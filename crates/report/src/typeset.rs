//! Typst の呼び出し。ファイルやネットワークには触れず、時計も読まない(同じ入力なら同じPDFになる)。

use std::sync::LazyLock;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::layout::Abs;
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook, FontInstance, FontVariant, FontVariations, FontWeight};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// 入力の誤りか、対応範囲の外
    Input(Vec<String>),
    /// 組版の失敗。プログラムの不具合
    Typeset(Vec<String>),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(m) => write!(f, "{}", m.join("\n")),
            Self::Typeset(m) => {
                write!(f, "計算書を組版できませんでした(プログラムの不具合です)\n{}", m.join("\n"))
            }
        }
    }
}

impl std::error::Error for Error {}

/// 標準の文字と、見出しや強調の文字の太さ。書体は 100〜900 のどの太さにもなる
pub(crate) const WEIGHTS: [u16; 2] = [300, 500];

static FONTS: LazyLock<Vec<Font>> = LazyLock::new(|| {
    let data = &include_bytes!("../../../assets/fonts/NotoSansJP-VariableFont_wght.ttf")[..];
    Font::iter(Bytes::new(data)).collect()
});

/// 幅を測るための、[`WEIGHTS`] の太さの書体
static FACES: LazyLock<[FontInstance; 2]> = LazyLock::new(|| {
    WEIGHTS.map(|weight| {
        let variant = FontVariant { weight: FontWeight::from_number(weight), ..FontVariant::default() };
        FONTS[0].clone().instantiate(variant, Abs::pt(10.0), &FontVariations::default())
    })
});

/// 1行に置いた文字の幅 mm。`size` はポイント。字詰めは数えない
pub(crate) fn width(size: f64, strong: bool, t: &str) -> f64 {
    let face = &FACES[usize::from(strong)];
    // 書体にない文字は、全角1文字分とみなす
    let advance = |c| face.ttf().glyph_index(c).and_then(|g| face.x_advance(g.0)).map_or(1.0, |v| v.get());
    t.chars().map(advance).sum::<f64>() * Abs::pt(size).to_mm()
}

struct Paper {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    source: Source,
}

impl World for Paper {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }
    fn main(&self) -> FileId {
        self.source.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.source.id() { Ok(self.source.clone()) } else { Err(FileError::AccessDenied) }
    }
    fn file(&self, _: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        FONTS.get(index).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

/// 組版の結果と、組版中の警告
pub(crate) fn typeset(source: String) -> Result<(PagedDocument, Vec<String>), Error> {
    let world = Paper {
        library: LazyHash::new(Library::default()),
        book: LazyHash::new(FontBook::from_fonts(FONTS.iter())),
        source: Source::detached(source),
    };
    let result = typst::compile::<PagedDocument>(&world);
    let messages = |d: &[typst::diag::SourceDiagnostic]| d.iter().map(|d| d.message.to_string()).collect();
    let warnings: Vec<String> = messages(&result.warnings);
    match result.output {
        Ok(doc) => Ok((doc, warnings)),
        Err(e) => Err(Error::Typeset(messages(&e))),
    }
}

pub(crate) fn pdf(source: String, name: &str) -> Result<Vec<u8>, Error> {
    let (doc, _) = typeset(source)?;
    let options = typst_pdf::PdfOptions {
        ident: Smart::Custom(name.to_string()),
        creator: Smart::Custom(Some("みんなの建築設計".to_string())),
        ..Default::default()
    };
    typst_pdf::pdf(&doc, &options)
        .map_err(|e| Error::Typeset(e.iter().map(|d| d.message.to_string()).collect()))
}

/// 文字を Typst の文字列にする。記号を命令として読ませない。
pub(crate) fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

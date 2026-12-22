//! Typst の呼び出し。ファイルやネットワークには触れず、時計も読まない(同じ入力なら同じPDFになる)。

use std::sync::LazyLock;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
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

static FONTS: LazyLock<Vec<Font>> = LazyLock::new(|| {
    [
        &include_bytes!("../../../assets/fonts/BIZUDGothic-Regular.ttf")[..],
        &include_bytes!("../../../assets/fonts/BIZUDGothic-Bold.ttf")[..],
    ]
    .into_iter()
    .flat_map(|data| Font::iter(Bytes::new(data)))
    .collect()
});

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

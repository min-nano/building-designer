//! 入力ファイルをたどり、`import` で分けた表を1つの表として読めるようにする。
//!
//! どの表にも `import = "ファイル名"`(複数なら配列)を書ける。読み込んだファイルの中身は、
//! その表に直接書いたのと同じに扱う。同じ項目が2か所にあれば誤りにし、どちらかを黙って優先しない。

use crate::{Diagnostic, Place};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::{Deref, DerefMut, Range};
use toml_edit::{Document, Item, TableLike, Value};

/// 物件のファイルの、決まった名前。ほかの名前も使えるが、同じフォルダにこの名前があれば優先する
pub const ENTRY: &str = "project.toml";
const IMPORT: &str = "import";
pub(crate) const FORMAT_KEY: &str = "format";

/// 読み込みの回数の上限。互いに何度も読み込む入力で終わらなくなるのを防ぐ。
const MAX_IMPORTS: usize = 1_000;

struct Doc<'a> {
    pub file: &'a str,
    text: &'a str,
    parsed: Option<Document<&'a str>>,
}

impl Doc<'_> {
    pub fn line(&self, span: Option<Range<usize>>) -> usize {
        let at = span.map_or(0, |s| s.start).min(self.text.len());
        self.text.as_bytes()[..at].iter().filter(|b| **b == b'\n').count() + 1
    }
}

/// 物件1件の入力ファイル(ファイル名 → 本文)と、最初に読むファイルの名前
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Files {
    /// 最初に読むファイル。ほかのファイルの名前は、このファイルのあるフォルダから見た位置で書く
    pub entry: String,
    pub texts: BTreeMap<String, String>,
}

impl Deref for Files {
    type Target = BTreeMap<String, String>;
    fn deref(&self) -> &Self::Target {
        &self.texts
    }
}

impl DerefMut for Files {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.texts
    }
}

/// 最初に並べたものを、最初に読むファイルとする
impl<const N: usize> From<[(String, String); N]> for Files {
    fn from(list: [(String, String); N]) -> Self {
        Self { entry: list.first().map_or_else(String::new, |(name, _)| name.clone()), texts: list.into() }
    }
}

/// 物件のファイル(最初に読むファイル)か。いちばん外側に `format` を書いたファイルを、そう見なす。
/// 書きかけで TOML として読めないときは、最初の見出しより前の行から探す
pub fn is_entry(text: &str) -> bool {
    match Document::parse(text) {
        Ok(d) => d.as_table().contains_key(FORMAT_KEY),
        Err(_) => (text.lines().map(str::trim_start).take_while(|l| !l.starts_with('[')))
            .any(|l| l.split_once('=').is_some_and(|(key, _)| key.trim_end() == FORMAT_KEY)),
    }
}

/// 最初のファイルからたどれるファイル
pub(crate) struct Docs<'a> {
    entry: &'a str,
    /// たどった順
    order: Vec<&'a str>,
    docs: BTreeMap<&'a str, Doc<'a>>,
    errors: RefCell<Vec<Diagnostic>>,
    imports: Cell<usize>,
}

/// 物件のフォルダの中だけを指す名前か。フォルダの区切りは `/` とする。
fn check_name(name: &str) -> Result<(), String> {
    let inside = name.split('/').all(|s| !matches!(s, "" | "." | "..")) && !name.contains(['\\', ':']);
    if inside && name.ends_with(".toml") {
        Ok(())
    } else {
        Err(format!(
            "\"{name}\" は、最初に読むファイルのあるフォルダから見た .toml ファイルの名前で書いてください"
        ))
    }
}

/// `import` に書かれた名前。書き方が違えば None
fn names(item: &Item) -> Option<Vec<&str>> {
    match item.as_array() {
        Some(a) => a.iter().map(|v| v.as_str()).collect(),
        None => item.as_str().map(|s| vec![s]),
    }
}

fn collect_imports<'t>(table: &'t dyn TableLike, out: &mut Vec<&'t str>) {
    for (key, item) in table.iter() {
        if key == IMPORT {
            out.extend(names(item).into_iter().flatten().filter(|n| check_name(n).is_ok()));
        } else if let Some(t) = item.as_table_like() {
            collect_imports(t, out);
        }
    }
}

/// `entry` から順に、読み込みをたどって集める。`read` はファイルがなければ None を返す。
pub fn load<E>(entry: &str, mut read: impl FnMut(&str) -> Result<Option<String>, E>) -> Result<Files, E> {
    let mut files = Files { entry: entry.to_string(), texts: BTreeMap::new() };
    let mut tried = BTreeSet::new();
    let mut queue = VecDeque::from([entry.to_string()]);
    while let Some(name) = queue.pop_front() {
        if !tried.insert(name.clone()) {
            continue;
        }
        let Some(text) = read(&name)? else { continue };
        if let Ok(d) = Document::parse(text.as_str()) {
            let mut found = Vec::new();
            collect_imports(d.as_table(), &mut found);
            queue.extend(found.into_iter().map(str::to_string));
        }
        files.insert(name, text);
    }
    Ok(files)
}

/// 計算に使うファイルの名前。最初のファイルから読み込みをたどった順
pub fn used_files(files: &Files) -> Vec<String> {
    Docs::read(files).order.iter().map(|s| s.to_string()).collect()
}

/// 行の値に、引用符で囲まない式があるか。数字のすぐ後に演算の記号があれば、式とみなす
fn has_bare_formula(line: &str) -> bool {
    let value = line.split_once('=').map_or(line, |(_, value)| value);
    let bare: String = value.split('"').step_by(2).collect::<Vec<_>>().join("\"");
    let bare: Vec<char> =
        bare.split('#').next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
    bare.windows(2).any(|w| w[0].is_ascii_digit() && "+-*/".contains(w[1]))
}

impl<'a> Docs<'a> {
    pub fn read(files: &'a Files) -> Self {
        let mut out = Docs {
            entry: &files.entry,
            order: Vec::new(),
            docs: BTreeMap::new(),
            errors: RefCell::default(),
            imports: Cell::new(0),
        };
        let mut queue = VecDeque::from([files.entry.clone()]);
        while let Some(name) = queue.pop_front() {
            // ないファイルは、読み込みを書いた行の誤りとして Table が知らせる
            let Some((file, text)) = files.get_key_value(&name) else { continue };
            if out.docs.contains_key(file.as_str()) {
                continue;
            }
            let mut doc = Doc { file, text, parsed: None };
            match Document::parse(text.as_str()) {
                Ok(d) => {
                    let mut found = Vec::new();
                    collect_imports(d.as_table(), &mut found);
                    queue.extend(found.into_iter().map(str::to_string));
                    doc.parsed = Some(d);
                }
                Err(e) => {
                    let first = e.message().lines().next().unwrap_or("").to_string();
                    let line = doc.line(e.span());
                    let is_formula = text.lines().nth(line - 1).is_some_and(has_bare_formula);
                    let hint = if is_formula {
                        "。式は \"1820/3\" のように引用符で囲みます"
                    } else {
                        ""
                    };
                    out.error(file, line, format!("TOML として読めません: {first}{hint}"));
                }
            }
            out.order.push(file);
            out.docs.insert(file, doc);
        }
        if out.docs.is_empty() {
            out.error(&files.entry, 1, "ファイルがありません。このファイルから順に読み込みます");
        }
        out
    }

    pub fn error(&self, file: &str, line: usize, message: impl Into<String>) {
        self.errors.borrow_mut().push(Diagnostic { file: file.into(), line, message: message.into() });
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.borrow().is_empty()
    }

    /// たどった順、行の順に並べた誤り
    pub fn into_errors(self) -> Vec<Diagnostic> {
        let mut errors = self.errors.into_inner();
        errors.sort_by_key(|e| (self.order.iter().position(|n| *n == e.file), e.line));
        errors.dedup();
        errors
    }

    pub fn entry(&self) -> &'a str {
        self.entry
    }

    pub fn root(&'a self) -> Option<Table<'a>> {
        let doc = self.docs.get(self.entry)?;
        let table = doc.parsed.as_ref()?.as_table();
        let part = Part { doc, table, path: Vec::new(), line: 1, chain: vec![doc.file] };
        Some(Table::new(self, String::new(), vec![part]))
    }
}

/// 表のうち、1つのファイルの1か所に書かれた部分
#[derive(Clone)]
struct Part<'a> {
    pub doc: &'a Doc<'a>,
    pub table: &'a dyn TableLike,
    /// ファイルの中での場所
    pub path: Vec<String>,
    line: usize,
    /// ここに至るまでに読み込んだファイル
    chain: Vec<&'a str>,
}

impl Part<'_> {
    /// `import` のほかに書かれた項目があるか
    fn has_content(&self) -> bool {
        self.table.iter().any(|(k, _)| k != IMPORT)
    }
}

/// 表を1つ読む。読んだ項目を覚え、最後に読まなかった項目を誤りとして出す。
pub(crate) struct Table<'a> {
    docs: &'a Docs<'a>,
    parts: Vec<Part<'a>>,
    /// 読み込みを開いたあとの場所(例 "members.C1")
    pub path: String,
    seen: RefCell<BTreeSet<String>>,
    /// 読み込めなかった部分がある。足りない項目を重ねて知らせない。
    broken: bool,
}

impl<'a> Table<'a> {
    fn new(docs: &'a Docs<'a>, path: String, written: Vec<Part<'a>>) -> Self {
        let mut t = Self { docs, parts: Vec::new(), path, seen: RefCell::default(), broken: false };
        for part in written {
            t.expand(part);
        }
        t.check_duplicates();
        t
    }

    fn expand(&mut self, part: Part<'a>) {
        let import = part.table.get_key_value(IMPORT);
        self.parts.push(part.clone());
        let Some((key, item)) = import else { return };
        let line = part.doc.line(key.span().or_else(|| item.span()));
        let fail = |t: &mut Self, message: String| {
            t.broken = true;
            t.docs.error(part.doc.file, line, format!("{}: {message}", t.name(IMPORT)));
        };
        let Some(names) = names(item) else {
            return fail(self, "\"walls.toml\" か [\"a.toml\", \"b.toml\"] のように書いてください".into());
        };
        for name in names {
            self.docs.imports.set(self.docs.imports.get() + 1);
            if self.docs.imports.get() > MAX_IMPORTS {
                return fail(self, format!("読み込みが {MAX_IMPORTS} 回を超えました"));
            }
            if let Err(m) = check_name(name) {
                fail(self, m);
            } else if part.chain.contains(&name) {
                fail(self, format!("\"{name}\" が自分自身を読み込んでいます"));
            } else if let Some(doc) = self.docs.docs.get(name) {
                // TOML として読めないファイルは、読んだときに知らせてある
                let Some(parsed) = &doc.parsed else {
                    self.broken = true;
                    continue;
                };
                let mut chain = part.chain.clone();
                chain.push(doc.file);
                self.expand(Part { doc, table: parsed.as_table(), path: Vec::new(), line: 1, chain });
            } else {
                fail(self, format!("\"{name}\" がありません"));
            }
        }
    }

    fn check_duplicates(&self) {
        for (i, part) in self.parts.iter().enumerate() {
            for (key, item) in part.table.iter().filter(|(k, _)| *k != IMPORT) {
                let Some((first, other)) = self.parts[..i].iter().find_map(|p| Some((p, p.table.get(key)?)))
                else {
                    continue;
                };
                // [見出し] で書いた表どうしは、中身を合わせて読む
                if !(item.is_table() && other.is_table()) {
                    let (here, there) = (line_in(part, key), line_in(first, key));
                    self.docs.error(
                        part.doc.file,
                        here,
                        format!("{}: {} の{there}行目にも書かれています", self.name(key), first.doc.file),
                    );
                }
            }
        }
    }

    pub fn name(&self, key: &str) -> String {
        if self.path.is_empty() { key.to_string() } else { format!("{}.{key}", self.path) }
    }

    /// 中身が書かれている部分。どこにもなければ最初の部分
    fn home(&self) -> &Part<'a> {
        self.parts.iter().find(|p| p.has_content()).unwrap_or(&self.parts[0])
    }

    fn part_of(&self, key: &str) -> Option<(&Part<'a>, &'a Item)> {
        self.parts.iter().find_map(|p| Some((p, p.table.get(key)?)))
    }

    /// この表が書かれた場所
    pub fn place(&self) -> Place {
        let p = self.home();
        Place { file: p.doc.file.to_string(), line: p.line, path: p.path.clone() }
    }

    pub fn place_of(&self, key: &str) -> Place {
        let Some((p, _)) = self.part_of(key) else { return self.place() };
        let mut path = p.path.clone();
        path.push(key.to_string());
        Place { file: p.doc.file.to_string(), line: line_in(p, key), path }
    }

    pub fn error(&self, key: &str, message: impl std::fmt::Display) {
        let at = self.place_of(key);
        self.docs.error(&at.file, at.line, format!("{}: {message}", self.name(key)));
    }

    /// 表全体についての誤り
    pub fn error_here(&self, message: impl std::fmt::Display) {
        let at = self.place();
        self.docs.error(&at.file, at.line, format!("{}: {message}", self.path));
    }

    /// 項目の値の中の1か所についての誤り
    pub fn error_at(&self, key: &str, span: Option<Range<usize>>, message: impl std::fmt::Display) {
        if let Some((p, _)) = self.part_of(key) {
            self.docs.error(p.doc.file, p.doc.line(span), format!("{}: {message}", self.name(key)));
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.part_of(key).is_some()
    }

    pub fn optional(&self, key: &str) -> Option<&'a Item> {
        self.seen.borrow_mut().insert(key.to_string());
        self.part_of(key).map(|(_, item)| item)
    }

    pub fn required(&self, key: &str) -> Option<&'a Item> {
        let item = self.optional(key);
        if item.is_none() && !self.broken {
            let at = self.place();
            self.docs.error(&at.file, at.line, format!("{} がありません", self.name(key)));
        }
        item
    }

    /// 読み込めなかった部分があり、書かれていない項目を誤りと言えない
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    pub fn table(&self, key: &str) -> Option<Table<'a>> {
        self.required(key)?;
        self.optional_table(key)
    }

    pub fn optional_table(&self, key: &str) -> Option<Table<'a>> {
        let first = self.optional(key)?;
        if first.as_table_like().is_none() {
            self.error(key, "表([見出し] か { } )で書いてください");
            return None;
        }
        let mut parts = Vec::new();
        for p in &self.parts {
            let Some(item) = p.table.get(key) else { continue };
            // 重複の誤りは check_duplicates が知らせる
            if !parts.is_empty() && !(first.is_table() && item.is_table()) {
                continue;
            }
            let Some(table) = item.as_table_like() else { continue };
            let mut path = p.path.clone();
            path.push(key.to_string());
            parts.push(Part { doc: p.doc, table, path, line: line_in(p, key), chain: p.chain.clone() });
        }
        Some(Table::new(self.docs, self.name(key), parts))
    }

    /// 配列の項目の `index` 番目に書かれた { }
    pub fn element(&self, key: &str, index: usize, value: &'a Value) -> Option<Table<'a>> {
        let table = value.as_inline_table()?;
        let (p, _) = self.part_of(key)?;
        let mut path = p.path.clone();
        path.extend([key.to_string(), index.to_string()]);
        let part = Part { doc: p.doc, table, path, line: p.doc.line(value.span()), chain: p.chain.clone() };
        Some(Table::new(self.docs, format!("{}[{index}]", self.name(key)), vec![part]))
    }

    /// `import` を除く項目の名前。書かれた順で、重複はない
    pub fn keys(&self) -> Vec<&'a str> {
        let mut known = BTreeSet::new();
        self.parts
            .iter()
            .flat_map(|p| p.table.iter().map(|(k, _)| k))
            .filter(|k| *k != IMPORT && known.insert(*k))
            .collect()
    }

    /// 残りの項目を読まずに済ませ、知らない項目として知らせない
    pub fn ignore_rest(&self) {
        self.seen.borrow_mut().extend(self.keys().into_iter().map(str::to_string));
    }

    pub fn finish(&self) {
        for key in self.keys() {
            if !self.seen.borrow().contains(key) {
                self.error(key, "知らない項目です。つづりを確かめてください");
            }
        }
    }
}

fn line_in(part: &Part, key: &str) -> usize {
    match part.table.get_key_value(key) {
        Some((k, v)) => part.doc.line(k.span().or_else(|| v.span())),
        None => part.line,
    }
}

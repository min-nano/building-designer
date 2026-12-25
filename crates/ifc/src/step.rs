//! STEP(ISO 10303-21)の行を組み立てる最小の部品。

use std::fmt::Write;

/// 書き出した行への参照(`#12`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ref(usize);

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.0)
    }
}

#[derive(Default)]
pub struct Lines {
    text: String,
    count: usize,
}

impl Lines {
    pub fn push(&mut self, entity: impl std::fmt::Display) -> Ref {
        self.count += 1;
        // String への書き込みは失敗しない
        let _ = writeln!(self.text, "#{}={entity};", self.count);
        Ref(self.count)
    }
    pub fn into_text(self) -> String {
        self.text
    }
}

/// 参照の並び `(#1,#2)`
pub fn list(refs: &[Ref]) -> String {
    let v: Vec<String> = refs.iter().map(Ref::to_string).collect();
    format!("({})", v.join(","))
}

/// 実数。STEP では小数点が必ず要り、小文字の e は使えない。
pub fn real(v: f64) -> String {
    let mut s = format!("{v:.9}");
    while s.ends_with('0') && !s.ends_with(".0") {
        s.pop();
    }
    if s == "-0.0" { "0.0".into() } else { s }
}

pub fn reals(v: &[f64]) -> String {
    let v: Vec<String> = v.iter().map(|v| real(*v)).collect();
    format!("({})", v.join(","))
}

/// 文字列。ASCII 以外は `\X2\` で書く。BMP の外の文字も UTF-16 の組で表せないため `\X4\` を使う。
pub fn text(s: &str) -> String {
    let mut out = String::from("'");
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            _ => {
                let wide = |c: char| c as u32 > 0xFFFF;
                let plain = |c: &char| !(' '..='~').contains(c);
                let w = wide(c);
                let hex = |c: char| if w { format!("{:08X}", c as u32) } else { format!("{:04X}", c as u32) };
                out.push_str(if w { "\\X4\\" } else { "\\X2\\" });
                out.push_str(&hex(c));
                while let Some(n) = chars.next_if(|n| plain(n) && wide(*n) == w) {
                    out.push_str(&hex(n));
                }
                out.push_str("\\X0\\");
            }
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_reals_and_text() {
        assert_eq!(real(910.0), "910.0");
        assert_eq!(real(-0.0), "0.0");
        assert_eq!(real(-1e-12), "0.0");
        assert_eq!(real(0.1), "0.1");
        assert_eq!(text("it's"), "'it''s'");
        assert_eq!(text(r"a\b"), r"'a\\b'");
        assert_eq!(text("柱:C1"), "'\\X2\\67F1\\X0\\:C1'");
        assert_eq!(text("通り芯"), "'\\X2\\901A308A82AF\\X0\\'");
        assert_eq!(text("𠮷野"), "'\\X4\\00020BB7\\X0\\\\X2\\91CE\\X0\\'");
        assert_eq!(text("改\n行"), "'\\X2\\6539000A884C\\X0\\'");
    }
}

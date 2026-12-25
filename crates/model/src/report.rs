//! 計算書の用紙と、図の縮尺。計算の結果には影響しない。

use crate::Place;
use crate::doc::Table;
use serde::{Serialize, Serializer};

/// 用紙。入力の書き方と、縦横の寸法 mm
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    pub name: &'static str,
    /// Typst での用紙の名前と、横に置くかどうか
    pub kind: &'static str,
    pub landscape: bool,
    /// 幅と高さ mm
    pub size: [f64; 2],
}

pub const PAPERS: [Paper; 4] = [
    Paper { name: "A4", kind: "a4", landscape: false, size: [210.0, 297.0] },
    Paper { name: "A4横", kind: "a4", landscape: true, size: [297.0, 210.0] },
    Paper { name: "A3", kind: "a3", landscape: false, size: [297.0, 420.0] },
    Paper { name: "A3横", kind: "a3", landscape: true, size: [420.0, 297.0] },
];

impl Serialize for Paper {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportSetup {
    pub paper: Paper,
    /// 縮尺の分母。`None` なら、用紙に収まる縮尺を自動で選ぶ
    pub scale: Option<u32>,
    /// 書かれた場所。`[report]` がなければ `None`
    #[serde(skip)]
    pub place: Option<Place>,
}

impl Default for ReportSetup {
    /// `[report]` がないとき。見た目だけの設定なので、これだけは省ける
    fn default() -> Self {
        Self { paper: PAPERS[0], scale: None, place: None }
    }
}

impl ReportSetup {
    pub(crate) fn read(t: &Table) -> Option<Self> {
        let paper = t.string("paper").and_then(|name| {
            let found = PAPERS.into_iter().find(|p| p.name == name);
            if found.is_none() {
                let names: Vec<&str> = PAPERS.iter().map(|p| p.name).collect();
                t.error("paper", format!("用紙は {} のどれかで書いてください", names.join("、")));
            }
            found
        });
        let scale = t.string("scale").and_then(|text| {
            let scale = scale(text);
            if scale.is_none() {
                t.error("scale", "縮尺は \"auto\" か、\"1/100\" のように 1/1〜1/10000 で書いてください");
            }
            scale
        });
        t.finish();
        Some(Self { paper: paper?, scale: scale?, place: Some(t.place()) })
    }
}

fn scale(text: &str) -> Option<Option<u32>> {
    if text == "auto" {
        return Some(None);
    }
    let digits = text.strip_prefix("1/").filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    let n = digits.parse().ok().filter(|n| (1..=10_000).contains(n))?;
    Some(Some(n))
}

#[cfg(test)]
mod tests {
    use super::scale;

    #[test]
    fn reads_scales() {
        assert_eq!(scale("auto"), Some(None));
        assert_eq!(scale("1/100"), Some(Some(100)));
        for wrong in ["100", "1/0", "1/", "1/-50", "1/+50", "1/50.5", "2/100", "1/10001", "1/99999999999", ""]
        {
            assert_eq!(scale(wrong), None, "{wrong}");
        }
    }
}

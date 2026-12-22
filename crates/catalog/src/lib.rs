//! 壁の仕様と倍率。値には出典と、確かめられていない点を必ず付ける。

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Source {
    /// 法令・告示・資料の名前と条項
    pub title: &'static str,
    /// 確かめた日
    pub checked_on: &'static str,
    /// 確かめられていない点。空でも、確かめた資料の範囲は docs/sources.md による
    pub unverified: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Panel {
    pub key: &'static str,
    pub name: &'static str,
    /// 厚さ mm
    pub thickness: f64,
    pub multiplier: f64,
    pub source: Source,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Brace {
    pub key: &'static str,
    pub name: &'static str,
    /// 厚さ、幅 mm
    pub size: [f64; 2],
    pub single: f64,
    /// たすき掛け
    pub double: f64,
    pub source: Source,
}

/// 昭56建告1100号の、令和6年国土交通省告示第447号より後の改正について
pub const LATER_AMENDMENT: &str =
    "令和6年告示第447号までの条文で確認。令和7年告示第976号による改正の内容は未確認";

pub const PANELS: &[Panel] = &[
    Panel {
        key: "plywood-9-n50",
        name: "構造用合板 9mm(大壁、N50@150以下)",
        thickness: 9.0,
        multiplier: 2.5,
        source: Source {
            title: "昭56建告1100号 別表第二(四)項",
            checked_on: "2026-12-22",
            unverified: LATER_AMENDMENT,
        },
    },
    Panel {
        key: "plywood-9-cn50",
        name: "構造用合板 9mm(大壁、CN50@外周75・他150以下)",
        thickness: 9.0,
        multiplier: 3.7,
        source: Source {
            title: "昭56建告1100号 別表第二(二)項",
            checked_on: "2026-12-22",
            unverified: LATER_AMENDMENT,
        },
    },
];

pub const BRACES: &[Brace] = &[Brace {
    key: "45x90",
    name: "筋かい 45×90",
    size: [45.0, 90.0],
    single: 2.0,
    double: 4.0,
    source: Source {
        title: "昭56建告1100号 別表第一(四)項、(六)項",
        checked_on: "2026-12-22",
        unverified: LATER_AMENDMENT,
    },
}];

pub fn panel(key: &str) -> Option<&'static Panel> {
    PANELS.iter().find(|p| p.key == key)
}

pub fn brace(key: &str) -> Option<&'static Brace> {
    BRACES.iter().find(|b| b.key == key)
}

//! 線材の断面。`[sections]` に名前を付けて並べ、`[members]` から名前で選ぶ。
//!
//! 形を足すときは、[`SectionShape`] に加える。Rust の中で形ごとに扱いを変える所は `match` で分けてあり、
//! 足りなければコンパイルの誤りになる。画面(web/src の viewer.ts と main.ts)は、手で合わせる。

use crate::doc::Table;
use crate::parse::Places;
use crate::units::Mm;
use serde::Serialize;
use std::ops::RangeInclusive;

/// 断面の寸法の範囲 mm
const SIZES: RangeInclusive<f64> = 15.0..=1_000.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// 入力で付けた名前
    pub id: String,
    #[serde(flatten)]
    pub shape: SectionShape,
}

/// 断面の形と寸法。材軸は、どの形でも [`SectionShape::bounds`] の長方形の中心を通る
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "shape", rename_all = "lowercase")]
pub enum SectionShape {
    /// 鉛直な部材では `width` が X方向、`depth` が Y方向。ほかは水平な幅と、それに直交するせい
    Rectangle {
        width: Mm,
        depth: Mm,
    },
    Circle {
        diameter: Mm,
    },
}

impl SectionShape {
    /// 入力に書く形の名前
    const NAMES: [&str; 2] = ["rectangle", "circle"];

    /// 断面を囲む長方形の幅とせい。上に載る横架材のせいや柱の面の位置など、外側の寸法だけが要る所で使う。
    /// 断面積や断面二次半径は、ここから求めずに形ごとに求める
    pub fn bounds(self) -> [Mm; 2] {
        match self {
            Self::Rectangle { width, depth } => [width, depth],
            Self::Circle { diameter } => [diameter; 2],
        }
    }

    /// 断面積 mm²
    pub fn area(self) -> f64 {
        match self {
            Self::Rectangle { width, depth } => width.0 * depth.0,
            Self::Circle { diameter } => std::f64::consts::PI / 4.0 * diameter.0 * diameter.0,
        }
    }

    /// 幅の向きと、せいの向きにたわむときの断面二次半径 mm
    pub fn radii_of_gyration(self) -> [f64; 2] {
        match self {
            Self::Rectangle { width, depth } => [width, depth].map(|v| v.0 / 12f64.sqrt()),
            Self::Circle { diameter } => [diameter.0 / 4.0; 2],
        }
    }

    /// 材軸まわりに 90 度回した形
    pub(crate) fn turned(self) -> Self {
        match self {
            Self::Rectangle { width, depth } => Self::Rectangle { width: depth, depth: width },
            Self::Circle { .. } => self,
        }
    }

    /// 寸法の書き方。例 "120×240"、"φ150"
    pub fn label(self) -> String {
        match self {
            Self::Rectangle { width, depth } => format!("{}×{}", width.0, depth.0),
            Self::Circle { diameter } => format!("φ{}", diameter.0),
        }
    }

    fn read(t: &Table) -> Option<Self> {
        let size = |key| t.number(key, SIZES).map(Mm);
        match t.string("shape") {
            Some("rectangle") => {
                let (width, depth) = (size("width"), size("depth"));
                Some(Self::Rectangle { width: width?, depth: depth? })
            }
            Some("circle") => Some(Self::Circle { diameter: size("diameter")? }),
            name => {
                if name.is_some() {
                    t.error("shape", format!("{} のどれかで書いてください", Self::NAMES.join("、")));
                }
                t.ignore_rest();
                None
            }
        }
    }
}

/// 断面の表。誤りのある断面は None にして、使った部材の側で重ねて知らせない
pub(crate) struct Sections {
    list: Vec<(String, Option<Section>)>,
    /// 読めなかった部分があり、ない名前を誤りと言えない
    incomplete: bool,
}

impl Sections {
    pub fn missing() -> Self {
        Self { list: Vec::new(), incomplete: true }
    }

    pub fn read(t: &Table, places: &mut Places) -> Self {
        let read = |id: &str, t: &Table| SectionShape::read(t).map(|shape| Section { id: id.into(), shape });
        let mut list = t.rows(places, |id, s| Some((id.to_string(), read(id, s))));
        // 表になっていない行も、名前はある
        for id in t.keys() {
            if list.iter().all(|(k, _)| k != id) {
                list.push((id.to_string(), None));
            }
        }
        Self { list, incomplete: t.is_broken() }
    }

    /// 部材の項目 `section` で選んだ断面
    pub fn chosen(&self, member: &Table) -> Option<Section> {
        let id = member.string("section")?;
        let found = self.list.iter().find(|(k, _)| k == id);
        if found.is_none() && !self.incomplete {
            member.error("section", format!("断面 \"{id}\" が sections にありません"));
        }
        found?.1.clone()
    }

    /// 書かれた順
    pub fn into_list(self) -> Vec<Section> {
        self.list.into_iter().filter_map(|(_, s)| s).collect()
    }
}

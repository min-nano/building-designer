//! 基礎の種類と、地盤の強さ。`[foundation]` に書く。
//!
//! 1つの建築物で違う構造の基礎を併用できない(令第38条第2項)ので、建物に1つだけ書く。

use crate::Place;
use crate::doc::Table;
use crate::units::{KnPerM2, Mm};
use serde::{Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoundationKind {
    /// べた基礎
    Mat,
    /// 布基礎
    Strip,
}

impl FoundationKind {
    pub const ALL: [Self; 2] = [Self::Mat, Self::Strip];
    /// 入力に書く名前
    pub fn label(self) -> &'static str {
        match self {
            Self::Mat => "べた基礎",
            Self::Strip => "布基礎",
        }
    }
}

impl Serialize for FoundationKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Foundation {
    #[serde(rename = "type")]
    pub kind: FoundationKind,
    /// 地盤の長期に生ずる力に対する許容応力度(地耐力)。改良した地盤では、改良後の値
    pub bearing_capacity: KnPerM2,
    /// 凍結深度。書かれていなければ、値を決めずに設計者の確認とする
    pub frost_depth: Option<Mm>,
    /// `type` と `long_term_bearing_capacity` が書かれた場所
    #[serde(skip)]
    pub places: [Place; 2],
    /// `frost_depth` が書かれた場所
    #[serde(skip)]
    pub frost_place: Option<Place>,
}

impl Foundation {
    pub(crate) fn read(t: &Table) -> Option<Self> {
        const KEYS: [&str; 2] = ["type", "long_term_bearing_capacity"];
        const FROST: &str = "frost_depth";
        let kind = t.string(KEYS[0]).and_then(|name| {
            let kind = FoundationKind::ALL.into_iter().find(|k| k.label() == name);
            if kind.is_none() {
                let known = FoundationKind::ALL.map(FoundationKind::label).join("、");
                t.error(KEYS[0], format!("{known} のどれかで書いてください"));
            }
            kind
        });
        let bearing_capacity = t.number(KEYS[1], 1.0..=1_000.0).map(KnPerM2);
        // 0 は、凍結しない土地。0 より大きく LEAST に満たない値は、m で書いた誤りとみなす
        const LEAST: f64 = 10.0;
        let is_frost_given = t.has(FROST);
        let frost_depth = if is_frost_given { t.number(FROST, 0.0..=2_000.0).map(Mm) } else { None };
        if frost_depth.is_some_and(|d| d.0 > 0.0 && d.0 < LEAST) {
            t.error(FROST, "凍結深度が小さすぎます。mm で書いてください");
        }
        t.finish();
        Some(Self {
            kind: kind?,
            bearing_capacity: bearing_capacity?,
            frost_depth,
            places: KEYS.map(|k| t.place_of(k)),
            frost_place: is_frost_given.then(|| t.place_of(FROST)),
        })
    }
}

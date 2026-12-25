//! 地震力の計算に使う重さと、その集計の仕方。

use crate::Place;
use crate::doc::Table;
use crate::units::KnPerM2;
use serde::Serialize;

/// 部位の面積あたりの重さから、階ごとの重さを集計する仕方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Aggregation {
    /// 外壁の面積を、入力した外形と階高から求める
    Outline,
    /// 平面を決まった大きさの長方形とみなす。公開されている表計算ツールと同じ集計
    Rectangle,
}

/// 部位の面積あたりの重さと、集計の条件。記号は国土交通省の補足資料に合わせる。
#[derive(Debug, Clone, Serialize)]
pub struct Loads {
    pub aggregation: Aggregation,
    /// 床面積に対する屋根面の面積の比。勾配と軒の出による
    pub roof_area_ratio: f64,
    /// 外壁の面積に対する開口の面積の比
    pub opening_ratio: f64,
    /// G1 屋根(屋根面)
    pub roof: KnPerM2,
    /// D2 太陽光発電設備等(屋根面)
    pub solar: KnPerM2,
    /// D1 天井断熱材(床面積)
    pub ceiling_insulation: KnPerM2,
    /// G2 外壁(壁面)
    pub outer_wall: KnPerM2,
    /// D3 外壁断熱材(壁面)
    pub wall_insulation: KnPerM2,
    /// D4 窓(開口面)
    pub window: KnPerM2,
    /// G3 内壁(床面積。階高 [`INNER_WALL_HEIGHT`] のとき)
    pub inner_wall: KnPerM2,
    /// G4 床(床面積)
    pub floor: KnPerM2,
    /// P1 積載(床面積、地震用)
    pub live: KnPerM2,
    /// `aggregation` が書かれた場所
    #[serde(skip)]
    pub aggregation_place: Place,
}

/// 内壁の重さが表す階高 m。ほかの階高では比例させる
pub const INNER_WALL_HEIGHT: f64 = 2.8;

impl Loads {
    pub(crate) fn read(t: &Table) -> Option<Self> {
        const KEY: &str = "aggregation";
        let aggregation = t.string(KEY).and_then(|text| match text {
            "outline" => Some(Aggregation::Outline),
            "rectangle" => Some(Aggregation::Rectangle),
            _ => {
                t.error(KEY, "\"outline\"(建物の外形から)か \"rectangle\"(長方形と仮定)で書いてください");
                None
            }
        });
        let roof_area_ratio = t.number("roof_area_ratio", 1.0..=3.0);
        let opening_ratio = t.number("opening_ratio", 0.0..=0.9);
        let v = |k: &str| t.number(k, 0.0..=20.0).map(KnPerM2);
        let (roof, solar, ceiling_insulation) = (v("roof"), v("solar"), v("ceiling_insulation"));
        let (outer_wall, wall_insulation) = (v("outer_wall"), v("wall_insulation"));
        let (window, inner_wall) = (v("window"), v("inner_wall"));
        let (floor, live) = (v("floor"), v("live"));
        t.finish();
        Some(Self {
            aggregation: aggregation?,
            roof_area_ratio: roof_area_ratio?,
            opening_ratio: opening_ratio?,
            roof: roof?,
            solar: solar?,
            ceiling_insulation: ceiling_insulation?,
            outer_wall: outer_wall?,
            wall_insulation: wall_insulation?,
            window: window?,
            inner_wall: inner_wall?,
            floor: floor?,
            live: live?,
            aggregation_place: t.place_of(KEY),
        })
    }
}

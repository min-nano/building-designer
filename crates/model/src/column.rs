//! 柱の小径の検討に使う入力。必要な小径の求め方と、木材の強度。

use crate::Place;
use crate::doc::Table;
use crate::units::{NPerMm2, SquareMeter};
use serde::Serialize;

/// 必要な柱の小径の求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnMethod {
    /// 告示の算定式。荷重と、横架材の間の距離だけで決まる
    Formula,
    /// 座屈の理論式。柱が負担する床面積と、木材の強度も使う
    Buckling,
}

/// 入力の `[column_size]`
#[derive(Debug, Clone, Serialize)]
pub struct ColumnSizing {
    pub method: ColumnMethod,
    /// 柱1本が負担する床面積。座屈の理論式だけで使う。書いておけば、`method` だけで切り替えられる
    pub load_area: Option<SquareMeter>,
    /// `method` が書かれた場所
    #[serde(skip)]
    pub method_place: Place,
}

impl ColumnSizing {
    pub(crate) fn read(t: &Table) -> Option<Self> {
        const METHOD: &str = "method";
        const AREA: &str = "load_area";
        let method = t.string(METHOD).and_then(|text| match text {
            "formula" => Some(ColumnMethod::Formula),
            "buckling" => Some(ColumnMethod::Buckling),
            _ => {
                t.error(METHOD, "\"formula\"(告示の算定式)か \"buckling\"(座屈の理論式)で書いてください");
                None
            }
        });
        let is_needed = method == Some(ColumnMethod::Buckling) || t.has(AREA);
        let load_area = if is_needed { Some(t.number(AREA, 0.1..=100.0).map(SquareMeter)?) } else { None };
        t.finish();
        Some(Self { method: method?, load_area, method_place: t.place_of(METHOD) })
    }
}

/// 木材。柱から名前で選ぶ
#[derive(Debug, Clone, Serialize)]
pub struct Material {
    pub id: String,
    /// 繊維方向の圧縮の基準強度 Fc
    pub compressive_strength: NPerMm2,
}

impl Material {
    pub(crate) fn read(id: &str, t: &Table) -> Option<Self> {
        // kN/m² や kgf/cm² で書いた間違いは範囲外になる
        let strength = t.number("compressive_strength", 5.0..=60.0)?;
        Some(Self { id: id.to_string(), compressive_strength: NPerMm2(strength) })
    }
}

//! 床面積に入れた範囲。長方形・台形・三角形に分けて、寸法と面積をたどれるようにする。

use crate::lofts::{self, LoftPart, StoreyLofts};
use bd_model::seismic::Aggregation;
use bd_model::units::{Mm, SquareMeter};
use bd_model::{Area, Building, Point, Region, Trapezoid};
use serde::Serialize;

/// 階の床面積の算定範囲
#[derive(Debug, Clone, Default, Serialize)]
pub struct FloorArea {
    /// 単位面積あたりの必要壁量に掛ける床面積。`counts_voids` なら吹抜けを、小屋裏があれば小屋裏面積を含む
    pub area: SquareMeter,
    /// `voids` を `area` に含めているか。吹抜けがなければ false
    pub counts_voids: bool,
    /// 範囲を分けた長方形・台形・三角形。平面図で上から、左から。`counts_voids` なら、床の後に `voids` が続く
    pub parts: Vec<Trapezoid>,
    /// `area` に小屋裏面積を加えた、この階と上の階の小屋裏。零にできるものは入れない
    pub lofts: Vec<LoftPart>,
    /// 床面積(`area` から小屋裏面積を除いた値)から、分けた形の面積の合計を引いた残り。面と面の細いすき間の分で、ふつうは 0
    pub rest: SquareMeter,
    /// 範囲の縁の線分
    #[serde(skip)]
    pub boundary: Vec<[Point; 2]>,
    /// 役割を吹抜けと書いた所
    pub voids: Vec<Trapezoid>,
    /// 床のない所の縁の線分
    #[serde(skip)]
    pub void_boundary: Vec<[Point; 2]>,
}

impl FloorArea {
    /// `parts` の `index` 番目が、床面積に含めた吹抜けか
    pub fn is_void(&self, index: usize) -> bool {
        self.counts_voids && index + self.voids.len() >= self.parts.len()
    }

    /// 掛ける床面積に、床のほかの面積(吹抜けか小屋裏面積)を加えているか
    pub fn has_added(&self) -> bool {
        self.counts_voids || !self.lofts.is_empty()
    }

    /// 図と表で符号を付ける形の数
    pub fn marks(&self) -> usize {
        self.parts.len() + self.lofts.len()
    }

    /// 面積を小数第4位まで書くときに、残りを書く必要があるか
    pub fn has_rest(&self) -> bool {
        self.rest.0.abs() >= 5e-5
    }
}

/// 長さを m で書く。1 mm 未満の端数があるときだけ、桁を増やす
pub fn meters(v: Mm) -> String {
    let digits = if (v.0 - v.0.round()).abs() < 0.005 { 3 } else { 5 };
    format!("{:.digits$}", v.0 / 1000.0)
}

/// 分けた形1つの面積の式。単位は m
pub fn part_formula(part: &Trapezoid) -> String {
    let height = meters(part.height());
    let [a, b] = part.sides();
    if let Some(r) = part.rectangle() {
        let [x, y] = r.size().map(meters);
        return format!("{x}×{y}");
    }
    match (a.0 > 0.0, b.0 > 0.0) {
        (true, false) => format!("{}×{height}÷2", meters(a)),
        (false, true) => format!("{}×{height}÷2", meters(b)),
        _ => format!("({}+{})×{height}÷2", meters(a), meters(b)),
    }
}

pub(crate) fn floor_areas(b: &Building, lofts: &[StoreyLofts]) -> Vec<FloorArea> {
    let one = |storey: usize| {
        let found = b.enclosure.as_ref().map(|e| &e.storeys[storey]);
        let mut parts = found.map(|s| s.floor_parts.clone()).unwrap_or_default();
        let mut area = found.map(|s| s.floor).unwrap_or_default();
        let corners: Vec<[Point; 4]> = parts.iter().map(Trapezoid::corners).collect();
        let floor: Region = corners.iter().map(<[Point; 4]>::as_slice).collect();
        let void = Area::of([&b.void_region(storey)], |[void]| void);
        // 床の縁と外壁の、計算機の端数によるずれの分は、床のない所とみなさない
        let gap = b.gap();
        let is_wide = |r: &Trapezoid| {
            let [x, y] = r.bounds().size().map(|v| v.0);
            r.area().0 * 1e6 > gap * (x + y)
        };
        let voids = Some(void.pieces()).filter(|v| v.iter().any(is_wide));
        let mut boundary = Area::of([&floor], |[here]| here).boundary();
        let counts_voids = voids.is_some() && b.loads.aggregation == Aggregation::Rectangle;
        if let Some(voids) = voids.as_ref().filter(|_| counts_voids) {
            area.0 += void.area().0;
            parts.extend(voids);
            boundary = Area::of([&b.void_region(storey), &floor], |[void, floor]| void || floor).boundary();
        }
        // 残りは、小屋裏を加える前に求める
        let lofts = lofts::added(lofts, storey, None);
        FloorArea {
            area: SquareMeter(area.0 + lofts::total(&lofts)),
            counts_voids,
            lofts,
            rest: SquareMeter(area.0 - parts.iter().map(|r| r.area().0).sum::<f64>()),
            boundary,
            void_boundary: voids.as_ref().map(|_| void.boundary()).unwrap_or_default(),
            voids: voids.unwrap_or_default(),
            parts,
        }
    };
    (0..b.storeys.len()).map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_triangle_has_its_own_formula() {
        for y in [[0.0, 0.0, 1000.0], [1000.0, 1000.0, 0.0]] {
            let p = [Point::new(0.0, y[0]), Point::new(2000.0, y[1]), Point::new(2000.0, y[2])];
            let region: Region = [p.as_slice()].into_iter().collect();
            let pieces = Area::of([&region], |[inside]| inside).pieces();
            let formulas: Vec<String> = pieces.iter().map(part_formula).collect();
            assert!(formulas == ["2.000×1.000÷2"] || formulas == ["1.000×2.000÷2"], "{formulas:?}");
            assert!((pieces[0].area().0 - 1.0).abs() < 1e-9);
        }
    }
}

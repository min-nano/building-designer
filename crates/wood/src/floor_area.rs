//! 床面積に入れた範囲。長方形に分けて、寸法と面積をたどれるようにする。

use bd_model::units::{Mm, SquareMeter};
use bd_model::{Area, Building, Point, Rectangle, Region};
use serde::Serialize;

/// 階の床面積の算定範囲
#[derive(Debug, Clone, Default, Serialize)]
pub struct FloorArea {
    /// 計算に使う床面積
    pub area: SquareMeter,
    /// 範囲を分けた長方形。平面図で上から、左から
    pub parts: Vec<Rectangle>,
    /// 床面積から長方形の面積の合計を引いた残り。面と面の細いすき間の分で、ふつうは 0
    pub rest: SquareMeter,
    /// 範囲の縁の線分
    #[serde(skip)]
    pub boundary: Vec<[Point; 2]>,
    /// 屋内のうち、階の床のない所(吹抜け)
    pub voids: Vec<Rectangle>,
    /// 床のない所の縁の線分
    #[serde(skip)]
    pub void_boundary: Vec<[Point; 2]>,
}

impl FloorArea {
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

pub(crate) fn floor_areas(b: &Building) -> Vec<FloorArea> {
    let one = |storey: usize| {
        let found = b.enclosure.as_ref().map(|e| &e.storeys[storey]);
        let parts = found.map(|s| s.floor_parts.clone()).unwrap_or_default();
        let area = found.map(|s| s.floor).unwrap_or_default();
        let corners: Vec<[Point; 4]> = parts.iter().map(Rectangle::corners).collect();
        let floor: Region = corners.iter().map(<[Point; 4]>::as_slice).collect();
        let void = Area::of([&b.indoor(storey), &floor], |[inside, floor]| inside && !floor);
        // 床の縁と外壁の、計算機の端数によるずれの分は、床のない所とみなさない
        let gap = b.gap();
        let is_wide = |r: &Rectangle| r.size().iter().all(|v| v.0 > gap);
        let voids = Some(void.rectangles()).filter(|v| v.iter().any(is_wide));
        FloorArea {
            area,
            rest: SquareMeter(area.0 - parts.iter().map(|r| r.area().0).sum::<f64>()),
            boundary: Area::of([&floor], |[here]| here).boundary(),
            void_boundary: voids.as_ref().map(|_| void.boundary()).unwrap_or_default(),
            voids: voids.unwrap_or_default(),
            parts,
        }
    };
    (0..b.storeys.len()).map(one).collect()
}

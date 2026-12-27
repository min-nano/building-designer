//! 床面積に入れた範囲。長方形に分けて、寸法と面積をたどれるようにする。

use bd_model::envelope::GAP;
use bd_model::units::{Mm, SquareMeter};
use bd_model::{Area, Building, Point, Rectangle, Region};
use serde::Serialize;

/// 階の床面積の算定範囲
#[derive(Debug, Clone, Serialize)]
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
    /// まわりにあるが、床面積に入れない所
    pub excluded: Vec<Excluded>,
}

/// 床面積に入れない所。種類ごとに1つ
#[derive(Debug, Clone, Serialize)]
pub struct Excluded {
    pub kind: ExcludedKind,
    pub parts: Vec<Rectangle>,
    #[serde(skip)]
    pub boundary: Vec<[Point; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ExcludedKind {
    /// 屋内で、階の床のない所
    #[serde(rename = "吹抜け")]
    Void,
    /// 階の床の層にある、下屋の小屋梁面
    #[serde(rename = "下屋")]
    LeanTo,
    /// 屋内の範囲に囲まれた屋外
    #[serde(rename = "中庭")]
    Courtyard,
}

impl ExcludedKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Void => "吹抜け",
            Self::LeanTo => "下屋",
            Self::Courtyard => "中庭",
        }
    }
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

pub(crate) fn floor_areas(b: &Building) -> [FloorArea; 2] {
    [0, 1].map(|storey| {
        let found = b.enclosure.as_ref().map(|e| &e.storeys[storey]);
        let parts = found.map(|s| s.floor_parts.clone()).unwrap_or_default();
        let area = found.map(|s| s.floor).unwrap_or_default();
        let corners: Vec<[Point; 4]> = parts.iter().map(Rectangle::corners).collect();
        let floor: Region = corners.iter().map(<[Point; 4]>::as_slice).collect();
        let (indoor, faces) = (b.indoor(storey), b.layer_region(b.storeys[storey].lower_layer));
        let counted = Area::of([&floor], |[here]| here);
        let excluded = [
            (ExcludedKind::Void, Area::of([&indoor, &floor], |[inside, floor]| inside && !floor)),
            (ExcludedKind::LeanTo, Area::of([&faces, &indoor], |[face, inside]| face && !inside)),
            (ExcludedKind::Courtyard, Area::of([&indoor], |[inside]| inside).holes()),
        ];
        FloorArea {
            area,
            rest: SquareMeter(area.0 - parts.iter().map(|r| r.area().0).sum::<f64>()),
            parts,
            boundary: counted.boundary(),
            excluded: excluded.into_iter().filter_map(|(kind, area)| exclude(kind, &area)).collect(),
        }
    })
}

/// 床の縁と外壁の、数 mm のずれの分は、入れない所とみなさない
fn exclude(kind: ExcludedKind, area: &Area) -> Option<Excluded> {
    let parts = area.rectangles();
    let is_wide = |r: &Rectangle| r.size().iter().all(|v| v.0 > GAP);
    parts.iter().any(is_wide).then(|| Excluded { kind, parts, boundary: area.boundary() })
}

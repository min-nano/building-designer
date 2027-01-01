//! 木材を相欠きで縦横に組んだ格子壁(面格子壁)

use crate::infill;
use bd_model::wall::{Clause, Layer, Paper, Placement, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{LATER_AMENDMENT, Source};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "lattice-wall", read };

/// 見付け幅(以上)、厚さ(以上)、格子の間隔(以上、以下)mm と倍率。昭56建告1100号 別表第八
const ROWS: [(f64, f64, [f64; 2], f64); 3] = [
    (45.0, 90.0, [90.0, 160.0], 0.9),
    (90.0, 90.0, [180.0, 310.0], 0.6),
    (105.0, 105.0, [180.0, 310.0], 1.0),
];

#[derive(Debug)]
struct LatticeWall {
    /// 木材の厚さ(壁の厚さの向き)、見付け幅 mm
    size: [f64; 2],
    pitch: f64,
    multiplier: f64,
}

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    let (size, pitch) = (t.size("size", 5.0..=300.0), t.number("pitch", 10.0..=1_000.0));
    let (size, pitch) = (size?, pitch?);
    let Some(multiplier) = find(size, pitch) else {
        t.error(
            "type",
            "告示の表に、この木材と間隔の格子壁はありません。size は [厚さ, 見付け幅] の順です。\
             間隔 90〜160 mm なら厚さ 90 mm・見付け幅 45 mm 以上、\
             180〜310 mm なら厚さ、見付け幅とも 90 mm 以上にしてください",
        );
        return None;
    };
    Some(Arc::new(LatticeWall { size, pitch, multiplier }))
}

/// 条件に合う行のうち、倍率がいちばん大きいもの
fn find([thickness, face]: [f64; 2], pitch: f64) -> Option<f64> {
    let fits = |(w, t, [low, high], _): &&(f64, f64, [f64; 2], f64)| {
        face >= *w && thickness >= *t && (*low..=*high).contains(&pitch)
    };
    ROWS.iter().filter(fits).map(|r| r.3).max_by(f64::total_cmp)
}

impl WallElement for LatticeWall {
    fn name(&self) -> String {
        let [thickness, face] = self.size;
        format!("格子壁 厚さ{thickness}×見付け{face}@{}(相欠き、継手なし、含水率15%以下)", self.pitch)
    }
    fn multiplier(&self) -> Option<f64> {
        Some(self.multiplier)
    }
    fn source(&self) -> Source {
        Source {
            title: "昭56建告1100号 第一第十号、別表第八",
            checked_on: "2027-01-01",
            unverified: LATER_AMENDMENT,
        }
    }
    fn layer(&self) -> Layer {
        Layer::Frame
    }
    fn clause(&self) -> Option<Clause> {
        Some(Clause::Lattice)
    }
    /// 輪郭の中を、等間隔の線で区切る
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        infill::outline(self.size[0], Some(1.0), at, paper)
    }
    /// 格子の1本ずつは描かず、厚さだけの1枚にする
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        infill::solids("格子壁", self.size[0], at.clear, at).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_table() {
        for (size, pitch, expected) in [
            ([90.0, 45.0], 90.0, Some(0.9)),
            ([90.0, 45.0], 160.0, Some(0.9)),
            ([90.0, 45.0], 161.0, None),
            ([90.0, 45.0], 180.0, None),
            ([90.0, 90.0], 180.0, Some(0.6)),
            ([90.0, 90.0], 310.0, Some(0.6)),
            ([90.0, 105.0], 200.0, Some(0.6)),
            ([105.0, 105.0], 310.0, Some(1.0)),
            ([105.0, 105.0], 311.0, None),
            ([105.0, 105.0], 120.0, Some(0.9)),
            ([45.0, 90.0], 90.0, None),
        ] {
            assert_eq!(find(size, pitch), expected, "{size:?} {pitch}");
        }
    }
}

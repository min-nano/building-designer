//! 筋かい1組。片側(`brace`)とたすき掛け(`cross-brace`)

use bd_model::wall::{
    Layer, Paper, Placement, Reduction, Role, Shape, Solid, SpecInput, WallElement, WallType,
};
use bd_model::{BraceFoot, EPS_MM, LATER_AMENDMENT, LineWidth, Source};
use std::sync::Arc;

pub const SINGLE: WallType = WallType { key: "brace", read: |t| read(t, false) };
pub const CROSS: WallType = WallType { key: "cross-brace", read: |t| read(t, true) };

/// 倍率を低減する階高 mm
const REDUCTION_HEIGHT: f64 = 3_200.0;

const REDUCTION: Source =
    Source {
        title: "昭56建告1100号 別表第一 備考", checked_on: "2026-12-22", unverified: LATER_AMENDMENT
    };

const TABLE: Source = Source {
    title: "昭56建告1100号 別表第一(二)項〜(六)項",
    checked_on: "2026-12-23",
    unverified: LATER_AMENDMENT,
};

/// 木材の筋かいの厚さ(以上)と、片側・たすき掛けの倍率。幅はどれも 9 cm 以上。大きい順
const ROWS: [(f64, f64, f64); 4] = [(90.0, 3.0, 5.0), (45.0, 2.0, 4.0), (30.0, 1.5, 3.0), (15.0, 1.0, 2.0)];
const WIDTH: f64 = 90.0;

/// 図の三角形の高さ mm(実際の寸法)。モジュール 910 mm の2割
const TRIANGLE: f64 = 910.0 * 0.2;

#[derive(Debug)]
struct Brace {
    multiplier: f64,
    /// 厚さ、幅 mm
    size: [f64; 2],
    cross: bool,
}

fn read(t: &SpecInput, cross: bool) -> Option<Arc<dyn WallElement>> {
    let size = t.size("size", 5.0..=300.0)?;
    let Some(multiplier) = multiplier(size, cross) else {
        t.error(
            "size",
            "告示の筋かいは、厚さ 15 mm 以上、幅 90 mm 以上です。[厚さ, 幅] の順に書いてください",
        );
        return None;
    };
    Some(Arc::new(Brace { multiplier, size, cross }))
}

fn multiplier([thickness, width]: [f64; 2], cross: bool) -> Option<f64> {
    let row = ROWS.iter().find(|(least, ..)| width >= WIDTH && thickness >= *least)?;
    Some(if cross { row.2 } else { row.1 })
}

impl Brace {
    /// 下端のある側ごとに形を作る。たすき掛けは両方
    fn each<T>(&self, at: &Placement, make: impl Fn(bool) -> T) -> Vec<T> {
        let from = at.foot == Some(BraceFoot::From);
        let feet = [true, false].into_iter().filter(|f| self.cross || *f == from);
        feet.map(make).collect()
    }
}

impl WallElement for Brace {
    fn name(&self) -> String {
        let [thickness, width] = self.size;
        format!("筋かい {thickness}×{width}{}", if self.cross { " たすき掛け" } else { "" })
    }
    fn multiplier(&self) -> f64 {
        self.multiplier
    }
    fn source(&self) -> Source {
        TABLE
    }
    fn reduction(&self, at: &Placement) -> Option<Reduction> {
        let applies = at.storey_height > REDUCTION_HEIGHT + EPS_MM;
        applies.then(|| Reduction {
            symbol: "αh",
            factor: alpha_h(at.length, at.storey_height),
            reason: "階高が 3.2 m を超える階では、筋かいの倍率に αh = 3.5·Ld/Ho(1.0 以下)を掛けて低減します。",
            source: REDUCTION,
        })
    }
    fn layer(&self) -> Layer {
        Layer::Brace
    }
    fn needs_foot(&self) -> bool {
        !self.cross
    }
    fn combines_by_notification(&self) -> bool {
        true
    }
    /// 壁の中心付近の直角三角形。下端のある側が低い。縮尺によらず、モジュール幅に対する高さが一定になる
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        self.each(at, |foot_at_from| {
            let (low, high) = if foot_at_from { (0.3, 0.7) } else { (0.7, 0.3) };
            Shape::Polygon(LineWidth::Medium, vec![[low, 0.0], [high, 0.0], [high, paper.length(TRIANGLE)]])
        })
    }
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let ([s0, s1], [z0, z1]) = (at.inner, at.clear);
        self.each(at, |foot_at_from| {
            let (low, high) = if foot_at_from { (s0, s1) } else { (s1, s0) };
            Solid {
                role: Role::Brace,
                from: [low, z0],
                to: [high, z1],
                thickness: self.size[0],
                depth: self.size[1],
                offset: 0.0,
            }
        })
    }
}

/// 低減 αh = 3.5·Ld/Ho(1.0 以下)
fn alpha_h(span: f64, height: f64) -> f64 {
    (3.5 * span / height).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduction_starts_above_3200() {
        let b = Brace { multiplier: 2.0, size: [45.0, 90.0], cross: false };
        let at = |length, storey_height| Placement { length, storey_height, ..Placement::sample() };
        assert!(b.reduction(&at(910.0, 3200.0)).is_none());
        assert!((b.reduction(&at(910.0, 3500.0)).unwrap().factor - 0.91).abs() < 1e-12);
        assert_eq!(b.reduction(&at(1820.0, 3500.0)).unwrap().factor, 1.0);
    }

    #[test]
    fn the_triangle_keeps_its_ratio_to_the_module() {
        let b = Brace { multiplier: 2.0, size: [45.0, 90.0], cross: false };
        for (length, scale) in [(910.0, 0.024), (910.0, 0.007), (1820.0, 0.007)] {
            let shapes = b.symbol(&Placement { length, ..Placement::sample() }, &Paper::new(scale, 1.0));
            assert!(
                ((shapes[0].extent()[1] - LineWidth::Medium.mm() / 2.0) / (910.0 * scale) - 0.2).abs()
                    < 1e-12
            );
        }
    }

    #[test]
    fn follows_the_table() {
        for (size, single, cross) in [
            ([15.0, 90.0], 1.0, 2.0),
            ([30.0, 90.0], 1.5, 3.0),
            ([45.0, 90.0], 2.0, 4.0),
            ([45.0, 105.0], 2.0, 4.0),
            // 9 cm 角のたすき掛けは2倍ではなく 5
            ([90.0, 90.0], 3.0, 5.0),
        ] {
            assert_eq!((multiplier(size, false), multiplier(size, true)), (Some(single), Some(cross)));
        }
        assert_eq!(multiplier([45.0, 89.0], false), None);
        assert_eq!(multiplier([90.0, 45.0], false), None);
        assert_eq!(multiplier([14.0, 90.0], false), None);
    }
}

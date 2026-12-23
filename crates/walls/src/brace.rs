//! 筋かい1組。片側(`brace`)とたすき掛け(`cross-brace`)

use crate::Basics;
use bd_model::wall::{Layer, Placement, Reduction, Role, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{BraceFoot, EPS_MM, LATER_AMENDMENT, Source};
use std::sync::Arc;

pub const SINGLE: WallType = WallType { key: "brace", read: |t| read(t, false) };
pub const CROSS: WallType = WallType { key: "cross-brace", read: |t| read(t, true) };

/// 倍率を低減する階高 mm
const REDUCTION_HEIGHT: f64 = 3_200.0;

const REDUCTION: Source =
    Source {
        title: "昭56建告1100号 別表第一 備考", checked_on: "2026-12-22", unverified: LATER_AMENDMENT
    };

#[derive(Debug)]
struct Brace {
    basics: Basics,
    /// 厚さ、幅 mm
    size: [f64; 2],
    cross: bool,
}

fn read(t: &SpecInput, cross: bool) -> Option<Arc<dyn WallElement>> {
    let (basics, size) = (Basics::read(t), t.size("size", 5.0..=300.0));
    Some(Arc::new(Brace { basics: basics?, size: size?, cross }))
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
        self.basics.full_name()
    }
    fn multiplier(&self) -> f64 {
        self.basics.multiplier
    }
    /// 告示の筋かいだけを低減する。認定の仕様の扱いは認定書による
    fn reduction(&self, at: &Placement) -> Option<Reduction> {
        let applies = self.basics.approval.is_none() && at.storey_height > REDUCTION_HEIGHT + EPS_MM;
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
        self.basics.approval.is_none()
    }
    /// 直角三角形。下端のある側が低い
    fn symbol(&self, at: &Placement) -> Vec<Shape> {
        self.each(at, |foot_at_from| {
            let (low, high) = if foot_at_from { (0.0, 1.0) } else { (1.0, 0.0) };
            Shape::Polygon(vec![[low, 0.0], [high, 0.0], [high, 3.0]])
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
        let basics = Basics { name: "例".into(), multiplier: 2.0, approval: None };
        let mut b = Brace { basics, size: [45.0, 90.0], cross: false };
        let at = |length, storey_height| Placement { length, storey_height, ..Placement::sample() };
        assert!(b.reduction(&at(910.0, 3200.0)).is_none());
        assert!((b.reduction(&at(910.0, 3500.0)).unwrap().factor - 0.91).abs() < 1e-12);
        assert_eq!(b.reduction(&at(1820.0, 3500.0)).unwrap().factor, 1.0);
        b.basics.approval = Some("FRM-0000".into());
        assert!(b.reduction(&at(910.0, 3500.0)).is_none());
    }
}

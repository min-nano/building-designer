//! 木ずり(これに類するものを含む)の片面。両面に打つ壁は、両側に1つずつ配置する

use bd_model::wall::{Clause, Layer, Paper, Placement, Role, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{LATER_AMENDMENT, Source};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "wood-lath", read };

#[derive(Debug)]
struct WoodLath {
    thickness: f64,
}

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    Some(Arc::new(WoodLath { thickness: t.number("thickness", 1.0..=100.0)? }))
}

impl WallElement for WoodLath {
    fn name(&self) -> String {
        format!("木ずり {}mm(片面。柱と間柱に打ち付け)", self.thickness)
    }
    fn multiplier(&self) -> Option<f64> {
        Some(0.5)
    }
    fn source(&self) -> Source {
        Source {
            title: "昭56建告1100号 別表第一(一)項、(二)項",
            checked_on: "2027-01-01",
            unverified: LATER_AMENDMENT,
        }
    }
    fn layer(&self) -> Layer {
        Layer::Face
    }
    fn clause(&self) -> Option<Clause> {
        Some(Clause::WoodLath)
    }
    /// 柱の外面に沿う、塗りつぶした帯。大壁の面材は中を塗らないので見分けられる
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        let low = paper.column(at.column_width) / 2.0;
        let high = low + paper.thickness(self.thickness);
        vec![Shape::Fill(vec![[0.0, low], [1.0, low], [1.0, high], [0.0, high]])]
    }
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let [low, high] = at.beam_tops;
        let z = (low + high) / 2.0;
        vec![Solid {
            role: Role::Panel,
            from: [0.0, z],
            to: [at.length, z],
            thickness: self.thickness,
            depth: high - low,
            offset: (at.column_width + self.thickness) / 2.0,
        }]
    }
}

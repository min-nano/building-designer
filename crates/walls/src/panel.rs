//! 面材1面

use crate::Basics;
use bd_model::wall::{Layer, Placement, Role, Shape, Solid, SpecInput, WallElement, WallType};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "panel", read };

#[derive(Debug)]
struct Panel {
    basics: Basics,
    thickness: f64,
}

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    let (basics, thickness) = (Basics::read(t), t.number("thickness", 1.0..=100.0));
    Some(Arc::new(Panel { basics: basics?, thickness: thickness? }))
}

impl WallElement for Panel {
    fn name(&self) -> String {
        self.basics.full_name()
    }
    fn multiplier(&self) -> f64 {
        self.basics.multiplier
    }
    fn layer(&self) -> Layer {
        Layer::Face
    }
    fn combines_by_notification(&self) -> bool {
        self.basics.approval.is_none()
    }
    /// 張る側に寄せた線
    fn symbol(&self, _: &Placement) -> Vec<Shape> {
        vec![Shape::Filled(vec![[0.0, 0.2], [1.0, 0.2], [1.0, 1.0], [0.0, 1.0]])]
    }
    /// 上下の横架材の天端から天端まで、柱の外面に張る
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let [z0, z1] = at.beam_tops;
        let z = (z0 + z1) / 2.0;
        vec![Solid {
            role: Role::Panel,
            from: [0.0, z],
            to: [at.length, z],
            thickness: self.thickness,
            depth: z1 - z0,
            offset: (at.column_width + self.thickness) / 2.0,
        }]
    }
}

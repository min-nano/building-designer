//! 専用の種類がまだない、軸組の中に納まるもの。計算には入れるが、3D と IFC には描かない

use crate::Basics;
use bd_model::wall::{Layer, SpecInput, WallElement, WallType};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "other", read };

#[derive(Debug)]
struct Other(Basics);

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    Some(Arc::new(Other(Basics::read(t)?)))
}

impl WallElement for Other {
    fn name(&self) -> String {
        self.0.full_name()
    }
    fn multiplier(&self) -> f64 {
        self.0.multiplier
    }
    fn layer(&self) -> Layer {
        Layer::Frame
    }
}

//! 製品の種類の書き方の例。**架空の製品なので、実際の設計には使えない。**
//!
//! 製品の値はすべてここに書き、入力からは何も受け取らない。

use bd_model::wall::{Layer, Paper, Placement, Role, Shape, Solid, WallElement, WallType};
use bd_model::{LineWidth, Source};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "example-damper", read: |_| Some(Arc::new(ExampleDamper)) };

#[derive(Debug)]
struct ExampleDamper;

/// 枠の断面と、中央の箱の寸法 mm
const FRAME: f64 = 45.0;
const BOX: [f64; 2] = [200.0, 300.0];

impl WallElement for ExampleDamper {
    fn name(&self) -> String {
        "制振ダンパー(架空の例。設計には使えません)".into()
    }
    fn multiplier(&self) -> Option<f64> {
        Some(3.5)
    }
    fn source(&self) -> Source {
        Source {
            title: "なし(架空の製品)",
            checked_on: "—",
            unverified: "実在しない製品の例。設計には使えない",
        }
    }
    fn layer(&self) -> Layer {
        Layer::Frame
    }
    /// 線の中央に、丸の入った箱
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        let (half, radius) = (paper.length(75.0), paper.length(42.0));
        let [start, end] = at.inner.map(|s| s / at.length);
        vec![
            Shape::Line(LineWidth::Medium, vec![[start, 0.0], [0.35, 0.0]]),
            Shape::Line(LineWidth::Medium, vec![[0.65, 0.0], [end, 0.0]]),
            Shape::Polygon(LineWidth::Medium, vec![[0.35, -half], [0.65, -half], [0.65, half], [0.35, half]]),
            Shape::Circle(LineWidth::Medium, [0.5, 0.0], radius),
        ]
    }
    /// 上下の束と、中央の箱
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let ([s0, s1], [z0, z1]) = (at.inner, at.clear);
        let (s, z, half) = ((s0 + s1) / 2.0, (z0 + z1) / 2.0, BOX[1] / 2.0);
        let part = |name, from, to, thickness, depth| Solid {
            role: Role::Device(name),
            from: [s, from],
            to: [s, to],
            thickness,
            depth,
            offset: 0.0,
        };
        vec![
            part("ダンパー束", z0, z - half, FRAME, FRAME * 2.0),
            part("ダンパー本体", z - half, z + half, FRAME * 2.0, BOX[0]),
            part("ダンパー束", z + half, z1, FRAME, FRAME * 2.0),
        ]
    }
}

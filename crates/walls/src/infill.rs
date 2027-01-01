//! 柱と柱の間をふさぐ壁(土塗壁、格子壁、落とし込み板)に共通する形

use bd_model::LineWidth;
use bd_model::wall::{Paper, Placement, Role, Shape, Solid};

/// 柱と柱の間ごとの範囲を、壁の長さに対する割合で返す。下限の大きさで描く柱に重ならないように、
/// 柱が太った分だけ端を縮める
pub fn clear_bays(at: &Placement, paper: &Paper) -> Vec<[f64; 2]> {
    let width = at.column_width;
    let grown = (paper.column(width) - paper.length(width)) / 2.0 / paper.length(1.0);
    at.bays.iter().map(|[a, b]| [(a + grown) / at.length, (b - grown) / at.length]).collect()
}

/// 壁の厚さの半分 mm(紙の上)。柱の幅を超えず、線と線の間がつぶれない大きさにする
fn half(thickness: f64, at: &Placement, paper: &Paper) -> f64 {
    let least = paper.line(LineWidth::Fine) * 3.0;
    paper.length(thickness).max(least).min(paper.column(at.column_width)) / 2.0
}

/// 壁の輪郭と、壁を横切る線。線は `pitch` mm(紙の上)おきに並べる。None なら輪郭だけ
pub fn outline(thickness: f64, pitch: Option<f64>, at: &Placement, paper: &Paper) -> Vec<Shape> {
    let half = half(thickness, at, paper) - paper.line(LineWidth::Fine) / 2.0;
    let mut out = Vec::new();
    for [a, b] in clear_bays(at, paper) {
        out.push(Shape::Polygon(LineWidth::Fine, vec![[a, -half], [b, -half], [b, half], [a, half]]));
        let Some(pitch) = pitch else { continue };
        let count = ((b - a) * paper.length(at.length) / pitch).round().max(1.0) as usize;
        for i in 1..count {
            let s = a + (b - a) * i as f64 / count as f64;
            out.push(Shape::Line(LineWidth::ExtraFine, vec![[s, -half], [s, half]]));
        }
    }
    out
}

/// 壁の両面の線を切れ切れに描く。上か下の一部だけにある壁に使う
pub fn broken_outline(thickness: f64, at: &Placement, paper: &Paper) -> Vec<Shape> {
    const PARTS: usize = 4;
    let half = half(thickness, at, paper) - paper.line(LineWidth::Fine) / 2.0;
    let mut out = Vec::new();
    for [a, b] in clear_bays(at, paper) {
        // 線と空きを 2:1 で並べ、両端を線にする
        let unit = (b - a) / (PARTS * 3 - 1) as f64;
        for i in 0..PARTS {
            let start = a + unit * (i * 3) as f64;
            for away in [-half, half] {
                out.push(Shape::Line(LineWidth::Fine, vec![[start, away], [start + unit * 2.0, away]]));
            }
        }
    }
    out
}

/// 柱と柱の間ごとの、`[下, 上]` の高さの立体
pub fn solids(
    name: &'static str,
    thickness: f64,
    [low, high]: [f64; 2],
    at: &Placement,
) -> impl Iterator<Item = Solid> {
    let z = (low + high) / 2.0;
    at.bays.iter().map(move |[a, b]| Solid {
        role: Role::Infill(name),
        from: [*a, z],
        to: [*b, z],
        thickness,
        depth: high - low,
        offset: 0.0,
    })
}

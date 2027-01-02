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

/// 壁の芯から、両面の線の中心までの距離 mm(紙の上)。大壁の面材と同じく、線と線の間の空きを実際の厚さにする。
/// 柱の幅は超えない
fn half(thickness: f64, at: &Placement, paper: &Paper) -> f64 {
    let line = paper.line(LineWidth::Fine);
    (paper.thickness(thickness) + line).min(paper.column(at.column_width) - line) / 2.0
}

/// 輪郭の中に引く線
#[derive(Debug, Clone, Copy)]
pub enum Inside {
    Empty,
    /// 45° の斜めの線。土塗壁
    Hatch,
    /// 壁を横切る線。格子の縦の材を、芯から芯までの間隔 mm(実際の寸法)で並べる
    Bars(f64),
}

/// 斜めの線の、壁に沿う間隔 mm と、格子の線の間隔の下限 mm(どちらも紙の上)
const HATCH: f64 = 1.0;
const LEAST_BARS: f64 = 0.8;

/// 壁の輪郭と、中の線
pub fn outline(thickness: f64, inside: Inside, at: &Placement, paper: &Paper) -> Vec<Shape> {
    let half = half(thickness, at, paper);
    let length = paper.length(at.length);
    let mut out = Vec::new();
    for [a, b] in clear_bays(at, paper) {
        out.push(Shape::Polygon(LineWidth::Fine, vec![[a, -half], [b, -half], [b, half], [a, half]]));
        // 紙の上の長さで並べ、壁の長さに対する割合へ戻す
        let (start, end) = (a * length, b * length);
        let mut line = |from: [f64; 2], to: [f64; 2]| {
            let points = [from, to].map(|[s, away]| [s / length, away]).to_vec();
            out.push(Shape::Line(LineWidth::ExtraFine, points));
        };
        match inside {
            Inside::Empty => {}
            Inside::Hatch => {
                // 線の下の端の位置。輪郭の両端からはみ出す分は切る
                let count = ((end - start + half * 2.0) / HATCH).ceil() as usize;
                for foot in (1..count).map(|i| start - half * 2.0 + HATCH * i as f64) {
                    let (from, to) = (foot.max(start), (foot + half * 2.0).min(end));
                    line([from, from - foot - half], [to, to - foot - half]);
                }
            }
            Inside::Bars(pitch) => {
                let pitch = paper.length(pitch).max(LEAST_BARS);
                let count = ((end - start) / pitch).floor().max(1.0) as usize;
                // 両端の空きをそろえ、輪郭と重ならないように、間隔の半分以上あける
                let first = (start + end - pitch * (count - 1) as f64) / 2.0;
                for s in (0..count).map(|i| first + pitch * i as f64) {
                    line([s, -half], [s, half]);
                }
            }
        }
    }
    out
}

/// 壁の両面の線を切れ切れに描く。上か下の一部だけにある壁に使う
pub fn broken_outline(thickness: f64, at: &Placement, paper: &Paper) -> Vec<Shape> {
    const PARTS: usize = 4;
    let half = half(thickness, at, paper);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 紙の上の、輪郭の外から外までの大きさと、中の線の数
    fn drawn(thickness: f64, inside: Inside, scale: f64) -> (f64, usize) {
        let shapes = outline(thickness, inside, &Placement::sample(), &Paper::new(1.0 / scale, 1.0));
        let [low, high] = shapes[0].extent();
        // 中の線は輪郭からはみ出さない
        let ([a, b], eps) = (shapes[0].along(), 1e-9);
        for s in &shapes[1..] {
            let ([from, to], [near, far]) = (s.along(), s.extent());
            assert!(from >= a - eps && to <= b + eps && near >= low - eps && far <= high + eps, "{s:?}");
        }
        (high - low, shapes.len() - 1)
    }

    #[test]
    fn walls_are_drawn_to_scale() {
        // 1/50 で、27 mm の板は空きが 0.54 mm、線を含めて 0.9 mm。1/200 では下限の 0.18 mm
        for (scale, expected) in [(50.0, 0.9), (200.0, 0.54)] {
            assert!((drawn(27.0, Inside::Empty, scale).0 - expected).abs() < 1e-9);
        }
        // 柱より厚くは描かない
        assert!(drawn(500.0, Inside::Empty, 50.0).0 < drawn(500.0, Inside::Empty, 20.0).0);
        let (_, hatches) = drawn(70.0, Inside::Hatch, 50.0);
        assert!(hatches > 10);
    }

    #[test]
    fn bars_keep_the_real_pitch() {
        for (scale, step) in [(50.0, 120.0), (200.0, LEAST_BARS * 200.0)] {
            let at = Placement::sample();
            let shapes = outline(90.0, Inside::Bars(120.0), &at, &Paper::new(1.0 / scale, 1.0));
            let found: Vec<f64> = shapes[1..].iter().map(|s| s.along()[0] * at.length).collect();
            assert!(
                found.len() > 1 && found.windows(2).all(|w| (w[1] - w[0] - step).abs() < 1e-6),
                "{found:?}"
            );
        }
    }
}

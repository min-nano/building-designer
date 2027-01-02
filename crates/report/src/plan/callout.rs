//! 床を分けた形の符号。大きさはそろえ、形に入らない符号は、平面の右か上へ引き出す

use super::*;
use bd_model::Trapezoid;

/// 符号の文字の大きさ pt
const MARK: f64 = 10.0;
/// 1 ポイントの文字の高さ mm。ゆとりを入れる
const HEIGHT: f64 = 0.4;
/// 引き出し線が平面を出てから、斜めに延びて符号に届くまでの幅 mm
const TURN: f64 = 3.0;
/// 引き出し線のはじまりの点の半径 mm
const DOT: f64 = 0.4;
/// はじまりの点を置くのに望ましい、形の厚み mm
const ROOM: f64 = 1.5;
/// はじまりの点の候補の数
const STEPS: i32 = 20;

/// 引き出す向き
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    Right,
    Above,
}

/// 引き出す符号
pub(super) struct Callout {
    /// もとの形の番号
    pub index: usize,
    from: At,
    to: To,
    /// 符号の中央の、平面の縁に沿う位置
    along: f64,
    size: [f64; 2],
    body: String,
}

/// 文字の枠の大きさ mm と、本文
pub(super) fn body(t: &str) -> ([f64; 2], String) {
    ([typeset::width(MARK, false, t) + 0.8, MARK * HEIGHT], plain(MARK, t))
}

/// 符号を動かせる幅と高さ mm。三角形や台形では、囲む長方形を占める割合で縮める
pub(super) fn room(r: &Trapezoid) -> [f64; 2] {
    let bounds = r.bounds();
    let share = if r.rectangle().is_some() { 1.0 } else { r.area().0 / bounds.area().0 };
    bounds.size().map(|v| v.0 * share)
}

/// 形の中央(図心)に置く符号。文字の枠が形からはみ出すなら None
pub(super) fn label(plane: &Plane, r: &Trapezoid, t: &str) -> Option<Label> {
    let (size, body) = body(t);
    let center = plane.at(r.center());
    let corners = r.corners().map(|p| plane.at(p));
    let Rect([x0, y0, x1, y1]) = Rect::around(center, size);
    // 枠の左右の辺が、形の中に収まるか
    let fits =
        [x0, x1].into_iter().all(|x| section(&corners, x).is_some_and(|[low, high]| low <= y0 && y1 <= high));
    fits.then_some((center, size, body))
}

/// 凸な形を、x の位置の鉛直な線で切った範囲
fn section(corners: &[At; 4], x: f64) -> Option<[f64; 2]> {
    let mut out: Option<[f64; 2]> = None;
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let [left, right] = if a.0 <= b.0 { [a, b] } else { [b, a] };
        if x < left.0 || right.0 < x {
            continue;
        }
        let t = if right.0 > left.0 { (x - left.0) / (right.0 - left.0) } else { 0.0 };
        let ends = if right.0 > left.0 { [left.1 + (right.1 - left.1) * t; 2] } else { [left.1, right.1] };
        for y in ends {
            out = Some(out.map_or([y; 2], |[low, high]| [low.min(y), high.max(y)]));
        }
    }
    out
}

/// 入らない符号を引き出す所を決める。`parts` は、もとの形の番号、形、符号と、はじまりの点をなるべく置かない所。
/// `labels` は、形の中に置いた符号
pub(super) fn arrange(
    plane: &Plane,
    parts: &[(usize, &Trapezoid, String, Vec<Rect>)],
    labels: &[Label],
) -> Vec<Callout> {
    let ((left, top), [width, height]) = (plane.corner, plane.plan);
    let texts: Vec<Rect> = labels.iter().map(|(c, s, _)| Rect::around(*c, *s)).collect();
    let swap = |(x, y): At| (y, x);
    let wide = |Rect([a, b, c, d]): Rect, by: f64| Rect([a - by, b - by, c + by, d + by]);
    // 決めた引き出し線の、向きと、点と線
    let mut taken: Vec<(To, Rect, Rect)> = Vec::new();
    let mut out: Vec<Callout> = Vec::new();
    for (index, r, t, avoid) in parts {
        let corners = r.corners().map(|p| plane.at(p));
        let mut best: Option<(f64, At, To, [Rect; 2])> = None;
        for to in [To::Right, To::Above] {
            // 上へ引き出すときは、縦横を入れ替えて同じに扱う
            let turned = if to == To::Right { corners } else { corners.map(swap) };
            let xs = turned.map(|p| p.0);
            let [low, high] = [
                xs.iter().copied().fold(f64::INFINITY, f64::min),
                xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            ];
            for (i, across) in (1..STEPS).flat_map(|i| [0.5, 0.25, 0.75].map(|t| (i, t))) {
                let x = low + (high - low) * f64::from(i) / f64::from(STEPS);
                let Some([y0, y1]) = section(&turned, x) else { continue };
                let at = (x, y0 + (y1 - y0) * across);
                let (from, edge) = match to {
                    To::Right => (at, (left + width, at.1)),
                    To::Above => (swap(at), (at.1, top)),
                };
                let length = (edge.0 - from.0).abs() + (edge.1 - from.1).abs();
                let point = wide(Rect::around(from, [0.0; 2]), DOT);
                let line = wide(Rect::between(from, edge), DOT);
                let crossed = texts.iter().filter(|t| t.overlap(&line) > 0.0).count() as f64;
                // ほかの引き出し線とは、点も線も重ねない。交わるだけなら許す
                let joined = |(other, dot, lead): &(To, Rect, Rect)| {
                    line.overlap(dot) > 0.0
                        || point.overlap(lead) > 0.0
                        || *other == to && line.overlap(lead) > 0.0
                };
                let joined = taken.iter().filter(|t| joined(t)).count() as f64;
                let is_shared = avoid.iter().any(|o| o.overlap(&point) > 0.0);
                let thin = (ROOM - (y1 - y0)).max(0.0);
                let cost = length
                    + 1000.0 * (crossed + joined)
                    + if is_shared { 200.0 } else { 0.0 }
                    + 20.0 * thin
                    + 4.0 * (across - 0.5).abs();
                // 同じ良さなら先の候補にし、計算の端数で変わらないようにする
                if best.as_ref().is_none_or(|(least, ..)| cost < least - 1e-6) {
                    best = Some((cost, from, to, [point, line]));
                }
            }
        }
        if let Some((_, from, to, [point, line])) = best {
            taken.push((to, point, line));
            let along = if to == To::Right { from.1 } else { from.0 };
            let (size, body) = body(t);
            out.push(Callout { index: *index, from, to, along, size, body });
        }
    }
    for (to, range) in [(To::Right, [top, top + height]), (To::Above, [left, left + width])] {
        let mut here: Vec<&mut Callout> = out.iter_mut().filter(|c| c.to == to).collect();
        here.sort_by(|a, b| a.along.total_cmp(&b.along));
        let pitch = here.iter().map(|c| c.size[usize::from(to == To::Right)]).fold(0.0, f64::max);
        let places = spread(&here.iter().map(|c| c.along).collect::<Vec<_>>(), pitch, range);
        for (c, along) in here.into_iter().zip(places) {
            c.along = along;
        }
    }
    out
}

/// 小さい順の位置を、順を変えず、`pitch` 以上離して、なるべく動かさずに並べ直す。できるだけ `range` に収める
fn spread(at: &[f64], pitch: f64, range: [f64; 2]) -> Vec<f64> {
    // 間隔を引けば「小さい順」だけが条件になるので、順の逆になる所を平均でまとめる
    let mut groups: Vec<(f64, usize)> = Vec::new();
    for (i, v) in at.iter().enumerate() {
        let mut group = (v - i as f64 * pitch, 1);
        while let Some(&(mean, count)) = groups.last() {
            if mean <= group.0 {
                break;
            }
            groups.pop();
            let all = count + group.1;
            group = ((mean * count as f64 + group.0 * group.1 as f64) / all as f64, all);
        }
        groups.push(group);
    }
    let last = range[1] - at.len().saturating_sub(1) as f64 * pitch;
    let placed = groups.into_iter().flat_map(|(v, count)| std::iter::repeat_n(v, count));
    placed.enumerate().map(|(i, v)| v.min(last).max(range[0]) + i as f64 * pitch).collect()
}

/// 引き出した符号のために、図の上と右と下に足す幅 mm。どの階でも平面を同じ位置に置けるように、全階の図から決める
pub(super) fn margins(figures: &[(Plane, [f64; 2], Vec<Callout>)]) -> [f64; 3] {
    let all =
        figures.iter().flat_map(|(plane, size, callouts)| callouts.iter().map(move |c| (plane, size, c)));
    all.fold([0.0; 3], |[above, right, below]: [f64; 3], (plane, size, c)| {
        let past = c.along + c.size[usize::from(c.to == To::Right)] / 2.0;
        match c.to {
            To::Right => {
                let end = plane.corner.0 + plane.plan[0] + OVERRUN + LEADER_GAP + TURN + c.size[0];
                [above, right.max(end - size[0]), below.max(past - size[1])]
            }
            To::Above => {
                let end = plane.corner.1 - OVERRUN - LEADER_GAP - TURN - c.size[1];
                [above.max(-end), right.max(past - size[0]), below]
            }
        }
    })
}

/// 引き出し線と符号を描く。`ink` は線、`text` は文字の色
pub(super) fn draw(c: &mut Canvas, plane: &Plane, x: &Callout, [ink, text]: [&'static str; 2]) -> Result {
    let (bend, end, center) = match x.to {
        To::Right => {
            let edge = plane.corner.0 + plane.plan[0] + OVERRUN + LEADER_GAP;
            ((edge, x.from.1), (edge + TURN, x.along), (edge + TURN + x.size[0] / 2.0, x.along))
        }
        To::Above => {
            let edge = plane.corner.1 - OVERRUN - LEADER_GAP;
            ((x.from.0, edge), (x.along, edge - TURN), (x.along, edge - TURN - x.size[1] / 2.0))
        }
    };
    c.path(&[x.from, bend, end], Pen(LineWidth::Fine, ink, Dash::Solid))?;
    writeln!(
        c.s,
        "place(dx: {:.3}mm, dy: {:.3}mm, circle(radius: {DOT}mm, fill: rgb(\"{ink}\"), stroke: none))",
        x.from.0 - DOT,
        x.from.1 - DOT
    )?;
    let body = format!("{{ set text(fill: rgb(\"{text}\")); {} }}", x.body);
    c.cell(center, x.size, "center", false, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_spread_without_changing_order() {
        assert_eq!(spread(&[1.0, 10.0], 4.0, [0.0, 20.0]), [1.0, 10.0]);
        assert_eq!(spread(&[9.0, 10.0, 11.0], 4.0, [0.0, 20.0]), [6.0, 10.0, 14.0]);
        assert_eq!(spread(&[19.0, 20.0], 4.0, [0.0, 20.0]), [16.0, 20.0]);
        assert!(spread(&[], 4.0, [0.0, 20.0]).is_empty());
    }

    /// 同じ高さに並ぶ細い形の引き出し線は、点も線も重ねない
    #[test]
    fn leaders_do_not_join() {
        let part = |x: f64| {
            let (low, high) = (Point::new(x, 1700.0), Point::new(x + 100.0, 1900.0));
            Trapezoid::from(bd_model::Rectangle { low, high })
        };
        let dims = || Dimensions::new(vec![0.0, 3640.0], &[], 0.01, 1.0, true, 3.5);
        let plane = Plane {
            k: 0.01,
            origin: (0.0, 3640.0),
            corner: (2.0, 2.0),
            plan: [36.4, 36.4],
            dims_x: dims(),
            dims_y: dims(),
        };
        let shapes = [2000.0, 2400.0, 2800.0, 3200.0].map(part);
        let parts: Vec<_> = shapes.iter().enumerate().map(|(i, r)| (i, r, "①".to_string(), vec![])).collect();
        let callouts = arrange(&plane, &parts, &[]);
        assert_eq!(callouts.len(), 4);
        for (i, a) in callouts.iter().enumerate() {
            for b in &callouts[i + 1..] {
                let apart = if a.to == To::Right { a.from.1 - b.from.1 } else { a.from.0 - b.from.0 };
                assert!(a.to != b.to || apart.abs() > DOT);
            }
        }
        // 平面より長く並ぶ符号の分は、図を広げる
        let many: Vec<_> = (0..12).map(|i| (i, &shapes[0], "①".to_string(), vec![])).collect();
        let size = [plane.corner.0 + 36.4 + OVERRUN, plane.corner.1 + 36.4 + OVERRUN];
        let callouts = arrange(&plane, &many, &[]);
        let figure = (plane, size, callouts);
        let [above, right, below] = margins(std::slice::from_ref(&figure));
        for c in &figure.2 {
            let past = c.along + c.size[usize::from(c.to == To::Right)] / 2.0;
            assert!(past <= if c.to == To::Right { size[1] + below } else { size[0] + right } + 1e-9);
        }
        assert!(above > 0.0 || right > 0.0);
    }

    #[test]
    fn a_triangle_is_cut_by_a_line() {
        let triangle = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 0.0)];
        assert_eq!(section(&triangle, 4.0), Some([0.0, 2.0]));
        assert_eq!(section(&triangle, 10.0), Some([0.0, 5.0]));
        assert_eq!(section(&triangle, 11.0), None);
    }
}

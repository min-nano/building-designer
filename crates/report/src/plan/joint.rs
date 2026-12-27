//! 柱頭・柱脚の接合方法の図。値は [`bd_wood::ColumnJoint`] のもので、ここでは計算しない。

use super::*;
use crate::joints::ends;

/// 文字と柱の間 mm
const GAP: f64 = 0.3;
/// 文字を柱からずらしてよい幅の、文字と柱が並ぶ幅からのゆとり mm
const ROOM: f64 = 2.0;

/// 引き出し線なしで、柱のそばの文字とみなす間 mm
const NEAR: f64 = 0.8;
/// 文字の枠の中の、左右と上下の余白 mm。引き出し線は、枠でなく見える文字まで引く
const MARGIN: [f64; 2] = [0.4, 0.3];
/// ほかの柱との間が、自分の柱との間よりこれだけ広くなければ、どちらの文字か分かりにくいとみなす mm
const CLEAR: f64 = 0.5;

/// 四角 `rect` の中で、`p` に一番近い点
fn nearest(rect: Rect, (x, y): At) -> At {
    let Rect([left, top, right, bottom]) = rect;
    (x.clamp(left, right), y.clamp(top, bottom))
}

/// 柱と文字の引き出し線の両端。文字が柱のそばにあり、ほかの柱と紛れなければ None
fn leader(own: Rect, others: &[Rect], label: Rect) -> Option<[At; 2]> {
    let gap = |r: &Rect| {
        let (a, b) = (r.0, label.0);
        let apart = |i: usize| (a[i].max(b[i]) - a[i + 2].min(b[i + 2])).max(0.0);
        apart(0).hypot(apart(1))
    };
    let distance = gap(&own);
    let other = others.iter().filter(|r| **r != own).map(gap).fold(f64::INFINITY, f64::min);
    if distance <= NEAR && other >= distance + CLEAR {
        return None;
    }
    let Rect([left, top, right, bottom]) = own;
    // 柱の角でなく中心へ向けて引き、柱の縁で止める
    let end = nearest(label, ((left + right) / 2.0, (top + bottom) / 2.0));
    Some([nearest(own, end), end])
}

/// 縮尺 1/`scale` の平面図。柱のそばに、柱頭と柱脚の接合方法の符号を書く
pub fn joint_plan(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> String {
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut s, b, w, storey, scale);
    s
}

fn draw(s: &mut String, b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> Result {
    let k = 1.0 / f64::from(scale);
    let paper = Paper::new(k, 1.0);
    let columns: Vec<(Point, [f64; 2])> =
        b.columns_on_plan(storey).map(|(p, size)| (p, size.map(|v| paper.column(v.0)))).collect();
    // 階で寸法の段や文字の長さが違っても、平面は紙の上の同じ位置に置く
    let widest = columns.iter().flat_map(|(_, size)| *size).fold(0.0, f64::max);
    let long = |t: &str| typeset::width(LABEL_TEXT, false, t) + 0.8;
    let longest = w.joints.columns.iter().flatten().map(|c| long(&ends(c))).fold(0.0, f64::max);
    let ranges = [0, 1].map(|i| plan_range(b, i));
    let [(x0, x1), (y0, y1)] =
        [0, 1].map(|i| (ranges[0][i].0.min(ranges[1][i].0), ranges[0][i].1.max(ranges[1][i].1)));
    let (width, height) = ((x1 - x0) * k, (y1 - y0) * k);
    let dims = |i: usize| {
        let x = Dimensions::new(held(b, i, |p| p.x.0), &b.grid_x, k, 1.0, true, widest / 2.0 + LABEL + 1.5);
        let y =
            Dimensions::new(held(b, i, |p| p.y.0), &b.grid_y, k, 1.0, false, widest / 2.0 + longest + 1.5);
        (x, y)
    };
    let both = [dims(0), dims(1)];
    let left = both.iter().map(|d| d.1.end()).fold(0.0, f64::max);
    let bottom = both.iter().map(|d| d.0.end()).fold(0.0, f64::max);
    let top = widest / 2.0 + LABEL + 1.0;
    let (dims_x, dims_y) = dims(storey);
    let plane = Plane { k, origin: (x0, y1), corner: (left, top), plan: [width, height], dims_x, dims_y };
    let at = |p: Point| plane.at(p);

    // 壁の記号は、存在壁量の図と同じ側に描く
    let side = |direction: Direction, (x, y): At| {
        let (v, start, length) = if direction == Direction::Y { (x, left, width) } else { (y, top, height) };
        let (low, edge) = (v < start + length / 2.0, v < start + 0.1 || v > start + length - 0.1);
        if low == edge { -1.0 } else { 1.0 }
    };
    let walls: Vec<&Wall> = b.storey_walls(storey).collect();
    let posts: Vec<Rect> = columns.iter().map(|(p, size)| Rect::around(at(*p), *size)).collect();
    let mut fixed = posts.clone();
    for wall in &walls {
        let ends = [at(wall.from), at(wall.to)];
        fixed.extend(wall_rects(b, &paper, wall, ends, side(wall.direction, ends[0])));
    }
    let (mut requests, mut texts) = (Vec::new(), Vec::new());
    for c in &w.joints.columns[storey] {
        let t = ends(c);
        let (long, middle) = (long(&t), at(c.position));
        requests.push(Request {
            size: [long, LABEL],
            middle,
            up: false,
            span: 2.0 * long + widest + ROOM,
            // 平面の上と下の端では外側、ほかでは柱の上に書く
            away: if middle.1 > top + height - 0.1 { 1.0 } else { -1.0 },
            distance: [widest / 2.0 + LABEL / 2.0 + GAP; 2],
        });
        texts.push(plain(LABEL_TEXT, &t));
    }
    let centers =
        labels::arrange(&requests, &fixed, Rect::between((left, top), (left + width, top + height)));
    let labels: Vec<Label> =
        centers.into_iter().zip(&requests).zip(texts).map(|((c, r), t)| (c, r.size, t)).collect();

    let size = [left + width + widest / 2.0 + longest + 1.5, top + height + bottom];
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for outline in b.storey_floors(storey).flat_map(|f| b.floor_parts(f)) {
        c.fill(&outline.iter().map(|p| at(*p)).collect::<Vec<_>>(), FLOOR)?;
    }
    for (p, size) in &columns {
        c.column(at(*p), *size)?;
    }
    plane.guides(&mut c, b, &labels)?;
    let (faces, inner): (Vec<&Wall>, Vec<&Wall>) = walls.into_iter().partition(|w| w.side.is_some());
    for wall in faces.into_iter().chain(inner) {
        let ends = [at(wall.from), at(wall.to)];
        wall_shape(&mut c, b, &paper, wall, ends, side(wall.direction, ends[0]))?;
    }
    for ((center, size, _), r) in labels.iter().zip(&requests) {
        let own = posts.iter().find(|p| p.overlap(&Rect::around(r.middle, [0.1; 2])) > 0.0);
        let line = own.and_then(|own| {
            leader(*own, &posts, Rect::around(*center, [0, 1].map(|i| size[i] - 2.0 * MARGIN[i])))
        });
        if let Some([from, to]) = line {
            c.line(from, to, COLUMN)?;
        }
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaders_are_drawn_only_when_a_label_may_be_misread() {
        let post = |x: f64, y: f64| Rect::around((x, y), [1.0; 2]);
        let label = |x: f64, y: f64| Rect::around((x, y), [2.0; 2]);
        let own = post(10.0, 10.0);
        // 柱のすぐ上にあり、ほかの柱は遠い
        assert_eq!(leader(own, &[own, post(20.0, 10.0)], label(10.0, 8.0)), None);
        // 柱から離れた。柱の縁から、文字の一番近い角まで引く
        assert_eq!(leader(own, &[own], label(7.0, 7.0)), Some([(9.5, 9.5), (8.0, 8.0)]));
        // 自分の柱のそばでも、ほかの柱にも同じくらい近い
        assert!(leader(own, &[own, post(8.0, 10.0)], label(9.0, 8.0)).is_some());
    }
}

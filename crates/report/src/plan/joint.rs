//! 柱頭・柱脚の接合方法の図。値は [`bd_wood::ColumnJoint`] のもので、ここでは計算しない。

use super::*;
use crate::joints::ends;

/// 文字と柱の間 mm
const GAP: f64 = 0.3;
/// 文字を柱からずらしてよい幅の、文字と柱が並ぶ幅からのゆとり mm
const ROOM: f64 = 2.0;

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
    let mut fixed: Vec<Rect> = columns.iter().map(|(p, size)| Rect::around(at(*p), *size)).collect();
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
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

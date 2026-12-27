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

/// 引き出し線の望ましい長さと、線の付く文字のために平面のまわりに足す幅 mm
const LINE: f64 = 3.0;
const MARGIN_AROUND: f64 = 4.5;
/// 引き出し線の付く文字を置き直す回数
const PASSES: usize = 4;

/// 四角 `rect` の中で、`p` に一番近い点
fn nearest(rect: Rect, (x, y): At) -> At {
    let Rect([left, top, right, bottom]) = rect;
    (x.clamp(left, right), y.clamp(top, bottom))
}

fn gap(a: &Rect, b: &Rect) -> f64 {
    let (a, b) = (a.0, b.0);
    let apart = |i: usize| (a[i].max(b[i]) - a[i + 2].min(b[i + 2])).max(0.0);
    apart(0).hypot(apart(1))
}

/// 柱から離れたか、ほかの柱と紛れる文字か
fn is_unclear(own: &Rect, posts: &[Rect], text: &Rect) -> bool {
    let distance = gap(own, text);
    let other = posts.iter().filter(|r| *r != own).map(|r| gap(r, text)).fold(f64::INFINITY, f64::min);
    distance > NEAR || other < distance + CLEAR
}

/// 線分が四角の中を通るか
fn crosses([(ax, ay), (bx, by)]: [At; 2], Rect([left, top, right, bottom]): &Rect) -> bool {
    let mut range = [0.0_f64, 1.0_f64];
    for (from, to, low, high) in [(ax, bx, *left, *right), (ay, by, *top, *bottom)] {
        let step = to - from;
        if step.abs() < 1e-9 {
            if from <= low || from >= high {
                return false;
            }
            continue;
        }
        let (a, b) = ((low - from) / step, (high - from) / step);
        range = [range[0].max(a.min(b)), range[1].min(a.max(b))];
    }
    range[0] < range[1]
}

/// 線分どうしが交わるか
fn meets([a, b]: [At; 2], [c, d]: [At; 2]) -> bool {
    let turn = |p: At, q: At, r: At| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0
}

/// 柱から離して置く文字
struct Callout {
    post: Rect,
    size: [f64; 2],
}

impl Callout {
    /// 文字を `center` に置いたときの、見える文字の範囲と、柱の縁から文字までの線
    fn put(&self, center: At) -> (Rect, [At; 2]) {
        let text = visible(center, self.size);
        let Rect([left, top, right, bottom]) = self.post;
        // 柱の角でなく中心へ向けて引き、柱の縁で止める
        let to = nearest(text, ((left + right) / 2.0, (top + bottom) / 2.0));
        (text, [nearest(self.post, to), to])
    }

    /// 置き方の悪さ。`texts` と `lines` は、ほかの文字の枠と引き出し線
    fn cost(&self, center: At, posts: &[Rect], walls: &[Rect], texts: &[Rect], lines: &[[At; 2]]) -> f64 {
        let (text, line) = self.put(center);
        let frame = Rect::around(center, self.size);
        let (dx, dy) = ((line[1].0 - line[0].0).abs(), (line[1].1 - line[0].1).abs());
        let mut cost = (dx.hypot(dy) - LINE).abs() * if dx.hypot(dy) < LINE { 6.0 } else { 1.0 };
        // 基準線に重なって見えないように、斜めに引く
        if dx.min(dy) < 0.35 * dx.max(dy) {
            cost += 6.0;
        }
        for post in posts.iter().filter(|r| **r != self.post) {
            cost += if post.overlap(&frame) > 0.0 || crosses(line, post) { 60.0 } else { 0.0 };
            cost += if gap(post, &text) < NEAR { 4.0 } else { 0.0 };
        }
        for wall in walls {
            cost += if wall.overlap(&text) > 0.0 { 40.0 } else { 0.0 };
            cost += if crosses(line, wall) { 5.0 } else { 0.0 };
        }
        for other in texts {
            cost += if other.overlap(&frame) > 0.0 || crosses(line, other) { 60.0 } else { 0.0 };
        }
        for other in lines {
            cost += if meets(line, *other) || crosses(*other, &frame) { 60.0 } else { 0.0 };
        }
        cost
    }

    /// 柱のまわりの、置ける所
    fn candidates(&self, area: &Rect) -> Vec<At> {
        let Rect([left, top, right, bottom]) = self.post;
        let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
        let ring = |r: i32| {
            (0..24).map(move |i| {
                let (sin, cos) = (f64::from(i) * 15.0).to_radians().sin_cos();
                (x + f64::from(r) * 0.5 * cos, y + f64::from(r) * 0.5 * sin)
            })
        };
        (6..=22).flat_map(ring).filter(|c| area.contains(&Rect::around(*c, self.size))).collect()
    }
}

/// 引き出し線の付く文字の位置を決める。`near` は、柱のそばに置いた文字の枠
fn call_out(callouts: &[Callout], posts: &[Rect], walls: &[Rect], near: &[Rect], area: &Rect) -> Vec<At> {
    let candidates: Vec<Vec<At>> = callouts.iter().map(|c| c.candidates(area)).collect();
    let mut out: Vec<Option<At>> = vec![None; callouts.len()];
    // 先に置いた文字は、あとの文字を知らずに決めるので、置き直して改める
    for _ in 0..PASSES {
        for (i, c) in callouts.iter().enumerate() {
            let others = || (0..out.len()).filter(|j| *j != i).filter_map(|j| Some((&callouts[j], out[j]?)));
            let mut texts = near.to_vec();
            texts.extend(others().map(|(c, at)| Rect::around(at, c.size)));
            let lines: Vec<[At; 2]> = others().map(|(c, at)| c.put(at).1).collect();
            let costs = candidates[i].iter().map(|at| (c.cost(*at, posts, walls, &texts, &lines), *at));
            out[i] = costs.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, at)| at);
        }
    }
    let middle = |c: &Callout| ((c.post.0[0] + c.post.0[2]) / 2.0, (c.post.0[1] + c.post.0[3]) / 2.0);
    out.into_iter().zip(callouts).map(|(at, c)| at.unwrap_or_else(|| middle(c))).collect()
}

/// 枠のうち、見える文字の範囲
fn visible(center: At, size: [f64; 2]) -> Rect {
    Rect::around(center, [0, 1].map(|i| size[i] - 2.0 * MARGIN[i]))
}

/// 1つの階の、図に置くもの。位置は紙の上のもの
struct Items<'a> {
    walls: Vec<(&'a Wall, [At; 2], f64)>,
    posts: Vec<Rect>,
    wall_rects: Vec<Rect>,
    requests: Vec<Request>,
    texts: Vec<String>,
    centers: Vec<At>,
}

impl<'a> Items<'a> {
    /// `corner` は平面の左上の紙の上の位置、`plan` は平面の大きさ
    fn new(
        b: &'a Building,
        w: &WallQuantity,
        storey: usize,
        paper: &Paper,
        at: impl Fn(Point) -> At,
        (corner, plan): (At, [f64; 2]),
    ) -> Self {
        let ((left, top), [width, height]) = (corner, plan);
        // 壁の記号は、存在壁量の図と同じ側に描く
        let side = |direction: Direction, (x, y): At| {
            let (v, start, length) =
                if direction == Direction::Y { (x, left, width) } else { (y, top, height) };
            let (low, edge) = (v < start + length / 2.0, v < start + 0.1 || v > start + length - 0.1);
            if low == edge { -1.0 } else { 1.0 }
        };
        let walls: Vec<(&Wall, [At; 2], f64)> = b
            .storey_walls(storey)
            .map(|wall| {
                let ends = [at(wall.from), at(wall.to)];
                (wall, ends, side(wall.direction, ends[0]))
            })
            .collect();
        let posts: Vec<Rect> = b
            .columns_on_plan(storey)
            .map(|(p, size)| Rect::around(at(p), size.map(|v| paper.column(v.0))))
            .collect();
        let wall_rects: Vec<Rect> =
            walls.iter().flat_map(|(wall, ends, side)| wall_rects(b, paper, wall, *ends, *side)).collect();
        let widest = posts.iter().map(|r| r.0[2] - r.0[0]).fold(0.0, f64::max);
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
        let fixed: Vec<Rect> = posts.iter().chain(&wall_rects).copied().collect();
        let centers =
            labels::arrange(&requests, &fixed, Rect::between((left, top), (left + width, top + height)));
        Self { walls, posts, wall_rects, requests, texts, centers }
    }

    /// 引き出し線の要る文字の番号と柱
    fn unclear(&self) -> Vec<(usize, Rect)> {
        let all = self.requests.iter().zip(&self.centers).enumerate();
        all.filter_map(|(i, (r, center))| {
            let own = self.posts.iter().find(|p| p.overlap(&Rect::around(r.middle, [0.1; 2])) > 0.0)?;
            is_unclear(own, &self.posts, &visible(*center, r.size)).then_some((i, *own))
        })
        .collect()
    }

    /// 引き出し線の要る文字を `area` の中の空いた所へ移し、線を返す
    fn call_out(&mut self, area: &Rect) -> Vec<[At; 2]> {
        let unclear = self.unclear();
        let is_far = |i: usize| unclear.iter().any(|(j, _)| *j == i);
        let near: Vec<Rect> = (0..self.centers.len())
            .filter(|i| !is_far(*i))
            .map(|i| Rect::around(self.centers[i], self.requests[i].size))
            .collect();
        let callouts: Vec<Callout> =
            unclear.iter().map(|(i, post)| Callout { post: *post, size: self.requests[*i].size }).collect();
        let centers = call_out(&callouts, &self.posts, &self.wall_rects, &near, area);
        for ((i, _), center) in unclear.iter().zip(&centers) {
            self.centers[*i] = *center;
        }
        callouts.iter().zip(centers).map(|(c, at)| c.put(at).1).collect()
    }
}

/// 文字の枠の長さ mm
fn long(t: &str) -> f64 {
    typeset::width(LABEL_TEXT, false, t) + 2.0 * MARGIN[0]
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
    let longest = w.joints.columns.iter().flatten().map(|c| long(&ends(c))).fold(0.0, f64::max);
    let ranges = [0, 1].map(|i| plan_range(b, i));
    let [(x0, x1), (y0, y1)] =
        [0, 1].map(|i| (ranges[0][i].0.min(ranges[1][i].0), ranges[0][i].1.max(ranges[1][i].1)));
    let (width, height) = ((x1 - x0) * k, (y1 - y0) * k);
    let plan = [width, height];
    // 引き出し線の要る文字がどちらかの階にあれば、両方の階で平面のまわりを広げ、位置をそろえる
    let items = |i: usize, corner: At| {
        let at = |p: Point| (corner.0 + (p.x.0 - x0) * k, corner.1 + (y1 - p.y.0) * k);
        Items::new(b, w, i, &paper, at, (corner, plan))
    };
    let needs_room = (0..2).any(|i| !items(i, (0.0, 0.0)).unclear().is_empty());
    let around = if needs_room { MARGIN_AROUND } else { 0.0 };
    let dims = |i: usize| {
        let x = Dimensions::new(
            held(b, i, |p| p.x.0),
            &b.grid_x,
            k,
            1.0,
            true,
            widest / 2.0 + LABEL + 1.5 + around,
        );
        let y = Dimensions::new(
            held(b, i, |p| p.y.0),
            &b.grid_y,
            k,
            1.0,
            false,
            widest / 2.0 + longest + 1.5 + around,
        );
        (x, y)
    };
    let both = [dims(0), dims(1)];
    let left = both.iter().map(|d| d.1.end()).fold(0.0, f64::max);
    let bottom = both.iter().map(|d| d.0.end()).fold(0.0, f64::max);
    let top = widest / 2.0 + LABEL + 1.0 + around;
    let (dims_x, dims_y) = dims(storey);
    let plane = Plane { k, origin: (x0, y1), corner: (left, top), plan, dims_x, dims_y };
    let at = |p: Point| plane.at(p);

    let mut items = items(storey, (left, top));
    let lines = if needs_room {
        // 平面の外では、寸法線にかからない所まで使う
        let [x, y] = [longest, LABEL].map(|v| widest / 2.0 + v + around);
        items.call_out(&Rect::between((left - x, top - y), (left + width + x, top + height + y)))
    } else {
        Vec::new()
    };
    let Items { walls, requests, texts, centers, .. } = items;
    let labels: Vec<Label> =
        centers.into_iter().zip(&requests).zip(texts).map(|((c, r), t)| (c, r.size, t)).collect();

    let size = [left + width + widest / 2.0 + longest + 1.5 + around, top + height + bottom];
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for outline in b.storey_floors(storey).flat_map(|f| b.floor_parts(f)) {
        c.fill(&outline.iter().map(|p| at(*p)).collect::<Vec<_>>(), FLOOR)?;
    }
    for (p, size) in &columns {
        c.column(at(*p), *size)?;
    }
    plane.guides(&mut c, b, &labels)?;
    let (faces, inner): (Vec<_>, Vec<_>) = walls.into_iter().partition(|(w, ..)| w.side.is_some());
    for (wall, ends, side) in faces.into_iter().chain(inner) {
        wall_shape(&mut c, b, &paper, wall, ends, side)?;
    }
    for [from, to] in lines {
        c.line(from, to, COLUMN)?;
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect([0.0, 0.0, 40.0, 40.0]);

    fn post(x: f64, y: f64) -> Rect {
        Rect::around((x, y), [1.0; 2])
    }

    #[test]
    fn leaders_are_needed_only_when_a_label_may_be_misread() {
        let text = |x: f64, y: f64| Rect::around((x, y), [2.0; 2]);
        let own = post(10.0, 10.0);
        // 柱のすぐ上にあり、ほかの柱は遠い
        assert!(!is_unclear(&own, &[own, post(20.0, 10.0)], &text(10.0, 8.0)));
        // 柱から離れた
        assert!(is_unclear(&own, &[own], &text(7.0, 7.0)));
        // 自分の柱のそばでも、ほかの柱にも同じくらい近い
        assert!(is_unclear(&own, &[own, post(8.0, 10.0)], &text(9.0, 8.0)));
    }

    #[test]
    fn called_out_labels_leave_a_visible_line_and_do_not_touch() {
        // 3.6 mm の間隔で並ぶ柱(910 mm の 1/250)
        let posts: Vec<Rect> = (0..5).map(|i| post(12.0 + 3.6 * f64::from(i), 20.0)).collect();
        let callouts: Vec<Callout> = posts.iter().map(|p| Callout { post: *p, size: [3.3, LABEL] }).collect();
        let at = call_out(&callouts, &posts, &[], &[], &AREA);
        let put: Vec<(Rect, [At; 2])> = callouts.iter().zip(&at).map(|(c, at)| c.put(*at)).collect();
        for (i, (text, line)) in put.iter().enumerate() {
            let [(ax, ay), (bx, by)] = *line;
            assert!((bx - ax).hypot(by - ay) > 2.0, "{line:?}");
            assert!(posts.iter().all(|p| p.overlap(text) == 0.0));
            for (other, other_line) in &put[i + 1..] {
                assert!(text.overlap(other) == 0.0 && !meets(*line, *other_line));
            }
        }
    }

    #[test]
    fn a_line_crosses_only_what_is_in_its_way() {
        let line = [(0.0, 0.0), (10.0, 10.0)];
        assert!(crosses(line, &post(5.0, 5.0)) && !crosses(line, &post(5.0, 8.0)));
        assert!(!crosses([(0.0, 0.0), (0.0, 10.0)], &post(5.0, 5.0)));
        assert!(meets(line, [(0.0, 10.0), (10.0, 0.0)]) && !meets(line, [(6.0, 0.0), (10.0, 4.0)]));
    }
}

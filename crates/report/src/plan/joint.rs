//! 柱頭・柱脚の接合方法の図。値は [`bd_wood::ColumnJoint`] のもので、ここでは計算しない。
//!
//! 符号は柱のそばに書く。いつもの置き方で柱と符号が紛れる縮尺では、柱のまわりの空いた側へ寄せて置き直す。
//! 「ろ/へ」のように2つ並べた符号を書き切れない階は、柱頭の図と柱脚の図に分けて、1文字ずつにする。
//! それでも柱のそばに置けない符号だけ、離して置いて引き出し線でつなぐ。

use super::*;
use crate::joints::{PAIR, Shown, ends};
use bd_model::Region;
use bd_wood::ColumnJoint;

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

/// 柱のそばへ寄せる文字の高さと、柱との間 mm
const BODY: f64 = 2.3;
const BESIDE: f64 = 0.25;
/// 外壁の面材の形をよけるときに、余分に離す幅 mm
const FARTHER: f64 = 0.75;
/// 柱の角の先に置くときの、角との間 mm
const CORNER: f64 = 0.1;
/// 柱のそばの置き場所。柱からの向き(右と下が正)、余分に離すか、好みの順(小さいほど先)。
/// 柱の真上、真下、右、左、外壁の形をよけた先、柱の角の先の順に試す
const SPOTS: [([i8; 2], bool, f64); 12] = [
    ([0, -1], false, 0.0),
    ([0, 1], false, 0.3),
    ([1, 0], false, 0.6),
    ([-1, 0], false, 0.7),
    ([0, -1], true, 0.4),
    ([0, 1], true, 0.7),
    ([1, 0], true, 1.0),
    ([-1, 0], true, 1.1),
    ([1, -1], false, 1.5),
    ([-1, -1], false, 1.6),
    ([1, 1], false, 1.7),
    ([-1, 1], false, 1.8),
];
/// 平面の縁の柱で、外側の置き場所を先にする分と、内側を後にする分
const OUTWARD: f64 = 3.0;
const INWARD: f64 = 1.0;
/// 柱のそばへ寄せた文字どうしの間 mm。これより近いと、隣の文字とつながって見える
const APART: f64 = 0.5;
/// 柱のそばへ寄せる文字のために、平面のまわりに足す幅 mm
const BESIDE_AROUND: f64 = 1.0;
/// 重なりとみなさない面積 mm²
const TOUCH: f64 = 0.01;
/// 柱のまわりに床があるかを確かめる点の、柱芯からの距離 mm(実際の寸法)
const PROBE: f64 = 300.0;

/// 引き出し線の望ましい長さと、線の付く文字のために平面のまわりに足す幅 mm
const LINE: f64 = 3.0;
const MARGIN_AROUND: f64 = 4.5;
/// 文字を置き直す回数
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

/// 柱のそばへ寄せる文字
struct Beside {
    post: Rect,
    /// 文字の幅と高さ
    size: [f64; 2],
    /// 平面の外へ向かう向き(右と下が正)。縁の柱でなければ 0
    out: [i8; 2],
}

impl Beside {
    /// 置ける所の中心を、好みの順に並べる。`only_front` なら、柱の正面(縁の柱では外側)に限る
    fn spots(&self, posts: &[Rect], walls: &[Rect], area: &Rect, only_front: bool) -> Vec<At> {
        let Rect([left, top, right, bottom]) = self.post;
        let middle = [(left + right) / 2.0, (top + bottom) / 2.0];
        let half = [(right - left) / 2.0, (bottom - top) / 2.0];
        let spot = |(toward, is_far, order): ([i8; 2], bool, f64)| {
            let is_straight = toward.contains(&0);
            let away = if is_straight { BESIDE + if is_far { FARTHER } else { 0.0 } } else { CORNER };
            let [x, y] =
                [0, 1].map(|i| middle[i] + f64::from(toward[i]) * (half[i] + away + self.size[i] / 2.0));
            let is_toward = |sign: i8| (0..2).any(|i| toward[i] != 0 && toward[i] == sign * self.out[i]);
            let is_front = is_straight && (self.out == [0, 0] || is_toward(1));
            let outward = if is_straight && is_toward(1) { OUTWARD } else { 0.0 };
            ((x, y), order - outward + if is_toward(-1) { INWARD } else { 0.0 }, is_front)
        };
        let mut spots: Vec<(At, f64, bool)> = SPOTS.into_iter().map(spot).collect();
        spots.retain(|(at, _, is_front)| (*is_front || !only_front) && self.fits(*at, posts, walls, area));
        spots.sort_by(|a, b| a.1.total_cmp(&b.1));
        spots.into_iter().map(|(at, ..)| at).collect()
    }

    /// `center` に置けるか。柱と壁に重ならず、ほかの柱の文字に見えない所に限る
    fn fits(&self, center: At, posts: &[Rect], walls: &[Rect], area: &Rect) -> bool {
        let text = Rect::around(center, self.size);
        let is_free = |others: &[Rect]| others.iter().all(|r| r.overlap(&text) <= TOUCH);
        let others = posts.iter().filter(|r| **r != self.post).map(|r| gap(r, &text));
        area.contains(&text)
            && is_free(posts)
            && is_free(walls)
            && others.fold(f64::INFINITY, f64::min) >= gap(&self.post, &text) + CLEAR
    }
}

/// 文字どうしが重なるか、つながって見えるほど近いか
fn clashes(a: &Rect, b: &Rect) -> bool {
    let Rect([left, top, right, bottom]) = *a;
    Rect([left - APART, top - APART, right + APART, bottom + APART]).overlap(b) > TOUCH
}

/// 文字ごとの置ける所 `spots`(好みの順)から、文字どうしが重ならない所を選ぶ。置けない文字は None
fn settle(sizes: &[[f64; 2]], spots: &[Vec<At>]) -> Vec<Option<At>> {
    let text = |i: usize, at: At| Rect::around(at, sizes[i]);
    // 置ける所の少ない文字から決める
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|i| spots[*i].len());
    let mut out: Vec<Option<At>> = vec![None; sizes.len()];
    // 先に置いた文字は、あとの文字を知らずに決めるので、置き直して改める
    for _ in 0..PASSES {
        for &i in &order {
            let others = (0..sizes.len()).filter(|j| *j != i);
            let taken: Vec<Rect> = others.filter_map(|j| Some(text(j, out[j]?))).collect();
            // 空いた所がなければ、重なる文字の少ない所に仮に置く。相手は、次に置き直すときによける
            let clashing = |at: &&At| taken.iter().filter(|r| clashes(&text(i, **at), r)).count();
            out[i] = spots[i].iter().min_by_key(clashing).copied();
        }
    }
    // 最後まで重なったままの文字は、あとに決めた方を置けなかったものとする
    let mut kept: Vec<Rect> = Vec::new();
    for &i in &order {
        let Some(at) = out[i] else { continue };
        if kept.iter().any(|r| clashes(&text(i, at), r)) {
            out[i] = None;
        } else {
            kept.push(text(i, at));
        }
    }
    out
}

/// 図に書く符号
struct Mark {
    /// 柱の位置
    middle: At,
    text: String,
    /// 平面の外へ向かう向き(右と下が正)。縁の柱でなければ 0
    out: [i8; 2],
}

/// 1つの階の、図に置くもの。位置は紙の上のもの
struct Items<'a> {
    walls: Vec<(&'a Wall, [At; 2], f64)>,
    posts: Vec<Rect>,
    wall_rects: Vec<Rect>,
    marks: Vec<Mark>,
    /// この階のいちばん大きい柱の幅
    widest: f64,
}

impl<'a> Items<'a> {
    /// `corner` は平面の左上の紙の上の位置
    fn new(sheet: &Sheet<'a>, storey: usize, shown: Shown, corner: At) -> Self {
        let Sheet { b, w, k, paper, origin: (x0, y1), plan: [width, height], .. } = sheet;
        let (left, top) = corner;
        let at = |p: Point| (left + (p.x.0 - x0) * k, top + (y1 - p.y.0) * k);
        // 壁の記号は、存在壁量の図と同じ側に描く
        let side = |direction: Direction, (x, y): At| {
            let (v, start, length) =
                if direction == Direction::Y { (x, left, *width) } else { (y, top, *height) };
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
        // 柱のまわりの4か所のうち、床のない側を平面の外とする
        let parts: Vec<Vec<Point>> = b.storey_floors(storey).flat_map(|f| b.floor_parts(f)).collect();
        let floor: Region = parts.iter().map(Vec::as_slice).collect();
        let out = |p: Point| {
            let has = |x: f64, y: f64| floor.contains_point(p.x.0 + x * PROBE, p.y.0 + y * PROBE);
            let toward = |low: bool, high: bool| i8::from(low && !high) - i8::from(high && !low);
            let [west, east] = [-1.0, 1.0].map(|x| has(x, -1.0) || has(x, 1.0));
            let [south, north] = [-1.0, 1.0].map(|y| has(-1.0, y) || has(1.0, y));
            // 紙の上では、北が上になる
            [toward(west, east), toward(north, south)]
        };
        let mark =
            |c: &ColumnJoint| Mark { middle: at(c.position), text: ends(c, shown), out: out(c.position) };
        let marks = w.joints.columns[storey].iter().map(mark).collect();
        Self { walls, posts, wall_rects, marks, widest }
    }

    /// 位置 `middle` に立つ柱
    fn post(&self, middle: At) -> Rect {
        let here = Rect::around(middle, [0.1; 2]);
        self.posts.iter().find(|p| p.overlap(&here) > 0.0).copied().unwrap_or(Rect::around(middle, [0.0; 2]))
    }

    /// いつもの置き方。柱の上(平面の下の端では下)に書き、壁やほかの文字に重なるときだけ、横へずらすか反対側へ移す
    fn usual(&self, plan: Rect) -> Vec<At> {
        let request = |m: &Mark| {
            let long = long(&m.text);
            Request {
                size: [long, LABEL],
                middle: m.middle,
                up: false,
                span: 2.0 * long + self.widest + ROOM,
                // 平面の上と下の端では外側、ほかでは柱の上に書く
                away: if m.middle.1 > plan.0[3] - 0.1 { 1.0 } else { -1.0 },
                distance: [self.widest / 2.0 + LABEL / 2.0 + GAP; 2],
            }
        };
        let requests: Vec<Request> = self.marks.iter().map(request).collect();
        let fixed: Vec<Rect> = self.posts.iter().chain(&self.wall_rects).copied().collect();
        labels::arrange(&requests, &fixed, plan)
    }

    /// `centers` に置いた文字に、柱から離れたか、ほかの柱と紛れるものがあるか
    fn is_unclear(&self, centers: &[At]) -> bool {
        let is_unclear = |(m, center): (&Mark, &At)| {
            is_unclear(&self.post(m.middle), &self.posts, &visible(*center, [long(&m.text), LABEL]))
        };
        self.marks.iter().zip(centers).any(is_unclear)
    }

    /// 柱のそばへ寄せて置く。置けない文字は None。
    /// `only_front` なら、2つ並べた符号は、柱の正面(縁の柱では外側)にだけ置く
    fn beside(&self, area: &Rect, only_front: bool) -> Vec<Option<At>> {
        let item = |m: &Mark| Beside {
            post: self.post(m.middle),
            size: [typeset::width(LABEL_TEXT, false, &m.text), BODY],
            out: m.out,
        };
        let items: Vec<Beside> = self.marks.iter().map(item).collect();
        let sizes: Vec<[f64; 2]> = items.iter().map(|item| item.size).collect();
        let spots = |(item, m): (&Beside, &Mark)| {
            item.spots(&self.posts, &self.wall_rects, area, only_front && m.text.contains(PAIR))
        };
        settle(&sizes, &items.iter().zip(&self.marks).map(spots).collect::<Vec<_>>())
    }

    /// 柱のそばに置けなかった文字を、`area` の中の空いた所へ離して置く。すべての文字の中心と、引き出し線を返す
    fn call_out(&self, placed: &[Option<At>], area: &Rect) -> (Vec<At>, Vec<[At; 2]>) {
        let frame = |i: usize| [long(&self.marks[i].text), LABEL];
        let far: Vec<usize> = (0..placed.len()).filter(|i| placed[*i].is_none()).collect();
        let near: Vec<Rect> =
            placed.iter().enumerate().filter_map(|(i, at)| Some(Rect::around((*at)?, frame(i)))).collect();
        let callouts: Vec<Callout> =
            far.iter().map(|i| Callout { post: self.post(self.marks[*i].middle), size: frame(*i) }).collect();
        let away = call_out(&callouts, &self.posts, &self.wall_rects, &near, area);
        let mut centers: Vec<At> = placed.iter().map(|at| at.unwrap_or_default()).collect();
        for (i, at) in far.iter().zip(&away) {
            centers[*i] = *at;
        }
        (centers, callouts.iter().zip(away).map(|(c, at)| c.put(at).1).collect())
    }
}

/// 文字の枠の長さ mm
fn long(t: &str) -> f64 {
    typeset::width(LABEL_TEXT, false, t) + 2.0 * MARGIN[0]
}

/// 1つの図に書く符号の位置と、引き出し線
struct Figure<'a> {
    storey: usize,
    shown: Shown,
    items: Items<'a>,
    centers: Vec<At>,
    lines: Vec<[At; 2]>,
}

/// 図の割り付け。階や図で寸法の段や文字の長さが違っても、平面は紙の上の同じ位置に置く
struct Sheet<'a> {
    b: &'a Building,
    w: &'a WallQuantity,
    k: f64,
    paper: Paper,
    /// いちばん大きい柱の幅と、いちばん長い符号の枠 mm
    widest: f64,
    longest: f64,
    /// 平面の左上の実際の位置と、紙の上の大きさ
    origin: At,
    plan: [f64; 2],
}

impl<'a> Sheet<'a> {
    fn new(b: &'a Building, w: &'a WallQuantity, scale: u32) -> Self {
        let k = 1.0 / f64::from(scale);
        let paper = Paper::new(k, 1.0);
        let sizes = (0..2).flat_map(|i| b.columns_on_plan(i)).flat_map(|(_, size)| size);
        let widest = sizes.map(|v| paper.column(v.0)).fold(0.0, f64::max);
        let all = w.joints.columns.iter().flatten();
        let longest = all.map(|c| long(&ends(c, Shown::Both))).fold(0.0, f64::max);
        let ranges = [0, 1].map(|i| plan_range(b, i));
        let [(x0, x1), (y0, y1)] =
            [0, 1].map(|i| (ranges[0][i].0.min(ranges[1][i].0), ranges[0][i].1.max(ranges[1][i].1)));
        Self { b, w, k, paper, widest, longest, origin: (x0, y1), plan: [(x1 - x0) * k, (y1 - y0) * k] }
    }

    /// 平面のまわりに `around` を空けたときの、階の寸法線。X方向とY方向
    fn dims(&self, storey: usize, around: f64) -> (Dimensions, Dimensions) {
        let Self { b, k, widest, longest, .. } = self;
        let margin = |label: f64| widest / 2.0 + label + 1.5 + around;
        let x = Dimensions::new(held(b, storey, |p| p.x.0), &b.grid_x, *k, 1.0, true, margin(LABEL));
        let y = Dimensions::new(held(b, storey, |p| p.y.0), &b.grid_y, *k, 1.0, false, margin(*longest));
        (x, y)
    }

    /// 平面の左上の紙の上の位置と、平面の下に要る高さ。どの階の図でも同じにする
    fn corner(&self, around: f64) -> (At, f64) {
        let both = [self.dims(0, around), self.dims(1, around)];
        let left = both.iter().map(|d| d.1.end()).fold(0.0, f64::max);
        let bottom = both.iter().map(|d| d.0.end()).fold(0.0, f64::max);
        ((left, self.widest / 2.0 + LABEL + 1.0 + around), bottom)
    }

    /// いつもの置き方の図。柱と紛れる文字が1つでもあれば None
    fn usual(&self) -> Option<Vec<Figure<'a>>> {
        let ((left, top), _) = self.corner(0.0);
        let plan = Rect::between((left, top), (left + self.plan[0], top + self.plan[1]));
        let figure = |storey: usize| {
            let items = Items::new(self, storey, Shown::Both, (left, top));
            let centers = items.usual(plan);
            Figure { storey, shown: Shown::Both, items, centers, lines: Vec::new() }
        };
        let figures = [1, 0].map(figure);
        figures.iter().all(|f| !f.items.is_unclear(&f.centers)).then(|| figures.into())
    }

    /// 柱のそばへ寄せて置き直した図。2つ並べた符号を柱の正面に書き切れない階は、柱頭の図と柱脚の図に分ける。
    /// それでも置けない文字は、離して置いて引き出し線でつなぐ
    fn beside(&self, around: f64) -> Vec<Figure<'a>> {
        let ((left, top), _) = self.corner(around);
        // 平面の外では、寸法線にかからない所まで使う
        let [x, y] = [self.longest, LABEL].map(|v| self.widest / 2.0 + v + around);
        let area = Rect::between((left - x, top - y), (left + self.plan[0] + x, top + self.plan[1] + y));
        let place = |storey: usize, shown: Shown, only_front: bool| {
            let items = Items::new(self, storey, shown, (left, top));
            let placed = items.beside(&area, only_front);
            (shown, items, placed)
        };
        let differs = |c: &ColumnJoint| {
            c.head.is_some() && c.foot.is_some() && ends(c, Shown::Head) != ends(c, Shown::Foot)
        };
        let mut figures = Vec::new();
        for storey in [1, 0] {
            let can_split = self.w.joints.columns[storey].iter().any(differs);
            let both = place(storey, Shown::Both, can_split);
            let parts = if can_split && both.2.contains(&None) {
                [Shown::Head, Shown::Foot].map(|shown| place(storey, shown, false)).into()
            } else {
                vec![both]
            };
            for (shown, items, placed) in parts {
                let (centers, lines) = items.call_out(&placed, &area);
                figures.push(Figure { storey, shown, items, centers, lines });
            }
        }
        figures
    }

    fn draw(&self, s: &mut String, figure: &Figure, around: f64) -> Result {
        let Self { b, k, paper, widest, longest, plan, .. } = self;
        let ((left, top), bottom) = self.corner(around);
        let (dims_x, dims_y) = self.dims(figure.storey, around);
        let plane = Plane { k: *k, origin: self.origin, corner: (left, top), plan: *plan, dims_x, dims_y };
        let at = |p: Point| plane.at(p);
        let label = |(center, m): (&At, &Mark)| (*center, [long(&m.text), LABEL], plain(LABEL_TEXT, &m.text));
        let labels: Vec<Label> = figure.centers.iter().zip(&figure.items.marks).map(label).collect();

        let size = [left + plan[0] + widest / 2.0 + longest + 1.5 + around, top + plan[1] + bottom];
        writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
        let mut c = Canvas { s, fit: 1.0 };
        for outline in b.storey_floors(figure.storey).flat_map(|f| b.floor_parts(f)) {
            c.fill(&outline.iter().map(|p| at(*p)).collect::<Vec<_>>(), FLOOR)?;
        }
        for (p, size) in b.columns_on_plan(figure.storey) {
            c.column(at(p), size.map(|v| paper.column(v.0)))?;
        }
        plane.guides(&mut c, b, &labels)?;
        let (faces, inner): (Vec<_>, Vec<_>) =
            figure.items.walls.iter().copied().partition(|(w, ..)| w.side.is_some());
        for (wall, ends, side) in faces.into_iter().chain(inner) {
            wall_shape(&mut c, b, paper, wall, ends, side)?;
        }
        for [from, to] in &figure.lines {
            c.line(*from, *to, COLUMN)?;
        }
        for (center, size, t) in labels {
            c.cell(center, size, "center", false, &t)?;
        }
        write!(c.s, "}})")
    }
}

/// 縮尺 1/`scale` の平面図。柱のそばに、柱頭と柱脚の接合方法の符号を書く。
/// 上の階から、階、図に書いた端、図の順に返す。2つ並べた符号を柱のそばに書き切れない階は、柱頭の図と柱脚の図に分かれる
pub fn joint_plans(b: &Building, w: &WallQuantity, scale: u32) -> Vec<(usize, Shown, String)> {
    let sheet = Sheet::new(b, w, scale);
    let (around, figures) = match sheet.usual() {
        Some(figures) => (0.0, figures),
        None => {
            let figures = sheet.beside(BESIDE_AROUND);
            if figures.iter().all(|f| f.lines.is_empty()) {
                (BESIDE_AROUND, figures)
            } else {
                // 引き出し線の付く文字のために、平面のまわりを広げて置き直す
                (MARGIN_AROUND, sheet.beside(MARGIN_AROUND))
            }
        }
    };
    let draw = |figure: Figure| {
        let mut s = String::new();
        // String への書き込みは失敗しない
        let _ = sheet.draw(&mut s, &figure, around);
        (figure.storey, figure.shown, s)
    };
    figures.into_iter().map(draw).collect()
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

    /// 平面の上の縁に、`pitch` mm の間隔で並ぶ柱の符号を、柱のそばに置く
    fn along_the_edge(pitch: f64, wide: f64, only_front: bool) -> (Vec<Rect>, Vec<Option<At>>) {
        let posts: Vec<Rect> = (0..5).map(|i| post(12.0 + pitch * f64::from(i), 20.0)).collect();
        let size = [wide, BODY];
        let spots = |p: &Rect| Beside { post: *p, size, out: [0, -1] }.spots(&posts, &[], &AREA, only_front);
        let at = settle(&[size; 5], &posts.iter().map(spots).collect::<Vec<_>>());
        (posts, at)
    }

    #[test]
    fn one_symbol_fits_beside_posts_too_close_for_two() {
        // 910 mm の 1/250。7pt の仮名1文字は、どの柱でも真上の外側に書ける
        let (posts, at) = along_the_edge(3.64, 2.47, true);
        for (p, at) in posts.iter().zip(at) {
            let (x, y) = at.unwrap();
            assert!(
                (x - (p.0[0] + p.0[2]) / 2.0).abs() < 1e-9 && (p.0[1] - y - BODY / 2.0 - BESIDE).abs() < 1e-9
            );
        }
        // 「ろ/は」のように2つ並べると、隣とつながるので、正面には書き切れない
        assert!(along_the_edge(3.64, 5.9, true).1.contains(&None));
        // 1/150 でも、隣との間が足りない
        assert!(along_the_edge(6.07, 5.9, true).1.contains(&None));
        // 正面に限らなければ、内側や角の先にも置く
        let (posts, at) = along_the_edge(6.07, 5.9, false);
        assert!(at.iter().all(Option::is_some));
        assert!(posts.iter().zip(at).any(|(p, at)| at.unwrap().1 > p.0[3]));
    }

    #[test]
    fn a_label_beside_a_post_keeps_off_walls_and_other_posts() {
        let own = post(20.0, 20.0);
        let first = |posts: &[Rect], walls: &[Rect], out: [i8; 2]| {
            Beside { post: own, size: [2.47, BODY], out }.spots(posts, walls, &AREA, false)[0]
        };
        // 何もなければ真上
        assert_eq!(first(&[own], &[], [0, 0]), (20.0, 19.5 - BESIDE - BODY / 2.0));
        // 縁の柱では外側。外壁の面材の形があれば、その先まで離す
        assert_eq!(first(&[own], &[], [1, 0]), (20.5 + BESIDE + 2.47 / 2.0, 20.0));
        let face = Rect([20.6, 15.0, 20.9, 25.0]);
        assert_eq!(first(&[own], &[face], [1, 0]), (20.5 + BESIDE + FARTHER + 2.47 / 2.0, 20.0));
        // 縁でなければ、壁の形をよけて反対側に書く
        let above = Rect([19.5, 19.2, 24.0, 19.4]);
        assert_eq!(first(&[own], &[above], [0, 0]), (20.0, 20.5 + BESIDE + BODY / 2.0));
        // 真上の柱との間に書くと、どちらの文字か分からないので、下に書く
        let other = post(20.0, 16.3);
        assert_eq!(first(&[own, other], &[], [0, 0]), (20.0, 20.5 + BESIDE + BODY / 2.0));
        // 図の範囲の外には置かない
        let low = Beside { post: post(20.0, 1.0), size: [2.47, BODY], out: [0, 0] };
        assert!(low.spots(&[low.post], &[], &AREA, false).iter().all(|(_, y)| *y > 1.0));
    }

    #[test]
    fn only_paired_symbols_must_be_in_front_of_their_posts() {
        // 壁が十字に交わる所の柱。真上、真下、左右は壁の記号でふさがり、角の先だけが空く
        let wall_rects = vec![
            Rect([19.6, 15.0, 20.4, 19.4]),
            Rect([19.6, 20.6, 20.4, 25.0]),
            Rect([20.6, 19.6, 26.0, 20.4]),
            Rect([14.0, 19.6, 19.4, 20.4]),
        ];
        let items = |text: &str| Items {
            walls: Vec::new(),
            posts: vec![post(20.0, 20.0)],
            wall_rects: wall_rects.clone(),
            marks: vec![Mark { middle: (20.0, 20.0), text: text.into(), out: [0, 0] }],
            widest: 1.0,
        };
        // 1文字の符号は、角の先に書く
        let (x, y) = items("ろ").beside(&AREA, true)[0].unwrap();
        assert!(x > 20.5 && y < 19.5);
        // 2つ並べた符号は、正面に置けなければ置かない。その階の図を、柱頭と柱脚に分けることになる
        assert_eq!(items("ろ/へ").beside(&AREA, true), [None]);
        assert!(items("ろ/へ").beside(&AREA, false)[0].is_some());
    }

    #[test]
    fn a_label_gives_way_to_one_with_no_other_place() {
        let (a, b, c, d) = ((0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0));
        // 2番目の文字の置ける所は、どれもほかの文字の好みの所。よけられる1番目がよける
        let spots = [vec![a, b], vec![a, c, d], vec![c], vec![d]];
        assert_eq!(settle(&[[2.0; 2]; 4], &spots), [Some(b), Some(a), Some(c), Some(d)]);
        // よける先がなければ、あとに決めた方は置けない。置ける所のない文字も同じ
        assert_eq!(settle(&[[2.0; 2]; 3], &[vec![a], vec![a], vec![]]), [Some(a), None, None]);
        // 重ならなくても、つながって見えるほど近い所には並べない
        let near = [vec![a], vec![(2.0 + APART - 0.1, 0.0), (2.0 + APART + 0.1, 0.0)]];
        assert_eq!(settle(&[[2.0; 2]; 2], &near), [Some(a), Some((2.0 + APART + 0.1, 0.0))]);
    }

    /// 見本の建物
    fn sample() -> (Building, WallQuantity) {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");
        let files = bd_model::load(|n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some)).unwrap();
        let b = bd_model::parse(&files, bd_walls::TYPES).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        (b, w)
    }

    #[test]
    fn a_storey_is_drawn_for_each_end_only_where_two_symbols_do_not_fit() {
        let (b, w) = sample();
        let drawn = |scale: u32| -> Vec<(usize, Shown)> {
            joint_plans(&b, &w, scale).into_iter().map(|(storey, shown, _)| (storey, shown)).collect()
        };
        // 符号が柱のそばに収まる縮尺では、階ごとに1つの図
        assert!(Sheet::new(&b, &w, 100).usual().is_some());
        assert_eq!(drawn(100), [(1, Shown::Both), (0, Shown::Both)]);
        // 1/200 では、2階を柱頭と柱脚に分ける。1階で2つ並ぶのは通し柱だけなので、分けない
        let sheet = Sheet::new(&b, &w, 200);
        assert!(sheet.usual().is_none());
        assert_eq!(drawn(200), [(1, Shown::Head), (1, Shown::Foot), (0, Shown::Both)]);
        // どの符号も、引き出し線なしで自分の柱のそばにあり、ほかの文字と離れている
        for figure in sheet.beside(BESIDE_AROUND) {
            assert!(figure.lines.is_empty());
            let texts: Vec<Rect> = figure
                .centers
                .iter()
                .zip(&figure.items.marks)
                .map(|(at, m)| Rect::around(*at, [typeset::width(LABEL_TEXT, false, &m.text), BODY]))
                .collect();
            for (i, (text, m)) in texts.iter().zip(&figure.items.marks).enumerate() {
                let own = figure.items.post(m.middle);
                assert!(gap(&own, text) < BESIDE + FARTHER + 1e-9, "{}", m.text);
                assert!(figure.items.posts.iter().all(|p| *p == own || gap(p, text) > gap(&own, text)));
                assert!(texts[i + 1..].iter().all(|other| !clashes(text, other)));
            }
        }
    }

    #[test]
    fn labels_that_fit_nowhere_beside_their_posts_are_called_out() {
        let (b, w) = sample();
        // 910 mm が 1.82 mm になり、7pt の文字が柱の間に入らない
        let sheet = Sheet::new(&b, &w, 500);
        let lines = |around: f64| sheet.beside(around).iter().map(|f| f.lines.len()).sum::<usize>();
        assert!(lines(BESIDE_AROUND) > 0 && lines(MARGIN_AROUND) > 0);
        // 引き出し線の付く図では、平面のまわりを広く空ける
        let width = |scale: u32, k: f64| {
            let (.., figure) = &joint_plans(&b, &w, scale)[0];
            let wide: f64 =
                figure.split("box(width: ").nth(1).unwrap().split("mm").next().unwrap().parse().unwrap();
            wide - 3640.0 * k
        };
        assert!(
            width(500, 1.0 / 500.0) > width(200, 1.0 / 200.0) + 2.0 * (MARGIN_AROUND - BESIDE_AROUND) - 1e-3
        );
    }

    #[test]
    fn a_line_crosses_only_what_is_in_its_way() {
        let line = [(0.0, 0.0), (10.0, 10.0)];
        assert!(crosses(line, &post(5.0, 5.0)) && !crosses(line, &post(5.0, 8.0)));
        assert!(!crosses([(0.0, 0.0), (0.0, 10.0)], &post(5.0, 5.0)));
        assert!(meets(line, [(0.0, 10.0), (10.0, 0.0)]) && !meets(line, [(6.0, 0.0), (10.0, 4.0)]));
    }
}

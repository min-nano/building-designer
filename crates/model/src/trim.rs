//! 線材の勝ち負けと、端の形。
//!
//! 勝ち負けは、端を書いた位置だけで決める。相手の線(両端を結ぶ線)を越えて書いた材が勝ち、相手の線までの材が
//! 負ける。負けた材は、勝った材の手前の面で切る。勝った材は、書いた長さのまま変えない。

use crate::shape::{Vec3, add, cross, dot, length, sub, unit};
use crate::{Alignment, Building, End, Member};
use serde::Serialize;

/// 平面 `normal`・x = `at`。`normal` の向く側を切り落とす
#[derive(Debug, Clone, Copy)]
struct Plane {
    normal: Vec3,
    at: f64,
}

impl Plane {
    fn flipped(self) -> Self {
        Self { normal: self.normal.map(|v| -v), at: -self.at }
    }
}

/// 端を切る面。断面の中心から side、up の向きに (x, y) だけ離れた所では、材を
/// `offset` + `slope`・(x, y) だけ外へ延ばした所で切れる。中心で材がいちばん短くなる面の `offset` が 0
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct EndCut {
    pub offset: f64,
    pub slope: [f64; 2],
}

/// 負けた端を切ったあとの線材
#[derive(Debug, Clone)]
pub struct Trimmed {
    /// 断面の中心を通る線の、低い方と高い方の端(水平なら from、to の順)
    pub ends: [Vec3; 2],
    pub up: Vec3,
    /// 端ごとの、切る面。材軸に直交する面だけで切れるなら空
    pub cuts: [Vec<EndCut>; 2],
    /// どちらかの端が負けた相手の、`Building::members` の番号
    pub loses_to: Vec<usize>,
    /// 勝ち負けが決まらず、重なったままの相手の番号
    pub undecided: Vec<usize>,
}

/// 勝ち負けについて、計算を止めずに知らせること
#[derive(Debug, Clone)]
pub struct Note {
    /// 知らせる部材の ID
    pub id: String,
    pub message: String,
}

/// 切る前の線材
struct Stick<'a> {
    member: &'a Member,
    /// 断面の中心を通る線の両端
    ends: [Vec3; 2],
    /// 書いた線の両端
    written: [Vec3; 2],
    axis: Vec3,
    side: Vec3,
    up: Vec3,
    half: [f64; 2],
}

fn point(e: End) -> Vec3 {
    [e.at.x.0, e.at.y.0, e.height.z.0]
}

impl<'a> Stick<'a> {
    fn new(member: &'a Member) -> Self {
        // 横架材は書かれた向きのまま、ほかは低い方から
        let written = member.low_high().map(point);
        let axis = unit(sub(written[1], written[0]));
        let up = if member.is_vertical() {
            [0.0, 1.0, 0.0]
        } else {
            // 材軸を含む鉛直面の中で、材軸に直交する上向き
            unit(add([0.0, 0.0, 1.0], axis, -axis[2]))
        };
        let half = member.size().map(|v| v.0 / 2.0);
        let ends = match member.alignment {
            Alignment::Top => written.map(|p| add(p, up, -half[1])),
            Alignment::Center => written,
        };
        Self { member, ends, written, axis, side: cross(up, axis), up, half }
    }

    /// 端 `end` から外へ向かう向き
    fn outward(&self, end: usize) -> Vec3 {
        if end == 1 { self.axis } else { self.axis.map(|v| -v) }
    }

    fn sides(&self) -> [Plane; 4] {
        let face = |n: Vec3, half: f64, sign: f64| {
            let normal = n.map(|v| v * sign);
            Plane { normal, at: dot(normal, self.ends[0]) + half }
        };
        let ([side, up], [w, d]) = ([self.side, self.up], self.half);
        [face(side, w, 1.0), face(side, w, -1.0), face(up, d, 1.0), face(up, d, -1.0)]
    }

    /// 書いた長さで、材軸に直交に切る面
    fn cap(&self, end: usize) -> Plane {
        let normal = self.outward(end);
        Plane { normal, at: dot(normal, self.ends[end]) }
    }

    /// 占める範囲の下限と上限
    fn range(&self) -> [Vec3; 2] {
        let reach: Vec3 =
            std::array::from_fn(|i| self.side[i].abs() * self.half[0] + self.up[i].abs() * self.half[1]);
        [
            std::array::from_fn(|i| self.ends[0][i].min(self.ends[1][i]) - reach[i]),
            std::array::from_fn(|i| self.ends[0][i].max(self.ends[1][i]) + reach[i]),
        ]
    }
}

/// 平面で囲まれた凸の立体に、中身があるか。角をすべて求め、その平均がどの面からも内側に離れているかで見る。
/// 点や線や面で触れるだけなら、平均もその面の上にある
fn has_volume(planes: &[Plane], eps: f64) -> bool {
    let (mut sum, mut count) = ([0.0; 3], 0.0);
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            let line = cross(a.normal, b.normal);
            for c in &planes[j + 1..] {
                let det = dot(line, c.normal);
                if det.abs() < 1e-9 {
                    continue;
                }
                let (bc, ca) = (cross(b.normal, c.normal), cross(c.normal, a.normal));
                let p: Vec3 = std::array::from_fn(|k| (a.at * bc[k] + b.at * ca[k] + c.at * line[k]) / det);
                if planes.iter().all(|f| dot(f.normal, p) < f.at + eps) {
                    sum = add(sum, p, 1.0);
                    count += 1.0;
                }
            }
        }
    }
    let middle = sum.map(|v| v / count);
    count > 3.0 && planes.iter().all(|f| dot(f.normal, middle) < f.at - eps)
}

/// 2本の線材が出会う所での、1本の側
#[derive(Clone, Copy)]
struct Reach {
    /// 相手の線に近い方の端
    end: usize,
    /// 書いた端が、相手の線を越えた長さ
    beyond: f64,
}

/// 相手の線と最も近づく点で、線を分けて見る。鉛直な材は、水平な材の天端の線と比べる。
/// 水平な材をどの線で押さえて書いても、天端まで書いた柱の扱いが変わらないようにする
fn reach(m: &Stick, other: &Stick) -> Reach {
    // 相手の線に沿う成分を除いて比べる
    let flat = |v: Vec3| add(v, other.axis, -dot(v, other.axis));
    let along = flat(m.axis);
    let is_topped = m.member.is_vertical() && other.member.is_horizontal();
    let line = if is_topped { add(other.ends[0], other.up, other.half[1]) } else { other.written[0] };
    let past = |end: usize| {
        let gap = flat(sub(m.written[end], line));
        let sign = if end == 1 { 1.0 } else { -1.0 };
        sign * dot(gap, along) / dot(along, along)
    };
    let end = usize::from(past(1) < past(0));
    Reach { end, beyond: past(end) }
}

/// 端へ向かって進んだときの、相手への入り方と抜け方。長さは端から測り、外が正
struct Passage {
    /// 相手に入る面
    enter: Option<Plane>,
    /// 相手から出る所までの長さ
    leave: f64,
    /// 奥の面までの長さ。横に延びる材では、上面や下面へ抜けても、ほかに外の面があれば、届いたことにはしない
    far: f64,
}

/// 端 `end` へ向かって進んだときに、相手をどう通るか。
/// 相手のどの面で切っても重なりはなくなるので、切り落とす量が最も少ない面を、入る面とする。
/// 材軸だけで選ぶと、せいや高さが違って芯がすれ違うときに、材を縦に裂く面を選ぶことがある
fn passage(m: &Stick, end: usize, other: &Stick, eps: f64) -> Passage {
    let (from, direction) = (m.ends[end], m.outward(end));
    let whole = length(sub(m.ends[1], m.ends[0]));
    let [w, d] = m.half;
    let corners = [[w, d], [w, -d], [-w, d], [-w, -d]].map(|[x, y]| add(add(from, m.side, x), m.up, y));
    // 45度は、位置を 0.1 mm に丸めて書いても、立っている側とする
    let upright = |v: Vec3| v[2].abs() > v[0].hypot(v[1]) * (1.0 - 1e-3);
    // 短い方の長さを進んでも幅の半分もずれない横の面は、平行とみなし、抜ける面に数えない
    let shared = whole.min(length(sub(other.ends[1], other.ends[0])));
    let thin = other.half[0].min(other.half[1]);
    let (mut enter, mut exits) = (None::<(bool, f64, Plane, bool)>, Vec::new());
    // 相手の端の面から入るのは、書いた端までのときだけ。ほぼ直交する面は、はるか先で交わる
    let caps = [0, 1].map(|e| (other.cap(e), eps));
    let sides = other.sides().map(|f| (f, f64::INFINITY));
    for (face, limit) in sides.into_iter().chain(caps) {
        let slant = dot(face.normal, direction);
        if slant.abs() < 1e-9 {
            continue;
        }
        let until = |p: Vec3| (face.at - dot(face.normal, p)) / slant;
        let t = until(from);
        if slant < 0.0 && t <= limit {
            // 断面の四隅で切り落とす長さの和。材の長さで頭打ちにすると、短い材を縦に裂く面が得に見える。
            // 端数を除いて同じなら、先に調べた面にする。材軸が残らない面は、ほかにないときだけ使う
            let lost: f64 = corners.iter().map(|p| (-until(*p)).max(0.0)).sum();
            let is_gone = t < eps - whole;
            let is_less = |(gone, least, ..): (bool, f64, Plane, bool)| {
                if is_gone == gone { lost < least * (1.0 - 1e-9) } else { gone }
            };
            if enter.is_none_or(is_less) {
                enter = Some((is_gone, lost, face, limit > eps));
            }
        } else if slant > 0.0 && limit > eps && (upright(face.normal) || slant * shared > thin) {
            // 鉛直な面までは、書いた線で測る。天端で押さえた傾いた材では、芯の端が書いた端からずれる
            let reached = if face.normal[2].abs() < 1e-9 { until(m.written[end]) } else { t };
            exits.push((t, reached, upright(face.normal)));
        }
    }
    let nearest = |it: &mut dyn Iterator<Item = f64>| it.fold(f64::INFINITY, f64::min);
    let any = nearest(&mut exits.iter().map(|e| e.0));
    // 相手と同じ鉛直面にある材は、横の面と平行で、上面や下面が外の面になる
    let is_level = |e: &(f64, f64, bool)| e.2;
    let far = if upright(direction) || exits.iter().all(is_level) {
        any
    } else {
        nearest(&mut exits.iter().filter(|e| !e.2).map(|e| e.1))
    };
    // 端の面や、上面や下面から入った材は、相手の横の面とほぼ平行なことがあるので、どの面から出てもよい
    let is_across = enter.is_some_and(|(_, _, f, is_side)| is_side && !upright(f.normal));
    Passage { enter: enter.map(|e| e.2), leave: if is_across { far } else { any }, far }
}

/// 線材の端の相手
#[derive(Clone, Copy)]
enum Meeting {
    /// 相手の番号、相手の端、相手の端がこの端の近くにあるか
    Loses(usize, usize, bool),
    Wins(usize),
    /// まっすぐ続く相手の番号と端
    Follows(usize, usize),
}

/// 端を切る面と、その面を持つ相手の番号
#[derive(Clone, Copy)]
struct Cut {
    face: Plane,
    by: usize,
}

struct Solver<'a> {
    /// 計算の端数とみなす長さ mm
    eps: f64,
    sticks: Vec<Stick<'a>>,
    /// 端ごとの相手
    meetings: Vec<[Vec<Meeting>; 2]>,
    /// 端ごとの切る面。決める途中なら None
    cuts: Vec<[Option<Vec<Cut>>; 2]>,
    /// たどっている途中の端
    open: Vec<(usize, usize)>,
    looped: Vec<[usize; 2]>,
}

impl Solver<'_> {
    /// 立体を囲む面。`near` は、切る面が決まっている端
    fn solid(&self, i: usize, near: [bool; 2]) -> Vec<Plane> {
        let mut out = self.sticks[i].sides().to_vec();
        for end in [0, 1] {
            out.push(self.sticks[i].cap(end));
            if let (true, Some(cuts)) = (near[end], &self.cuts[i][end]) {
                out.extend(cuts.iter().map(|c| c.face));
            }
        }
        out
    }

    fn beats(&self, i: usize, end: usize) -> impl Iterator<Item = usize> {
        self.meetings[i][end].iter().filter_map(|m| if let Meeting::Wins(o) = m { Some(*o) } else { None })
    }

    /// まっすぐ続く2本のうち、一方だけが勝った相手がいるので、そちらを残すか
    fn leads(&self, [i, end]: [usize; 2], [o, other]: [usize; 2]) -> bool {
        let only = |[a, x]: [usize; 2], [b, y]: [usize; 2]| {
            self.beats(a, x).any(|k| !self.beats(b, y).any(|j| j == k))
        };
        only([i, end], [o, other]) && !only([o, other], [i, end])
    }

    /// 端の切る面を決める。相手の端が先に決まっている必要があれば、そちらから決める
    fn settle(&mut self, i: usize, end: usize) {
        if self.cuts[i][end].is_some() {
            return;
        }
        self.open.push((i, end));
        // 切る面と、そこにある相手の立体
        let mut cuts: Vec<(Cut, Vec<Plane>)> = Vec::new();
        for meeting in self.meetings[i][end].clone() {
            let (o, other, is_near) = match meeting {
                Meeting::Loses(o, other, is_near) => (o, other, is_near),
                Meeting::Follows(o, other) if self.leads([o, other], [i, end]) => (o, other, true),
                _ => continue,
            };
            if is_near {
                if self.open.contains(&(o, other)) {
                    self.looped.push([i, o]);
                    continue;
                }
                self.settle(o, other);
            }
            let near = [0, 1].map(|e| is_near && e == other);
            let other_solid = self.solid(o, near);
            if !has_volume(&[self.solid(i, [false; 2]), other_solid.clone()].concat(), self.eps) {
                continue;
            }
            let face = match meeting {
                Meeting::Follows(..) => Some(self.sticks[o].cap(other)),
                _ => passage(&self.sticks[i], end, &self.sticks[o], self.eps).enter,
            };
            cuts.extend(face.map(|f| (Cut { face: f.flipped(), by: o }, other_solid)));
        }
        // ほかの面で切れば当たらなくなる相手の面では、切らない。自分も切られた相手から順に外す
        cuts.sort_by_key(|(c, _)| {
            let whole = self.solid(c.by, [false; 2]).len();
            self.solid(c.by, [true; 2]).len() == whole
        });
        let mut k = 0;
        while k < cuts.len() {
            let mut rest = self.solid(i, [false; 2]);
            rest.extend(cuts.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, c)| c.0.face));
            rest.extend(&cuts[k].1);
            if cuts.len() > 1 && !has_volume(&rest, self.eps) {
                cuts.remove(k);
            } else {
                k += 1;
            }
        }
        self.open.pop();
        self.cuts[i][end] = Some(cuts.into_iter().map(|c| c.0).collect());
    }

    fn trimmed(&self, i: usize) -> Trimmed {
        let s = &self.sticks[i];
        let loses = |m: &Meeting| if let Meeting::Loses(o, ..) = m { Some(*o) } else { None };
        let loses_to = self.meetings[i].iter().flatten().filter_map(loses).collect();
        let cuts = [Vec::new(), Vec::new()];
        let mut out = Trimmed { ends: s.ends, up: s.up, cuts, loses_to, undecided: Vec::new() };
        for end in [0, 1] {
            let direction = s.outward(end);
            let mut cuts: Vec<EndCut> = (self.cuts[i][end].iter().flatten())
                .map(|Cut { face: p, .. }| {
                    let slant = dot(p.normal, direction);
                    EndCut {
                        offset: (p.at - dot(p.normal, s.ends[end])) / slant,
                        slope: [s.side, s.up].map(|v| -dot(p.normal, v) / slant),
                    }
                })
                .collect();
            // 角だけが相手に触れ、相手の面が書いた端より外にあるなら、書いた端の面でも切る
            if cuts.iter().map(|c| c.offset).reduce(f64::min).is_some_and(|v| v > 0.0) {
                cuts.push(EndCut { offset: 0.0, slope: [0.0; 2] });
            }
            let nearest = cuts.iter().map(|c| c.offset).fold(f64::INFINITY, f64::min);
            if nearest < f64::INFINITY {
                out.ends[end] = add(s.ends[end], direction, nearest);
                cuts.iter_mut().for_each(|c| c.offset -= nearest);
            }
            if cuts.iter().any(|c| c.slope.iter().any(|v| v.abs() > 1e-9)) {
                out.cuts[end] = cuts;
            }
        }
        out
    }
}

/// 同じ向きの材とみなすか。短い方の長さの間のずれが、細い方の幅の半分より小さければ、ずれは書き方の誤差で、
/// 交わる材ではない
fn runs_along(a: &Stick, b: &Stick) -> bool {
    let span = |s: &Stick| length(sub(s.ends[1], s.ends[0]));
    let thin = |s: &Stick| s.half[0].min(s.half[1]);
    let sine = length(cross(a.axis, b.axis));
    dot(a.axis, b.axis).abs() > sine && span(a).min(span(b)) * sine < thin(a).min(thin(b))
}

/// 占める範囲が触れる、2本の線材の組
fn neighbors(sticks: &[Stick], eps: f64) -> Vec<[usize; 2]> {
    let ranges: Vec<[Vec3; 2]> = sticks.iter().map(Stick::range).collect();
    let mut order: Vec<usize> = (0..sticks.len()).collect();
    order.sort_by(|a, b| ranges[*a][0][0].total_cmp(&ranges[*b][0][0]));
    let mut out = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        for &j in order[k + 1..].iter().take_while(|&&j| ranges[j][0][0] < ranges[i][1][0] + eps) {
            let touches = |a: usize, b: usize| (1..3).all(|x| ranges[a][0][x] < ranges[b][1][x] + eps);
            if touches(i, j) && touches(j, i) {
                out.push([i.min(j), i.max(j)]);
            }
        }
    }
    out.sort_unstable();
    out
}

/// 端の位置の端数とみなす長さ mm。向きや交点を求める分だけ、座標の端数より大きくなる
pub fn tolerance(b: &Building) -> f64 {
    b.eps * 1e3
}

/// 線材の端の形を、`Building::members` と同じ順に返す。決まらない所と、書き誤りかもしれない所も返す
pub fn trim(b: &Building) -> (Vec<Trimmed>, Vec<Note>) {
    let eps = tolerance(b);
    let sticks: Vec<Stick> = b.members.iter().map(Stick::new).collect();
    let pairs = neighbors(&sticks, eps);
    let mut s = Solver {
        eps,
        meetings: sticks.iter().map(|_| [Vec::new(), Vec::new()]).collect(),
        cuts: sticks.iter().map(|_| [None, None]).collect(),
        open: Vec::new(),
        looped: Vec::new(),
        sticks,
    };
    let (mut open, mut lined, mut short) = (Vec::new(), Vec::new(), Vec::new());
    for &[i, j] in &pairs {
        let [a, c] = [&s.sticks[i], &s.sticks[j]];
        if runs_along(a, c) {
            lined.push([i, j]);
            let turned = dot(a.axis, c.axis) < 0.0;
            // 向かい合う端どうし
            let gap = |end: usize| {
                let other = if turned { end } else { 1 - end };
                (length(sub(a.written[end], c.written[other])), end, other)
            };
            let (_, end, other) = if gap(0).0 < gap(1).0 { gap(0) } else { gap(1) };
            // 横に並ぶだけの材は、継手ではない。どちらも、向かい合う端と反対の側が相手より先まであるときだけ継ぐ
            let beyond = |v: Vec3| dot(sub(v, a.ends[end]), a.outward(end));
            let (near, far) = (beyond(c.ends[other]), beyond(c.ends[1 - other]));
            if far < eps || near < beyond(a.ends[1 - end]) + eps {
                continue;
            }
            s.meetings[i][end].push(Meeting::Follows(j, other));
            s.meetings[j][other].push(Meeting::Follows(i, end));
            continue;
        }
        let whole = [s.solid(i, [false; 2]), s.solid(j, [false; 2])].concat();
        if !has_volume(&whole, eps) {
            continue;
        }
        let [x, y] = [reach(a, c), reach(c, a)];
        let is_first = match (x.beyond > eps, y.beyond > eps) {
            (true, false) => true,
            (false, true) => false,
            (true, true) => {
                open.push([i, j]);
                continue;
            }
            // どちらも相手の線まで。相手の奥の面に届いている方が勝つ
            _ => match (passage(a, x.end, c, eps).far < eps, passage(c, y.end, a, eps).far < eps) {
                (true, false) => true,
                (false, true) => false,
                _ => {
                    open.push([i, j]);
                    continue;
                }
            },
        };
        let ([w, l], [win, lose]) = if is_first { ([i, j], [x, y]) } else { ([j, i], [y, x]) };
        let across = |s: &Stick| s.half[0].hypot(s.half[1]);
        let is_near = win.beyond < across(&s.sticks[w]) + across(&s.sticks[l]);
        if passage(&s.sticks[w], win.end, &s.sticks[l], eps).leave > eps {
            short.push([w, l]);
        }
        s.meetings[w][win.end].push(Meeting::Wins(l));
        s.meetings[l][lose.end].push(Meeting::Loses(w, win.end, is_near));
    }
    for i in 0..s.sticks.len() {
        s.settle(i, 0);
        s.settle(i, 1);
    }

    let id = |i: usize| s.sticks[i].member.id.clone();
    let mut notes = Vec::new();
    let still =
        |[i, j]: [usize; 2]| has_volume(&[s.solid(i, [true; 2]), s.solid(j, [true; 2])].concat(), eps);
    open.retain(|p| still(*p));
    for [i, j] in open.iter().copied() {
        notes.push(Note {
            id: id(j),
            message: format!(
                "{} と重なり、どちらが勝つか決まりません。負ける材を相手の芯まで、勝つ材を相手の外の面まで書いてください。途中どうしで交わるなら、負ける材をそこで2行に分けます",
                id(i)
            ),
        });
    }
    for [i, j] in lined.into_iter().filter(|p| still(*p)) {
        notes.push(Note {
            id: id(j),
            message: format!(
                "{} と、ほぼ同じ向きのまま重なっています。継手なら、2本の端を同じ位置に書いてください",
                id(i)
            ),
        });
    }
    for [i, j] in s.looped.iter().copied() {
        notes.push(Note {
            id: id(i),
            message: format!("{} との勝ち負けが、ほかの材を通って一巡し、決まりません", id(j)),
        });
    }
    let is_cut = |[w, l]: &[usize; 2]| s.cuts[*l].iter().flatten().flatten().any(|c| c.by == *w);
    for [w, l] in short.into_iter().filter(is_cut) {
        notes.push(Note {
            id: id(w),
            message: format!("{} に勝っていますが、端が {} の外の面に届いていません", id(l), id(l)),
        });
    }
    let mut trimmed: Vec<Trimmed> = (0..s.sticks.len()).map(|i| s.trimmed(i)).collect();
    for [i, j] in open.into_iter().chain(s.looped.iter().copied()) {
        trimmed[i].undecided.push(j);
        trimmed[j].undecided.push(i);
    }
    (trimmed, notes)
}

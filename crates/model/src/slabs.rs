//! 斜めの辺を持つ範囲。頂点と辺の交点を通るY軸に平行な線で平面を帯に区切り、帯ごとの台形の集まりとして扱う。
//!
//! 軸に平行な辺だけの範囲は升目([`crate::Area`])で扱い、ここは通らない。

use crate::geometry::{Point, Trapezoid};
use std::collections::{BTreeMap, BTreeSet};

/// 帯の中の台形1つ。数は、左と右の区切りの線の上の、節点の番号
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slab {
    /// 左の区切りの番号
    strip: usize,
    low: [usize; 2],
    high: [usize; 2],
}

/// 区切りの番号と、その線の上の番号で表した節点
type Node = [usize; 2];

/// 帯に区切った範囲
#[derive(Debug, Clone)]
pub(crate) struct Slabs {
    /// 区切りのX座標。小さい順
    xs: Vec<f64>,
    /// 区切りごとの、節点のY座標。小さい順
    ys: Vec<Vec<f64>>,
    slabs: Vec<Slab>,
    /// 同じ位置とみなす離れ mm
    near: f64,
}

/// 帯にまとめた台形。`strips` は左右の区切りの番号
struct Run {
    strips: [usize; 2],
    low: [usize; 2],
    high: [usize; 2],
}

fn swap(p: Point) -> Point {
    Point { x: p.y, y: p.x }
}

/// 離れが `near` までの値を1つにする。頂点の座標があればそれを使い、計算で求めた値に置き換えない
fn cluster(mut values: Vec<(f64, bool)>, near: f64) -> Vec<f64> {
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64, bool)> = Vec::new();
    for (v, is_vertex) in values {
        match out.last_mut() {
            Some((kept, last, given)) if v - *last <= near => {
                *last = v;
                if is_vertex && !*given {
                    (*kept, *given) = (v, true);
                }
            }
            _ => out.push((v, v, is_vertex)),
        }
    }
    out.into_iter().map(|(v, ..)| v).collect()
}

fn nearest(values: &[f64], v: f64) -> usize {
    let i = values.partition_point(|x| *x < v);
    let is_lower = i == values.len() || i > 0 && v - values[i - 1] <= values[i] - v;
    if is_lower { i.saturating_sub(1) } else { i }
}

/// 2つの線分が交わる位置のX座標
fn crossing([a, b]: [Point; 2], [c, d]: [Point; 2]) -> Option<f64> {
    let side =
        |p: Point, q: Point, r: Point| (q.x.0 - p.x.0) * (r.y.0 - p.y.0) - (q.y.0 - p.y.0) * (r.x.0 - p.x.0);
    let (ca, cb) = (side(c, d, a), side(c, d, b));
    let crosses = ca * cb < 0.0 && side(a, b, c) * side(a, b, d) < 0.0;
    crosses.then(|| a.x.0 + (b.x.0 - a.x.0) * (ca / (ca - cb)))
}

/// 点から、2点を通る線までの離れ
fn off_line(p: Point, [a, b]: [Point; 2]) -> f64 {
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    ((p.x.0 - a.x.0) * dy - (p.y.0 - a.y.0) * dx).abs() / dx.hypot(dy)
}

/// 点の真上にある線分の数が奇数か。線分が範囲の縁をすべて覆っていれば、範囲の中にあるか
fn is_odd(edges: &[[Point; 2]], x: f64, y: f64) -> bool {
    let above = |[a, b]: &&[Point; 2]| {
        (a.x.0 > x) != (b.x.0 > x) && a.y.0 + (x - a.x.0) / (b.x.0 - a.x.0) * (b.y.0 - a.y.0) > y
    };
    edges.iter().filter(above).count() % 2 == 1
}

impl Slabs {
    /// `edges` で区切った平面のうち、`keep` が真になる所。`near` は、同じ位置とみなす離れ
    pub fn new(edges: &[[Point; 2]], near: f64, keep: impl Fn(f64, f64) -> bool) -> Self {
        // 左から右へ向ける。Y軸に平行な辺は、帯の区切りになるだけ
        let sloped: Vec<[Point; 2]> = (edges.iter())
            .filter(|[a, b]| (a.x.0 - b.x.0).abs() > near)
            .map(|&[a, b]| if a.x.0 < b.x.0 { [a, b] } else { [b, a] })
            .collect();
        // 区切りの位置の端数は、急な辺ほど大きなY座標の差になる
        let steepest =
            sloped.iter().map(|[a, b]| (b.y.0 - a.y.0).abs() / (b.x.0 - a.x.0)).fold(0.0, f64::max);
        let near_y = near * (1.0 + steepest).min(1e6);
        let mut cuts: Vec<(f64, bool)> = edges.iter().flatten().map(|p| (p.x.0, true)).collect();
        for (i, a) in sloped.iter().enumerate() {
            cuts.extend(sloped[i + 1..].iter().filter_map(|b| crossing(*a, *b)).map(|x| (x, false)));
        }
        let xs = cluster(cuts, near);
        // 区切りの上のY座標と、辺の端の値そのままか
        let at = |[a, b]: &[Point; 2], x: f64| match () {
            () if (x - a.x.0).abs() <= near => (a.y.0, true),
            () if (x - b.x.0).abs() <= near => (b.y.0, true),
            () => (a.y.0 + (x - a.x.0) / (b.x.0 - a.x.0) * (b.y.0 - a.y.0), false),
        };
        let mut nodes: Vec<Vec<(f64, bool)>> = vec![Vec::new(); xs.len()];
        let mut found: Vec<(usize, [[f64; 2]; 2])> = Vec::new();
        for (k, ends) in xs.windows(2).enumerate() {
            let middle = (ends[0] + ends[1]) / 2.0;
            let mut lines: Vec<(f64, [(f64, bool); 2])> = (sloped.iter())
                .filter(|[a, b]| a.x.0 < middle && middle < b.x.0)
                .map(|e| (at(e, middle).0, [at(e, ends[0]), at(e, ends[1])]))
                .collect();
            lines.sort_by(|a, b| a.0.total_cmp(&b.0));
            lines.dedup_by(|b, a| b.0 - a.0 <= near_y);
            let mut open: Option<usize> = None;
            for i in 0..lines.len() {
                let is_kept = lines.get(i + 1).is_some_and(|next| keep(middle, (lines[i].0 + next.0) / 2.0));
                match (open, is_kept) {
                    (None, true) => open = Some(i),
                    (Some(low), false) => {
                        let sides = [low, i].map(|i| lines[i].1);
                        for side in sides {
                            nodes[k].push(side[0]);
                            nodes[k + 1].push(side[1]);
                        }
                        found.push((k, sides.map(|s| s.map(|(y, _)| y))));
                        open = None;
                    }
                    _ => {}
                }
            }
        }
        let ys: Vec<Vec<f64>> = nodes.into_iter().map(|v| cluster(v, near_y)).collect();
        let slab = |(strip, sides): (usize, [[f64; 2]; 2])| {
            let [low, high] = sides.map(|[l, r]| [nearest(&ys[strip], l), nearest(&ys[strip + 1], r)]);
            Slab { strip, low, high }
        };
        let slabs = found.into_iter().map(slab).collect();
        Self { xs, ys, slabs, near: near_y }
    }

    /// 縁の線分から作る。線分は縁をすべて覆い、中を通らないものとする
    pub fn within(edges: &[[Point; 2]], near: f64) -> Self {
        Self::new(edges, near, |x, y| is_odd(edges, x, y))
    }

    pub fn is_empty(&self) -> bool {
        self.slabs.is_empty()
    }

    fn point(&self, [cut, node]: Node) -> Point {
        Point::new(self.xs[cut], self.ys[cut][node])
    }

    /// 重ならずに範囲を覆う台形。縦の帯と横の帯のうち、数の少ない分け方にする
    pub fn pieces(&self) -> Vec<Trapezoid> {
        let turned: Vec<[Point; 2]> = self.boundary().into_iter().map(|e| e.map(swap)).collect();
        let rows = Self::within(&turned, self.near).runs();
        let columns = self.runs();
        if columns.len() < rows.len() {
            columns
        } else {
            rows.into_iter().map(|t| Trapezoid::new(t.corners().map(swap), false)).collect()
        }
    }

    /// 帯ごとの台形を、上下の辺がまっすぐ続く隣の帯とつないだもの
    fn runs(&self) -> Vec<Trapezoid> {
        let is_straight =
            |a: Node, b: Node, c: Node| off_line(self.point(b), [self.point(a), self.point(c)]) <= self.near;
        let mut runs: Vec<Run> = Vec::new();
        for s in &self.slabs {
            let end = s.strip + 1;
            let joins = |r: &&mut Run| {
                let [start, at] = r.strips;
                let goes_on = |r: [usize; 2], s: [usize; 2]| {
                    r[1] == s[0] && is_straight([start, r[0]], [at, r[1]], [end, s[1]])
                };
                at == s.strip && r.low[1] != r.high[1] && goes_on(r.low, s.low) && goes_on(r.high, s.high)
            };
            match runs.iter_mut().find(joins) {
                Some(r) => (r.strips[1], r.low[1], r.high[1]) = (end, s.low[1], s.high[1]),
                None => runs.push(Run { strips: [s.strip, end], low: s.low, high: s.high }),
            }
        }
        let trapezoid = |r: Run| {
            let [from, to] = r.strips;
            let corners = [[from, r.low[0]], [to, r.low[1]], [to, r.high[1]], [from, r.high[0]]];
            Trapezoid::new(corners.map(|n| self.point(n)), true)
        };
        runs.into_iter().map(trapezoid).collect()
    }

    /// 縁の線分。まっすぐ続く所は1本にする
    pub fn boundary(&self) -> Vec<[Point; 2]> {
        let loops = self.loops();
        loops.iter().flat_map(|l| l.iter().enumerate().map(|(i, p)| [*p, l[(i + 1) % l.len()]])).collect()
    }

    /// 囲まれた空きの外形
    pub fn holes(&self) -> Vec<Vec<Point>> {
        let parts = self.parts();
        parts.iter().flat_map(|p| self.around(p)).filter(|l| signed(l) < 0.0).collect()
    }

    /// 範囲を覆う多角形。離れた部分ごとに分け、空きを囲む部分は、空きを通る線で左右に分ける
    pub fn outlines(&self) -> Vec<Vec<Point>> {
        let mut open = self.parts();
        let mut out = Vec::new();
        while let Some(part) = open.pop() {
            let (around, holes): (Vec<_>, Vec<_>) =
                self.around(&part).into_iter().partition(|l| signed(l) > 0.0);
            let Some(cut) = holes.iter().filter_map(|h| self.opening(h)).min_by(f64::total_cmp) else {
                out.extend(around);
                continue;
            };
            let (left, right): (Vec<Slab>, Vec<Slab>) =
                part.into_iter().partition(|s| self.xs[s.strip + 1] <= cut);
            open.extend([left, right].into_iter().flat_map(|slabs| self.parts_of(slabs)));
        }
        out.sort_by(|a, b| a[0].x.0.total_cmp(&b[0].x.0).then(a[0].y.0.total_cmp(&b[0].y.0)));
        out
    }

    /// 空きに幅のある、いちばん左の区切りの位置。左の端が1点だけの空きをそこで切っても、空きは開かない
    fn opening(&self, hole: &[Point]) -> Option<f64> {
        let xs = hole.iter().map(|p| p.x.0);
        let [left, right] = [xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max)];
        let is_open = |x: &f64| left < *x && *x < right || hole.iter().filter(|p| p.x.0 == *x).count() > 1;
        self.xs.iter().copied().find(is_open)
    }

    fn parts(&self) -> Vec<Vec<Slab>> {
        self.parts_of(self.slabs.clone())
    }

    /// 辺でつながる組に分ける
    fn parts_of(&self, mut rest: Vec<Slab>) -> Vec<Vec<Slab>> {
        let touches = |a: &Slab, b: &Slab| {
            let shares = |a: &Slab, b: &Slab| {
                a.strip + 1 == b.strip && a.low[1].max(b.low[0]) < a.high[1].min(b.high[0])
            };
            shares(a, b) || shares(b, a)
        };
        let mut out = Vec::new();
        while let Some(first) = rest.pop() {
            let mut part = vec![first];
            let mut at = 0;
            while let Some(&slab) = part.get(at) {
                at += 1;
                let (next, others) = rest.into_iter().partition(|s| touches(&slab, s));
                rest = others;
                part.extend::<Vec<Slab>>(next);
            }
            out.push(part);
        }
        out
    }

    /// 角の範囲の側を見るための輪。角だけで接する所では、同じ部分の縁をたどり、向かい合う部分とつながない
    pub fn wedges(&self) -> Vec<Vec<Point>> {
        let mut next = self.edges(&self.slabs);
        let mut out = Vec::new();
        while let Some((&start, ends)) = next.first_key_value() {
            let Some(&first) = ends.first() else { break };
            let (mut from, mut at) = (start, first);
            let mut path = vec![start];
            // 初めの辺に戻るまで、いちばん左へ曲がる
            while let Some(choices) = next.get_mut(&at) {
                let inner = |to: &Node| {
                    (self.heading(at, from) - self.heading(at, *to)).rem_euclid(std::f64::consts::TAU)
                };
                let best =
                    (0..choices.len()).min_by(|&i, &j| inner(&choices[i]).total_cmp(&inner(&choices[j])));
                let to = choices.swap_remove(best.unwrap_or(0));
                if choices.is_empty() {
                    next.remove(&at);
                }
                if (at, to) == (start, first) {
                    break;
                }
                path.push(at);
                (from, at) = (at, to);
            }
            out.push(self.corners(&path));
        }
        out
    }

    /// 範囲の縁をたどった輪。外側は左回り、囲まれた空きは右回り
    pub fn loops(&self) -> Vec<Vec<Point>> {
        self.around(&self.slabs)
    }

    /// 台形を合わせた範囲の縁の、範囲が左になる向きの辺。始まりの点ごとの、終わりの点
    fn edges(&self, slabs: &[Slab]) -> BTreeMap<Node, Vec<Node>> {
        let mut next: BTreeMap<Node, Vec<Node>> = BTreeMap::new();
        let mut covered: [BTreeSet<Node>; 2] = Default::default();
        for s in slabs {
            let [from, to] = [s.strip, s.strip + 1];
            next.entry([from, s.low[0]]).or_default().push([to, s.low[1]]);
            next.entry([to, s.high[1]]).or_default().push([from, s.high[0]]);
            // 区切りの線の、左側と右側で範囲に接する所
            covered[0].extend((s.low[1]..s.high[1]).map(|n| [to, n]));
            covered[1].extend((s.low[0]..s.high[0]).map(|n| [from, n]));
        }
        let [left, right] = &covered;
        for &[cut, n] in left.difference(right) {
            next.entry([cut, n]).or_default().push([cut, n + 1]);
        }
        for &[cut, n] in right.difference(left) {
            next.entry([cut, n + 1]).or_default().push([cut, n]);
        }
        next
    }

    fn heading(&self, a: Node, b: Node) -> f64 {
        let (p, q) = (self.point(a), self.point(b));
        (q.y.0 - p.y.0).atan2(q.x.0 - p.x.0)
    }

    /// 台形を合わせた範囲の縁をたどった輪。外側は左回り、囲まれた空きは右回り。輪はどれも自分に触れない
    fn around(&self, slabs: &[Slab]) -> Vec<Vec<Point>> {
        let mut next = self.edges(slabs);
        let mut out = Vec::new();
        while let Some((&start, _)) = next.first_key_value() {
            let mut path = Vec::new();
            let (mut from, mut at) = (None, start);
            while let Some(choices) = next.get_mut(&at) {
                // 角だけで接する所では、いちばん右へ曲がり、外側どうしを1つの輪にしない
                let turn = |to: &Node| {
                    let back = from.map_or(0.0, |from| self.heading(at, from));
                    (self.heading(at, *to) - back).rem_euclid(std::f64::consts::TAU)
                };
                let best =
                    (0..choices.len()).min_by(|&i, &j| turn(&choices[i]).total_cmp(&turn(&choices[j])));
                let to = choices.swap_remove(best.unwrap_or(0));
                if choices.is_empty() {
                    next.remove(&at);
                }
                path.push(at);
                (from, at) = (Some(at), to);
                if at == start {
                    break;
                }
            }
            out.push(self.corners(&path));
        }
        out
    }

    /// まっすぐ続く途中の点を除く。初めの点は、いちばん左の下にある角とする
    fn corners(&self, path: &[Node]) -> Vec<Point> {
        let mut out: Vec<Point> = Vec::new();
        for (i, node) in path.iter().enumerate() {
            let p = self.point(*node);
            let next = self.point(path[(i + 1) % path.len()]);
            if out.last().is_none_or(|last| off_line(p, [*last, next]) > self.near) {
                out.push(p);
            }
        }
        out
    }
}

/// 左回りなら正の、面積の2倍
fn signed(p: &[Point]) -> f64 {
    crate::geometry::edges(p).map(|(a, b)| a.x.0 * b.y.0 - b.x.0 * a.y.0).sum()
}

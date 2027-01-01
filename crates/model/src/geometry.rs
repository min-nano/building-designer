use crate::round_off;
use crate::slabs::Slabs;
use crate::units::{Mm, SquareMeter};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub x: Mm,
    pub y: Mm,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x: Mm(x), y: Mm(y) }
    }
    pub fn same(self, o: Self, eps: f64) -> bool {
        (self.x.0 - o.x.0).abs() <= eps && (self.y.0 - o.y.0).abs() <= eps
    }
}

/// 多角形の面積
pub fn area(p: &[Point]) -> SquareMeter {
    let s: f64 = edges(p).map(|(a, b)| a.x.0 * b.y.0 - b.x.0 * a.y.0).sum();
    SquareMeter(s.abs() / 2.0 / 1e6)
}

pub(crate) fn edges(p: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    p.iter().enumerate().map(|(i, a)| (*a, p[(i + 1) % p.len()]))
}

/// 点が線分の上(端を含む)にあるか
pub fn on_segment(p: Point, a: Point, b: Point, eps: f64) -> bool {
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    let len = dx.hypot(dy);
    if len <= eps {
        return p.same(a, eps);
    }
    let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
    let t = (px * dx + py * dy) / len;
    (px * dy - py * dx).abs() / len <= eps && t >= -eps && t <= len + eps
}

/// 点が多角形の内側にあるか(辺の上は対象にしない)
pub(crate) fn inside(x: f64, y: f64, polygon: &[Point]) -> bool {
    edges(polygon).filter(|(a, b)| (a.y.0 > y) != (b.y.0 > y)).fold(false, |odd, (a, b)| {
        let cross = a.x.0 + (y - a.y.0) / (b.y.0 - a.y.0) * (b.x.0 - a.x.0);
        odd ^ (x < cross)
    })
}

/// 多角形を合わせた範囲。隣り合う床を1つの外形として扱う
#[derive(Debug, Clone, Default)]
pub struct Region<'a>(Vec<&'a [Point]>);

impl<'a> FromIterator<&'a [Point]> for Region<'a> {
    fn from_iter<T: IntoIterator<Item = &'a [Point]>>(polygons: T) -> Self {
        Self(polygons.into_iter().collect())
    }
}

/// 全頂点の座標で平面を区切った升目
#[derive(Debug, Clone)]
struct Cells {
    xs: Vec<f64>,
    ys: Vec<f64>,
}

impl Cells {
    fn new<'a>(polygons: impl Iterator<Item = &'a [Point]> + Clone) -> Self {
        let eps = round_off(polygons.clone().flatten().flat_map(|p| [p.x.0, p.y.0]));
        let cuts = |of: fn(&Point) -> f64| {
            let mut v: Vec<f64> = polygons.clone().flatten().map(of).collect();
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() <= eps);
            v
        };
        Self { xs: cuts(|p| p.x.0), ys: cuts(|p| p.y.0) }
    }
    fn size(&self) -> [usize; 2] {
        [&self.xs, &self.ys].map(|v| v.len().saturating_sub(1))
    }
    fn all(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        let [nx, ny] = self.size();
        (0..nx).flat_map(move |i| (0..ny).map(move |j| [i, j]))
    }
    fn center(&self, [i, j]: [usize; 2]) -> [f64; 2] {
        [(self.xs[i] + self.xs[i + 1]) / 2.0, (self.ys[j] + self.ys[j + 1]) / 2.0]
    }
    /// 4つの隣の升と、間の辺の長さ。升目の外なら None
    fn neighbours(&self, [i, j]: [usize; 2]) -> [(Option<[usize; 2]>, f64); 4] {
        let [nx, ny] = self.size();
        let (dx, dy) = (self.xs[i + 1] - self.xs[i], self.ys[j + 1] - self.ys[j]);
        [
            (i.checked_sub(1).map(|i| [i, j]), dy),
            ((i + 1 < nx).then_some([i + 1, j]), dy),
            (j.checked_sub(1).map(|j| [i, j]), dx),
            ((j + 1 < ny).then_some([i, j + 1]), dx),
        ]
    }
}

impl Region<'_> {
    /// 2つを合わせた範囲
    pub fn joined(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn corners(&self) -> impl Iterator<Item = Point> + '_ {
        self.0.iter().copied().flatten().copied()
    }
    pub fn contains_point(&self, x: f64, y: f64) -> bool {
        self.0.iter().any(|p| inside(x, y, p))
    }
    /// 斜めの辺が、点から `within` までの所にあるか
    pub fn is_slanted_near(&self, p: Point, within: f64) -> bool {
        let eps = round_off(self.0.iter().copied().flatten().flat_map(|p| [p.x.0, p.y.0]));
        let is_near = |(a, b): (Point, Point)| {
            let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
            let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
            let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            dx.abs() > eps && dy.abs() > eps && (px - t * dx).hypot(py - t * dy) < within
        };
        self.0.iter().flat_map(|p| edges(p)).any(is_near)
    }
    /// 面積の合計。多角形どうしは重ならないものとする
    pub fn area(&self) -> SquareMeter {
        SquareMeter(self.0.iter().map(|p| area(p).0).sum())
    }
    /// `inner` がこの範囲からはみ出さないか
    pub fn contains(&self, inner: &Region) -> bool {
        Area::of([self, inner], |[here, inner]| inner && !here).is_empty()
    }
    /// 線分が範囲の縁を横切る所や、頂点の横を通る所で、線分を区切った位置。始点からの長さで、小さい順。
    /// `gap` より短い区間は除く
    pub(crate) fn cuts(&self, a: Point, b: Point, gap: f64) -> Vec<[f64; 2]> {
        let length = (b.x.0 - a.x.0).hypot(b.y.0 - a.y.0);
        let [ux, uy] = [(b.x.0 - a.x.0) / length, (b.y.0 - a.y.0) / length];
        let place = |p: Point| {
            let (x, y) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
            [x * ux + y * uy, y * ux - x * uy]
        };
        let mut cuts = vec![0.0, length];
        for (p, q) in self.0.iter().flat_map(|p| edges(p)) {
            let ([s0, t0], [s1, t1]) = (place(p), place(q));
            cuts.push(s0);
            if t0 * t1 < 0.0 {
                cuts.push(s0 + (s1 - s0) * (t0 / (t0 - t1)));
            }
        }
        cuts.retain(|s| (0.0..=length).contains(s));
        cuts.sort_by(f64::total_cmp);
        cuts.windows(2).filter(|w| w[1] - w[0] > gap).map(|w| [w[0], w[1]]).collect()
    }
    /// 線分のどこでも、両側のどちらかが範囲に入るか。
    /// `gap` は、範囲の縁に出る計算機の端数の幅([`crate::Building::gap`])
    pub fn is_beside(&self, a: Point, b: Point, gap: f64) -> bool {
        let length = (b.x.0 - a.x.0).hypot(b.y.0 - a.y.0);
        let [ux, uy] = [(b.x.0 - a.x.0) / length, (b.y.0 - a.y.0) / length];
        self.cuts(a, b, gap).into_iter().map(|[s, e]| (s + e) / 2.0).all(|s| {
            let (x, y) = (a.x.0 + s * ux, a.y.0 + s * uy);
            [-2.0, 2.0].map(|v| v * gap).iter().any(|t| self.contains_point(x - t * uy, y + t * ux))
        })
    }
    pub fn overlaps(&self, other: &Region) -> bool {
        !Area::of([self, other], |[a, b]| a && b).is_empty()
    }
}

/// 辺が軸に平行な長方形
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rectangle {
    /// 座標の小さい方の角
    pub low: Point,
    pub high: Point,
}

impl Rectangle {
    /// X方向とY方向の長さ
    pub fn size(&self) -> [Mm; 2] {
        [Mm(self.high.x.0 - self.low.x.0), Mm(self.high.y.0 - self.low.y.0)]
    }
    pub fn area(&self) -> SquareMeter {
        let [x, y] = self.size();
        SquareMeter(x.0 * y.0 / 1e6)
    }
    pub fn center(&self) -> Point {
        Point::new((self.low.x.0 + self.high.x.0) / 2.0, (self.low.y.0 + self.high.y.0) / 2.0)
    }
    /// 角の位置。左回り
    pub fn corners(&self) -> [Point; 4] {
        let ([x0, y0], [x1, y1]) = ([self.low.x.0, self.low.y.0], [self.high.x.0, self.high.y.0]);
        [Point::new(x0, y0), Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1)]
    }
}

/// 向かい合う2辺がX軸かY軸に平行な台形。長方形と三角形を含む。床面積は、範囲をこの形に分けて求める
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Trapezoid {
    /// 角の位置。左回り。三角形では、続く2つが同じ位置になる
    corners: [Point; 4],
    /// 平行な2辺がY軸に平行か。そうでなければX軸に平行
    upright: bool,
}

impl From<Rectangle> for Trapezoid {
    fn from(r: Rectangle) -> Self {
        Self { corners: r.corners(), upright: true }
    }
}

impl Trapezoid {
    /// 角は、座標の小さい側にそろえて、左下、右下、右上、左上の順
    pub(crate) fn new(corners: [Point; 4], upright: bool) -> Self {
        // 縦横を入れ替えて求めた角は右回りになっているので、並べ直す
        let [a, b, c, d] = corners;
        Self { corners: if upright { corners } else { [a, d, c, b] }, upright }
    }
    pub fn corners(&self) -> [Point; 4] {
        self.corners
    }
    /// 図形を囲む長方形
    pub fn bounds(&self) -> Rectangle {
        let of = |v: fn(&Point) -> f64| {
            let values = self.corners.iter().map(v);
            [values.clone().fold(f64::INFINITY, f64::min), values.fold(f64::NEG_INFINITY, f64::max)]
        };
        let ([x0, x1], [y0, y1]) = (of(|p| p.x.0), of(|p| p.y.0));
        Rectangle { low: Point::new(x0, y0), high: Point::new(x1, y1) }
    }
    /// 長方形なら、その長方形
    pub fn rectangle(&self) -> Option<Rectangle> {
        let bounds = self.bounds();
        (bounds.corners() == self.corners).then_some(bounds)
    }
    /// 平行な2辺の長さ。三角形では片方が 0
    pub fn sides(&self) -> [Mm; 2] {
        let [a, b, c, d] = self.corners;
        if self.upright {
            [Mm(d.y.0 - a.y.0), Mm(c.y.0 - b.y.0)]
        } else {
            [Mm(b.x.0 - a.x.0), Mm(c.x.0 - d.x.0)]
        }
    }
    /// 平行な2辺の間の長さ
    pub fn height(&self) -> Mm {
        let [a, b, _, d] = self.corners;
        if self.upright { Mm(b.x.0 - a.x.0) } else { Mm(d.y.0 - a.y.0) }
    }
    pub fn area(&self) -> SquareMeter {
        if let Some(r) = self.rectangle() {
            return r.area();
        }
        let [a, b] = self.sides();
        SquareMeter((a.0 + b.0) / 2.0 * self.height().0 / 1e6)
    }
    /// 図心
    pub fn center(&self) -> Point {
        if let Some(r) = self.rectangle() {
            return r.center();
        }
        let [a, b] = self.sides().map(|v| v.0);
        // 平行な2辺の中央を結ぶ線の上で、長い辺に寄った位置
        let t = (a + 2.0 * b) / (3.0 * (a + b));
        let [p, q, r, s] = self.corners;
        let middle = |p: Point, q: Point| [(p.x.0 + q.x.0) / 2.0, (p.y.0 + q.y.0) / 2.0];
        let ([x0, y0], [x1, y1]) =
            if self.upright { (middle(p, s), middle(q, r)) } else { (middle(p, q), middle(s, r)) };
        Point::new(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
    }
}

/// 平面を、X軸かY軸に直交する線で区切った片側
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Half {
    /// X座標で区切るか。そうでなければY座標で区切る
    pub by_x: bool,
    pub at: Mm,
    /// 座標の大きい側か
    pub upper: bool,
}

impl Half {
    /// 区切る線から、この側へ入る距離。反対側なら負
    pub fn depth(&self, p: Point) -> f64 {
        let v = if self.by_x { p.x.0 } else { p.y.0 } - self.at.0;
        if self.upper { v } else { -v }
    }
    /// 多角形の、この側にある部分。離れた部分は、区切る線の上の幅のない辺でつながる
    pub fn clip(&self, polygon: &[Point]) -> Vec<Point> {
        let mut out = Vec::new();
        for (p, q) in edges(polygon) {
            let (a, b) = (self.depth(p), self.depth(q));
            if a >= 0.0 {
                out.push(p);
            }
            if a * b < 0.0 {
                let t = a / (a - b);
                let (x, y) = (p.x.0 + (q.x.0 - p.x.0) * t, p.y.0 + (q.y.0 - p.y.0) * t);
                // 区切る線の上の座標は、割り算の端数を出さずに、線の位置そのものにする
                out.push(if self.by_x { Point::new(self.at.0, y) } else { Point::new(x, self.at.0) });
            }
        }
        out
    }
}

/// いくつかの範囲を重ねて、条件に合う所だけを取り出した範囲
#[derive(Debug, Clone)]
pub struct Area(Form);

#[derive(Debug, Clone)]
enum Form {
    /// 縁がどこも軸に平行な範囲
    Grid(Grid),
    /// 斜めの縁のある範囲
    Slabs(Slabs),
}

impl Area {
    /// `keep` は、それぞれの範囲に入っているかどうかから、取り出す所かを決める
    pub fn of<const N: usize>(regions: [&Region; N], keep: impl Fn([bool; N]) -> bool) -> Self {
        let polygons = regions.iter().flat_map(|r| &r.0).copied();
        let eps = round_off(polygons.clone().flatten().flat_map(|p| [p.x.0, p.y.0]));
        let kept = |x: f64, y: f64| keep(regions.map(|r| r.contains_point(x, y)));
        let is_slanted = |(a, b): (Point, Point)| (a.x.0 - b.x.0).abs() > eps && (a.y.0 - b.y.0).abs() > eps;
        if polygons.clone().flat_map(edges).any(is_slanted) {
            let edges: Vec<[Point; 2]> = polygons.flat_map(edges).map(|(a, b)| [a, b]).collect();
            return Self(Form::Slabs(Slabs::new(&edges, eps, kept)));
        }
        let cells = Cells::new(polygons);
        let is_filled = |c: &[usize; 2]| {
            let [x, y] = cells.center(*c);
            kept(x, y)
        };
        let filled = cells.all().filter(is_filled).collect();
        Self(Form::Grid(Grid { cells, filled }))
    }
    /// 平面を `xs` と `ys`(小さい順)で区切った升のうち、番号が `filled` にある所
    pub(crate) fn tiles(xs: Vec<f64>, ys: Vec<f64>, filled: BTreeSet<[usize; 2]>) -> Self {
        Self(Form::Grid(Grid { cells: Cells { xs, ys }, filled }))
    }
    /// 縁の線分から作る。線分は縁をすべて覆い、範囲の中を通らないものとする。`gap` は線分の位置の端数の幅
    pub(crate) fn within(edges: &[[Point; 2]], gap: f64) -> Self {
        Self(Form::Slabs(Slabs::within(edges, gap)))
    }
    pub fn is_empty(&self) -> bool {
        match &self.0 {
            Form::Grid(g) => g.filled.is_empty(),
            Form::Slabs(s) => s.is_empty(),
        }
    }
    pub fn area(&self) -> SquareMeter {
        match &self.0 {
            Form::Grid(g) => g.area(),
            // 空の和は -0 になるので、0 に直す
            Form::Slabs(s) => SquareMeter(s.pieces().iter().map(|t| t.area().0).sum::<f64>() + 0.0),
        }
    }
    /// 周長。囲まれた空きのまわりも数える
    pub fn perimeter(&self) -> Mm {
        match &self.0 {
            Form::Grid(g) => g.perimeter(),
            Form::Slabs(s) => {
                s.boundary().iter().map(|[a, b]| Mm((b.x.0 - a.x.0).hypot(b.y.0 - a.y.0))).sum()
            }
        }
    }
    /// 重ならずに範囲を覆う長方形・台形・三角形。X方向とY方向の帯のうち、数の少ない分け方にする。
    /// 平面図で上にあるものから、同じ高さなら左から並べる
    pub fn pieces(&self) -> Vec<Trapezoid> {
        let mut out = match &self.0 {
            Form::Grid(g) => g.rectangles().into_iter().map(Trapezoid::from).collect(),
            Form::Slabs(s) => s.pieces(),
        };
        out.sort_by(|a: &Trapezoid, b| {
            let [a, b] = [a.bounds(), b.bounds()];
            b.high.y.0.total_cmp(&a.high.y.0).then(a.low.x.0.total_cmp(&b.low.x.0))
        });
        out
    }
    /// 範囲の縁の線分。空きのまわりも含み、まっすぐ続く所は1本にする
    pub fn boundary(&self) -> Vec<[Point; 2]> {
        match &self.0 {
            Form::Grid(g) => g.boundary(),
            Form::Slabs(s) => s.boundary(),
        }
    }
    /// 縁の角の位置と、範囲の側の角度(度)
    pub fn corners(&self) -> Vec<(Point, f64)> {
        let loops = match &self.0 {
            Form::Grid(g) => g.outlines(),
            Form::Slabs(s) => s.wedges(),
        };
        let corner = |p: &[Point], i: usize| {
            let (at, n) = (p[i], p.len());
            let heading = |q: Point| (q.y.0 - at.y.0).atan2(q.x.0 - at.x.0);
            // 範囲は辺の左にあるので、次の辺から左回りに、前の辺までが範囲の側になる
            let inner = heading(p[(i + n - 1) % n]) - heading(p[(i + 1) % n]);
            (at, inner.rem_euclid(std::f64::consts::TAU).to_degrees())
        };
        loops.iter().flat_map(|p| (0..p.len()).map(move |i| corner(p, i))).collect()
    }
    /// 範囲を覆う多角形。離れた部分ごとに分け、空きを囲む部分は、空きの左の辺を通る線で左右に分ける
    pub fn outlines(&self) -> Vec<Vec<Point>> {
        match &self.0 {
            Form::Grid(g) => g.outlines(),
            Form::Slabs(s) => s.outlines(),
        }
    }
    /// 範囲に囲まれた空き
    pub fn holes(&self) -> Self {
        match &self.0 {
            Form::Grid(g) => Self(Form::Grid(g.holes())),
            Form::Slabs(s) => {
                let holes = s.holes();
                Self::of([&holes.iter().map(Vec::as_slice).collect()], |[is]| is)
            }
        }
    }
}

/// 升の集まり
#[derive(Debug, Clone)]
struct Grid {
    cells: Cells,
    filled: BTreeSet<[usize; 2]>,
}

impl Grid {
    fn area(&self) -> SquareMeter {
        let of = |&[i, j]: &[usize; 2]| {
            (self.cells.xs[i + 1] - self.cells.xs[i]) * (self.cells.ys[j + 1] - self.cells.ys[j])
        };
        // 空の和は -0 になるので、0 に直す
        SquareMeter(self.filled.iter().map(of).sum::<f64>() / 1e6 + 0.0)
    }
    fn perimeter(&self) -> Mm {
        let around = self.filled.iter().flat_map(|c| self.cells.neighbours(*c));
        let open = around.filter(|(next, _)| !next.is_some_and(|n| self.filled.contains(&n)));
        open.map(|(_, length)| Mm(length)).sum()
    }
    /// 重ならずに範囲を覆う長方形
    fn rectangles(&self) -> Vec<Rectangle> {
        let [rows, columns] = [false, true].map(|up| self.strips(up));
        if columns.len() < rows.len() { columns } else { rows }
    }
    /// 升を `up` ならY方向、そうでなければX方向につないだ帯。両端のそろう隣の帯とは合わせる
    fn strips(&self, up: bool) -> Vec<Rectangle> {
        let [nx, ny] = self.cells.size();
        let (along, across) = if up { (ny, nx) } else { (nx, ny) };
        let is = |s: usize, t: usize| self.filled.contains(&if up { [t, s] } else { [s, t] });
        // 帯に沿う範囲と、直交する範囲の、区切りの番号
        let mut strips: Vec<([usize; 2], [usize; 2])> = Vec::new();
        for t in 0..across {
            for run in runs(along, |s| is(s, t)) {
                match strips.iter_mut().find(|(r, [_, end])| *r == run && *end == t) {
                    Some((_, [_, end])) => *end = t + 1,
                    None => strips.push((run, [t, t + 1])),
                }
            }
        }
        let rectangle = |(s, t): ([usize; 2], [usize; 2])| {
            let ([x0, x1], [y0, y1]) = if up { (t, s) } else { (s, t) };
            let point = |i: usize, j: usize| Point::new(self.cells.xs[i], self.cells.ys[j]);
            Rectangle { low: point(x0, y0), high: point(x1, y1) }
        };
        strips.into_iter().map(rectangle).collect()
    }
    fn boundary(&self) -> Vec<[Point; 2]> {
        let [nx, ny] = self.cells.size();
        let is =
            |i: Option<usize>, j: Option<usize>| i.zip(j).is_some_and(|(i, j)| self.filled.contains(&[i, j]));
        let point = |i: usize, j: usize| Point::new(self.cells.xs[i], self.cells.ys[j]);
        let mut out = Vec::new();
        // 升目が空なら、区切りの線もない
        for i in 0..self.cells.xs.len() {
            let edge = |j| is(i.checked_sub(1), Some(j)) != is(Some(i), Some(j));
            out.extend(runs(ny, edge).into_iter().map(|[a, b]| [point(i, a), point(i, b)]));
        }
        for j in 0..self.cells.ys.len() {
            let edge = |i| is(Some(i), j.checked_sub(1)) != is(Some(i), Some(j));
            out.extend(runs(nx, edge).into_iter().map(|[a, b]| [point(a, j), point(b, j)]));
        }
        out
    }
    fn outlines(&self) -> Vec<Vec<Point>> {
        let mut rest = self.filled.clone();
        let mut out = Vec::new();
        while let Some(&first) = rest.first() {
            let part = self.connected(first, |c| rest.contains(&c));
            rest.retain(|c| !part.contains(c));
            if let Some(&[cut, _]) = self.enclosed(&part).first() {
                let (left, right) = part.into_iter().partition(|[i, _]| *i < cut);
                for filled in [left, right] {
                    out.extend(Self { cells: self.cells.clone(), filled }.outlines());
                }
            } else {
                out.push(self.trace(&part));
            }
        }
        out
    }
    /// 辺でつながる升
    fn connected(&self, first: [usize; 2], is: impl Fn([usize; 2]) -> bool) -> BTreeSet<[usize; 2]> {
        let mut reached = BTreeSet::from([first]);
        let mut open = vec![first];
        while let Some(c) = open.pop() {
            for next in self.cells.neighbours(c).into_iter().filter_map(|(next, _)| next) {
                if is(next) && reached.insert(next) {
                    open.push(next);
                }
            }
        }
        reached
    }
    fn holes(&self) -> Self {
        Self { cells: self.cells.clone(), filled: self.enclosed(&self.filled) }
    }
    /// `part` に囲まれた空きの升
    fn enclosed(&self, part: &BTreeSet<[usize; 2]>) -> BTreeSet<[usize; 2]> {
        let edge = |c: &[usize; 2]| self.cells.neighbours(*c).iter().any(|(next, _)| next.is_none());
        let mut empty: BTreeSet<_> = self.cells.all().filter(|c| !part.contains(c)).collect();
        while let Some(outside) = empty.iter().copied().find(edge) {
            let reached = self.connected(outside, |c| !part.contains(&c));
            empty.retain(|c| !reached.contains(c));
        }
        empty
    }
    /// 空きを囲まない、ひとつながりの部分の外形。左回り
    fn trace(&self, part: &BTreeSet<[usize; 2]>) -> Vec<Point> {
        // 升の辺を、部分の内側が左になる向きに並べる。空きを囲まないので、1つの角から出る辺は1本だけ
        let mut next: BTreeMap<[usize; 2], [usize; 2]> = BTreeMap::new();
        for &[i, j] in part {
            let corners = [[i, j + 1], [i, j], [i + 1, j], [i + 1, j + 1]];
            // neighbours の順(左、右、下、上)に合わせる
            let sides = [(0, 1), (2, 3), (1, 2), (3, 0)];
            for ((beside, _), (a, b)) in self.cells.neighbours([i, j]).into_iter().zip(sides) {
                if !beside.is_some_and(|c| part.contains(&c)) {
                    next.insert(corners[a], corners[b]);
                }
            }
        }
        let mut path = Vec::new();
        let mut at = next.first_key_value().map(|(start, _)| *start);
        while let Some(corner) = at {
            path.push(corner);
            at = next.remove(&corner).filter(|to| next.contains_key(to));
        }
        // まっすぐ続く途中の点を除く
        let turns = |k: &usize| {
            let n = path.len();
            let ([a, b], [c, d]) = (path[(k + n - 1) % n], path[(k + 1) % n]);
            a != c && b != d
        };
        let point = |k: usize| Point::new(self.cells.xs[path[k][0]], self.cells.ys[path[k][1]]);
        (0..path.len()).filter(turns).map(point).collect()
    }
}

/// 0 から `count` までの番号のうち、`is` が続く範囲。始まりと、終わりの次の番号
fn runs(count: usize, is: impl Fn(usize) -> bool) -> Vec<[usize; 2]> {
    let mut out: Vec<[usize; 2]> = Vec::new();
    for i in (0..count).filter(|i| is(*i)) {
        match out.last_mut() {
            Some([_, end]) if *end == i => *end = i + 1,
            _ => out.push([i, i + 1]),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn poly(p: &[(f64, f64)]) -> Vec<Point> {
        p.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn region<'a>(polygons: &[&'a [Point]]) -> Region<'a> {
        polygons.iter().copied().collect()
    }

    fn whole(polygons: &[&[Point]]) -> Area {
        Area::of([&region(polygons)], |[a]| a)
    }

    fn square(x: f64, y: f64, w: f64, h: f64) -> Vec<Point> {
        poly(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
    }

    #[test]
    fn area_and_perimeter_of_l_shape() {
        let l = poly(&[(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 3000.), (0., 3000.)]);
        assert!((area(&l).0 - 10.0).abs() < 1e-12);
        assert!((whole(&[&l]).perimeter().0 - 14_000.0).abs() < 1e-9);
    }

    #[test]
    fn region_must_not_stick_out_of_a_notch() {
        let l = poly(&[(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 4000.), (0., 4000.)]);
        let within = |inner: &[(f64, f64)]| region(&[&l]).contains(&region(&[&poly(inner)]));
        assert!(within(&[(0., 0.), (2000., 0.), (2000., 4000.), (0., 4000.)]));
        // 4つの角のうち3つは内側だが、切り欠きの部分がはみ出す
        assert!(!within(&[(0., 0.), (4000., 0.), (4000., 4000.), (0., 4000.)]));
        assert!(region(&[&l]).contains(&region(&[&l])));
    }

    #[test]
    fn adjoining_polygons_make_one_outline() {
        // 4 m × 3 m を、角の位置をずらして2つに分ける
        let parts = [square(0., 0., 1500., 3000.), square(1500., 0., 2500., 3000.)];
        let both = whole(&[&parts[0], &parts[1]]);
        assert_eq!((both.area().0, both.perimeter().0), (12.0, 14_000.0));
        assert_eq!(both.outlines(), [square(0., 0., 4000., 3000.)]);
        assert!(region(&[&parts[0], &parts[1]]).contains(&region(&[&square(1000., 0., 1000., 3000.)])));
        assert!(!region(&[&parts[0]]).overlaps(&region(&[&parts[1]])));
        assert!(region(&[&parts[0]]).overlaps(&region(&[&square(500., 500., 3000., 1000.)])));
        // 離れていれば、それぞれの周長を足す
        let apart = [square(0., 0., 1000., 1000.), square(2000., 0., 1000., 1000.)];
        let two = whole(&[&apart[0], &apart[1]]);
        assert_eq!((two.perimeter().0, two.outlines()), (8_000.0, apart.to_vec()));
    }

    #[test]
    fn a_polygon_is_cut_by_a_line() {
        // 下に開いたコの字。脚は幅 1 m が2本で、下の 1 m の側では2つに離れる
        let u = poly(&[
            (0., 0.),
            (1000., 0.),
            (1000., 2000.),
            (3000., 2000.),
            (3000., 0.),
            (4000., 0.),
            (4000., 3000.),
            (0., 3000.),
        ]);
        let half = |by_x, at, upper| area(&Half { by_x, at: Mm(at), upper }.clip(&u)).0;
        assert_eq!([half(false, 1000., false), half(false, 1000., true)], [2.0, 6.0]);
        assert_eq!([half(true, 500., false), half(true, 500., true)], [1.5, 6.5]);
        assert_eq!([half(true, -1., false), half(true, -1., true)], [0.0, 8.0]);
        // 斜めの辺
        let triangle = poly(&[(0., 0.), (4000., 0.), (0., 4000.)]);
        assert!(
            (area(&Half { by_x: true, at: Mm(1000.), upper: true }.clip(&triangle)).0 - 4.5).abs() < 1e-12
        );
    }

    /// 区切る位置が離れた座標から求めた値でも、切り口は線の位置と同じ値になる
    #[test]
    fn a_cut_is_exactly_on_the_line() {
        let wide = square(-7280., -7280., 14560., 14560.);
        for at in [1820., 910.1, 0.1] {
            let on_line = |by_x| {
                let cut = Half { by_x, at: Mm(at), upper: false }.clip(&wide);
                cut.iter().filter(|p| if by_x { p.x.0 == at } else { p.y.0 == at }).count()
            };
            assert_eq!([on_line(true), on_line(false)], [2, 2]);
        }
    }

    #[test]
    fn a_point_is_on_a_segment_within_round_off() {
        let (a, b) = (Point::new(0., 0.), Point::new(3000., 4000.));
        let eps = round_off([4000.]);
        let on = |x, y| on_segment(Point::new(x, y), a, b, eps);
        assert!(on(300.3, 400.4) && on(0., 0.) && on(3000., 4000.));
        // 割り切れない位置も、計算で求めた値なら線の上にある
        assert!(on(910. / 3., 910. / 3. * 4. / 3.));
        assert!(!on(300.3, 400.400001) && !on(-0.0003, -0.0004) && !on(3000.0003, 4000.0004));
        // 長さのない線分では、その点と同じ位置だけ
        let point = |x| on_segment(Point::new(x, 0.), a, a, eps);
        assert!(point(0.) && !point(0.000001));
    }

    #[test]
    fn a_part_of_a_region_is_traced() {
        // 4 m × 4 m から、右上の 2 m × 2 m を除いた L 形
        let (all, corner) = (square(0., 0., 4000., 4000.), square(2000., 2000., 3000., 3000.));
        let l = Area::of([&region(&[&all]), &region(&[&corner])], |[a, b]| a && !b);
        assert_eq!((l.area().0, l.perimeter().0), (12.0, 16_000.0));
        let expected = [(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 4000.), (0., 4000.)];
        assert_eq!(l.outlines(), [poly(&expected)]);
        assert!(Area::of([&region(&[&corner]), &region(&[&all])], |_| false).outlines().is_empty());
    }

    #[test]
    fn a_region_is_divided_into_few_rectangles() {
        let of = |x: f64, y: f64, w: f64, h: f64| {
            Trapezoid::from(Rectangle { low: Point::new(x, y), high: Point::new(x + w, y + h) })
        };
        // 分けて書いた床も、1つの長方形に戻る
        let parts = [square(0., 0., 1500., 3000.), square(1500., 0., 2500., 3000.)];
        assert_eq!(whole(&[&parts[0], &parts[1]]).pieces(), [of(0., 0., 4000., 3000.)]);
        // H 形。横の帯では5つになるので、縦の3つに分ける
        let bars = [
            square(0., 0., 1000., 3000.),
            square(1000., 1000., 1000., 1000.),
            square(2000., 0., 1000., 3000.),
        ];
        let bars = whole(&[&bars[0], &bars[1], &bars[2]]);
        assert_eq!(
            bars.pieces(),
            [of(0., 0., 1000., 3000.), of(2000., 0., 1000., 3000.), of(1000., 1000., 1000., 1000.)]
        );
        // 空きを囲む範囲。面積は変わらず、縁は外と内の4本ずつ
        let (all, middle) = (square(0., 0., 3000., 3000.), square(1000., 1000., 1000., 1000.));
        let ring = Area::of([&region(&[&all]), &region(&[&middle])], |[a, b]| a && !b);
        let parts = ring.pieces();
        assert_eq!((parts.len(), parts.iter().map(|r| r.area().0).sum::<f64>()), (4, 8.0));
        let edges = ring.boundary();
        let length = |[a, b]: &[Point; 2]| (b.x.0 - a.x.0) + (b.y.0 - a.y.0);
        assert_eq!((edges.len(), edges.iter().map(length).sum::<f64>()), (8, 16_000.0));
        let none = whole(&[]);
        assert!(none.pieces().is_empty() && none.boundary().is_empty());
    }

    #[test]
    fn a_ring_is_cut_into_simple_outlines() {
        let (all, middle) = (square(0., 0., 3000., 3000.), square(1000., 1000., 1000., 1000.));
        let ring = Area::of([&region(&[&all]), &region(&[&middle])], |[a, b]| a && !b);
        // 内側の辺も数える
        assert_eq!((ring.area().0, ring.perimeter().0), (8.0, 16_000.0));
        assert_eq!(ring.holes().outlines(), std::slice::from_ref(&middle));
        let parts = ring.outlines();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0], square(0., 0., 1000., 3000.));
        assert!((parts.iter().map(|p| area(p).0).sum::<f64>() - 8.0).abs() < 1e-12);
        // 角だけで接する空きを2つ囲む。どの部分も、角で自分に触れない
        let diagonal = square(2000., 2000., 1000., 1000.);
        let all = square(0., 0., 4000., 4000.);
        let pinched =
            Area::of([&region(&[&all]), &region(&[&middle, &diagonal])], |[a, b]| a && !b).outlines();
        assert!((pinched.iter().map(|p| area(p).0).sum::<f64>() - 14.0).abs() < 1e-12);
        for p in &pinched {
            assert!(p.iter().enumerate().all(|(i, a)| !p[..i].iter().any(|b| b.same(*a, 1e-9))));
        }
        // 外から奥まで続く切り欠きは、囲まれた空きではない
        let slit = square(1000., 1000., 3000., 1000.);
        let bent = Area::of([&region(&[&all]), &region(&[&slit])], |[a, b]| a && !b).outlines();
        assert_eq!((bent.len(), bent[0].len()), (1, 8));
    }

    fn total(parts: &[Trapezoid]) -> f64 {
        parts.iter().map(|t| t.area().0).sum()
    }

    /// 右上の角を斜めに落とした 5 m × 4 m。落とした三角形は 1 m × 2 m
    fn chamfered() -> Vec<Point> {
        poly(&[(0., 0.), (5000., 0.), (5000., 2000.), (4000., 4000.), (0., 4000.)])
    }

    #[test]
    fn a_slanted_edge_makes_a_trapezoid() {
        let c = chamfered();
        let all = whole(&[&c]);
        assert_eq!((all.area().0, all.outlines()), (19.0, vec![c.clone()]));
        assert!((all.perimeter().0 - (15_000.0 + 2000f64.hypot(1000.))).abs() < 1e-9);
        // 横の帯で、下の長方形と上の台形の2つ
        let parts = all.pieces();
        assert_eq!(parts.len(), 2);
        assert_eq!(
            parts[0].corners().to_vec(),
            poly(&[(0., 2000.), (5000., 2000.), (4000., 4000.), (0., 4000.)])
        );
        assert_eq!((parts[0].sides(), parts[0].height()), ([Mm(5000.), Mm(4000.)], Mm(2000.)));
        assert_eq!(
            parts[1].rectangle(),
            Some(Rectangle { low: Point::new(0., 0.), high: Point::new(5000., 2000.) })
        );
        // 台形の図心。長方形 4×2 と三角形 1×2÷2 を合わせて、x は (8×2 + 1×13/3) ÷ 9、y は 2 + (8×1 + 1×2/3) ÷ 9
        let center = parts[0].center();
        assert!((center.x.0 - (16. + 13. / 3.) / 9. * 1e3).abs() < 1e-9);
        assert!((center.y.0 - (2. + (8. + 2. / 3.) / 9.) * 1e3).abs() < 1e-9);
    }

    #[test]
    fn slanted_regions_are_combined() {
        let (c, all) = (chamfered(), square(0., 0., 5000., 4000.));
        // 斜めの線で分けて書いた床は、つなげると元の長方形に戻る
        let corner = poly(&[(4000., 4000.), (5000., 2000.), (5000., 4000.)]);
        let both = whole(&[&c, &corner]);
        assert_eq!((both.outlines(), both.pieces().len()), (vec![all.clone()], 1));
        assert!(!region(&[&c]).overlaps(&region(&[&corner])));
        assert!(region(&[&all]).contains(&region(&[&c])) && !region(&[&c]).contains(&region(&[&all])));
        let rest = Area::of([&region(&[&all]), &region(&[&c])], |[a, b]| a && !b);
        assert_eq!((rest.area().0, rest.pieces().len(), rest.outlines()), (1.0, 1, vec![corner.clone()]));
        // 斜めの縁の途中の点は、割り切れない位置でも角にならない
        let third =
            [Point::new(5000. - 1000. / 3., 2000. + 2000. / 3.), Point::new(3000., 2000. + 2000. / 3.)];
        let notch = vec![third[1], third[0], Point::new(4000., 4000.), Point::new(3000., 4000.)];
        let split = Area::of([&region(&[&c]), &region(&[&notch])], |[a, b]| a && !b);
        assert!((split.area().0 - (19.0 - area(&notch).0)).abs() < 1e-9);
        let joined = Area::of(
            [&split.outlines().iter().map(Vec::as_slice).collect(), &region(&[&notch])],
            |[a, b]| a || b,
        );
        assert_eq!(joined.outlines()[0].len(), 5);
    }

    #[test]
    fn a_slanted_hole_is_found() {
        // 4 m 角の中に、角で立てた正方形(対角 2 m)
        let (all, hole) = (
            square(0., 0., 4000., 4000.),
            poly(&[(1000., 2000.), (2000., 1000.), (3000., 2000.), (2000., 3000.)]),
        );
        let ring = Area::of([&region(&[&all]), &region(&[&hole])], |[a, b]| a && !b);
        assert_eq!(ring.area().0, 14.0);
        assert_eq!(ring.holes().outlines(), std::slice::from_ref(&hole));
        let parts = ring.outlines();
        assert!((parts.iter().map(|p| area(p).0).sum::<f64>() - 14.0).abs() < 1e-9);
        assert_eq!(parts.len(), 2);
        assert!((total(&ring.pieces()) - 14.0).abs() < 1e-9);
        // 左の端の1点に触れる空き
        let touching = poly(&[(0., 2000.), (1000., 1000.), (1000., 3000.)]);
        let ring = Area::of([&region(&[&all]), &region(&[&touching])], |[a, b]| a && !b);
        assert_eq!(ring.area().0, 15.0);
        assert!((ring.outlines().iter().map(|p| area(p).0).sum::<f64>() - 15.0).abs() < 1e-9);
        // 穴だけを残し、左の端の1点でくびれた範囲
        let bow = poly(&[(0., 2000.), (2000., 0.), (4000., 2000.), (2000., 4000.)]);
        let inner = poly(&[(0., 2000.), (2000., 1000.), (3000., 2000.), (2000., 3000.)]);
        let ring = Area::of([&region(&[&bow]), &region(&[&inner])], |[a, b]| a && !b);
        assert!((ring.outlines().iter().map(|p| area(p).0).sum::<f64>() - ring.area().0).abs() < 1e-9);
        assert_eq!(ring.area().0, 5.0);
    }

    #[test]
    fn slanted_segment_is_beside_a_region() {
        let c = chamfered();
        let beside = |a: (f64, f64), b: (f64, f64)| {
            region(&[&c]).is_beside(Point::new(a.0, a.1), Point::new(b.0, b.1), 1e-6)
        };
        assert!(beside((5000., 2000.), (4000., 4000.)) && beside((4500., 3000.), (4000., 4000.)));
        // 範囲の中を斜めに通るのはよい。外へ出るのはいけない
        assert!(beside((1000., 1000.), (2000., 3000.)));
        assert!(!beside((4500., 3000.), (3500., 5000.)) && !beside((4000., 1000.), (6000., 3000.)));
    }

    #[test]
    fn corners_of_a_rectangle_are_square() {
        let p = [(0.0, 0.0), (2000.0, 0.0), (2000.0, 1000.0), (0.0, 1000.0)].map(|(x, y)| Point::new(x, y));
        let region: Region = [p.as_slice()].into_iter().collect();
        let corners = Area::of([&region], |[inside]| inside).corners();
        assert!(corners.len() == 4 && corners.iter().all(|(_, angle)| (angle - 90.0).abs() < 1e-9));
    }
}

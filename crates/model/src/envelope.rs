//! 外皮。屋内と屋外を分ける外壁と屋根を、3次元の平らな面で表し、面で囲まれた所を屋内と判定する。
//!
//! 役割(外壁、屋根)は判定に使わない。斜めの壁のように、どちらとも言える面があるため。
//!
//! 判定の仕方: 面と床の辺、面どうしの交線の平面への投影で、平面を凸多角形の升に分ける。1つの升の中では、
//! 鉛直でない面の上下の順が変わらないので、面と面の間を1つの空間とみなせる。隣の升の空間とは、
//! 境に立つ鉛直な面が塞いでいなければつながる。外側からたどり着ける空間が屋外になる。

use crate::geometry::{edges, inside};
use crate::shape::{Vec3, cross, length, sub};
use crate::units::{Mm, SquareMeter};
use crate::{Building, End, Floor, Point, area};
use serde::{Serialize, Serializer};
use std::collections::VecDeque;

/// 端数の丸めで生じる、面と面のすき間とみなす大きさ mm。これより狭い所は通り抜けられない
pub const GAP: f64 = 10.0;

/// 同じ平面とみなす離れ mm。斜めの面の角を、整数の mm に丸めて書けるようにする
pub(crate) const FLAT: f64 = 1.0;

/// 外皮の面の役割。設計者の判断を表す
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceRole {
    Wall,
    Roof,
}

impl FaceRole {
    pub const ALL: [Self; 2] = [Self::Wall, Self::Roof];
    /// 入力に書く名前
    pub fn label(self) -> &'static str {
        match self {
            Self::Wall => "外壁",
            Self::Roof => "屋根",
        }
    }
}

impl Serialize for FaceRole {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

/// 外皮の面1枚
#[derive(Debug, Clone, Serialize)]
pub struct Face {
    pub id: String,
    pub role: FaceRole,
    /// 角の位置(閉じる点は書かない)
    pub outline: Vec<End>,
}

impl Face {
    pub fn corners(&self) -> Vec<Vec3> {
        self.outline.iter().map(|e| [e.at.x.0, e.at.y.0, e.height.z.0]).collect()
    }
    /// 面にならない外形なら、その理由
    pub(crate) fn mistake(&self) -> Option<String> {
        let corners = self.corners();
        let n = normal(&corners);
        let size = length(n);
        let far = |a: Vec3, b: Vec3| length(sub(a, b));
        let count = corners.len();
        let next = |i: usize| corners[(i + 1) % count];
        if count < 3 || (0..count).any(|i| far(corners[i], next(i)) < FLAT) {
            return Some("角は3つ以上、1 mm 以上離して、面を囲む順に書いてください(最初の角を最後にもう一度書く必要はありません)".into());
        }
        // 隣り合わない辺が交わるか触れていれば、囲む順が違うか、同じ所を2回通っている
        let crossing = (0..count).any(|i| {
            (i + 1..count).any(|j| {
                let next_to = j == i + 1 || (i == 0 && j == count - 1);
                !next_to && gap_between([corners[i], next(i)], [corners[j], next(j)]) < FLAT
            })
        });
        if crossing {
            return Some("外形の辺が交差しているか、触れています。角は面を囲む順に書いてください".into());
        }
        let mean: Vec3 = std::array::from_fn(|k| corners.iter().map(|c| c[k]).sum::<f64>() / count as f64);
        let away = |c: &Vec3| (0..3).map(|k| (c[k] - mean[k]) * n[k]).sum::<f64>().abs() / size;
        let worst = corners.iter().map(away).fold(0.0, f64::max);
        if worst > FLAT {
            return Some(format!(
                "角が1つの平面にありません(平面から最大 {worst:.1} mm 外れています)。ねじれた面は、平らな面に分けてください"
            ));
        }
        None
    }
    fn plan(&self) -> Vec<Point> {
        self.outline.iter().map(|e| e.at).collect()
    }
}

/// 多角形の面積ベクトル。向きは面に直交し、長さは面積の2倍
pub(crate) fn normal(corners: &[Vec3]) -> Vec3 {
    // 桁落ちを避けるため、最初の角を原点にする
    let from = |i: usize| sub(corners[i], corners[0]);
    (1..corners.len().saturating_sub(1)).fold([0.0; 3], |n, i| {
        let c = cross(from(i), from(i + 1));
        std::array::from_fn(|k| n[k] + c[k])
    })
}

/// 2本の線分の間の、いちばん近い距離
fn gap_between([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> f64 {
    let dot = |p: Vec3, q: Vec3| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let at = |p: Vec3, q: Vec3, t: f64| -> Vec3 { std::array::from_fn(|k| p[k] + q[k] * t) };
    let to_segment = |p: Vec3, from: Vec3, along: Vec3| {
        let t = (dot(sub(p, from), along) / dot(along, along)).clamp(0.0, 1.0);
        length(sub(p, at(from, along, t)))
    };
    let ends = [to_segment(a, c, v), to_segment(b, c, v), to_segment(c, a, u), to_segment(d, a, u)];
    let near = ends.into_iter().fold(f64::INFINITY, f64::min);
    // 途中どうしが交わる場合
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let det = uu * vv - uv * uv;
    let (s, t) = ((uv * vw - vv * uw) / det, (uu * vw - uv * uw) / det);
    let inside = |v: f64| (0.0..=1.0).contains(&v);
    if inside(s) && inside(t) { near.min(length(sub(at(a, u, s), at(c, v, t)))) } else { near }
}

/// 平面上の線。`n` は単位ベクトルで、n・p = d
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line {
    n: [f64; 2],
    d: f64,
}

impl Line {
    fn through(a: Point, b: Point) -> Option<Self> {
        let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
        let l = dx.hypot(dy);
        let n = [-dy / l, dx / l];
        (l > FLAT).then(|| Self { n, d: n[0] * a.x.0 + n[1] * a.y.0 })
    }
    fn distance(&self, [x, y]: [f64; 2]) -> f64 {
        self.n[0] * x + self.n[1] * y - self.d
    }
    fn along(&self, [x, y]: [f64; 2]) -> f64 {
        -self.n[1] * x + self.n[0] * y
    }
    fn point(&self, s: f64) -> [f64; 2] {
        [self.n[0] * self.d - self.n[1] * s, self.n[1] * self.d + self.n[0] * s]
    }
    /// 線が、`size` 離れた所まで `other` と重なるか
    fn is(&self, other: &Self, center: [f64; 2], size: f64) -> bool {
        let s = self.along(center);
        [s - size, s + size].iter().all(|s| other.distance(self.point(*s)).abs() < GAP)
    }
}

/// 鉛直でない面。床と小屋梁面のほか、層の高さを表す、塞がない水平面にも使う
struct Sheet {
    /// 平面への投影。None は平面全体
    plan: Option<Vec<Point>>,
    /// z = a x + b y + c
    z: [f64; 3],
    /// [`Building::floors`] の番号
    floor: Option<usize>,
    /// 空間を塞ぐか
    solid: bool,
}

impl Sheet {
    fn level(z: Mm) -> Self {
        Self { plan: None, z: [0.0, 0.0, z.0], floor: None, solid: false }
    }
    fn floor(index: usize, f: &Floor) -> Self {
        let z = [0.0, 0.0, f.height.z.0];
        Self { plan: Some(f.outline.clone()), z, floor: Some(index), solid: true }
    }
    fn at(&self, [x, y]: [f64; 2]) -> f64 {
        self.z[0] * x + self.z[1] * y + self.z[2]
    }
    /// 平面の点が、投影の中か、`margin` までの近くにあるか
    fn covers(&self, [x, y]: [f64; 2], margin: f64) -> bool {
        let near = |p: &Vec<Point>| edges(p).any(|(a, b)| distance([x, y], a, b) <= margin);
        self.plan.as_ref().is_none_or(|p| inside(x, y, p) || margin > 0.0 && near(p))
    }
    fn is_level(&self) -> bool {
        self.z[0] == 0.0 && self.z[1] == 0.0
    }
    /// 上下の順が入れ替わる線。平面で重なる所になければ None
    fn crossing(&self, other: &Self) -> Option<Line> {
        let [a, b, c] = std::array::from_fn(|i| self.z[i] - other.z[i]);
        let l = a.hypot(b);
        if l < 1e-9 {
            return None;
        }
        let line = Line { n: [a / l, b / l], d: -c / l };
        // どちらかの投影のすべてが線の片側にあれば、その範囲では入れ替わらない
        let crossed = |s: &Self| {
            s.plan.as_ref().is_none_or(|p| {
                let sides = p.iter().map(|p| line.distance([p.x.0, p.y.0]));
                let (low, high) = range(sides);
                low < -FLAT && FLAT < high
            })
        };
        (crossed(self) && crossed(other)).then_some(line)
    }
}

/// 平面の点から線分までの距離
fn distance([x, y]: [f64; 2], a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    let t = ((x - a.x.0) * dx + (y - a.y.0) * dy) / (dx * dx + dy * dy);
    let t = t.clamp(0.0, 1.0);
    (x - a.x.0 - dx * t).hypot(y - a.y.0 - dy * t)
}

/// 鉛直な面。線に沿う位置と高さで表す
struct Upright {
    line: usize,
    outline: Vec<Point>,
}

/// 平面の升。凸多角形で、`edges[i]` は角 i から次の角までの辺がある線
#[derive(Clone)]
struct Cell {
    corners: Vec<[f64; 2]>,
    edges: Vec<Option<usize>>,
}

impl Cell {
    fn center(&self) -> [f64; 2] {
        let n = self.corners.len() as f64;
        [0, 1].map(|k| self.corners.iter().map(|p| p[k]).sum::<f64>() / n)
    }
    fn outline(&self) -> Vec<Point> {
        self.corners.iter().map(|[x, y]| Point::new(*x, *y)).collect()
    }
    fn area(&self) -> f64 {
        area(&self.outline()).0
    }
    /// 幅がすき間より狭いか
    fn is_thin(&self) -> bool {
        let around: f64 = edges(&self.outline()).map(|(a, b)| (a.x.0 - b.x.0).hypot(a.y.0 - b.y.0)).sum();
        self.area() * 1e6 * 2.0 / around < GAP
    }
    /// 線の片側(`sign` の側)に残る部分
    fn half(&self, line: &Line, index: usize, sign: f64) -> Option<Self> {
        let side = |i: usize| {
            let d = line.distance(self.corners[i]) * sign;
            if d.abs() < 1e-6 { 0.0 } else { d }
        };
        let n = self.corners.len();
        let (mut corners, mut edges) = (Vec::new(), Vec::new());
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b) = (side(i), side(j));
            if a >= 0.0 {
                corners.push(self.corners[i]);
                // ここで外に出るなら、次の辺は切った線の上になる
                edges.push(if a == 0.0 && b < 0.0 { Some(index) } else { self.edges[i] });
            }
            if a * b < 0.0 {
                let t = a / (a - b);
                let [p, q] = [self.corners[i], self.corners[j]];
                corners.push([0, 1].map(|k| p[k] + (q[k] - p[k]) * t));
                edges.push(if a > 0.0 { Some(index) } else { self.edges[i] });
            }
        }
        (corners.len() >= 3 && (0..n).any(|i| side(i) > 0.0)).then_some(Self { corners, edges })
    }
}

/// 升の中の、上下の面の間の空間。面の番号の組で、None はどこまでも続く
struct Space {
    cell: usize,
    below: Option<usize>,
    above: Option<usize>,
}

/// 面の両側の空間から決まる、床や小屋梁面の使われ方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorUse {
    /// 階の床
    Floor,
    /// 上は外皮で囲まれているが、階の部屋とはつながっていない。小屋梁面
    UnderAttic,
    /// 上が屋外で、下が屋内。屋上か、屋根の書き忘れ
    Terrace,
    /// 上も下も屋外。バルコニー、ポーチの屋根など
    Outdoor,
}

impl FloorUse {
    pub fn label(self) -> &'static str {
        match self {
            Self::Floor => "床",
            Self::UnderAttic => "小屋裏の下",
            Self::Terrace => "屋上",
            Self::Outdoor => "屋外",
        }
    }
}

impl Serialize for FloorUse {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

/// 1枚の床(か小屋梁面)の判定
#[derive(Debug, Clone, Serialize)]
pub struct FloorSpace {
    pub id: String,
    /// 使われ方ごとの面積
    pub parts: Vec<(FloorUse, SquareMeter)>,
    /// 上下の面の重なりから決めた使われ方と違う部分の面積
    pub differs: SquareMeter,
    /// 屋根などが上にあるのに、上の空間が屋外とつながっているときの、横から入れる所の位置
    pub opening: Option<Vec3>,
}

/// 階の屋内の判定
#[derive(Debug, Clone, Serialize)]
pub struct StoreySpace {
    pub name: String,
    /// 床面積
    pub floor: SquareMeter,
    /// 吹抜けの面積
    pub void: SquareMeter,
    /// 上下の面の重なりから決めた吹抜けと違う部分の面積
    pub void_differs: SquareMeter,
    /// 上下に面があるのに屋外とつながっているときの、外から入れる所の位置
    pub leak: Option<Vec3>,
}

/// 外皮から決めた屋内と屋外
#[derive(Debug, Clone, Serialize)]
pub struct Enclosure {
    pub storeys: Vec<StoreySpace>,
    pub floors: Vec<FloorSpace>,
}

fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)))
}

/// 屋内か屋外かを調べる。外皮が書かれていなければ None
pub(crate) fn enclosure(b: &Building) -> Option<Enclosure> {
    if b.envelope.is_empty() {
        return None;
    }
    let model = Model::new(b);
    Some(model.judge(b))
}

struct Model {
    sheets: Vec<Sheet>,
    lines: Vec<Line>,
    uprights: Vec<Upright>,
    cells: Vec<Cell>,
    spaces: Vec<Space>,
    /// つながる空間と、その間の位置
    links: Vec<Vec<(usize, Vec3)>>,
}

impl Model {
    fn new(b: &Building) -> Self {
        let mut sheets: Vec<Sheet> = b.floors.iter().enumerate().map(|(i, f)| Sheet::floor(i, f)).collect();
        sheets.extend((0..b.layers.len()).map(|l| Sheet::level(b.layer_range(l)[0])));
        let plans = b.envelope.iter().map(Face::plan).chain(b.floors.iter().map(|f| f.outline.clone()));
        let points: Vec<Point> = plans.flatten().collect();
        let ((x0, x1), (y0, y1)) = (range(points.iter().map(|p| p.x.0)), range(points.iter().map(|p| p.y.0)));
        let center = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let size = (x1 - x0).hypot(y1 - y0);
        let mut lines: Vec<Line> = Vec::new();
        let mut add = |line: Line| {
            let found = lines.iter().position(|l| l.is(&line, center, size));
            found.unwrap_or_else(|| {
                lines.push(line);
                lines.len() - 1
            })
        };
        for (p, q) in b.floors.iter().flat_map(|f| edges(&f.outline)) {
            Line::through(p, q).map(&mut add);
        }
        let mut uprights = Vec::new();
        for face in &b.envelope {
            let (corners, plan) = (face.corners(), face.plan());
            if let Some(line) = upright(&plan) {
                let index = add(line);
                let on = |c: &Vec3| Point::new(line.along([c[0], c[1]]), c[2]);
                uprights.push((index, line, corners.iter().map(on).collect::<Vec<_>>()));
                continue;
            }
            for (p, q) in edges(&plan) {
                Line::through(p, q).map(&mut add);
            }
            let n = normal(&corners);
            let mean = |k: usize| corners.iter().map(|c| c[k]).sum::<f64>() / corners.len() as f64;
            let (a, c) = (-n[0] / n[2], -n[1] / n[2]);
            let z = [a, c, mean(2) - a * mean(0) - c * mean(1)];
            sheets.push(Sheet { plan: Some(plan), z, floor: None, solid: true });
        }
        for (i, s) in sheets.iter().enumerate() {
            for o in sheets[..i].iter().filter(|o| !(s.is_level() && o.is_level())) {
                s.crossing(o).map(&mut add);
            }
        }
        // 線をまとめたときに、線に沿う向きが変わることがある
        let uprights = uprights.into_iter().map(|(index, line, outline)| {
            let to = |p: Point| Point::new(lines[index].along(line.point(p.x.0)), p.y.0);
            Upright { line: index, outline: outline.into_iter().map(to).collect() }
        });
        let uprights = uprights.collect();
        let margin = 1_000.0;
        let (x0, x1, y0, y1) = (x0 - margin, x1 + margin, y0 - margin, y1 + margin);
        let whole = Cell { corners: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], edges: vec![None; 4] };
        let cells = lines.iter().enumerate().fold(vec![whole], |cells, (i, line)| {
            let split = |c: Cell| [1.0, -1.0].into_iter().filter_map(move |sign| c.half(line, i, sign));
            cells.into_iter().flat_map(split).collect()
        });
        let mut model = Self { sheets, lines, uprights, cells, spaces: Vec::new(), links: Vec::new() };
        model.stack(b);
        model.join();
        model
    }

    /// 升ごとに、面と面の間の空間を下から順に作る。塞がない面を挟む空間はつなぐ
    fn stack(&mut self, b: &Building) {
        // 上に階の部屋がある床に接する外皮は床の裏側、ほかの床(小屋梁面など)に接する外皮は屋根とみなす
        let covered: Vec<_> = (b.floors.iter())
            .map(|f| b.layer_of(f.height).map(|l| b.covered(l)).unwrap_or_default())
            .collect();
        for (cell, c) in self.cells.iter().enumerate() {
            let center = c.center();
            // 面と面の間の細いすき間では、両側の面が続いているとみなす
            let margin = if c.is_thin() { GAP } else { 0.0 };
            let here: Vec<usize> =
                (0..self.sheets.len()).filter(|&i| self.sheets[i].covers(center, margin)).collect();
            let floors: Vec<(usize, f64)> =
                here.iter().filter_map(|&i| Some((self.sheets[i].floor?, self.sheets[i].z[2]))).collect();
            // 高さと、同じ高さの中での順。塞がない面は、階の空間に床の下のすき間を入れないように、床の下にする
            let order = |i: usize| {
                let (s, z) = (&self.sheets[i], self.sheets[i].at(center));
                if !s.solid {
                    return (z, 0);
                }
                if s.floor.is_some() {
                    return (z, 2);
                }
                let touching = floors.iter().find(|(_, floor)| (floor - z).abs() <= GAP);
                touching.map_or((z, 2), |&(f, floor)| {
                    (floor, if covered[f].contains_point(center[0], center[1]) { 1 } else { 3 })
                })
            };
            let mut found: Vec<((f64, u8), usize)> = here.iter().map(|&i| (order(i), i)).collect();
            found.sort_by(|((a, i), _), ((b, j), _)| a.total_cmp(b).then(i.cmp(j)));
            let mut below = None;
            for above in found.into_iter().map(|(_, i)| Some(i)).chain([None]) {
                self.spaces.push(Space { cell, below, above });
                self.links.push(Vec::new());
                if let Some(i) = below.filter(|&i: &usize| !self.sheets[i].solid) {
                    let at = [center[0], center[1], self.sheets[i].at(center)];
                    let n = self.spaces.len();
                    self.links[n - 1].push((n - 2, at));
                    self.links[n - 2].push((n - 1, at));
                }
                below = above;
            }
        }
    }

    /// 隣り合う升の空間を、境の鉛直な面が塞いでいなければつなぐ
    fn join(&mut self) {
        let mut on_line: Vec<Vec<(usize, f64, f64)>> = vec![Vec::new(); self.lines.len()];
        for (i, c) in self.cells.iter().enumerate() {
            for (k, line) in c.edges.iter().enumerate() {
                let Some(line) = *line else { continue };
                let ends = [k, (k + 1) % c.corners.len()].map(|k| self.lines[line].along(c.corners[k]));
                on_line[line].push((i, ends[0].min(ends[1]), ends[0].max(ends[1])));
            }
        }
        let mut of_cell: Vec<Vec<usize>> = vec![Vec::new(); self.cells.len()];
        for (i, s) in self.spaces.iter().enumerate() {
            of_cell[s.cell].push(i);
        }
        let mut found = Vec::new();
        for (line, sides) in on_line.iter().enumerate() {
            let left = |i: usize| self.lines[line].distance(self.cells[i].center()) > 0.0;
            for &(a, a0, a1) in sides.iter().filter(|s| left(s.0)) {
                for &(c, c0, c1) in sides.iter().filter(|s| !left(s.0)) {
                    let (low, high) = (a0.max(c0), a1.min(c1));
                    if high > low {
                        self.openings(line, [low, high], [&of_cell[a], &of_cell[c]], &mut found);
                    }
                }
            }
        }
        for (a, b, at) in found {
            self.links[a].push((b, at));
            self.links[b].push((a, at));
        }
    }

    /// 境の線の `span` の間で、塞がれていない所のある空間の組
    fn openings(
        &self,
        line: usize,
        span: [f64; 2],
        sides: [&[usize]; 2],
        found: &mut Vec<(usize, usize, Vec3)>,
    ) {
        let [low, high] = span;
        let l = &self.lines[line];
        let walls: Vec<&Upright> = self.uprights.iter().filter(|w| w.line == line).collect();
        // 高さが線に沿って変わるもの。両端の (位置, 高さ) で表す
        let mut slopes: Vec<[(f64, f64); 2]> = Vec::new();
        let mut cuts = vec![low, high];
        for w in &walls {
            for (p, q) in edges(&w.outline) {
                cuts.extend([p.x.0, q.x.0]);
                slopes.push([(p.x.0, p.y.0), (q.x.0, q.y.0)]);
            }
        }
        let mut used: Vec<usize> = sides
            .iter()
            .copied()
            .flatten()
            .flat_map(|&i| [self.spaces[i].below, self.spaces[i].above])
            .flatten()
            .collect();
        used.sort_unstable();
        used.dedup();
        slopes.extend(used.iter().map(|&i| span.map(|s| (s, self.sheets[i].at(l.point(s))))));
        for (i, a) in slopes.iter().enumerate() {
            cuts.extend(slopes[..i].iter().filter_map(|b| meeting(a, b)));
        }
        cuts.retain(|s| (low..=high).contains(s));
        cuts.sort_by(f64::total_cmp);
        // 開いている所が、途中の区切りをまたいで続いている長さ
        let mut wide: Vec<((usize, usize), f64)> = Vec::new();
        for (from, to) in cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| b > a) {
            let s = (from + to) / 2.0;
            let at = l.point(s);
            let mut blocked: Vec<(f64, f64)> = walls.iter().flat_map(|w| w.heights(s)).collect();
            blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
            let bounds = |i: usize| {
                let Space { below, above, .. } = self.spaces[i];
                let z = |sheet: Option<usize>, none: f64| sheet.map_or(none, |i| self.sheets[i].at(at));
                (z(below, f64::NEG_INFINITY), z(above, f64::INFINITY))
            };
            for &a in sides[0] {
                for &b in sides[1] {
                    let k = wide.iter().position(|(pair, _)| *pair == (a, b));
                    let (p, q) = (bounds(a), bounds(b));
                    let Some(z) = open_height(p.0.max(q.0), p.1.min(q.1), &blocked) else {
                        if let Some(k) = k {
                            wide.swap_remove(k);
                        }
                        continue;
                    };
                    let before = k.map_or(0.0, |k| wide[k].1);
                    let now = before + to - from;
                    match k {
                        Some(k) => wide[k].1 = now,
                        None => wide.push(((a, b), now)),
                    }
                    if before <= GAP && now > GAP {
                        found.push((a, b, [at[0], at[1], z]));
                    }
                }
            }
        }
    }

    /// `starts` からたどり着ける空間。先にたどった空間と、その間の位置を持つ
    fn reach(
        &self,
        starts: impl Iterator<Item = usize>,
        allowed: impl Fn(usize) -> bool,
    ) -> Vec<Option<Option<(usize, Vec3)>>> {
        let mut reached = vec![None; self.spaces.len()];
        let mut open: VecDeque<usize> = starts.collect();
        for &i in &open {
            reached[i] = Some(None);
        }
        while let Some(i) = open.pop_front() {
            for &(next, at) in &self.links[i] {
                if reached[next].is_none() && allowed(next) {
                    reached[next] = Some(Some((i, at)));
                    open.push_back(next);
                }
            }
        }
        reached
    }

    fn judge(&self, b: &Building) -> Enclosure {
        // 上に面のない空間は、どれも空につながる
        let sky = (0..self.spaces.len()).filter(|&i| self.spaces[i].above.is_none());
        let outside = self.reach(sky, |_| true);
        let floor_of = |sheet: Option<usize>| sheet.and_then(|i| self.sheets[i].floor);
        let layers: Vec<Option<usize>> = b.floors.iter().map(|f| b.layer_of(f.height)).collect();
        let covered: Vec<_> = (0..b.layers.len()).map(|l| b.covered(l)).collect();
        let is_covered = |layer: usize, cell: usize| {
            let [x, y] = self.cells[cell].center();
            covered[layer].contains_point(x, y)
        };
        // 階の空間。上の層の面のすぐ下から、階の床の高さより上だけをたどる
        let rooms: Vec<Vec<bool>> = (b.storeys.iter())
            .map(|s| {
                let low = b.layer_range(s.lower_layer)[0].0;
                let within = |i: usize| {
                    let below = self.spaces[i].below;
                    let z = |sheet: usize| self.sheets[sheet].at(self.cells[self.spaces[i].cell].center());
                    outside[i].is_none() && below.is_some_and(|sheet| z(sheet) > low - GAP)
                };
                let over = |i: &usize| {
                    let layer = floor_of(self.spaces[*i].above).and_then(|f| layers[f]);
                    within(*i) && layer.is_some_and(|l| l != s.lower_layer && b.leads(s.lower_layer, l))
                };
                let reached = self.reach((0..self.spaces.len()).filter(over), within);
                reached.into_iter().map(|r| r.is_some()).collect()
            })
            .collect();
        let mut floors: Vec<FloorSpace> = (b.floors.iter())
            .map(|f| FloorSpace {
                id: f.id.clone(),
                parts: Vec::new(),
                differs: SquareMeter(0.0),
                opening: None,
            })
            .collect();
        let mut storeys: Vec<StoreySpace> = (b.storeys.iter())
            .map(|s| StoreySpace {
                name: s.name.clone(),
                floor: SquareMeter(0.0),
                void: SquareMeter(0.0),
                void_differs: SquareMeter(0.0),
                leak: None,
            })
            .collect();
        for (i, space) in self.spaces.iter().enumerate() {
            let Some(f) = floor_of(space.below) else { continue };
            let cell = &self.cells[space.cell];
            // 細いすき間に続いているとみなした床は、面積に数えない
            if !self.sheets[f].covers(cell.center(), 0.0) {
                continue;
            }
            let area = cell.area();
            // 面のすぐ下の空間は、1つ前にある
            let under = i - 1;
            let here = (0..b.storeys.len()).filter(|&s| Some(b.storeys[s].lower_layer) == layers[f]);
            let room = here.clone().find(|&s| rooms[s][i]);
            let is = match (room, outside[i].is_some(), outside[under].is_some()) {
                (Some(_), ..) => FloorUse::Floor,
                (None, false, _) => FloorUse::UnderAttic,
                (None, true, false) => FloorUse::Terrace,
                (None, true, true) => FloorUse::Outdoor,
            };
            if let Some(s) = room {
                storeys[s].floor.0 += area;
            }
            let part = &mut floors[f];
            match part.parts.iter_mut().find(|(u, _)| *u == is) {
                Some((_, sum)) => sum.0 += area,
                None => part.parts.push((is, SquareMeter(area))),
            }
            let floor = layers[f].is_some_and(|l| is_covered(l, space.cell));
            let expected = if floor { FloorUse::Floor } else { FloorUse::UnderAttic };
            // 面どうしの細いすき間は、入力の端数なので、違いとみなさない
            let thin = self.cells[space.cell].is_thin();
            if is != expected && !thin {
                part.differs.0 += area;
                if !floor && part.opening.is_none() {
                    part.opening = self.entrance(&outside, i, |cell| {
                        let [x, y] = self.cells[cell].center();
                        inside(x, y, &b.floors[f].outline)
                    });
                }
            }
            if floor && outside[i].is_some() && !thin {
                for s in here.filter(|&s| storeys[s].leak.is_none()).collect::<Vec<_>>() {
                    storeys[s].leak =
                        self.entrance(&outside, i, |cell| is_covered(b.storeys[s].lower_layer, cell));
                }
            }
        }
        let level = |layer: usize| b.floors.len() + layer;
        for (i, space) in self.spaces.iter().enumerate() {
            for (s, storey) in b.storeys.iter().enumerate() {
                if space.below != Some(level(storey.lower_layer)) {
                    continue;
                }
                let [x, y] = self.cells[space.cell].center();
                if b.layer_region(storey.lower_layer).contains_point(x, y) {
                    continue;
                }
                let area = self.cells[space.cell].area();
                // 張り出しの下のように、真下に下の階の屋内がない所は、面の重なりでは吹抜けとみなさない
                let lower = b.storeys.iter().find(|o| o.upper_layer == storey.lower_layer);
                let below = lower.is_some_and(|o| b.layer_region(o.lower_layer).contains_point(x, y));
                let void = rooms[s][i];
                if void {
                    storeys[s].void.0 += area;
                }
                if !self.cells[space.cell].is_thin()
                    && void != (below && is_covered(storey.lower_layer, space.cell))
                {
                    storeys[s].void_differs.0 += area;
                }
            }
        }
        Enclosure { storeys, floors }
    }

    /// 真上に、空間を塞ぐ面がないか
    fn is_open_above(&self, space: usize) -> bool {
        self.spaces[space].above.is_none_or(|s| !self.sheets[s].solid && self.is_open_above(space + 1))
    }

    /// 屋外から空間 `to` までの道で、`indoor` の升の、真上に面のある所へ最後に入る所。`to` の真上に面がなければ None
    fn entrance(
        &self,
        outside: &[Option<Option<(usize, Vec3)>>],
        to: usize,
        indoor: impl Fn(usize) -> bool,
    ) -> Option<Vec3> {
        if self.is_open_above(to) {
            return None;
        }
        let mut at = to;
        while let Some(Some((from, place))) = outside[at] {
            if !indoor(self.spaces[from].cell) || self.is_open_above(from) {
                return Some(place);
            }
            at = from;
        }
        None
    }
}

/// 投影が1本の線になれば、鉛直な面のある線
pub(crate) fn upright(plan: &[Point]) -> Option<Line> {
    let far = |a: Point, b: Point| (a.x.0 - b.x.0).hypot(a.y.0 - b.y.0);
    // いちばん離れた2つの角を結ぶ
    let pairs = plan.iter().enumerate().flat_map(|(i, a)| plan[..i].iter().map(move |b| (*a, *b)));
    let (a, b) = pairs.max_by(|p, q| far(p.0, p.1).total_cmp(&far(q.0, q.1)))?;
    let line = Line::through(a, b)?;
    plan.iter().all(|p| line.distance([p.x.0, p.y.0]).abs() < FLAT).then_some(line)
}

impl Upright {
    /// 線に沿う位置 `s` で、面が占める高さの範囲
    fn heights(&self, s: f64) -> Vec<(f64, f64)> {
        let crossing = edges(&self.outline).filter(|(a, b)| (a.x.0 > s) != (b.x.0 > s));
        let mut z: Vec<f64> =
            crossing.map(|(a, b)| a.y.0 + (s - a.x.0) / (b.x.0 - a.x.0) * (b.y.0 - a.y.0)).collect();
        z.sort_by(f64::total_cmp);
        z.chunks_exact(2).map(|c| (c[0], c[1])).collect()
    }
}

/// 高さの線どうしが交わる位置
fn meeting(a: &[(f64, f64); 2], b: &[(f64, f64); 2]) -> Option<f64> {
    let slope = |l: &[(f64, f64); 2]| (l[1].1 - l[0].1) / (l[1].0 - l[0].0);
    let (p, q) = (slope(a), slope(b));
    let s = (b[0].1 - q * b[0].0 - a[0].1 + p * a[0].0) / (p - q);
    s.is_finite().then_some(s)
}

/// 下から順に並べた塞がれた範囲を除いて、`low` から `high` までに残る、すき間より広い所の高さ
fn open_height(low: f64, high: f64, blocked: &[(f64, f64)]) -> Option<f64> {
    let mut at = low;
    for &(from, to) in blocked.iter().chain([&(high, high)]) {
        let end = from.min(high);
        if end - at > GAP {
            return Some(match (at.is_finite(), end.is_finite()) {
                (true, true) => (at + end) / 2.0,
                (true, false) => at,
                (false, true) => end,
                (false, false) => 0.0,
            });
        }
        at = at.max(to);
    }
    None
}

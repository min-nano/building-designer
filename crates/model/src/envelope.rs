//! 外皮。屋内と屋外を分ける外壁と屋根を、3次元の平らな面で表し、面で囲まれた所を屋内と判定する。
//!
//! 外壁か屋根かは判定に使わない。斜めの壁のように、どちらとも言える面があるため。
//! 間仕切壁と内壁も同じ形で書くが、外皮ではないので、判定には入れない。判定のあとで、面積を階に分ける。
//!
//! 面には表と裏がある。角を左回りに見る側が表で、外壁と屋根では屋外、内壁では部屋を向く。
//! 屋内かどうかは向きによらずに決め、そのあとで、向きが合っているかを確かめる。
//!
//! 判定の仕方: 面と床の辺、面どうしの交線の平面への投影で、平面を凸多角形の升に分ける。1つの升の中では、
//! 鉛直でない面の上下の順が変わらないので、面と面の間を1つの空間とみなせる。隣の升の空間とは、
//! 境に立つ鉛直な面が塞いでいなければつながる。外側からたどり着ける空間が屋外になる。

use crate::geometry::{edges, inside};
use crate::shape::{Vec3, cross, length, sub};
use crate::units::{Mm, SquareMeter};
use crate::{
    Area, Bearing, Building, End, Floor, FloorRole, Member, Point, Region, STRAIGHT, SurfaceLoads, Trapezoid,
    area,
};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::f64::consts::SQRT_2;

/// 角から平面、平面から交線、交線から交点と、求めた位置からさらに位置を求める間に端数が増える分の倍率
const STEPS: f64 = 16.0;

/// 計算機の端数とみなす大きさ。寸法の許容差は設けず、書いた値のとおりに、閉じているかを決める
#[derive(Debug, Clone, Copy)]
struct Near {
    /// 同じ位置とみなす離れ mm。これより狭いすき間は通り抜けられない
    gap: f64,
    /// 平行とみなす、向きの差(単位ベクトルの成分)か勾配の差
    turn: f64,
    /// 面と床の全体の大きさ mm
    size: f64,
    /// 外形の幅がこれ以下なら、幅から求める位置の端数が幅そのものより大きくなり、面の形が決まらない mm
    shape: f64,
}

impl Near {
    /// `eps` は座標1つの端数([`round_off`])。面を含む平面や線は角から決めるので、短い辺や細い面を全体の大きさまで延ばした所では、
    /// 端数が長さの比だけ大きくなる。`outlines` のいちばん狭い所と全体の大きさから、その比を決める
    fn new<'a>(eps: f64, outlines: impl Iterator<Item = &'a [Vec3]> + Clone) -> Self {
        let side = |k: usize| {
            let (low, high) = range(outlines.clone().flatten().map(|p| p[k]));
            high - low
        };
        let size = length([side(0), side(1), side(2)]);
        let (narrowest, _) = range(outlines.map(|o| Narrow::new(o).least()));
        let shape = (STEPS * eps * size).sqrt();
        let turn = STEPS * eps / narrowest.max(shape);
        Self { gap: eps.max(turn * size), turn, size, shape }
    }
    fn of(b: &Building) -> Self {
        let outlines: Vec<Vec<Vec3>> =
            (b.surfaces.iter().map(Face::corners)).chain(b.floors.iter().map(floor_corners)).collect();
        Self::new(b.eps, outlines.iter().map(Vec::as_slice))
    }
}

impl Building {
    /// 面と床の角から決めた平面や線の位置に含まれる、計算機の端数 mm。これより近い位置は同じとみなす
    pub fn gap(&self) -> f64 {
        Near::of(self).gap
    }
    /// 端数だけの幅で、建物の端から端まで続くすき間の面積。これより狭い所は、ないものとみなす
    pub fn sliver(&self) -> SquareMeter {
        let near = Near::of(self);
        SquareMeter(near.gap * near.size / 1e6)
    }
}

/// 書き誤りかもしれないとみなす離れ mm。二重に書いた面、短い辺、近すぎる通り芯、間仕切壁の書き忘れを知らせるときに使う。
/// 知らせるだけなので広くとる。囲まれているかの判定と、計算を止めるかどうかには使わない
pub const SLIP: f64 = 10.0;

/// 面の役割。設計者の判断を表す
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceRole {
    Wall,
    Roof,
    /// 壁や天井の、部屋に向いた片面。外皮ではない
    Inner,
    /// 屋内を分ける壁を、両面をまとめて1枚で書いたもの。外皮ではない
    Partition,
}

impl FaceRole {
    pub const ALL: [Self; 4] = [Self::Wall, Self::Roof, Self::Inner, Self::Partition];
    /// 入力に書く名前
    pub fn label(self) -> &'static str {
        match self {
            Self::Wall => "外壁",
            Self::Roof => "屋根",
            Self::Inner => "内壁",
            Self::Partition => "間仕切壁",
        }
    }
    /// 屋内と屋外を分ける面か
    pub fn is_envelope(self) -> bool {
        matches!(self, Self::Wall | Self::Roof)
    }
    /// 表と裏の区別があるか。間仕切壁は1枚で両面を表す
    pub fn has_sides(self) -> bool {
        self != Self::Partition
    }
}

impl Serialize for FaceRole {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

/// 外壁、屋根、内壁、間仕切壁の面1枚
#[derive(Debug, Clone, Serialize)]
pub struct Face {
    pub id: String,
    pub role: FaceRole,
    /// 角の位置(閉じる点は書かない)。表から見て左回り
    pub outline: Vec<End>,
    /// 角を書いた面から、表の仕上げ面までの距離。表と裏のない間仕切壁では None
    pub thickness: Option<Mm>,
    pub loads: SurfaceLoads,
}

impl Face {
    pub fn corners(&self) -> Vec<Vec3> {
        self.outline.iter().map(|e| [e.at.x.0, e.at.y.0, e.height.z.0]).collect()
    }
    /// 面にならない外形か、役割に合わない向きなら、その理由
    ///
    /// `eps` は座標1つの端数
    pub(crate) fn mistake(&self, eps: f64) -> Option<String> {
        let corners = self.corners();
        let n = normal(&corners);
        let size = length(n);
        let count = corners.len();
        let near = Near::new(eps, std::iter::once(corners.as_slice()));
        let narrow = Narrow::new(&corners);
        if count < 3 || narrow.edge <= near.shape {
            return Some("角は3つ以上、離れた位置に、面を囲む順に書いてください(最初の角を最後にもう一度書く必要はありません)".into());
        }
        if narrow.fold <= near.shape {
            return Some(
                "外形の辺が折り返して重なっているので、面になりません。角の位置とずれを確かめてください"
                    .into(),
            );
        }
        if narrow.across <= near.shape {
            return Some("外形の辺が交差しているか、触れています。角は面を囲む順に書いてください".into());
        }
        let mean: Vec3 = std::array::from_fn(|k| corners.iter().map(|c| c[k]).sum::<f64>() / count as f64);
        let away = |c: &Vec3| (0..3).map(|k| (c[k] - mean[k]) * n[k]).sum::<f64>().abs() / size;
        let worst = corners.iter().map(away).fold(0.0, f64::max);
        if worst > near.gap {
            return Some(format!(
                "角が1つの平面にありません(平面から最大 {} mm 外れています)。割り切れない寸法は \"1820/3\" のように式で書き、ねじれた面は平らな面に分けてください",
                shown(worst)
            ));
        }
        if self.role == FaceRole::Partition && upright(&self.plan(), near.gap).is_none() {
            return Some("間仕切壁は、鉛直な面で書いてください。傾いた間仕切壁には対応していません".into());
        }
        None
    }
    fn plan(&self) -> Vec<Point> {
        self.outline.iter().map(|e| e.at).collect()
    }
}

/// 外形の狭い所の寸法 mm
struct Narrow {
    /// いちばん短い辺
    edge: f64,
    /// 隣り合う辺の、端からもう一方の辺までの離れ。0 なら、折り返して重なっている
    fold: f64,
    /// 隣り合わない辺の間の離れ。0 なら、囲む順が違うか、同じ所を2回通っている
    across: f64,
}

impl Narrow {
    fn new(corners: &[Vec3]) -> Self {
        let count = corners.len();
        let at = |i: usize| corners[i % count];
        let least = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::INFINITY, f64::min);
        let apart = |i: usize| {
            let others = (i + 2..count).filter(move |j| (j + 1) % count != i);
            others.map(move |j| gap_between([at(i), at(i + 1)], [at(j), at(j + 1)]))
        };
        let fold = |i: usize| {
            let (a, b, c) = (at(i), at(i + 1), at(i + 2));
            gap_between([a, b], [c, c]).min(gap_between([b, c], [a, a]))
        };
        Self {
            edge: least(&mut (0..count).map(|i| length(sub(at(i + 1), at(i))))),
            fold: least(&mut (0..count).map(fold)),
            across: least(&mut (0..count).flat_map(apart)),
        }
    }
    fn least(&self) -> f64 {
        self.edge.min(self.fold).min(self.across)
    }
}

/// 書き誤りかもしれない、辺が短いか辺どうしが近い面の id と、その寸法 mm
pub fn narrow_faces(b: &Building) -> Vec<(&str, f64)> {
    let faces = b.surfaces.iter().map(|f| (f.id.as_str(), f.corners()));
    let all = faces.chain(b.floors.iter().map(|f| (f.id.as_str(), floor_corners(f))));
    all.map(|(id, corners)| (id, Narrow::new(&corners).least())).filter(|(_, w)| *w < SLIP).collect()
}

fn floor_corners(f: &Floor) -> Vec<Vec3> {
    f.outline.iter().map(|p| [p.x.0, p.y.0, f.height.z.0]).collect()
}

/// ずれの大きさを、0 にならない桁で書く
pub fn shown(mm: f64) -> String {
    match mm {
        0.1.. => format!("{mm:.1}"),
        0.0001.. => format!("{mm:.4}"),
        _ => format!("{mm:.0e}"),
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
        // 長さのない線分は点とみなす
        let t = (dot(sub(p, from), along) / dot(along, along).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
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
    fn through(a: Point, b: Point, gap: f64) -> Option<Self> {
        let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
        let l = dx.hypot(dy);
        let n = [-dy / l, dx / l];
        (l > gap).then(|| Self { n, d: n[0] * a.x.0 + n[1] * a.y.0 })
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
    /// 向きが、直角より平行に近いか
    fn is_along(&self, other: &Self) -> bool {
        (self.n[0] * other.n[0] + self.n[1] * other.n[1]).abs() > std::f64::consts::FRAC_1_SQRT_2
    }
    /// `other` と交わる所の、この線に沿う位置。平行なら None
    fn meets(&self, other: &Self, near: Near) -> Option<f64> {
        let turn = self.n[0] * other.n[1] - self.n[1] * other.n[0];
        (turn.abs() > near.turn).then(|| -other.distance(self.point(0.0)) / turn)
    }
    /// 線が、`size` 離れた所まで `other` と重なるか
    fn is(&self, other: &Self, center: [f64; 2], size: f64, gap: f64) -> bool {
        let s = self.along(center);
        [s - size, s + size].iter().all(|s| other.distance(self.point(*s)).abs() <= gap)
    }
}

/// 鉛直でない面。床と小屋梁面のほか、層の高さを表す、塞がない水平面にも使う
struct Sheet {
    /// [`Building::surfaces`] の番号
    face: Option<usize>,
    /// 平面への投影。None は平面全体
    plan: Option<Vec<Point>>,
    /// z = a x + b y + c
    z: [f64; 3],
    /// [`Building::floors`] の番号
    floor: Option<usize>,
    /// 空間を塞ぐか
    solid: bool,
    /// 表が上を向くか。同じ所にある面の、上下の順を決める
    is_up: bool,
}

impl Sheet {
    fn level(z: Mm) -> Self {
        Self { face: None, plan: None, z: [0.0, 0.0, z.0], floor: None, solid: false, is_up: true }
    }
    fn floor(index: usize, f: &Floor) -> Self {
        let z = [0.0, 0.0, f.height.z.0];
        Self { face: None, plan: Some(f.outline.clone()), z, floor: Some(index), solid: true, is_up: true }
    }
    fn at(&self, [x, y]: [f64; 2]) -> f64 {
        self.z[0] * x + self.z[1] * y + self.z[2]
    }
    /// 平面の点が、投影の中にあるか
    /// 面に直角な向きに測った、もう1枚との離れ mm。平行でなければ、鉛直に測る
    fn apart(&self, other: &Self, at: [f64; 2], near: Near) -> f64 {
        let up = |s: &Self| [-s.z[0], -s.z[1], 1.0];
        let (n, m) = (up(self), up(other));
        let turn = length(cross(n, m)) / (length(n) * length(m));
        (self.at(at) - other.at(at)).abs() / if turn <= near.turn { length(n) } else { 1.0 }
    }
    fn covers(&self, [x, y]: [f64; 2]) -> bool {
        self.plan.as_ref().is_none_or(|p| inside(x, y, p))
    }
    fn is_level(&self) -> bool {
        self.z[0] == 0.0 && self.z[1] == 0.0
    }
    /// 上下の順が入れ替わる線。平面で重なる所になければ None
    fn crossing(&self, other: &Self, near: Near) -> Option<Line> {
        let [a, b, c] = std::array::from_fn(|i| self.z[i] - other.z[i]);
        let l = a.hypot(b);
        if l <= near.turn {
            return None;
        }
        let line = Line { n: [a / l, b / l], d: -c / l };
        // どちらかの投影のすべてが線の片側にあれば、その範囲では入れ替わらない
        let crossed = |s: &Self| {
            s.plan.as_ref().is_none_or(|p| {
                let sides = p.iter().map(|p| line.distance([p.x.0, p.y.0]));
                let (low, high) = range(sides);
                low < -near.gap && near.gap < high
            })
        };
        (crossed(self) && crossed(other)).then_some(line)
    }
}

/// 鉛直な面。線に沿う位置と高さで表す
struct Upright {
    /// [`Building::surfaces`] の番号
    face: usize,
    /// [`Model::wall_lines`] の番号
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
    /// 点が、升の中か、すき間の幅までの近くにあるか
    fn is_near(&self, [x, y]: [f64; 2], gap: f64) -> bool {
        let n = self.corners.len();
        (0..n).all(|i| {
            // 角は左回りに並ぶので、辺の左が内側
            let ([ax, ay], [bx, by]) = (self.corners[i], self.corners[(i + 1) % n]);
            let (dx, dy) = (bx - ax, by - ay);
            dx * (y - ay) - dy * (x - ax) >= -gap * dx.hypot(dy)
        })
    }
    /// 細長い升の幅 mm
    fn width(&self) -> f64 {
        let around: f64 = edges(&self.outline()).map(|(a, b)| (a.x.0 - b.x.0).hypot(a.y.0 - b.y.0)).sum();
        self.area() * 1e6 * 2.0 / around
    }
    /// 重ねて書いた面とみなす離れ mm。細い升では、角度を付けて接する面どうしも近いので、同じ位置にある面だけにする
    fn limit(&self, gap: f64) -> f64 {
        if self.width() < SLIP { gap } else { SLIP }
    }
    /// 線の片側(`sign` の側)に残る部分
    fn half(&self, line: &Line, index: usize, sign: f64, gap: f64) -> Option<Self> {
        let side = |i: usize| {
            let d = line.distance(self.corners[i]) * sign;
            if d.abs() <= gap { 0.0 } else { d }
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
    /// 上が屋外で、下が屋内。屋上か、屋根や外壁の書き忘れ。軒天との間のふところは、屋内とみなさない
    Terrace,
    /// 上も下も屋外。バルコニー、ポーチの屋根など
    Outdoor,
}

impl FloorUse {
    pub fn label(self) -> &'static str {
        match self {
            Self::Floor => "床",
            Self::UnderAttic => "小屋裏の下",
            Self::Terrace => "屋外(下は屋内)",
            Self::Outdoor => "屋外(下も屋外)",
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
    /// 上が屋内か、面が屋外床なのに、真下が屋外の面積。軒天(下向きの外壁)か、下の階の床の書き忘れ。
    /// 真下の床の上も屋外のときは、外壁の書き忘れとして、その床で数えるので入れない
    pub open_below: SquareMeter,
    /// 屋根などが上にあるのに、上の空間が屋外とつながっているときの、入れる所の位置
    pub opening: Option<Vec3>,
}

impl FloorSpace {
    pub fn area(&self, of: FloorUse) -> SquareMeter {
        sum(&self.parts, of)
    }
}

fn sum(parts: &[(FloorUse, SquareMeter)], of: FloorUse) -> SquareMeter {
    SquareMeter(parts.iter().filter(|(u, _)| *u == of).map(|(_, a)| a.0).sum())
}

fn add(parts: &mut Vec<(FloorUse, SquareMeter)>, to: FloorUse, area: f64) {
    match parts.iter_mut().find(|(u, _)| *u == to) {
        Some((_, sum)) => sum.0 += area,
        None => parts.push((to, SquareMeter(area))),
    }
}

/// 外壁、屋根、間仕切壁の面1枚の面積を、重さが入る階に分けたもの。[`Building::storeys`] の順
#[derive(Debug, Clone, Default, Serialize)]
pub struct FaceSpace {
    /// 階の部屋を囲む外壁か、部屋の中の間仕切壁。重さは、階の上下の層に半分ずつ入る
    pub rooms: Vec<SquareMeter>,
    /// 屋根、妻壁、小屋裏の間仕切壁など。重さは、階の上の層に全部入る
    pub tops: Vec<SquareMeter>,
    /// 表と裏が、屋内と屋外で逆になっている面積
    pub reversed: SquareMeter,
    /// 鉛直でない外皮の面では、表も裏も屋外に出ている面積。軒天の書き忘れ。鉛直でない内壁では、表が屋外の面積
    pub bare: SquareMeter,
}

/// 階の部屋とつながるのに、床も吹抜けも書かれていない所
#[derive(Debug, Clone, Serialize)]
pub struct Blank {
    pub area: SquareMeter,
    /// 階の床の高さから、真上の屋根か上の層までの高さの、いちばん低い所といちばん高い所
    pub heights: [Mm; 2],
    /// 範囲を覆う多角形
    #[serde(skip)]
    pub outline: Vec<Vec<Point>>,
}

/// 階の屋内の判定と、重さを求めるための外皮の面積
#[derive(Debug, Clone, Default, Serialize)]
pub struct StoreySpace {
    pub name: String,
    /// 床面積。床面積に入れる屋外床を含む
    pub floor: SquareMeter,
    /// `floor` のうち、屋外床の面積
    pub outdoor: SquareMeter,
    /// 床面積に入れる屋外床の、[`Building::floors`] での番号
    #[serde(skip)]
    pub outdoor_floors: Vec<usize>,
    /// 階の床の層にあって、床面積に入れない屋外床の番号と、柱にも屋内の範囲にも当たらない角の1つ。上に屋根も上の階もない所があるなら None
    #[serde(skip)]
    pub open_floors: Vec<(usize, Option<Point>)>,
    /// 役割を吹抜けと書いた面の面積。屋外の分も入る
    pub void: SquareMeter,
    /// `void` のうち、上に屋根も上の階もない面積
    pub open_void: SquareMeter,
    /// 階の部屋とつながるのに、床も吹抜けも書かれていない所。つながる所ごと
    pub blanks: Vec<Blank>,
    /// 階の床の高さでの屋内の範囲(床と吹抜け。`blanks` は除く)を覆う多角形
    #[serde(skip)]
    pub indoor: Vec<Vec<Point>>,
    /// `indoor` のうち床のある範囲と、床面積に入れる屋外床を分けた長方形・台形・三角形
    #[serde(skip)]
    pub floor_parts: Vec<Trapezoid>,
    /// 階の部屋を囲む外壁の面積
    pub wall: SquareMeter,
    /// 階の上の層より高い所や、小屋裏を囲む外壁(妻壁など)の面積。上の階の下にある下屋の分は、下の階に入る
    pub gable: SquareMeter,
    /// 階の部屋か、その上の小屋裏を覆う屋根の面積。軒とけらばの出を含む
    pub roof: SquareMeter,
    /// 階の部屋の中にある間仕切壁の面積
    pub partition: SquareMeter,
    /// 小屋裏など、階の上の層より高い所にある間仕切壁の面積
    pub attic_partition: SquareMeter,
    /// 階の部屋の中に間仕切壁があるか。ほかの階の壁の縁が数 mm はみ出す分は数えない
    pub has_partition: bool,
    /// 上下に面があるのに屋内がないときの、外から入れる所の位置
    pub leak: Option<Vec3>,
}

/// 面の、ほかの階か小屋裏へわずかに突き出した部分
#[derive(Debug, Clone)]
pub struct Stray {
    /// 面の id
    pub face: String,
    /// 突き出した先の階。[`Building::storeys`] の番号
    pub storey: usize,
    /// 突き出した先が、その階の上の小屋裏か
    pub attic: bool,
    /// 突き出した長さ mm
    pub by: f64,
}

/// 物置などに使う小屋裏の床1枚が、どの階に属するか
#[derive(Debug, Clone, Default)]
pub struct LoftSpace {
    /// 1階からの階ごとの、属する面積。[`Building::storeys`] の順
    pub storeys: Vec<SquareMeter>,
    /// 階の部屋の床と同じ高さにある面積。小屋裏でなく、階の床
    pub on_floor: SquareMeter,
    /// 屋外や、屋根と軒天の間などの、屋内でない所にある面積
    pub outside: SquareMeter,
}

/// 外皮から決めた屋内と屋外
#[derive(Debug, Clone, Serialize)]
pub struct Enclosure {
    /// 階ごと。[`Building::storeys`] の順
    pub storeys: Vec<StoreySpace>,
    /// 面ごと。[`Building::floors`] の順
    pub floors: Vec<FloorSpace>,
    /// 面ごと。[`Building::surfaces`] の順
    #[serde(skip)]
    pub faces: Vec<FaceSpace>,
    /// 面ごと。[`Building::lofts`] の順
    #[serde(skip)]
    pub lofts: Vec<LoftSpace>,
    /// 同じ所に重ねて書かれた面の id の組。二重に書いた誤りかもしれないので、警告する
    pub overlaps: Vec<[String; 2]>,
    /// 間仕切壁と内壁のうち、屋内にない部分のあるものの id と、その面積
    pub partitions_outside: Vec<(String, SquareMeter)>,
    /// 間仕切壁と内壁のうち、ほかの階か小屋裏へ、[`SLIP`] 未満だけ突き出しているもの。書き誤りかもしれないので、警告する
    #[serde(skip)]
    pub strays: Vec<Stray>,
    /// 表と裏が逆の面の id
    pub reversed: Vec<String>,
    /// 屋根や軒天のうち、裏が屋外に出ている部分のあるものの id と、その面積
    pub bare: Vec<(String, SquareMeter)>,
}

/// 空間に接する外皮の重さが、どの階に入るか
#[derive(Debug, Clone, Copy)]
struct Owner {
    storey: usize,
    /// 部屋でなく、その上の小屋裏か。上の層より高い所
    attic: bool,
}

fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)))
}

/// 屋内か屋外かを調べる。外皮が書かれていなければ None
pub(crate) fn enclosure(b: &Building) -> Option<Enclosure> {
    if !b.surfaces.iter().any(|f| f.role.is_envelope()) {
        return None;
    }
    let model = Model::new(b);
    Some(model.judge(b))
}

struct Model {
    near: Near,
    sheets: Vec<Sheet>,
    /// 升を切った線
    lines: Vec<Line>,
    /// `lines` に、間仕切壁だけがある線を続けたもの
    wall_lines: Vec<Line>,
    /// 鉛直な外皮の面
    uprights: Vec<Upright>,
    partitions: Vec<Upright>,
    cells: Vec<Cell>,
    /// 升の順、下から順
    spaces: Vec<Space>,
    /// 升にある空間の番号
    of_cell: Vec<std::ops::Range<usize>>,
    /// つながる空間と、その間の位置
    links: Vec<Vec<(usize, Vec3)>>,
}

impl Model {
    fn new(b: &Building) -> Self {
        let near = Near::of(b);
        let gap = near.gap;
        let mut sheets: Vec<Sheet> = b.floors.iter().enumerate().map(|(i, f)| Sheet::floor(i, f)).collect();
        sheets.extend((0..b.layers.len()).map(|l| Sheet::level(b.layer_range(l)[0])));
        // 段差のある層では、いちばん高い所でも、部屋とその上の小屋裏を分ける
        let stepped = (0..b.layers.len()).filter(|&l| b.is_stepped(l));
        sheets.extend(stepped.map(|l| Sheet::level(b.layer_range(l)[1])));
        // 傾いた内壁(勾配天井など)は、面積を空間ごとに分けるために、塞がない面として入れる
        let slanted = |f: &Face| f.role == FaceRole::Inner && upright(&f.plan(), gap).is_none();
        let sheeted = || b.surfaces.iter().enumerate().filter(|(_, f)| f.role.is_envelope() || slanted(f));
        let plans = sheeted().map(|(_, f)| f.plan()).chain(
            b.floors
                .iter()
                .chain(&b.voids)
                .chain(b.lofts.iter().map(|l| &l.floor))
                .map(|f| f.outline.clone()),
        );
        let points: Vec<Point> = plans.flatten().collect();
        let ((x0, x1), (y0, y1)) = (range(points.iter().map(|p| p.x.0)), range(points.iter().map(|p| p.y.0)));
        let center = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let size = (x1 - x0).hypot(y1 - y0);
        let mut lines: Vec<Line> = Vec::new();
        let join = |lines: &mut Vec<Line>, line: Line| {
            let found = lines.iter().position(|l| l.is(&line, center, size, gap));
            found.unwrap_or_else(|| {
                lines.push(line);
                lines.len() - 1
            })
        };
        let mut add = |line: Line| join(&mut lines, line);
        // 鉛直な面を、線に沿う位置と高さで表す
        let on = |line: Line, corners: &[Vec3]| -> Vec<Point> {
            corners.iter().map(|c| Point::new(line.along([c[0], c[1]]), c[2])).collect()
        };
        for (p, q) in b.floors.iter().chain(&b.voids).flat_map(|f| edges(&f.outline)) {
            Line::through(p, q, gap).map(&mut add);
        }
        let mut uprights = Vec::new();
        for (index, face) in sheeted() {
            let (corners, plan) = (face.corners(), face.plan());
            if let Some(line) = upright(&plan, gap) {
                let on_line = add(line);
                uprights.push((index, on_line, line, on(line, &corners)));
                continue;
            }
            for (p, q) in edges(&plan) {
                Line::through(p, q, gap).map(&mut add);
            }
            let n = normal(&corners);
            let mean = |k: usize| corners.iter().map(|c| c[k]).sum::<f64>() / corners.len() as f64;
            let (a, c) = (-n[0] / n[2], -n[1] / n[2]);
            let z = [a, c, mean(2) - a * mean(0) - c * mean(1)];
            let solid = face.role != FaceRole::Inner;
            sheets.push(Sheet {
                face: Some(index),
                plan: Some(plan),
                z,
                floor: None,
                solid,
                is_up: n[2] > 0.0,
            });
        }
        for (i, s) in sheets.iter().enumerate() {
            for o in sheets[..i].iter().filter(|o| !(s.is_level() && o.is_level())) {
                s.crossing(o, near).map(&mut add);
            }
        }
        // 小屋裏の床は空間を分けない。縁と、屋根などと交わる線だけで升を切る
        for f in b.lofts.iter().map(|l| &l.floor) {
            for (p, q) in edges(&f.outline) {
                Line::through(p, q, gap).map(&mut add);
            }
            let plane = Sheet { floor: None, ..Sheet::floor(0, f) };
            for s in sheets.iter().filter(|s| !s.is_level()) {
                plane.crossing(s, near).map(&mut add);
            }
        }
        // 間仕切壁は、判定が変わらないように、升を切る線には加えない
        let mut wall_lines = lines.clone();
        let mut partitions = Vec::new();
        let inside = |f: &Face| !f.role.is_envelope() && !slanted(f);
        for (index, face) in b.surfaces.iter().enumerate().filter(|(_, f)| inside(f)) {
            if let Some(line) = upright(&face.plan(), gap) {
                partitions.push((index, join(&mut wall_lines, line), line, on(line, &face.corners())));
            }
        }
        // 線をまとめたときに、線に沿う向きが変わることがある
        let placed = |(face, index, line, outline): (usize, usize, Line, Vec<Point>)| {
            let to = |p: Point| Point::new(wall_lines[index].along(line.point(p.x.0)), p.y.0);
            Upright { face, line: index, outline: outline.into_iter().map(to).collect() }
        };
        let [uprights, partitions] =
            [uprights, partitions].map(|walls| walls.into_iter().map(placed).collect());
        let margin = 1_000.0;
        let (x0, x1, y0, y1) = (x0 - margin, x1 + margin, y0 - margin, y1 + margin);
        let whole = Cell { corners: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], edges: vec![None; 4] };
        let cells = lines.iter().enumerate().fold(vec![whole], |cells, (i, line)| {
            let split = |c: Cell| [1.0, -1.0].into_iter().filter_map(move |sign| c.half(line, i, sign, gap));
            cells.into_iter().flat_map(split).collect()
        });
        let mut model = Self {
            near,
            sheets,
            lines,
            wall_lines,
            uprights,
            partitions,
            cells,
            spaces: Vec::new(),
            of_cell: Vec::new(),
            links: Vec::new(),
        };
        model.stack(b);
        model.join();
        model
    }

    /// 升ごとに、面と面の間の空間を下から順に作る。塞がない面を挟む空間はつなぐ
    fn stack(&mut self, b: &Building) {
        let gap = self.near.gap;
        // 上に階の部屋がある床に接する外皮は床の裏側、ほかの床(小屋梁面など)に接する外皮は屋根とみなす
        let covered: Vec<_> =
            (b.floors.iter()).map(|f| b.layer_of(f.height).map(|l| b.under(l)).unwrap_or_default()).collect();
        for (cell, c) in self.cells.iter().enumerate() {
            let center = c.center();
            let here: Vec<usize> =
                (0..self.sheets.len()).filter(|&i| self.sheets[i].covers(center)).collect();
            let floors: Vec<(usize, f64)> =
                here.iter().filter_map(|&i| Some((self.sheets[i].floor?, self.sheets[i].z[2]))).collect();
            // 高さと、同じ高さの中での順。塞がない面は、階の空間に床の下のすき間を入れないように、床の下にする
            let order = |i: usize| {
                let (s, z) = (&self.sheets[i], self.sheets[i].at(center));
                let near = |o: &Sheet| o.solid && (o.at(center) - z).abs() <= gap;
                if !s.solid && s.face.is_some() {
                    // 床か外皮に接する内壁は、その表の側に置く
                    let z = here
                        .iter()
                        .find(|o| near(&self.sheets[**o]))
                        .map_or(z, |&o| self.sheets[o].at(center));
                    return (z, if s.is_up { 4 } else { 0 });
                }
                if !s.solid {
                    return (z, 0);
                }
                if s.floor.is_some() {
                    return (z, 2);
                }
                let touching = floors.iter().find(|(_, floor)| (floor - z).abs() <= gap);
                if let Some(&(f, floor)) = touching {
                    // 屋外床や、屋根の下で外へ延びる小屋梁面の裏には、下向きの軒天を書く
                    let is_roofed = || {
                        let above = here.iter().map(|&o| &self.sheets[o]);
                        above.filter(|o| o.solid && o.face.is_some()).any(|o| o.at(center) > floor + gap)
                    };
                    let is_under = covered[f].contains_point(center[0], center[1])
                        || !s.is_up && (b.floors[f].role == FloorRole::Outdoor || is_roofed());
                    return (floor, if is_under { 1 } else { 3 });
                }
                // 屋根と軒天のように、裏どうしが接する面は、表が外を向く順に並べる
                let backs = here.iter().map(|&o| &self.sheets[o]).filter(|o| near(o) && o.is_up != s.is_up);
                (backs.map(|o| o.at(center)).fold(z, f64::max), if s.is_up { 3 } else { 1 })
            };
            let mut found: Vec<((f64, u8), usize)> = here.iter().map(|&i| (order(i), i)).collect();
            found.sort_by(|((a, i), _), ((b, j), _)| a.total_cmp(b).then(i.cmp(j)));
            let start = self.spaces.len();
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
            self.of_cell.push(start..self.spaces.len());
        }
    }

    /// 隣り合う升の空間を、境の鉛直な面が塞いでいなければつなぐ
    fn join(&mut self) {
        let mut found = Vec::new();
        for (line, sides) in self.sides().into_iter().enumerate() {
            for (pair, span) in sides {
                self.openings(line, span, pair, &mut found);
            }
        }
        for (a, b, at) in found {
            self.links[a].push((b, at));
            self.links[b].push((a, at));
        }
    }

    /// 境の線の `span` の中で、面の高さの順が変わりうる位置。両端を含む
    fn cuts(
        &self,
        line: &Line,
        span: [f64; 2],
        walls: &[&Upright],
        spaces: impl Iterator<Item = usize>,
    ) -> Vec<f64> {
        let [low, high] = span;
        // 高さが線に沿って変わるもの。両端の (位置, 高さ) で表す
        let mut slopes: Vec<[(f64, f64); 2]> = Vec::new();
        let mut cuts = vec![low, high];
        for w in walls {
            for (p, q) in edges(&w.outline) {
                cuts.extend([p.x.0, q.x.0]);
                slopes.push([(p.x.0, p.y.0), (q.x.0, q.y.0)]);
            }
        }
        let mut used: Vec<usize> = spaces.filter_map(|i| self.spaces[i].above).collect();
        used.sort_unstable();
        used.dedup();
        slopes.extend(used.iter().map(|&i| span.map(|s| (s, self.sheets[i].at(line.point(s))))));
        for (i, a) in slopes.iter().enumerate() {
            cuts.extend(slopes[..i].iter().filter_map(|b| meeting(a, b)));
        }
        cuts.retain(|s| (low..=high).contains(s));
        cuts.sort_by(f64::total_cmp);
        cuts
    }

    /// 境の線の `span` の間で、塞がれていない所のある空間の組
    fn openings(&self, line: usize, span: [f64; 2], pair: [usize; 2], found: &mut Vec<(usize, usize, Vec3)>) {
        let gap = self.near.gap;
        let l = &self.lines[line];
        let walls: Vec<&Upright> = self.uprights.iter().filter(|w| w.line == line).collect();
        let sides = pair.map(|c| self.of_cell[c].clone());
        let cuts = self.cuts(l, span, &walls, sides.clone().into_iter().flatten());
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
            for a in sides[0].clone() {
                for b in sides[1].clone() {
                    let k = wide.iter().position(|(pair, _)| *pair == (a, b));
                    let (p, q) = (bounds(a), bounds(b));
                    let Some(z) = open_height(p.0.max(q.0), p.1.min(q.1), &blocked, gap) else {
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
                    if before <= gap && now > gap {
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
        let gap = self.near.gap;
        // 上に面のない空間は、どれも空につながる
        let sky = (0..self.spaces.len()).filter(|&i| self.spaces[i].above.is_none());
        let outside = self.reach(sky, |_| true);
        let layers: Vec<Option<usize>> = b.floors.iter().map(|f| b.layer_of(f.height)).collect();
        // 階の空間。上の層の面のすぐ下から、階の床の高さより上だけをたどる
        let rooms: Vec<Vec<bool>> = (b.storeys.iter())
            .map(|s| {
                let low = b.layer_range(s.lower_layer)[0].0;
                let within = |i: usize| {
                    let below = self.spaces[i].below;
                    let z = |sheet: usize| self.sheets[sheet].at(self.cells[self.spaces[i].cell].center());
                    outside[i].is_none() && below.is_some_and(|sheet| z(sheet) > low - gap)
                };
                let over = |i: &usize| {
                    let layer = self.floor_of(self.spaces[*i].above).and_then(|f| layers[f]);
                    within(*i) && layer.is_some_and(|l| l != s.lower_layer && b.leads(s.lower_layer, l))
                };
                // 張り出した床の裏のすき間のように、階の床の高さまで届かない所は、部屋ではない
                let is_low = |i: usize| {
                    let below = self.spaces[i].below;
                    below == Some(b.floors.len() + s.lower_layer)
                        || self.floor_of(below).is_some_and(|f| layers[f] == Some(s.lower_layer))
                };
                let mut room = vec![false; self.spaces.len()];
                for part in self.parts((0..self.spaces.len()).filter(over), within) {
                    let is_room = part.iter().any(|&i| is_low(i));
                    part.into_iter().for_each(|i| room[i] = is_room);
                }
                room
            })
            .collect();
        // 軒天との間のふところ。囲まれているが、部屋でも小屋裏でもなく、下に床がない
        let mut hollow = vec![false; self.spaces.len()];
        let enclosed = |i: usize| outside[i].is_none() && !rooms.iter().any(|r| r[i]);
        for part in self.parts(0..self.spaces.len(), enclosed) {
            let is_hollow = part.iter().all(|&i| self.floor_of(self.spaces[i].below).is_none());
            part.into_iter().for_each(|i| hollow[i] = is_hollow);
        }
        let mut floors: Vec<FloorSpace> = (b.floors.iter())
            .map(|f| FloorSpace {
                id: f.id.clone(),
                parts: Vec::new(),
                open_below: SquareMeter(0.0),
                opening: None,
            })
            .collect();
        let mut storeys: Vec<StoreySpace> =
            b.storeys.iter().map(|s| StoreySpace { name: s.name.clone(), ..Default::default() }).collect();
        // 階の床の高さで屋内になる升
        let mut indoor: Vec<Vec<usize>> = vec![Vec::new(); b.storeys.len()];
        for (i, space) in self.spaces.iter().enumerate() {
            let Some(f) = self.floor_of(space.below) else { continue };
            let cell = &self.cells[space.cell];
            let area = cell.area();
            // 面のすぐ下の空間は、1つ前にある
            let under = i - 1;
            let mut here = (0..b.storeys.len()).filter(|&s| Some(b.storeys[s].lower_layer) == layers[f]);
            let room = here.find(|&s| rooms[s][i]);
            let is = match (room, outside[i].is_some(), outside[under].is_some() || hollow[under]) {
                (Some(_), ..) => FloorUse::Floor,
                (None, false, _) => FloorUse::UnderAttic,
                (None, true, false) => FloorUse::Terrace,
                (None, true, true) => FloorUse::Outdoor,
            };
            if let Some(s) = room {
                storeys[s].floor.0 += area;
                indoor[s].push(space.cell);
            }
            let part = &mut floors[f];
            let is_indoor = matches!(is, FloorUse::Floor | FloorUse::UnderAttic);
            // 真下に、同じ屋外に面する床があるか。あいだに下屋の屋根などがあれば、その床では知らせない
            let is_told_below = (self.of_cell[space.cell].start..=under)
                .rev()
                .find_map(|i| Some((i, self.floor_of(self.spaces[i].below)?)))
                .is_some_and(|(i, f)| b.floors[f].role == FloorRole::Floor && outside[i].is_some());
            let needs_back = is_indoor || b.floors[f].role == FloorRole::Outdoor;
            if needs_back && outside[under].is_some() && !is_told_below {
                part.open_below.0 += area;
            }
            add(&mut part.parts, is, area);
            // 屋外床は開いているのが正しいので、すき間として知らせない
            if outside[i].is_some() && part.opening.is_none() && b.floors[f].role == FloorRole::Floor {
                let on = &b.floors[f].outline;
                part.opening = self.entrance(&outside, i, |cell| {
                    let [x, y] = self.cells[cell].center();
                    inside(x, y, on)
                });
            }
        }
        let level = |layer: usize| b.floors.len() + layer;
        let under: Vec<_> = b.storeys.iter().map(|s| b.under(s.lower_layer)).collect();
        for (s, storey) in b.storeys.iter().enumerate() {
            let faces = b.layer_region(storey.lower_layer);
            let mut counted = indoor[s].clone();
            let levels: Vec<f64> =
                b.layers[storey.lower_layer].levels.iter().map(|&l| b.levels[l].z.0).collect();
            // 張り出しの軒天が階の床と同じ高さにあれば、部屋の下の面は、層の高さでなく軒天になる
            let at_level = |i: &usize| {
                let Space { below: Some(below), cell, .. } = self.spaces[*i] else { return false };
                let is_on_soffit = || {
                    let z = self.sheets[below].at(self.cells[cell].center());
                    self.sheets[below].face.is_some() && levels.iter().any(|l| (l - z).abs() <= gap)
                };
                rooms[s][*i] && (below == level(storey.lower_layer) || is_on_soffit())
            };
            // 吹抜けは、書いたとおりに数える。階の部屋とつながっているかは問わない
            let void = b.void_region(s);
            let here = Some(storey.lower_layer);
            let voids: Vec<&Floor> = b.voids.iter().filter(|v| b.layer_of(v.height) == here).collect();
            for cell in 0..self.cells.len() {
                let [x, y] = self.cells[cell].center();
                let Some(face) = voids.iter().find(|v| inside(x, y, &v.outline)) else { continue };
                let area = self.cells[cell].area();
                storeys[s].void.0 += area;
                let z = |sheet: usize| self.sheets[sheet].at([x, y]);
                let here = self.of_cell[cell].clone();
                // 面の高さをまたぐか、その高さから上へ続く空間
                let is_low =
                    |i: &usize| self.spaces[*i].below.is_none_or(|sheet| z(sheet) <= face.height.z.0 + gap);
                match here.rev().find(is_low) {
                    Some(on) if outside[on].is_none() => indoor[s].push(cell),
                    Some(on) if self.ceiling(on).is_some() => {}
                    _ => storeys[s].open_void.0 += area,
                }
            }
            let is_blank = |i: usize| {
                let cell = self.spaces[i].cell;
                let [x, y] = self.cells[cell].center();
                at_level(&i) && !faces.contains_point(x, y) && !void.contains_point(x, y)
            };
            storeys[s].blanks = (self.parts(0..self.spaces.len(), is_blank).into_iter())
                .map(|part| {
                    let area = part.iter().map(|&i| self.cells[self.spaces[i].cell].area()).sum();
                    let low = b.layer_range(storey.lower_layer)[0].0;
                    let (bottom, top) = range(part.iter().flat_map(|&i| {
                        let sheet = self.ceiling(i).map(|sheet| &self.sheets[sheet]);
                        let corners = &self.cells[self.spaces[i].cell].corners;
                        sheet.into_iter().flat_map(move |s| corners.iter().map(move |p| s.at(*p) - low))
                    }));
                    let cells: Vec<usize> = part.iter().map(|&i| self.spaces[i].cell).collect();
                    let outline = self.merged(&cells).outlines();
                    Blank { area: SquareMeter(area), heights: [Mm(bottom), Mm(top)], outline }
                })
                // 床の縁と外壁の、計算機の端数によるずれの分は除く
                .filter(|blank| {
                    let edges = blank.outline.iter().flat_map(|o| edges(o));
                    let around: f64 = edges.map(|(p, q)| (q.x.0 - p.x.0).hypot(q.y.0 - p.y.0)).sum();
                    blank.area.0 * 1e6 > around / 2.0 * gap
                })
                .collect();
            // 面が上下にあるのに床が1つもなければ、外皮のどこかが開いている
            if indoor[s].is_empty() {
                let covered = |cell: usize| {
                    let [x, y] = self.cells[cell].center();
                    under[s].contains_point(x, y)
                };
                let above_floor = |i: &usize| {
                    let floor = self.floor_of(self.spaces[*i].below);
                    let floor =
                        floor.filter(|&f| b.floors[f].role == FloorRole::Floor).and_then(|f| layers[f]);
                    floor == Some(storey.lower_layer) && covered(self.spaces[*i].cell)
                };
                storeys[s].leak = (0..self.spaces.len())
                    .filter(above_floor)
                    .filter(|&i| outside[i].is_some())
                    .find_map(|i| self.entrance(&outside, i, covered));
            }
            storeys[s].indoor = self.merged(&indoor[s]).outlines();
            let inside: Region = storeys[s].indoor.iter().map(Vec::as_slice).collect();
            let here = Some(storey.lower_layer);
            let (covered, bare): (Vec<usize>, Vec<usize>) = (0..b.floors.len())
                .filter(|&f| b.floors[f].role == FloorRole::Outdoor && layers[f] == here)
                .partition(|&f| self.is_covered(f, &outside, b.sliver()));
            let (enclosed, open) = enclosed_outdoor(b, s, &inside, covered);
            let open = bare.into_iter().map(|f| (f, None)).chain(open).collect();
            for (i, space) in self.spaces.iter().enumerate().filter(|(i, _)| outside[*i].is_some()) {
                if self.floor_of(space.below).is_some_and(|f| enclosed.contains(&f)) {
                    let area = self.cells[space.cell].area();
                    storeys[s].floor.0 += area;
                    storeys[s].outdoor.0 += area;
                    counted.push(self.spaces[i].cell);
                }
            }
            (storeys[s].outdoor_floors, storeys[s].open_floors) = (enclosed, open);
            storeys[s].floor_parts = self.merged(&counted).pieces();
        }
        let owners = self.owners(b, &rooms, &outside, &layers);
        let none = vec![SquareMeter(0.0); b.storeys.len()];
        let mut faces =
            vec![FaceSpace { rooms: none.clone(), tops: none, ..Default::default() }; b.surfaces.len()];
        let pairs = self.overlaps(&b.surfaces, &outside);
        let partners = |i: usize| pairs.iter().filter(move |p| p.contains(&i)).flatten();
        // 同じ向きに重なる面。屋根と、数 mm ずれて重なった軒天のような組は除く
        let is_copy = |i: usize, o: usize| o != i && !are_opposite(&b.surfaces[i], &b.surfaces[o]);
        let copies: Vec<Vec<usize>> = (0..b.surfaces.len())
            .map(|i| partners(i).copied().filter(|&o| is_copy(i, o)).collect())
            .collect();
        self.weigh(b, &owners, &outside, &copies, &mut storeys, &mut faces);
        let (mut partitions_outside, strays) =
            self.weigh_partitions(b, &owners, &copies, &mut storeys, &mut faces);
        // 縁が計算機の端数だけはみ出す分は、誤りとしない
        let is_wide = |i: usize, area: SquareMeter| {
            let c = b.surfaces[i].corners();
            let around: f64 = (0..c.len()).map(|i| length(sub(c[i], c[(i + 1) % c.len()]))).sum();
            area.0 * 1e6 > around * gap
        };
        let is_reversed = |i: usize| is_wide(i, faces[i].reversed);
        // 外壁の裏の内壁のように、向きを直せば重ならない面があるので、向きの誤りを先に知らせる
        let overlaps = (pairs.iter())
            .filter(|pair| !pair.iter().any(|i| is_reversed(*i)))
            .map(|pair| pair.map(|i| b.surfaces[i].id.clone()))
            .collect();
        let reversed =
            (0..b.surfaces.len()).filter(|i| is_reversed(*i)).map(|i| b.surfaces[i].id.clone()).collect();
        // 向きの誤りと重なる面は、向きを直してから確かめる
        let is_bare = |i: &usize| is_wide(*i, faces[*i].bare) && !partners(*i).any(|o| is_reversed(*o));
        let bare = (0..b.surfaces.len()).filter(is_bare);
        let (bare, inner): (Vec<_>, Vec<_>) = bare.partition(|&i| b.surfaces[i].role.is_envelope());
        let [bare, inner] = [bare, inner]
            .map(|v| v.into_iter().map(|i| (b.surfaces[i].id.clone(), faces[i].bare)).collect::<Vec<_>>());
        partitions_outside.extend(inner);
        let lofts = b.lofts.iter().map(|l| self.place(b, &l.floor, &owners, &outside)).collect();
        Enclosure { storeys, floors, faces, lofts, overlaps, partitions_outside, strays, reversed, bare }
    }

    /// 小屋裏の床を、そのすぐ上の空間が入る階に割り当てる
    fn place(
        &self,
        b: &Building,
        loft: &Floor,
        owners: &[Option<Owner>],
        outside: &[Option<Option<(usize, Vec3)>>],
    ) -> LoftSpace {
        let (gap, z) = (self.near.gap, loft.height.z.0);
        let mut out = LoftSpace { storeys: vec![SquareMeter(0.0); b.storeys.len()], ..Default::default() };
        for (c, cell) in self.cells.iter().enumerate() {
            let [x, y] = cell.center();
            if !inside(x, y, &loft.outline) {
                continue;
            }
            let bottom = |i: usize| self.spaces[i].below.map(|s| self.sheets[s].at([x, y]));
            let here = self.of_cell[c].clone().rev().find(|&i| bottom(i).is_none_or(|low| low <= z + gap));
            let owner = here.filter(|&i| outside[i].is_none()).and_then(|i| Some((i, owners[i]?)));
            let to = match owner {
                Some((i, owner)) if !owner.attic && bottom(i).is_some_and(|low| low >= z - gap) => {
                    &mut out.on_floor
                }
                Some((_, owner)) => &mut out.storeys[owner.storey],
                None => &mut out.outside,
            };
            to.0 += cell.area();
        }
        out
    }

    /// 空間 `from` から上へたどって、はじめに当たる屋根か上の層の面
    fn ceiling(&self, from: usize) -> Option<usize> {
        let above = (from..self.of_cell[self.spaces[from].cell].end).filter_map(|i| self.spaces[i].above);
        above.into_iter().find(|&s| self.sheets[s].solid || self.sheets[s].floor.is_some())
    }

    /// 屋外床 `floor` の全体の上に、屋根か上の階があるか
    fn is_covered(
        &self,
        floor: usize,
        outside: &[Option<Option<(usize, Vec3)>>],
        sliver: SquareMeter,
    ) -> bool {
        let on = |i: &usize| outside[*i].is_some() && self.floor_of(self.spaces[*i].below) == Some(floor);
        let bare = (0..self.spaces.len()).filter(on).filter(|&i| {
            let above = self.of_cell[self.spaces[i].cell].end;
            !(i..above).any(|o| self.spaces[o].above.is_some_and(|s| self.sheets[s].solid))
        });
        bare.map(|i| self.cells[self.spaces[i].cell].area()).sum::<f64>() <= sliver.0
    }

    /// 同じ所に重なる面の番号の組。数 mm ずらして二重に書いた面も見つける。縁の重なりのうち、計算機の端数の分は数えない
    fn overlaps(&self, b_faces: &[Face], outside: &[Option<Option<(usize, Vec3)>>]) -> BTreeSet<[usize; 2]> {
        let gap = self.near.gap;
        let mut found = BTreeSet::new();
        let mut add = |a: usize, b: usize| found.insert([a.min(b), a.max(b)]);
        for (i, c) in self.cells.iter().enumerate() {
            let center = c.center();
            let limit = c.limit(gap);
            let on = self.of_cell[i].clone().filter_map(|i| Some((i, self.spaces[i].above?)));
            let on = on.filter(|&(_, s)| self.sheets[s].covers(center));
            // 面と、その下の空間の番号
            let faces: Vec<(usize, &Sheet, usize)> =
                on.filter_map(|(i, s)| Some((self.sheets[s].face?, &self.sheets[s], i))).collect();
            for (k, (a, sheet, _)) in faces.iter().enumerate() {
                let is_near = |other: &Sheet| sheet.apart(other, center, self.near) < limit;
                // 軒の屋根と軒天は、合わせた上と下がどちらも屋外になる
                let stack = faces.iter().filter(|(_, other, _)| is_near(other)).map(|f| f.2);
                let ends = [stack.clone().min(), stack.max().map(|i| i + 1)];
                let is_eave = ends.iter().flatten().all(|&i| outside[i].is_some());
                let near = faces[..k].iter().filter(|(b, other, _)| {
                    let [a, b] = [*a, *b].map(|i| &b_faces[i]);
                    let may_touch = are_back_to_back(a, b) || is_eave && are_opposite(a, b);
                    is_near(other) && !may_touch
                });
                for (b, ..) in near {
                    add(*a, *b);
                }
            }
        }
        let walls: Vec<&Upright> = self.uprights.iter().chain(&self.partitions).collect();
        for (k, w) in walls.iter().enumerate() {
            let apart = |o: &Upright| are_back_to_back(&b_faces[w.face], &b_faces[o.face]);
            for other in walls[..k].iter().filter(|other| !apart(other) && self.is_stacked(w, other)) {
                add(w.face, other.face);
            }
        }
        found
    }

    /// 鉛直な面どうしが、同じ所に重なっているか。短い壁では、線の向きがわずかに違っても重なるので、
    /// まとめた線が同じかでなく、2つの面がともにある範囲での離れで決める
    fn is_stacked(&self, a: &Upright, b: &Upright) -> bool {
        let gap = self.near.gap;
        let [line, other] = [a, b].map(|w| &self.wall_lines[w.line]);
        // 直角に近い角度で交わる壁は、相手の線に落とすと短くなり、下の離れだけでは重なりと区別できない
        if !line.is_along(other) {
            return false;
        }
        let to = |p: &Point| Point::new(line.along(other.point(p.x.0)), p.y.0);
        let b = Upright { outline: b.outline.iter().map(to).collect(), ..*b };
        let [(a0, a1), (b0, b1)] = [a, &b].map(|w| range(w.outline.iter().map(|p| p.x.0)));
        let (low, high) = (a0.max(b0), a1.min(b1));
        if high - low <= gap || [low, high].iter().any(|s| other.distance(line.point(*s)).abs() >= SLIP) {
            return false;
        }
        let cuts = self.cuts(line, [low, high], &[a, &b], std::iter::empty());
        cuts.iter().zip(cuts.iter().skip(1)).filter(|(from, to)| *to - *from > gap).any(|(from, to)| {
            let s = (from + to) / 2.0;
            let meets =
                |(a0, a1): &(f64, f64)| b.heights(s).iter().any(|(b0, b1)| a1.min(*b1) - a0.max(*b0) > gap);
            a.heights(s).iter().any(meets)
        })
    }

    /// 鉛直な面 `w` の線に沿う位置と高さで表した点が、もう1枚の面の上か、縦にも横にも [`SLIP`] 未満ずらした範囲にあるか
    fn is_beside(&self, w: &Upright, p: &Point, other: &Upright) -> bool {
        let line = &self.wall_lines[other.line];
        let at = self.wall_lines[w.line].point(p.x.0);
        // 斜めの壁に沿うずれも、平面の縦と横のずれで測る
        let scale = 1.0 / (line.n[0].abs() + line.n[1].abs());
        let (s, z) = (line.along(at) * scale, p.y.0);
        let outline: Vec<Point> = other.outline.iter().map(|p| Point::new(p.x.0 * scale, p.y.0)).collect();
        let is_on = inside(s, z, &outline) || distance(&outline, [s, z]) < SLIP;
        is_on && line.distance(at).abs() < SLIP
    }

    fn floor_of(&self, sheet: Option<usize>) -> Option<usize> {
        sheet.and_then(|i| self.sheets[i].floor)
    }

    /// `from` のうち `within` の空間を含む、`within` の空間だけでつながる組
    fn parts(&self, from: impl Iterator<Item = usize>, within: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.spaces.len()];
        let mut out = Vec::new();
        for start in from.filter(|&i| within(i)) {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let mut part = vec![start];
            let mut at = 0;
            while let Some(&i) = part.get(at) {
                at += 1;
                for &(next, _) in &self.links[i] {
                    if within(next) && !seen[next] {
                        seen[next] = true;
                        part.push(next);
                    }
                }
            }
            out.push(part);
        }
        out
    }

    /// 升を合わせた範囲。縁がどこも軸に平行なら軸に平行な線だけで区切り直し、斜めの縁があれば縁の線分から作る
    fn merged(&self, inside: &[usize]) -> Area {
        let cuts = |k: usize| {
            let on = self.lines.iter().filter(|l| l.n[1 - k].abs() <= self.near.turn);
            let mut v: Vec<f64> = on.map(|l| l.d / l.n[k] + 0.0).collect();
            v.sort_by(f64::total_cmp);
            v.dedup();
            v
        };
        let [xs, ys] = [cuts(0), cuts(1)];
        // どの升も軸に平行な線で切ってあるので、1つの区画に入る
        let tile = |cell: &Cell| {
            let [x, y] = cell.center();
            let [i, j] = [(&xs, x), (&ys, y)].map(|(v, at)| v.partition_point(|v| *v < at));
            ((1..xs.len()).contains(&i) && (1..ys.len()).contains(&j)).then(|| [i - 1, j - 1])
        };
        let mut is_inside = vec![false; self.cells.len()];
        inside.iter().for_each(|&i| is_inside[i] = true);
        // 区画ごとの、範囲に入る面積から入らない面積を引いた値
        let mut tiles: BTreeMap<[usize; 2], f64> = BTreeMap::new();
        for (cell, is_inside) in self.cells.iter().zip(&is_inside) {
            if let Some(t) = tile(cell) {
                *tiles.entry(t).or_default() += if *is_inside { cell.area() } else { -cell.area() };
            }
        }
        let is_filled = |t: &[usize; 2]| tiles.get(t).is_some_and(|v| *v > 0.0);
        // 斜めの縁があれば、区画と違う側にある升ができる
        let is_slanted = (self.cells.iter().zip(&is_inside))
            .any(|(cell, is_inside)| tile(cell).is_some_and(|t| is_filled(&t)) != *is_inside);
        if !is_slanted {
            let filled = tiles.keys().copied().filter(is_filled).collect();
            return Area::tiles(xs, ys, filled);
        }
        // 線の交点として求めた座標の端数を、軸に平行な線の位置に戻す
        let snap = |cuts: &[f64], v: f64| {
            let i = cuts.partition_point(|c| *c < v - self.near.gap);
            cuts.get(i).copied().filter(|c| (c - v).abs() <= self.near.gap).unwrap_or(v)
        };
        let mut edges = Vec::new();
        for (line, sides) in self.lines.iter().zip(self.sides()) {
            let on_edge = sides.iter().filter(|([a, c], _)| is_inside[*a] != is_inside[*c]);
            edges.extend(on_edge.map(|(_, span)| {
                span.map(|s| line.point(s)).map(|[x, y]| Point::new(snap(&xs, x), snap(&ys, y)))
            }));
        }
        Area::within(&edges, self.near.gap)
    }

    /// 空間に接する外皮の重さが入る階。屋外なら None
    fn owners(
        &self,
        b: &Building,
        rooms: &[Vec<bool>],
        outside: &[Option<Option<(usize, Vec3)>>],
        layers: &[Option<usize>],
    ) -> Vec<Option<Owner>> {
        let gap = self.near.gap;
        let n = self.spaces.len();
        // 段差のある床では、2階の部屋が、高い方の床の下にある1階の部屋の上部とつながる。真上の床を下の層とする階は除く
        let ceiling = |i: usize| {
            let mut above = (i..self.of_cell[self.spaces[i].cell].end).filter_map(|i| self.spaces[i].above);
            self.floor_of(above.find(|&s| self.sheets[s].solid)).and_then(|f| layers[f])
        };
        let room = |i: usize| {
            let above = ceiling(i);
            (0..rooms.len()).rev().find(|&s| rooms[s][i] && above != Some(b.storeys[s].lower_layer))
        };
        // 勾配天井のように小屋梁面がなく、部屋が小屋裏まで続いていても、上の層より高い所は小屋裏と同じに扱う
        let is_above = |i: usize, storey: usize| {
            let top = b.layer_range(b.storeys[storey].upper_layer)[1].0;
            let center = self.cells[self.spaces[i].cell].center();
            self.spaces[i].below.is_some_and(|s| self.sheets[s].at(center) > top - gap)
        };
        let mut out: Vec<Option<Owner>> =
            (0..n).map(|i| room(i).map(|storey| Owner { storey, attic: is_above(i, storey) })).collect();
        let mut eaves = Vec::new();
        let is_attic = |i: usize| outside[i].is_none() && room(i).is_none();
        for part in self.parts(0..n, is_attic) {
            // 小屋裏の下にある面の層を、上の層とする階のうち、いちばん高いもの。
            // 張り出した床の裏のように下に面がなければ、上の面の層で決める
            let of = |sheet: fn(&Space) -> Option<usize>| {
                let floors = part.iter().filter_map(|&i| self.floor_of(sheet(&self.spaces[i])));
                floors.filter_map(|f| b.storeys.iter().rposition(|s| Some(s.upper_layer) == layers[f])).max()
            };
            let storey = of(|s| s.below).or_else(|| of(|s| s.above));
            if storey.is_none() {
                eaves.push(part);
                continue;
            }
            for i in part {
                out[i] = storey.map(|storey| Owner { storey, attic: true });
            }
        }
        // 屋根と軒天の間は、その屋根が覆う階に入れる
        let covering = |part: &Vec<usize>| {
            let on = |i: usize| {
                self.spaces[i].above.filter(|&s| self.sheets[s].is_up && self.sheets[s].face.is_some())
            };
            let roofs: BTreeSet<usize> = part.iter().filter_map(|&i| on(i)).collect();
            let under = (0..n).filter(|&i| on(i).is_some_and(|s| roofs.contains(&s)));
            // ポーチの屋根のように、屋内を覆わない屋根では、高さで決める
            let by_roof = || {
                let (i, s) = part.iter().find_map(|&i| Some((i, on(i)?)))?;
                Some(by_height(b, self.sheets[s].at(self.cells[self.spaces[i].cell].center()), gap).storey)
            };
            under.filter_map(|i| Some(out[i]?.storey)).max().or_else(by_roof)
        };
        let found: Vec<Option<usize>> = eaves.iter().map(covering).collect();
        for (part, storey) in eaves.into_iter().zip(found) {
            for i in part {
                out[i] = storey.map(|storey| Owner { storey, attic: true });
            }
        }
        out
    }

    /// 外壁と屋根の面積を、重さが入る階に分ける
    fn weigh(
        &self,
        b: &Building,
        owners: &[Option<Owner>],
        outside: &[Option<Option<(usize, Vec3)>>],
        copies: &[Vec<usize>],
        storeys: &mut [StoreySpace],
        faces: &mut [FaceSpace],
    ) {
        let gap = self.near.gap;
        let mut parts: Vec<Vec<(Option<Owner>, f64, f64)>> = vec![Vec::new(); b.surfaces.len()];
        let fronts: Vec<Vec3> = b.surfaces.iter().map(|f| normal(&f.corners())).collect();
        for (i, space) in self.spaces.iter().enumerate() {
            let Some(sheet) = space.above.map(|s| &self.sheets[s]) else { continue };
            let (Some(face), center) = (sheet.face, self.cells[space.cell].center()) else { continue };
            let slope = (1.0 + sheet.z[0].powi(2) + sheet.z[1].powi(2)).sqrt();
            let area = self.cells[space.cell].area() * slope;
            let sides = if fronts[face][2] > 0.0 { [i + 1, i] } else { [i, i + 1] };
            // 同じ向きに重ねて書いた面
            let limit = self.cells[space.cell].limit(gap);
            let is_copy = |s: Option<usize>| {
                s.map(|s| &self.sheets[s]).is_some_and(|o| {
                    let apart = sheet.apart(o, center, self.near);
                    let is_pair = o.face.is_some_and(|f| copies[face].contains(&f));
                    let is_same_side = o.face.is_some() && o.is_up == sheet.is_up && o.solid == sheet.solid;
                    is_same_side && (apart <= limit || is_pair && apart < SLIP)
                })
            };
            // 重ねて書いた面の間は屋内でも屋外でもないので、続けて重なる全体の下と上の空間で確かめる
            let around = |i: usize| {
                let (mut low, mut high) = (i, i + 1);
                while is_copy(self.spaces[low].below) {
                    low -= 1;
                }
                while is_copy(self.spaces[high].above) {
                    high += 1;
                }
                [low, high]
            };
            // 二重に書いた面の片方だけがずれて余る所は、裏が屋外でも、面の書き忘れではない
            let column = || self.of_cell[space.cell].clone();
            let is_spare = |is_closed: &dyn Fn(usize) -> bool| {
                let has = |f: usize| {
                    column().filter_map(|k| self.spaces[k].above).any(|s| self.sheets[s].face == Some(f))
                };
                let juts = |f: &usize| {
                    let plan = b.surfaces[*f].plan();
                    let Cell { corners, .. } = &self.cells[space.cell];
                    // 切り欠きのように角だけが縁にある所は、幅で除く。縦にも横にもずらすと、斜めの縁の幅は √2 倍になる
                    let is_narrow =
                        self.cells[space.cell].width() < SLIP * SQRT_2 && distance(&plan, center) < SLIP;
                    !has(*f) && is_narrow && corners.iter().all(|p| distance(&plan, *p) < SLIP)
                };
                column().any(|k| k != i && is_copy(self.spaces[k].above) && is_closed(k))
                    || copies[face].iter().any(juts)
            };
            if !sheet.solid && outside[sides[0]].is_some() {
                // 上を向いて屋根の上に出ている内壁は、裏返しに書いた勾配天井。下を向くものは、張り出しの下などへ出た天井
                let touches = |s: Option<usize>| {
                    s.is_some_and(|s| (self.sheets[s].at(center) - sheet.at(center)).abs() <= gap)
                };
                let mut below = (self.of_cell[space.cell].start..=i).rev();
                let behind = below.find(|&k| !touches(self.spaces[k].below));
                let is_reversed = sheet.is_up && behind.is_some_and(|k| outside[k].is_none());
                let is_closed = |k: usize| outside[if sheet.is_up { k + 1 } else { k }].is_none();
                if is_reversed {
                    faces[face].reversed.0 += area;
                } else if !is_spare(&is_closed) {
                    faces[face].bare.0 += area;
                }
            }
            if sheet.solid {
                let is_out = |k: usize| {
                    let [low, high] = around(k).map(|i| outside[i].is_some());
                    if sheet.is_up { [high, low] } else { [low, high] }
                };
                match is_out(i) {
                    [false, true] => faces[face].reversed.0 += area,
                    [true, true] if !is_spare(&|k| !is_out(k)[1]) => faces[face].bare.0 += area,
                    _ => {}
                }
            }
            // 外へ傾いた壁のように、面の上が屋内のこともある
            let owner = if b.surfaces[face].role == FaceRole::Inner {
                owners[sides[0]]
            } else {
                sides.into_iter().filter_map(|i| owners[i]).max_by_key(prefer)
            };
            parts[face].push((owner, sheet.at(center), area));
        }
        for (line, sides) in self.sides().into_iter().enumerate() {
            let walls: Vec<&Upright> = self.uprights.iter().filter(|w| w.line == line).collect();
            for (pair, span) in sides {
                self.upright_parts(&walls, span, &pair, |w, spaces, piece| {
                    let (at, area) = (&piece.at, piece.area());
                    let [left, right] = [0, 1].map(|k| spaces[k].and_then(|i| owners[i]));
                    // `pair` の先の升は、線の左(法線の向き)にある
                    let n = fronts[w.face];
                    let turned = n[0] * self.lines[line].n[0] + n[1] * self.lines[line].n[1] < 0.0;
                    let sides = if turned { [right, left] } else { [left, right] };
                    // 両側が屋内か、両側が屋外なら、どちらを向いてもよい
                    let [left, right] = [0, 1].map(|k| spaces[k].is_none_or(|i| outside[i].is_some()));
                    let is_reversed = if turned { left && !right } else { right && !left };
                    if is_reversed {
                        faces[w.face].reversed.0 += area;
                    }
                    // 下屋の小屋裏と2階の部屋の間のように、両側が屋内なら、部屋の外壁とみなす
                    let owner = sides.into_iter().flatten().max_by_key(prefer);
                    parts[w.face].push((owner, at.y.0, area));
                });
            }
        }
        for ((face, parts), found) in b.surfaces.iter().zip(parts).zip(faces.iter_mut()) {
            // 軒の出は、同じ屋根の面の、屋内に接している部分と同じ階に入れる
            let whole = parts
                .iter()
                .filter(|_| face.role == FaceRole::Roof)
                .filter_map(|p| p.0)
                .max_by_key(|o| (o.storey, o.attic));
            for (owner, z, area) in parts {
                let Owner { storey, attic } = owner.or(whole).unwrap_or_else(|| by_height(b, z, gap));
                let is_room = matches!(face.role, FaceRole::Wall | FaceRole::Inner) && !attic;
                let part = if is_room { &mut found.rooms } else { &mut found.tops };
                part[storey].0 += area;
                let into = &mut storeys[storey];
                match (face.role, attic) {
                    (FaceRole::Roof, _) => into.roof.0 += area,
                    (FaceRole::Wall, true) => into.gable.0 += area,
                    (FaceRole::Wall, false) => into.wall.0 += area,
                    // 部屋を囲む外皮の面積ではない
                    (FaceRole::Inner | FaceRole::Partition, _) => {}
                }
            }
        }
    }

    /// 間仕切壁の面積を、重さが入る階に分ける。屋内にない部分があるものと、その面積を返す
    fn weigh_partitions(
        &self,
        b: &Building,
        owners: &[Option<Owner>],
        copies: &[Vec<usize>],
        storeys: &mut [StoreySpace],
        faces: &mut [FaceSpace],
    ) -> (Vec<(String, SquareMeter)>, Vec<Stray>) {
        let gap = self.near.gap;
        /// 屋内にない部分の、位置と高さ、面積
        type Part = (Point, f64);
        // 面ごとの、屋内にない部分と、許す面積
        let mut found: Vec<(Vec<Part>, f64)> = Vec::new();
        let mut strays = Vec::new();
        for w in &self.partitions {
            let line = &self.wall_lines[w.line];
            let (low, high) = range(w.outline.iter().map(|p| p.x.0));
            let mut cuts: Vec<f64> = self.lines.iter().filter_map(|l| line.meets(l, self.near)).collect();
            cuts.retain(|s| low < *s && *s < high);
            cuts.extend([low, high]);
            cuts.sort_by(f64::total_cmp);
            let role = b.surfaces[w.face].role;
            let front = {
                let n = normal(&b.surfaces[w.face].corners());
                [0, 1].map(|k| n[k] / n[0].hypot(n[1]))
            };
            let (mut outside, mut back_indoor) = (Vec::new(), 0.0);
            let mut rooms = vec![0.0; storeys.len()];
            // 階と、小屋裏かどうかごとの、面のある範囲
            let mut pieces: BTreeMap<(usize, bool), Vec<Piece>> = BTreeMap::new();
            for (from, to) in cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| b > a) {
                // 升の境にある壁では、両側の升を見る
                let at = line.point((from + to) / 2.0);
                let near = |at: [f64; 2]| -> Vec<usize> {
                    (0..self.cells.len()).filter(|&c| self.cells[c].is_near(at, gap)).collect()
                };
                // 内壁は表の側の升だけを見る。すき間とみなす離れより遠い所で、どちらの側かを決める
                let beside = |sign: f64| near([0, 1].map(|k| at[k] + front[k] * sign * 2.0 * gap));
                let (mut cells, behind) = if role == FaceRole::Inner {
                    (beside(1.0), beside(-1.0))
                } else {
                    (near(at), Vec::new())
                };
                let ahead = cells.len();
                cells.extend(behind);
                let owner_of = |spaces: &[Option<usize>]| {
                    spaces.iter().filter_map(|i| i.and_then(|i| owners[i])).max_by_key(prefer)
                };
                self.upright_parts(&[w], [*from, *to], &cells, |_, spaces, piece| {
                    let (at, area) = (&piece.at, piece.area());
                    let (front, back) = spaces.split_at(ahead);
                    let (owner, behind) = (owner_of(front), owner_of(back));
                    let is_back_indoor = behind.is_some();
                    // 軒のふところや下屋の小屋裏に接するだけの外壁の内側は、間仕切りではない
                    if behind.is_some_and(|o| !o.attic) {
                        back_indoor += area;
                    }
                    match owner {
                        Some(o) => {
                            let pieces = pieces.entry((o.storey, o.attic)).or_default();
                            match pieces.last_mut().filter(|p| p.span == piece.span) {
                                Some(p) => (0..2).for_each(|k| p.heights[k] += piece.heights[k]),
                                None => pieces.push(piece.clone()),
                            }
                        }
                        // 表が屋外で裏が屋内なら、角の順が逆
                        None if is_back_indoor => faces[w.face].reversed.0 += area,
                        None => outside.push((*at, area)),
                    }
                    let Owner { storey, attic } = owner.unwrap_or_else(|| by_height(b, at.y.0, gap));
                    let into = &mut storeys[storey];
                    let is_partition = role == FaceRole::Partition;
                    if attic {
                        into.attic_partition.0 += if is_partition { area } else { 0.0 };
                        faces[w.face].tops[storey].0 += area;
                    } else {
                        into.partition.0 += if is_partition { area } else { 0.0 };
                        faces[w.face].rooms[storey].0 += area;
                        rooms[storey] += area;
                    }
                });
            }
            // 縁が計算機の端数だけはみ出す分は許す
            let around: f64 = edges(&w.outline).map(|(a, b)| (a.x.0 - b.x.0).hypot(a.y.0 - b.y.0)).sum();
            let is_more = |area: f64, width: f64| area * 1e6 > around * width;
            // 裏も屋内なら、間仕切りの片面
            let divides = role == FaceRole::Partition || is_more(back_indoor, gap);
            for (storey, area) in storeys.iter_mut().zip(rooms) {
                storey.has_partition |= divides && is_more(area, SLIP);
            }
            found.push((outside, around * gap / 1e6));
            // 1つの階だけにある小さい面は、突き出しではない
            for ((storey, attic), pieces) in pieces.iter().filter(|_| pieces.len() > 1) {
                if let Some(by) = jutting(pieces, gap) {
                    let face = b.surfaces[w.face].id.clone();
                    strays.push(Stray { face, storey: *storey, attic: *attic, by });
                }
            }
        }
        let total = |parts: &[Part]| parts.iter().map(|p| p.1).sum::<f64>();
        let is_out = |k: usize| total(&found[k].0) > found[k].1;
        let mut wrong = Vec::new();
        for (k, w) in self.partitions.iter().enumerate().filter(|(k, _)| is_out(*k)) {
            // 数 mm ずらして二重に書き、もう一方が屋内にあれば、範囲の誤りではない
            let twins: Vec<&Upright> = (self.partitions.iter().enumerate())
                .filter(|(k, o)| {
                    let is_same = b.surfaces[o.face].role == b.surfaces[w.face].role;
                    is_same && copies[w.face].contains(&o.face) && !is_out(*k)
                })
                .map(|(_, o)| o)
                .collect();
            let is_near = |at: &Point| twins.iter().any(|o| self.is_beside(w, at, o));
            let is_twin = w.outline.iter().all(is_near);
            let is_spare = |at: &Point| is_twin && is_near(at);
            let parts: Vec<Part> = found[k].0.iter().filter(|(at, _)| !is_spare(at)).cloned().collect();
            if total(&parts) > found[k].1 {
                wrong.push((b.surfaces[w.face].id.clone(), SquareMeter(total(&parts))));
            }
        }
        (wrong, strays)
    }

    /// 線ごとに、両側の升の組と、共有する範囲
    fn sides(&self) -> Vec<Vec<([usize; 2], [f64; 2])>> {
        let mut on_line: Vec<Vec<(usize, f64, f64)>> = vec![Vec::new(); self.lines.len()];
        for (i, c) in self.cells.iter().enumerate() {
            for (k, line) in c.edges.iter().enumerate() {
                let Some(line) = *line else { continue };
                let ends = [k, (k + 1) % c.corners.len()].map(|k| self.lines[line].along(c.corners[k]));
                on_line[line].push((i, ends[0].min(ends[1]), ends[0].max(ends[1])));
            }
        }
        let pairs = |(line, sides): (usize, Vec<(usize, f64, f64)>)| {
            let (left, right): (Vec<_>, Vec<_>) =
                sides.into_iter().partition(|s| self.lines[line].distance(self.cells[s.0].center()) > 0.0);
            let shared = |&(a, a0, a1): &(usize, f64, f64)| {
                let of = move |&(c, c0, c1): &(usize, f64, f64)| ([a, c], [a0.max(c0), a1.min(c1)]);
                right.iter().map(of).filter(|(_, [low, high])| high > low).collect::<Vec<_>>()
            };
            left.iter().flat_map(shared).collect()
        };
        on_line.into_iter().enumerate().map(pairs).collect()
    }

    /// 同じ線の上の鉛直な面のうち `span` にある部分を、接する升 `cells` の空間ごとに分け、
    /// 升ごとの空間の番号、高さ、面積 m² を `add` に渡す
    fn upright_parts(
        &self,
        walls: &[&Upright],
        span: [f64; 2],
        cells: &[usize],
        mut add: impl FnMut(&Upright, &[Option<usize>], &Piece),
    ) {
        let Some(first) = walls.first() else { return };
        let l = &self.wall_lines[first.line];
        let cells: Vec<_> = cells.iter().map(|&c| self.of_cell[c].clone()).collect();
        let cuts = self.cuts(l, span, walls, cells.iter().cloned().flatten());
        for (from, to) in cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| b > a) {
            let s = (from + to) / 2.0;
            let at = l.point(s);
            // 高さは区切りの間でまっすぐ変わるので、中央の高さで面積が正しく求まる
            let z = |i: usize| self.sheets[i].at(at);
            // 端の高さは、中央と、端から 1/4 の所の高さから求める。上下の順は、端数で入れ替わらないよう中央だけで決める
            let quarter = (from + s) / 2.0;
            let sheets = cells.iter().cloned().flatten().filter_map(|i| self.spaces[i].above);
            let levels: Vec<[f64; 2]> =
                sheets.map(|i| [at, l.point(quarter)].map(|p| self.sheets[i].at(p))).collect();
            for w in walls {
                let beside = w.heights(quarter);
                for (k, (low, high)) in w.heights(s).into_iter().enumerate() {
                    let (low_beside, high_beside) = beside.get(k).copied().unwrap_or((low, high));
                    let bounds = levels.iter().copied().filter(|[v, _]| low < *v && *v < high);
                    let mut steps: Vec<[f64; 2]> = bounds.collect();
                    steps.extend([[low, low_beside], [high, high_beside]]);
                    steps.sort_by(|a, b| a[0].total_cmp(&b[0]));
                    for (a, c) in steps.iter().zip(steps.iter().skip(1)).filter(|(a, c)| c[0] > a[0]) {
                        let middle = (a[0] + c[0]) / 2.0;
                        let space = |cell: &std::ops::Range<usize>| {
                            let over = |i: &usize| self.spaces[*i].above.is_none_or(|s| z(s) > middle);
                            cell.clone().find(over)
                        };
                        let spaces: Vec<Option<usize>> = cells.iter().map(space).collect();
                        let [height, beside] = [0, 1].map(|k| c[k] - a[k]);
                        let heights = [2.0 * beside - height, 3.0 * height - 2.0 * beside];
                        add(w, &spaces, &Piece { at: Point::new(s, middle), span: [*from, *to], heights });
                    }
                }
            }
        }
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

/// 内壁と、裏どうしが向き合うほかの面か。1つの壁の外側と内側や、間仕切りの両面は、同じ所に書ける
fn are_back_to_back(a: &Face, b: &Face) -> bool {
    [a, b].iter().any(|f| f.role == FaceRole::Inner) && are_opposite(a, b)
}

/// 表と裏のある面どうしで、表が反対を向くか
fn are_opposite(a: &Face, b: &Face) -> bool {
    let [n, m] = [a, b].map(|f| normal(&f.corners()));
    let facing: f64 = (0..3).map(|k| n[k] * m[k]).sum();
    [a, b].iter().all(|f| f.role.has_sides()) && facing < 0.0
}

/// 鉛直な面の、線に沿う範囲で切り、床や屋根の面で区切った1片。上端と下端は直線
#[derive(Clone)]
struct Piece {
    /// 線に沿う位置と高さで表した中央
    at: Point,
    /// 線に沿う範囲
    span: [f64; 2],
    /// 範囲の始まりと終わりでの高さの幅 mm
    heights: [f64; 2],
}

impl Piece {
    fn area(&self) -> f64 {
        (self.span[1] - self.span[0]) * (self.heights[0] + self.heights[1]) / 2.0 / 1e6
    }
}

/// ほかの階に入った部分のうち、わずかに突き出しているものの長さ。線に沿って続く範囲ごとに確かめる
fn jutting(pieces: &[Piece], gap: f64) -> Option<f64> {
    let adjoins = |a: &Piece, b: &Piece| (b.span[0] - a.span[1]).abs() <= gap;
    // 1つの階を占める部分の横に、低い突き出しが続くことがある。高さの変わる所で分ける
    let is_level = |a: &Piece, b: &Piece| (b.heights[0] - a.heights[1]).abs() < SLIP;
    let runs = pieces.chunk_by(adjoins).flat_map(|run| {
        let width: f64 = run.iter().map(|p| p.span[1] - p.span[0]).sum();
        run.chunk_by(is_level)
            .map(move |part| part.iter().flat_map(|p| p.heights).fold(0.0, f64::max).min(width))
    });
    runs.filter(|by| *by > gap && *by < SLIP).max_by(f64::total_cmp)
}

/// 点から、多角形の縁までの、縦と横のずれの大きい方。縦にも横にもずらした写しと、
/// 1つの向きに同じだけはみ出す面を、同じ値で見分ける
fn distance(outline: &[Point], [x, y]: [f64; 2]) -> f64 {
    let to = |(a, b): (Point, Point)| {
        let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
        let (px, py) = (x - a.x.0, y - a.y.0);
        let at = |t: f64| (px - dx * t).abs().max((py - dy * t).abs());
        // 折れ線の最小は、端か、縦と横のずれが等しくなる所にある
        let equal = [(px - py) / (dx - dy), (px + py) / (dx + dy)].into_iter().filter(|t| t.is_finite());
        equal.map(|t| at(t.clamp(0.0, 1.0))).fold(at(0.0).min(at(1.0)), f64::min)
    };
    edges(outline).map(to).fold(f64::INFINITY, f64::min)
}

/// 両側が屋内の面では、小屋裏より部屋を、下の階より上の階を選ぶ
fn prefer(owner: &Owner) -> (bool, usize) {
    (!owner.attic, owner.storey)
}

/// 階の屋外床 `floors` を、外壁と柱の芯で囲まれたものと、そうでないもの(柱にも屋内の範囲 `indoor` にも当たらない角を添える)に分ける。
/// 続けて書いた面は1つの範囲とみなし、当たらない角のいちばん多い面から除きながら、残りを確かめ直す。
/// 持ち出したデッキの角を共有するだけの、囲まれた面を、一緒に除かないため
fn enclosed_outdoor(
    b: &Building,
    storey: usize,
    indoor: &Region,
    floors: Vec<usize>,
) -> (Vec<usize>, Vec<(usize, Option<Point>)>) {
    let mut enclosed = floors;
    let mut open = Vec::new();
    let gap = b.gap();
    // 短い束と、張り出しの下へ少し出た上の階の柱を除くため、階の高さの中央を通る柱だけを数える
    let [lower, upper] = b.storeys[storey].layers().map(|l| b.layer_range(l)[1].0);
    let middle = (lower + upper) / 2.0;
    let is_post = |m: &Member| {
        let [bottom, top] = m.range();
        bottom.0 <= middle && middle <= top.0
    };
    let posts: Vec<Point> = b.storey_columns(storey).filter(|m| is_post(m)).map(|m| m.from.at).collect();
    let is_held = |p: Point| {
        // 斜めの縁どうしが鋭く出合う屋内の隅も見落とさないように、まわりを1周して調べる
        let touches = |i: i32| {
            let (sin, cos) = (f64::from(i) * 5.0).to_radians().sin_cos();
            indoor.contains_point(p.x.0 + cos * 3.0 * gap, p.y.0 + sin * 3.0 * gap)
        };
        posts.iter().any(|c| c.same(p, gap)) || (0..72).any(touches)
    };
    // 合わせた外形の、柱も屋内もない角
    let loose = |floors: &[usize]| -> Vec<Point> {
        let range: Region = floors.iter().map(|&i| b.floors[i].outline.as_slice()).collect();
        // 縁の線分は続く限りつながっているので、向きの違う線分が出合う所が角になる。
        // `Area::corners` は、空きを囲む範囲を左右に分けた所も角に数えるので使わない
        let boundary = Area::of([&range], |[here]| here).boundary();
        let heading = |[p, q]: [Point; 2]| Bearing::between(p, q, b.eps);
        let is_bent = |one: Bearing, other: Bearing| one.cos(other) < STRAIGHT.to_radians().cos();
        let turns = |p: Point, at: usize| {
            let is_other = |s: &[Point; 2]| {
                s.iter().any(|q| q.same(p, gap))
                    && heading(*s).zip(heading(boundary[at])).is_some_and(|(a, b)| is_bent(a, b))
            };
            boundary.iter().any(is_other)
        };
        let ends = (0..boundary.len()).flat_map(|i| boundary[i].map(|p| (p, i)));
        ends.filter(|&(p, i)| turns(p, i) && !is_held(p)).map(|(p, _)| p).collect()
    };
    loop {
        let bad = loose(&enclosed);
        let of = |i: usize| -> Vec<Point> {
            let own = b.floors[i].outline.iter().copied();
            own.filter(|p| bad.iter().any(|q| q.same(*p, gap))).collect()
        };
        let most = enclosed.iter().map(|&i| of(i).len()).max().unwrap_or(0);
        if most == 0 {
            return (enclosed, open);
        }
        // 同じ数なら、除いたあとに残る角の少ないものから除き、角を共有するだけの面を巻き込まない
        let left = |i: usize| {
            let rest: Vec<usize> = enclosed.iter().copied().filter(|&o| o != i).collect();
            loose(&rest).len()
        };
        let worst = enclosed.iter().filter(|&&i| of(i).len() == most).map(|&i| (i, left(i)));
        let worst: Vec<(usize, usize)> = worst.collect();
        let least = worst.iter().map(|(_, n)| *n).min();
        let drop: Vec<usize> = worst.iter().filter(|(_, n)| Some(*n) == least).map(|(i, _)| *i).collect();
        enclosed.retain(|i| !drop.contains(i));
        open.extend(drop.into_iter().map(|i| (i, of(i).first().copied())));
    }
}

/// 屋内のどこにも接しない面(袖壁、ポーチの屋根など)の重さが入る階を、高さで決める
fn by_height(b: &Building, z: f64, gap: f64) -> Owner {
    let top = |s: usize| b.layers[b.storeys[s].upper_layer].beam_level.z.0;
    let storey = (0..b.storeys.len()).find(|&s| z <= top(s) + gap);
    Owner { storey: storey.unwrap_or(b.storeys.len() - 1), attic: storey.is_none() }
}

/// 投影が1本の線になれば、鉛直な面のある線。線をまとめると幅がなくなるので、すき間より細い投影も線とみなす
pub(crate) fn upright(plan: &[Point], gap: f64) -> Option<Line> {
    let far = |a: Point, b: Point| (a.x.0 - b.x.0).hypot(a.y.0 - b.y.0);
    // いちばん離れた2つの角を結ぶ
    let pairs = plan.iter().enumerate().flat_map(|(i, a)| plan[..i].iter().map(move |b| (*a, *b)));
    let (a, b) = pairs.max_by(|p, q| far(p.0, p.1).total_cmp(&far(q.0, q.1)))?;
    let line = Line::through(a, b, gap)?;
    plan.iter().all(|p| line.distance([p.x.0, p.y.0]).abs() <= gap).then_some(line)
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
fn open_height(low: f64, high: f64, blocked: &[(f64, f64)], gap: f64) -> Option<f64> {
    let mut at = low;
    for &(from, to) in blocked.iter().chain([&(high, high)]) {
        let end = from.min(high);
        if end - at > gap {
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

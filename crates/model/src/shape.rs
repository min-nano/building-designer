//! 部材の立体。3D表示と IFC が同じ形を使う。高さは設計GLから測る。

use crate::wall::{Layer, Placement, Role};
use crate::*;

pub type Vec3 = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Column,
    Beam,
    Panel,
    Brace,
    /// 壁の中に納まる、そのほかの部品
    Device,
    Slab,
}

/// 角材や板。材軸は start→end、断面は width(side の向き)× depth(up の向き)で、材軸が中心を通る。
/// 右手系で side = up × 材軸 とする。
#[derive(Debug, Clone, Serialize)]
pub struct Bar {
    /// 入力での場所(例 "floors.1.columns.C1")
    pub item: String,
    #[serde(flatten)]
    pub place: Place,
    /// 書かれた表(columns、walls、beams)と ID
    pub table: &'static str,
    pub id: String,
    pub kind: Kind,
    /// 同じ壁の要素の中での順番と、部品の名前([`Role::Device`] だけ)
    pub part: usize,
    pub part_name: &'static str,
    /// 含まれる高さ。0 = 1FL、1 = 2FL、2 = RFL
    pub level: usize,
    pub start: Vec3,
    pub end: Vec3,
    pub width: f64,
    pub depth: f64,
    pub up: Vec3,
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
pub fn add(a: Vec3, b: Vec3, k: f64) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i] * k)
}
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
pub fn unit(a: Vec3) -> Vec3 {
    let l = length(a);
    a.map(|v| v / l)
}

const Z: Vec3 = [0.0, 0.0, 1.0];

/// 入力での場所。`level` は 0 = 1階、1 = 2階、2 = 小屋
fn item(level: usize, table: &str, id: &str) -> String {
    if level < 2 { floor_item(level, table, id) } else { format!("roof.{table}.{id}") }
}

/// 柱の頂部を受ける横架材のせい。なければ 0。
fn beam_depth_over(b: &Building, level: usize, p: Point) -> f64 {
    b.beams_at(level).iter().filter(|g| on_segment(p, g.from, g.to)).map(|g| g.size[1].0).fold(0.0, f64::max)
}

/// 壁1枚分の枠
pub struct WallFrame {
    /// from 側の柱の内面と to 側の柱の内面(from からの距離)
    pub inner: [f64; 2],
    /// 下の横架材の天端と、上の横架材の下端
    pub z: [f64; 2],
    /// from → to の単位ベクトル
    pub along: Vec3,
    /// 屋外側(外周でない壁では仮に決めた側)の単位ベクトル
    pub outward: Vec3,
    /// 両端の柱の、壁に直交する方向の寸法の大きい方
    pub column_width: f64,
}

pub fn wall_frame(b: &Building, storey: usize, w: &Wall) -> WallFrame {
    let along = unit([w.to.x.0 - w.from.x.0, w.to.y.0 - w.from.y.0, 0.0]);
    let (a, n) = if w.direction == Direction::X { (0, 1) } else { (1, 0) };
    let column =
        |p: Point| b.columns_on(storey).find(|c| c.at.same(p)).map_or([0.0; 2], |c| c.size.map(|s| s.0));
    let (c0, c1) = (column(w.from), column(w.to));
    // 壁の中点から法線方向に少し動いた点が床の内側なら、反対側が屋外
    let normal = cross(along, Z);
    let mid = [(w.from.x.0 + w.to.x.0) / 2.0, (w.from.y.0 + w.to.y.0) / 2.0];
    let inside = geometry::inside(mid[0] + normal[0], mid[1] + normal[1], &b.floors[storey].outline);
    let outward = if inside { normal.map(|v| -v) } else { normal };
    let over = |p| beam_depth_over(b, storey + 1, p);
    WallFrame {
        inner: [c0[a] / 2.0, w.length().0 - c1[a] / 2.0],
        z: [b.levels.beam_top(storey).0, b.levels.beam_top(storey + 1).0 - over(w.from).max(over(w.to))],
        along,
        outward,
        column_width: c0[n].max(c1[n]),
    }
}

/// 壁の種類に渡す寸法
pub fn placement(b: &Building, storey: usize, w: &Wall) -> Placement {
    let f = wall_frame(b, storey, w);
    // 途中の柱の、壁に沿う位置と幅の半分
    let along = |p: Point| (p.x.0 - w.from.x.0) * f.along[0] + (p.y.0 - w.from.y.0) * f.along[1];
    let axis = usize::from(w.direction == Direction::Y);
    let mut between: Vec<(f64, f64)> = b
        .columns_on(storey)
        .filter(|c| on_segment(c.at, w.from, w.to) && !c.at.same(w.from) && !c.at.same(w.to))
        .map(|c| (along(c.at), c.size[axis].0 / 2.0))
        .collect();
    between.sort_by(|a, b| a.0.total_cmp(&b.0));
    let starts = std::iter::once(f.inner[0]).chain(between.iter().map(|(s, half)| s + half));
    let ends = between.iter().map(|(s, half)| s - half).chain(std::iter::once(f.inner[1]));
    let bays = starts.zip(ends).map(|(a, b)| [a, b]).filter(|[a, b]| b - a > EPS_MM).collect();
    Placement {
        length: w.length().0,
        storey_height: b.levels.storey_height(storey).0,
        beam_tops: [b.levels.beam_top(storey).0, b.levels.beam_top(storey + 1).0],
        inner: f.inner,
        bays,
        clear: f.z,
        column_width: f.column_width,
        foot: w.foot,
    }
}

/// 床以外の部材の立体
pub fn bars(b: &Building) -> Vec<Bar> {
    let mut out = Vec::new();
    for level in 0..3 {
        let top = b.levels.beam_top(level).0;
        for g in b.beams_at(level) {
            let z = top - g.size[1].0 / 2.0;
            let item = item(level, "beams", &g.id);
            out.push(Bar {
                place: b.place(&item),
                item,
                table: "beams",
                id: g.id.clone(),
                kind: Kind::Beam,
                part: 0,
                part_name: "",
                level,
                start: [g.from.x.0, g.from.y.0, z],
                end: [g.to.x.0, g.to.y.0, z],
                width: g.size[0].0,
                depth: g.size[1].0,
                up: Z,
            });
        }
    }
    for (storey, floor) in b.floors.iter().enumerate() {
        for c in &floor.columns {
            let head = if c.through { 2 } else { storey + 1 };
            let top = b.levels.beam_top(head).0 - beam_depth_over(b, head, c.at);
            let item = item(storey, "columns", &c.id);
            out.push(Bar {
                place: b.place(&item),
                item,
                table: "columns",
                id: c.id.clone(),
                kind: Kind::Column,
                part: 0,
                part_name: "",
                level: storey,
                start: [c.at.x.0, c.at.y.0, b.levels.beam_top(storey).0],
                end: [c.at.x.0, c.at.y.0, top],
                width: c.size[0].0,
                depth: c.size[1].0,
                up: [0.0, 1.0, 0.0],
            });
        }
        for w in &floor.walls {
            let Some(spec) = b.wall_spec(&w.spec) else { continue };
            let f = wall_frame(b, storey, w);
            let origin = [w.from.x.0, w.from.y.0, 0.0];
            let item = item(storey, "walls", &w.id);
            let place = b.place(&item);
            // 壁から離す向き。面材では張る側、ほかでは軸の正の側
            let face = spec.element.layer() == Layer::Face && w.side == Some(Side::Minus);
            let across = if w.direction == Direction::X { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
            let across = if face { across.map(|v| -v) } else { across };
            for (part, solid) in spec.element.solids(&placement(b, storey, w)).into_iter().enumerate() {
                let at = |[s, z]: [f64; 2]| add(add(add(origin, f.along, s), Z, z), across, solid.offset);
                let (start, end) = (at(solid.from), at(solid.to));
                let (kind, part_name, up) = match solid.role {
                    Role::Panel => (Kind::Panel, "", Z),
                    Role::Brace => (Kind::Brace, "", cross(unit(sub(end, start)), f.outward)),
                    Role::Device(name) => (Kind::Device, name, cross(unit(sub(end, start)), f.outward)),
                };
                out.push(Bar {
                    item: item.clone(),
                    place: place.clone(),
                    table: "walls",
                    id: w.id.clone(),
                    kind,
                    part,
                    part_name,
                    level: storey,
                    start,
                    end,
                    width: solid.thickness,
                    depth: solid.depth,
                    up,
                });
            }
        }
    }
    out
}

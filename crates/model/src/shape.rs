//! 部材の立体。3D表示と IFC が同じ形を使う。高さは設計GLから測る。

use crate::envelope::normal;
use crate::finish::finished;
use crate::trim::EndCut;
use crate::wall::{Layer, Placement, Role};
use crate::*;

pub type Vec3 = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Column,
    Beam,
    /// 柱にも横架材にも数えない斜めの部材
    Diagonal,
    Panel,
    Brace,
    /// 壁の中に納まる、そのほかの部品
    Device,
    Slab,
}

/// 角材、丸太、板。材軸は start→end、断面は width(side の向き)× depth(up の向き)で、材軸が中心を通る。
/// 右手系で side = up × 材軸 とする。
#[derive(Debug, Clone, Serialize)]
pub struct Bar {
    /// 入力での場所(例 "members.C1")
    pub item: String,
    #[serde(flatten)]
    pub place: Place,
    /// 書かれた表(members、walls)と ID
    pub table: &'static str,
    pub id: String,
    pub kind: Kind,
    /// 同じ壁の要素の中での順番
    pub part: usize,
    /// 線材の役割か、壁の部品の名前([`Role::Device`] と [`Role::Infill`] だけ)
    pub name: &'static str,
    /// 属する階([`Building::storey_levels`] の番号)。低い方の端で決める
    pub storey: usize,
    pub start: Vec3,
    pub end: Vec3,
    pub width: f64,
    pub depth: f64,
    pub up: Vec3,
    /// 線材と丸い棒の断面。`width` と `depth` は、これを囲む長方形になる。壁のほかの部品は長方形だけなので None
    pub section: Option<Section>,
    /// start と end の端を切る面。どちらも材軸に直交する面で終わる端は空
    pub cuts: [Vec<EndCut>; 2],
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
pub fn add(a: Vec3, b: Vec3, k: f64) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i] * k)
}
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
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

/// 高さ `z` に天端をそろえた横架材
fn beams_at(b: &Building, z: Mm) -> impl Iterator<Item = &Member> {
    let top = |m: &Member| match m.alignment {
        Alignment::Top => m.from.height.z,
        Alignment::Center => m.from.height.z + Mm(m.size()[1].0 / 2.0),
    };
    b.members.iter().filter(move |m| m.is_horizontal() && (top(m).0 - z.0).abs() <= b.eps)
}

/// 壁の上に載る横架材のせい。`along` は両端の柱の壁に沿う方向の寸法、`across` は直交する方向の寸法。
///
/// 両端の柱の面の間に、平面でかかる横架材を数える。壁と平行なものと、端の柱に載るものだけを見て、
/// 途中で壁の上の横架材に取り付くものは数えない。壁と平行なものがなければ、端の柱に載るものをすべて数える
fn beam_depth_over_wall(b: &Building, w: &Wall, along: [f64; 2], across: f64) -> f64 {
    // [壁に沿う位置, 壁に直交する位置]
    let flat = |p: Point| if w.direction == Direction::X { [p.x.0, p.y.0] } else { [p.y.0, p.x.0] };
    let mut ends = [(flat(w.from)[0], along[0] / 2.0), (flat(w.to)[0], along[1] / 2.0)];
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (low, high, n) = (ends[0].0 + ends[0].1, ends[1].0 - ends[1].1, flat(w.from)[1]);
    let eps = b.eps;
    let line = |m: &Member| [flat(m.from.at), flat(m.to.at)];
    let is_parallel = |m: &Member| (line(m)[0][1] - line(m)[1][1]).abs() <= b.eps;
    let on_end = |m: &Member| [w.from, w.to].iter().any(|p| on_segment(*p, m.from.at, m.to.at, b.eps));
    // 2つの長方形は、どちらの辺の向きに投影しても重なるときだけ重なる
    let is_inside = |m: &Member| {
        let ([[s, p], [t, q]], half) = (line(m), m.size()[0].0 / 2.0);
        let length = (t - s).hypot(q - p);
        let (dx, dy) = ((t - s) / length, (q - p) / length);
        let beam = [(s, p), (t, q)]
            .map(|(x, y)| [1.0, -1.0].map(|side| [x - side * dy * half, y + side * dx * half]))
            .concat();
        let room = [low, high].map(|x| [across, -across].map(|y| [x, n + y / 2.0])).concat();
        let range = |points: &[[f64; 2]], [x, y]: [f64; 2]| {
            let at = points.iter().map(|p| p[0] * x + p[1] * y);
            at.fold([f64::MAX, f64::MIN], |[low, high], v| [low.min(v), high.max(v)])
        };
        [[1.0, 0.0], [0.0, 1.0], [dx, dy], [-dy, dx]].into_iter().all(|axis| {
            let ([a, b], [c, d]) = (range(&beam, axis), range(&room, axis));
            b.min(d) - a.max(c) > eps
        })
    };
    // 柱どうしが重なる短い壁では、間に何もかからない
    let inside: Vec<&Member> = beams_at(b, w.top.z)
        .filter(|m| low < high && (is_parallel(m) || on_end(m)) && is_inside(m))
        .collect();
    let deepest = |beams: Vec<&Member>| beams.iter().map(|m| m.size()[1].0).fold(0.0, f64::max);
    if inside.iter().any(|m| is_parallel(m)) {
        deepest(inside)
    } else {
        deepest(beams_at(b, w.top.z).filter(|m| on_end(m)).collect())
    }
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
    /// 両端の柱の小径の、小さい方
    pub least_column: f64,
}

pub fn wall_frame(b: &Building, w: &Wall) -> WallFrame {
    let along = unit([w.to.x.0 - w.from.x.0, w.to.y.0 - w.from.y.0, 0.0]);
    let (a, n) = if w.direction == Direction::X { (0, 1) } else { (1, 0) };
    // 途中で継いでいれば、大きい方の寸法に合わせる
    let column = |p: Point| {
        let at = b.columns_between([w.bottom.z, w.top.z]).filter(|c| c.from.at.same(p, b.eps));
        at.map(Member::size).fold([0.0f64; 2], |s, c| [s[0].max(c[0].0), s[1].max(c[1].0)])
    };
    let (c0, c1) = (column(w.from), column(w.to));
    let least = |p: Point| {
        let at = b.columns_between([w.bottom.z, w.top.z]).filter(|c| c.from.at.same(p, b.eps));
        at.flat_map(Member::size).map(|v| v.0).fold(f64::INFINITY, f64::min)
    };
    // 壁の中点から法線方向に少し動いた点が床の内側なら、反対側が屋外
    let normal = cross(along, Z);
    let mid = [(w.from.x.0 + w.to.x.0) / 2.0, (w.from.y.0 + w.to.y.0) / 2.0];
    let sides =
        |r: &Region| [1.0, -1.0].map(|v| r.contains_point(mid[0] + v * normal[0], mid[1] + v * normal[1]));
    // 階の床に立つ壁は、外皮で決めた屋内の側を見る。床のない吹抜けも屋内、下屋の上は屋外。
    // 両側とも同じなら、床の範囲で決める
    let inside = match b.layer_of(w.bottom).map(|layer| sides(&b.covered(layer))) {
        Some([inside, other]) if inside != other => inside,
        _ => sides(&b.region_at_or_below(w.bottom))[0],
    };
    let outward = if inside { normal.map(|v| -v) } else { normal };
    WallFrame {
        inner: [c0[a] / 2.0, w.length().0 - c1[a] / 2.0],
        z: [w.bottom.z.0, w.top.z.0 - beam_depth_over_wall(b, w, [c0[a], c1[a]], c0[n].max(c1[n]))],
        along,
        outward,
        column_width: c0[n].max(c1[n]),
        least_column: least(w.from).min(least(w.to)),
    }
}

/// 壁の種類に渡す寸法
pub fn placement(b: &Building, w: &Wall) -> Placement {
    let f = wall_frame(b, w);
    // 途中の柱の、壁に沿う位置と幅の半分
    let along = |p: Point| (p.x.0 - w.from.x.0) * f.along[0] + (p.y.0 - w.from.y.0) * f.along[1];
    let axis = usize::from(w.direction == Direction::Y);
    let eps = b.eps;
    let mut between: Vec<(f64, f64)> = b
        .columns_between([w.bottom.z, w.top.z])
        .filter(|c| {
            on_segment(c.from.at, w.from, w.to, b.eps)
                && !c.from.at.same(w.from, b.eps)
                && !c.from.at.same(w.to, b.eps)
        })
        .map(|c| (along(c.from.at), c.size()[axis].0 / 2.0))
        .collect();
    between.sort_by(|a, b| a.0.total_cmp(&b.0));
    let starts = std::iter::once(f.inner[0]).chain(between.iter().map(|(s, half)| s + half));
    let ends = between.iter().map(|(s, half)| s - half).chain(std::iter::once(f.inner[1]));
    let bays = starts.zip(ends).map(|(a, b)| [a, b]).filter(|[a, b]| b - a > eps).collect();
    Placement {
        length: w.length().0,
        storey_height: w.top.z.0 - w.bottom.z.0,
        beam_tops: [w.bottom.z.0, w.top.z.0],
        inner: f.inner,
        bays,
        clear: f.z,
        column_width: f.column_width,
        least_column: f.least_column,
        foot: w.foot,
    }
}

/// 横架材の間が低すぎて、立体が壁の下端から上端までに納まらないか、つぶれるか
pub(crate) fn is_too_low(spec: &WallSpec, at: &Placement) -> bool {
    let [bottom, top] = at.beam_tops;
    let eps = round_off([bottom, top]);
    let inside = |z: f64| (bottom - eps..=top + eps).contains(&z);
    spec.element.solids(at).iter().any(|s| {
        let [along, rise] = [0, 1].map(|i| s.to[i] - s.from[i]);
        s.depth <= eps
            || along.hypot(rise) <= eps
            // 筋かいは傾くので、少なくとも断面のせいだけの高さが要る
            || (matches!(s.role, Role::Brace | Role::Rod) && rise < s.depth)
            || !(inside(s.from[1]) && inside(s.to[1]))
    })
}

/// 床以外の部材の立体
pub fn bars(b: &Building) -> Vec<Bar> {
    let mut out = Vec::new();
    for (m, trimmed) in b.members.iter().zip(&b.trimmed) {
        let item = format!("members.{}", m.id);
        let [width, depth] = m.size().map(|v| v.0);
        let [start, end] = trimmed.ends;
        out.push(Bar {
            place: b.place(&item),
            item,
            table: "members",
            id: m.id.clone(),
            kind: match m.role {
                MemberRole::Column => Kind::Column,
                MemberRole::Diagonal => Kind::Diagonal,
                MemberRole::Beam(_) => Kind::Beam,
            },
            part: 0,
            name: m.role.label(),
            storey: b.storey_of(m.low_high()[0].height),
            start,
            end,
            width,
            depth,
            up: trimmed.up,
            section: Some(m.section.clone()),
            cuts: trimmed.cuts.clone(),
        });
    }
    for w in &b.walls {
        let Some(spec) = b.wall_spec(&w.spec) else { continue };
        let f = wall_frame(b, w);
        let origin = [w.from.x.0, w.from.y.0, 0.0];
        let item = format!("walls.{}", w.id);
        let place = b.place(&item);
        // 壁から離す向き。面材では張る側、ほかでは軸の正の側
        let face = spec.element.layer() == Layer::Face && w.side == Some(Side::Minus);
        let across = if w.direction == Direction::X { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let across = if face { across.map(|v| -v) } else { across };
        for (part, solid) in spec.element.solids(&placement(b, w)).into_iter().enumerate() {
            let at = |[s, z]: [f64; 2]| add(add(add(origin, f.along, s), Z, z), across, solid.offset);
            let (start, end) = (at(solid.from), at(solid.to));
            let (kind, name, up) = match solid.role {
                Role::Panel => (Kind::Panel, "", Z),
                Role::Infill(name) => (Kind::Panel, name, Z),
                Role::Brace | Role::Rod => (Kind::Brace, "", cross(unit(sub(end, start)), f.outward)),
                Role::Device(name) => (Kind::Device, name, cross(unit(sub(end, start)), f.outward)),
            };
            out.push(Bar {
                item: item.clone(),
                place: place.clone(),
                table: "walls",
                id: w.id.clone(),
                kind,
                part,
                name,
                storey: b.storey_of(w.bottom),
                start,
                end,
                width: solid.thickness,
                depth: solid.depth,
                up,
                section: (solid.role == Role::Rod).then(|| {
                    let shape = SectionShape::Circle { diameter: Mm(solid.depth) };
                    Section { id: shape.label(), shape }
                }),
                cuts: [Vec::new(), Vec::new()],
            });
        }
    }
    out
}

/// 外壁、屋根、屋外床、内壁、間仕切壁の面の形。厚みのある面は、仕上げ面の位置
#[derive(Debug, Clone, Serialize)]
pub struct Panel {
    /// 入力での場所(例 "surfaces.S1")
    pub item: String,
    #[serde(flatten)]
    pub place: Place,
    pub id: String,
    pub role: &'static str,
    /// 角の位置。表から見て左回り
    pub corners: Vec<Vec3>,
    /// 三角形に分けたときの、角の番号。表から見て左回り
    pub triangles: Vec<[usize; 3]>,
    /// 角を書いた面の面積。重さに使う
    pub area: SquareMeter,
    /// 表と裏の区別があるか
    pub has_sides: bool,
}

pub fn panels(b: &Building) -> Vec<Panel> {
    let finished = finished(b);
    let panel = |id: &str, role: &'static str, base: Vec<Vec3>, has_sides: bool| {
        let item = format!("surfaces.{id}");
        let surface = finished.iter().find(|f| f.id == id);
        let area = SquareMeter(length(normal(&base)) / 2.0 / 1e6);
        let corners = surface.map_or(base, |f| f.surface.clone());
        let triangles = triangles(&corners);
        Panel { place: b.place(&item), item, id: id.to_string(), role, triangles, area, corners, has_sides }
    };
    let faces = b.surfaces.iter().map(|f| panel(&f.id, f.role.label(), f.corners(), f.role.has_sides()));
    let outdoors = b.floors.iter().filter(|f| f.role == FloorRole::Outdoor).map(|f| {
        let corners = f.outline.iter().map(|p| [p.x.0, p.y.0, f.height.z.0]).collect();
        panel(&f.id, f.role.label(), corners, true)
    });
    faces.chain(outdoors).collect()
}

/// 面を三角形に分ける。角の番号の組で返す
fn triangles(corners: &[Vec3]) -> Vec<[usize; 3]> {
    let n = normal(corners);
    // 面にいちばん直交する軸を落として、平面の多角形にする
    let drop = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).unwrap_or(2);
    let flat = |i: usize| [corners[i][(drop + 1) % 3], corners[i][(drop + 2) % 3]];
    let sign = n[drop].signum();
    let turn = |a: usize, b: usize, c: usize| {
        let [p, q, r] = [a, b, c].map(flat);
        ((q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])) * sign
    };
    let mut rest: Vec<usize> = (0..corners.len()).collect();
    let mut out = Vec::new();
    while rest.len() > 3 {
        let m = rest.len();
        let ear = (0..m).find(|&k| {
            let [a, b, c] = [rest[(k + m - 1) % m], rest[k], rest[(k + 1) % m]];
            let within = |p: usize| turn(a, b, p) >= 0.0 && turn(b, c, p) >= 0.0 && turn(c, a, p) >= 0.0;
            turn(a, b, c) > 0.0 && !rest.iter().any(|&p| ![a, b, c].contains(&p) && within(p))
        });
        // まっすぐ続く角しか残っていなければ、その角を除く
        let k = ear.unwrap_or(0);
        if ear.is_some() {
            out.push([rest[(k + m - 1) % m], rest[k], rest[(k + 1) % m]]);
        }
        rest.remove(k);
    }
    out.extend(<[usize; 3]>::try_from(rest));
    out
}

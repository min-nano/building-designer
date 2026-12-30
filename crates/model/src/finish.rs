//! 面の仕上げ面。角を書いた面を、厚みの分だけ表の側へずらした位置に作る。
//!
//! ずらしただけでは出隅や棟にすき間ができるので、辺を共有する面があれば、その仕上げ面と交わる所まで延び縮みさせる。
//! 外壁の上端のように、辺がほかの面の途中に突き当たる所では、その面(角を書いた面)で止める。

use crate::envelope::{FaceRole, normal};
use crate::shape::{Vec3, add, cross, dot, length, sub, unit};
use crate::{Building, FloorRole};

/// 平行とみなす、単位法線のなす角の正弦。これより平行に近い面とは、交わる所が遠くなるので延ばさない
const PARALLEL: f64 = 0.05;

/// これより鋭い角では、仕上げ面がとがって伸びるので、隣の面と交わる所まで延ばさない。ラジアン
const ACUTE: f64 = std::f64::consts::FRAC_PI_4;

/// 延ばしてよい長さの、厚み(隣の面と厚い方)に対する比。鋭い角で、仕上げ面がとがって伸びるのを防ぐ
const MAX_REACH: f64 = 4.0;

/// 面1枚の、角を書いた面と仕上げ面
#[derive(Debug, Clone)]
pub struct Finished {
    pub id: String,
    /// 外側の面(外壁、屋根、屋外床)か
    pub is_outer: bool,
    /// 角を書いた面。表から見て左回り。`surface` が段になる所では、同じ角が続く
    pub base: Vec<Vec3>,
    /// 仕上げ面。`base` と同じ順
    pub surface: Vec<Vec3>,
    /// 角を書いた面から仕上げ面までの、面に直角な向きの厚み
    pub offset: Vec3,
}

/// 平面。`n` は単位法線で、n・p = d
#[derive(Clone, Copy)]
struct Plane {
    n: Vec3,
    d: f64,
}

impl Plane {
    fn through(n: Vec3, p: Vec3) -> Self {
        Self { n, d: dot(n, p) }
    }
    fn distance(&self, p: Vec3) -> f64 {
        dot(self.n, p) - self.d
    }
}

struct Side {
    id: String,
    is_outer: bool,
    corners: Vec<Vec3>,
    base: Plane,
    thickness: f64,
    /// 同じ所にあるとみなす離れ mm。計算機の端数([`Building::gap`])
    near: f64,
}

impl Side {
    fn new(id: &str, is_outer: bool, corners: Vec<Vec3>, thickness: f64, near: f64) -> Self {
        let n = unit(normal(&corners));
        let base = Plane::through(n, corners[0]);
        Self { id: id.to_string(), is_outer, corners, base, thickness, near }
    }
    /// 仕上げ面のある平面
    fn surface(&self) -> Plane {
        Plane { d: self.base.d + self.thickness, ..self.base }
    }
    fn edge(&self, i: usize) -> [Vec3; 2] {
        [self.corners[i], self.corners[(i + 1) % self.corners.len()]]
    }
    /// 面の上の点か。縁から `near` までは外とする
    fn has_inside(&self, p: Vec3) -> bool {
        let n = self.base.n;
        let mut winding = 0.0_f64;
        let mut is_apart = true;
        for i in 0..self.corners.len() {
            let [a, b] = self.edge(i).map(|c| sub(c, p));
            is_apart &= gap(p, self.edge(i)) > self.near;
            winding += dot(cross(a, b), n).atan2(dot(a, b));
        }
        is_apart && self.base.distance(p).abs() <= self.near && winding.abs() > std::f64::consts::PI
    }
}

/// 点から線分までの距離
fn gap(p: Vec3, [a, b]: [Vec3; 2]) -> f64 {
    let v = sub(b, a);
    let t = (dot(sub(p, a), v) / dot(v, v)).clamp(0.0, 1.0);
    length(sub(p, add(a, v, t)))
}

/// 2つの辺が同じ線の上で重なる長さ
fn shared([a, b]: [Vec3; 2], [c, d]: [Vec3; 2], near: f64) -> f64 {
    let v = unit(sub(b, a));
    let off = |p: Vec3| length(sub(sub(p, a), v.map(|k| k * dot(sub(p, a), v))));
    if off(c) > near || off(d) > near {
        return 0.0;
    }
    let [s, t] = [c, d].map(|p| dot(sub(p, a), v));
    s.max(t).min(length(sub(b, a))) - s.min(t).max(0.0)
}

/// 3つの平面が交わる点
fn meet([a, b, c]: [Plane; 3]) -> Option<Vec3> {
    let [bc, ca, ab] = [cross(b.n, c.n), cross(c.n, a.n), cross(a.n, b.n)];
    let det = dot(a.n, bc);
    (det.abs() > PARALLEL * PARALLEL)
        .then(|| std::array::from_fn(|k| (bc[k] * a.d + ca[k] * b.d + ab[k] * c.d) / det))
}

/// 辺 `i` の所で、仕上げ面の縁を決める平面と、その面の厚み。隣の面がなければ、面に直交する平面
fn end(side: &Side, i: usize, all: &[Side]) -> (Plane, f64) {
    let edge = side.edge(i);
    let others = || {
        all.iter().filter(|o| !std::ptr::eq(*o, side) && o.is_outer == side.is_outer).filter(|o| {
            // 同じ平面で続く面とは、交わらない
            length(cross(o.base.n, side.base.n)) > PARALLEL
        })
    };
    let [a, b] = edge;
    // 屋外床と軒天のように、同じ辺に面がいくつも集まる所では、表の側から回って最初に当たる面とつなぐ
    let along = unit(sub(b, a));
    let into = |n: Vec3, along: Vec3| cross(n, along);
    let next = others().filter_map(|o| {
        let edges = (0..o.corners.len()).map(|k| (shared(edge, o.edge(k), side.near), o.edge(k)));
        let (overlap, [c, d]) = edges.max_by(|a, b| a.0.total_cmp(&b.0))?;
        let to = into(o.base.n, unit(sub(d, c)));
        let turn = dot(to, side.base.n).atan2(dot(to, into(side.base.n, along)));
        // 辺の向きが反対なら、裏どうし、表どうしがつながる
        let is_joined = dot(sub(d, c), along) < 0.0;
        let turn = if turn < 0.0 { turn + std::f64::consts::TAU } else { turn };
        // 軒先で屋根と水平な軒天が接するような鋭い縁は、面に直角に切る
        let is_sharp = is_joined && turn > std::f64::consts::TAU - ACUTE;
        (overlap > side.near && !is_sharp).then_some((o, (is_joined, overlap.round(), -turn)))
    });
    let order = |a: (bool, f64, f64), b: (bool, f64, f64)| {
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2))
    };
    if let Some((o, _)) = next.max_by(|a, b| order(a.1, b.1)) {
        return (o.surface(), o.thickness);
    }
    let middle = add(a, sub(b, a), 0.5);
    let flat = |o: &&Side| [a, b].iter().all(|p| o.base.distance(*p).abs() <= side.near);
    if let Some(o) = others().filter(flat).find(|o| o.has_inside(middle)) {
        // 屋根の裏に当たる外壁は角を書いた面まで、外壁の表に当たる軒天は仕上げ面まで
        let is_front = side.corners.iter().map(|p| o.base.distance(*p)).sum::<f64>() > 0.0;
        return (if is_front { o.surface() } else { o.base }, o.thickness);
    }
    (Plane::through(unit(cross(sub(b, a), side.base.n)), a), 0.0)
}

/// 面の角と、その仕上げ面の位置の組。隣の面の厚みが途中で変わる所では、1つの角から2点になる
fn corners(side: &Side, all: &[Side]) -> Vec<[Vec3; 2]> {
    let n = side.corners.len();
    let ends: Vec<(Plane, f64)> = (0..n).map(|i| end(side, i, all)).collect();
    let mut found = Vec::new();
    for (i, &base) in side.corners.iter().enumerate() {
        let plain = add(base, side.base.n, side.thickness);
        let [(a, s), (b, t)] = [ends[(i + n - 1) % n], ends[i]];
        // 薄い軒天も、厚い外壁の仕上げ面まで届かせる
        let [to, from] = [i + 1, i + n - 1].map(|k| unit(sub(side.corners[k % n], base)));
        let is_sharp = dot(to, from) > ACUTE.cos();
        let reach =
            if is_sharp { side.thickness } else { side.thickness.max(s).max(t) * MAX_REACH } + side.near;
        let at = |a: Plane, b: Plane| {
            let met = meet([side.surface(), a, b]);
            met.filter(|p| length(sub(*p, plain)) <= reach).unwrap_or(plain)
        };
        if length(cross(a.n, b.n)) > PARALLEL {
            found.push([base, at(a, b)]);
            continue;
        }
        // 辺の途中に書いた角。その位置で、両側の縁の平面までそれぞれ延ばす
        let across = |a: Plane| at(a, Plane::through(unit(cross(side.base.n, a.n)), plain));
        let (before, after) = (across(a), across(b));
        found.push([base, before]);
        // 平行に近い3つの平面の交点では、端数が [`meet`] の割る数の分だけ大きくなる
        if length(sub(before, after)) > side.near / (PARALLEL * PARALLEL) {
            found.push([base, after]);
        }
    }
    found
}

/// 厚みのある面の仕上げ面。面が書かれた順で、屋外床が後に続く
pub fn finished(b: &Building) -> Vec<Finished> {
    let near = b.gap();
    let faces = b.surfaces.iter().filter_map(|f| {
        let is_outer = f.role != FaceRole::Inner;
        Some(Side::new(&f.id, is_outer, f.corners(), f.thickness?.0, near))
    });
    let outdoors = b.floors.iter().filter(|f| f.role == FloorRole::Outdoor).filter_map(|f| {
        let mut corners: Vec<Vec3> = f.outline.iter().map(|p| [p.x.0, p.y.0, f.height.z.0]).collect();
        // 屋外床はいつも上が表なので、書いた順によらない
        if normal(&corners)[2] < 0.0 {
            corners.reverse();
        }
        Some(Side::new(&f.id, true, corners, f.thickness?.0, near))
    });
    let all: Vec<Side> = faces.chain(outdoors).collect();
    let finish = |s: &Side| {
        let [base, surface] = [0, 1].map(|k| corners(s, &all).iter().map(|c| c[k]).collect());
        let offset = s.base.n.map(|k| k * s.thickness);
        Finished { id: s.id.clone(), is_outer: s.is_outer, base, surface, offset }
    };
    all.iter().map(finish).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(id: &str, is_outer: bool, corners: Vec<Vec3>, thickness: f64) -> Side {
        Side::new(id, is_outer, corners, thickness, 1e-9)
    }

    fn surface(side: &Side, all: &[Side]) -> Vec<Vec3> {
        corners(side, all).iter().map(|c| c[1]).collect()
    }

    /// 南の壁の外へ、高さ 2800 で張り出すバルコニー。床と軒天と、上下の階の外壁が同じ辺に集まる
    #[test]
    fn faces_around_one_edge_meet_the_one_in_front() {
        let floor = vec![[0., -900., 2800.], [4000., -900., 2800.], [4000., 0., 2800.], [0., 0., 2800.]];
        let wall =
            |low: f64, high: f64| vec![[0., 0., low], [4000., 0., low], [4000., 0., high], [0., 0., high]];
        let mut soffit = floor.clone();
        soffit.reverse();
        for order in [[0, 1, 2, 3], [3, 2, 1, 0]] {
            let faces =
                [(&floor, 50.), (&soffit, 20.), (&wall(0., 2800.), 100.), (&wall(2800., 5500.), 100.)];
            let all = order.map(|i| side(&i.to_string(), true, faces[i].0.clone(), faces[i].1));
            let zs = |i: usize| {
                let found = surface(all.iter().find(|s| s.id == i.to_string()).unwrap(), &all);
                assert!(i < 2 || found.iter().all(|p| (p[1] + 100.).abs() < 1e-9));
                // バルコニーの床と軒天は、外壁の仕上げ面まで
                assert!(i > 1 || found.iter().any(|p| (p[1] + 100.).abs() < 1e-9));
                let z = found.iter().map(|p| p[2]);
                (z.clone().fold(f64::INFINITY, f64::min), z.fold(0.0, f64::max))
            };
            assert_eq!(
                [zs(0), zs(1), zs(2), zs(3)],
                [(2850., 2850.), (2780., 2780.), (0., 2780.), (2850., 5500.)]
            );
        }
        // 続いた1枚の外壁の途中に当たるときも、仕上げ面で止まる
        let all = [side("", true, soffit, 20.), side("", true, wall(0., 5500.), 100.)];
        assert_eq!(surface(&all[0], &all).iter().map(|p| p[1]).fold(-900., f64::max), -100.);
    }

    fn check(found: &[Vec3], expected: &[Vec3]) {
        assert_eq!(found.len(), expected.len());
        for (a, b) in found.iter().zip(expected) {
            assert!(length(sub(*a, *b)) < 1e-6, "{found:?} と {expected:?}");
        }
    }

    /// 南と東の外壁。東の壁の厚みは南と違う
    fn corner() -> [Side; 2] {
        let south = vec![[0., 0., 0.], [4000., 0., 0.], [4000., 0., 3000.], [0., 0., 3000.]];
        let east = vec![[4000., 0., 0.], [4000., 4000., 0.], [4000., 4000., 3000.], [4000., 0., 3000.]];
        [side("A", true, south, 100.0), side("B", true, east, 150.0)]
    }

    #[test]
    fn corners_written_along_an_edge_follow_the_edge() {
        let mut all = corner();
        let mut corners = all[0].corners.clone();
        corners.insert(2, [4000., 0., 1000.]);
        all[0] = side("A", true, corners, 100.0);
        let expected = [
            [0., -100., 0.],
            [4150., -100., 0.],
            [4150., -100., 1000.],
            [4150., -100., 3000.],
            [0., -100., 3000.],
        ];
        check(&surface(&all[0], &all), &expected);
    }

    /// 南の外壁は1枚で、東の外壁は高さ 1000 で厚みが 150 から 50 に変わる。角をどちら回りに見ても段になる
    #[test]
    fn a_step_in_the_next_wall_makes_a_step() {
        let [south, east] = corner();
        let mut outline = south.corners;
        outline.insert(2, [4000., 0., 1000.]);
        let part = |low: f64, high: f64, t: f64| {
            let z = [low, low, high, high];
            let corners = east.corners.iter().zip(z).map(|(c, z)| [c[0], c[1], z]).collect();
            side("", true, corners, t)
        };
        let all = [side("", true, outline, 100.0), part(0., 1000., 150.), part(1000., 3000., 50.)];
        let expected = [
            [0., -100., 0.],
            [4150., -100., 0.],
            [4150., -100., 1000.],
            [4050., -100., 1000.],
            [4050., -100., 3000.],
            [0., -100., 3000.],
        ];
        check(&surface(&all[0], &all), &expected);
        assert_eq!(corners(&all[0], &all)[2][0], corners(&all[0], &all)[3][0]);
    }

    #[test]
    fn walls_meet_at_an_outside_corner() {
        let all = corner();
        // 東の端だけが、東の壁の仕上げ面まで延びる
        let expected = [[0., -100., 0.], [4150., -100., 0.], [4150., -100., 3000.], [0., -100., 3000.]];
        check(&surface(&all[0], &all), &expected);
    }

    #[test]
    fn walls_shrink_at_an_inside_corner() {
        let mut all = corner();
        for s in &mut all {
            s.corners.reverse();
            *s = side("", true, s.corners.clone(), s.thickness);
        }
        let found = surface(&all[0], &all);
        let xs: Vec<f64> = found.iter().map(|p| p[0]).collect();
        assert_eq!(xs, [0., 3850., 3850., 0.], "{found:?}");
    }

    #[test]
    fn roofs_meet_at_the_ridge_and_stop_walls_at_their_underside() {
        // 勾配 3/4。厚み 100 の仕上げ面は、鉛直には 125 上がる
        let west = vec![[-400., 0., 2700.], [2000., 0., 4500.], [2000., 5000., 4500.], [-400., 5000., 2700.]];
        let east = vec![[2000., 0., 4500.], [4400., 0., 2700.], [4400., 5000., 2700.], [2000., 5000., 4500.]];
        let wall = vec![[0., 5000., 0.], [0., 1., 0.], [0., 1., 3000.], [0., 5000., 3000.]];
        let sides = [(west, 100.), (east, 100.), (wall, 80.)];
        let all = sides.map(|(corners, t)| side("", true, corners, t));
        assert!(all[0].base.n[2] > 0.0 && all[1].base.n[2] > 0.0 && all[2].base.n[0] < 0.0);
        let ridge = surface(&all[1], &all)[0];
        check(&[ridge], &[[2000., 0., 4625.]]);
        // 屋根は軒先で直角に終わる
        check(&[surface(&all[1], &all)[1]], &[[4460., 0., 2780.]]);
        // 外壁の上端は、80 外へ出た所の屋根の下端 3000 − 80×3/4
        check(&[surface(&all[2], &all)[3]], &[[-80., 5000., 2940.]]);
    }
}

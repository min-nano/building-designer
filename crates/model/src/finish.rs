//! 面の仕上げ面。角を書いた面を、厚みの分だけ表の側へずらした位置に作る。
//!
//! ずらしただけでは出隅や棟にすき間ができるので、辺を共有する面があれば、その仕上げ面と交わる所まで延び縮みさせる。
//! 外壁の上端のように、辺がほかの面の途中に突き当たる所では、その面(角を書いた面)で止める。

use crate::envelope::{FaceRole, normal};
use crate::shape::{Vec3, add, cross, dot, length, sub, unit};
use crate::{Building, FloorRole};

/// 同じ所にあるとみなす離れ mm。角を整数の mm に丸めて書けるようにする
const NEAR: f64 = crate::envelope::GAP;

/// 平行とみなす、単位法線のなす角の正弦。これより平行に近い面とは、交わる所が遠くなるので延ばさない
const PARALLEL: f64 = 0.05;

/// 延ばしてよい長さの、厚みに対する比。鋭い角で、仕上げ面がとがって伸びるのを防ぐ
const MAX_REACH: f64 = 4.0;

/// 面1枚の、角を書いた面と仕上げ面
#[derive(Debug, Clone)]
pub struct Finished {
    pub id: String,
    /// 外側の面(外壁、屋根、屋外床)か
    pub is_outer: bool,
    /// 角を書いた面。表から見て左回り
    pub base: Vec<Vec3>,
    /// 仕上げ面。`base` と同じ順
    pub surface: Vec<Vec3>,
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
}

impl Side {
    fn new(id: &str, is_outer: bool, corners: Vec<Vec3>, thickness: f64) -> Self {
        let n = unit(normal(&corners));
        let base = Plane::through(n, corners[0]);
        Self { id: id.to_string(), is_outer, corners, base, thickness }
    }
    /// 仕上げ面のある平面
    fn surface(&self) -> Plane {
        Plane { d: self.base.d + self.thickness, ..self.base }
    }
    fn edge(&self, i: usize) -> [Vec3; 2] {
        [self.corners[i], self.corners[(i + 1) % self.corners.len()]]
    }
    /// 面の上の点か。縁から `NEAR` までは外とする
    fn has_inside(&self, p: Vec3) -> bool {
        let n = self.base.n;
        let mut winding = 0.0_f64;
        let mut is_apart = true;
        for i in 0..self.corners.len() {
            let [a, b] = self.edge(i).map(|c| sub(c, p));
            is_apart &= gap(p, self.edge(i)) > NEAR;
            winding += dot(cross(a, b), n).atan2(dot(a, b));
        }
        is_apart && self.base.distance(p).abs() <= NEAR && winding.abs() > std::f64::consts::PI
    }
}

/// 点から線分までの距離
fn gap(p: Vec3, [a, b]: [Vec3; 2]) -> f64 {
    let v = sub(b, a);
    let t = (dot(sub(p, a), v) / dot(v, v)).clamp(0.0, 1.0);
    length(sub(p, add(a, v, t)))
}

/// 2つの辺が同じ線の上で重なる長さ
fn shared([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> f64 {
    let v = unit(sub(b, a));
    let off = |p: Vec3| length(sub(sub(p, a), v.map(|k| k * dot(sub(p, a), v))));
    if off(c) > NEAR || off(d) > NEAR {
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

/// 辺 `i` の所で、仕上げ面の縁を決める平面。隣の面がなければ、面に直交する平面
fn end(side: &Side, i: usize, all: &[Side]) -> Plane {
    let edge = side.edge(i);
    let others = || {
        all.iter().filter(|o| !std::ptr::eq(*o, side) && o.is_outer == side.is_outer).filter(|o| {
            // 同じ平面で続く面とは、交わらない
            length(cross(o.base.n, side.base.n)) > PARALLEL
        })
    };
    let overlap = |o: &Side| (0..o.corners.len()).map(|k| shared(edge, o.edge(k))).fold(0.0, f64::max);
    let next = others().map(|o| (o, overlap(o))).filter(|(_, l)| *l > NEAR);
    if let Some((o, _)) = next.max_by(|a, b| a.1.total_cmp(&b.1)) {
        return o.surface();
    }
    let [a, b] = edge;
    let middle = add(a, sub(b, a), 0.5);
    let flat = |o: &&Side| [a, b].iter().all(|p| o.base.distance(*p).abs() <= NEAR);
    if let Some(o) = others().filter(flat).find(|o| o.has_inside(middle)) {
        return o.base;
    }
    Plane::through(unit(cross(sub(b, a), side.base.n)), a)
}

fn surface(side: &Side, all: &[Side]) -> Vec<Vec3> {
    let n = side.corners.len();
    let ends: Vec<Plane> = (0..n).map(|i| end(side, i, all)).collect();
    let corner = |i: usize| {
        let plain = add(side.corners[i], side.base.n, side.thickness);
        let met = meet([side.surface(), ends[(i + n - 1) % n], ends[i]]);
        met.filter(|p| length(sub(*p, plain)) <= side.thickness * MAX_REACH + NEAR).unwrap_or(plain)
    };
    (0..n).map(corner).collect()
}

/// 厚みのある面の仕上げ面。面が書かれた順で、屋外床が後に続く
pub fn finished(b: &Building) -> Vec<Finished> {
    let faces = b.surfaces.iter().filter_map(|f| {
        let is_outer = f.role != FaceRole::Inner;
        Some(Side::new(&f.id, is_outer, f.corners(), f.thickness?.0))
    });
    let outdoors = b.floors.iter().filter(|f| f.role == FloorRole::Outdoor).filter_map(|f| {
        let mut corners: Vec<Vec3> = f.outline.iter().map(|p| [p.x.0, p.y.0, f.height.z.0]).collect();
        // 屋外床はいつも上が表なので、書いた順によらない
        if normal(&corners)[2] < 0.0 {
            corners.reverse();
        }
        Some(Side::new(&f.id, true, corners, f.thickness?.0))
    });
    let all: Vec<Side> = faces.chain(outdoors).collect();
    let finish = |s: &Side| Finished {
        id: s.id.clone(),
        is_outer: s.is_outer,
        base: s.corners.clone(),
        surface: surface(s, &all),
    };
    all.iter().map(finish).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        [Side::new("A", true, south, 100.0), Side::new("B", true, east, 150.0)]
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
            *s = Side::new("", true, s.corners.clone(), s.thickness);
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
        let all = sides.map(|(corners, t)| Side::new("", true, corners, t));
        assert!(all[0].base.n[2] > 0.0 && all[1].base.n[2] > 0.0 && all[2].base.n[0] < 0.0);
        let ridge = surface(&all[1], &all)[0];
        check(&[ridge], &[[2000., 0., 4625.]]);
        // 屋根は軒先で直角に終わる
        check(&[surface(&all[1], &all)[1]], &[[4460., 0., 2780.]]);
        // 外壁の上端は、80 外へ出た所の屋根の下端 3000 − 80×3/4
        check(&[surface(&all[2], &all)[3]], &[[-80., 5000., 2940.]]);
    }
}

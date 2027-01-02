//! 面の形から求める、最高の高さと、屋根の軒の出と勾配。どれも、いちばん大きい所の値にする。
//!
//! 長方形と仮定する集計では、最高の高さ、軒の出、勾配のどれが大きくなっても、ほかの値によらず、
//! 地震力に対する必要壁量は減らない。だから、項目ごとにいちばん大きい値を選べば、いちばん不利になる。

use crate::envelope::{Face, FaceRole, normal};
use crate::finish::finished;
use crate::{Area, Building, Point, Region};
use serde::Serialize;

/// 面の形から求めた値と、それを決めた面
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub value: f64,
    /// 面の id
    pub face: String,
}

/// 面の形から求めた値。決められなければ None
#[derive(Debug, Clone, Default, Serialize)]
pub struct RoofShape {
    /// 設計GLから、外側の面の仕上げ面のいちばん高い所まで m
    pub height: Option<Found>,
    /// 屋根の面の角から、いちばん近い外壁の線(屋内の範囲の縁)か柱の芯までの水平距離 mm。
    /// 出隅で √2 倍にならないように、線に直角な向きと平行な向きの大きい方で測る
    pub eaves: Option<Found>,
    /// 屋根の面の勾配。水平に対する高さの比
    pub slope: Option<Found>,
}

/// 面の形から求めた値を、計算に使うか。項目ごとに、値が入力されていなければ使う
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Auto {
    pub height: bool,
    /// 長方形と仮定する集計で使う
    pub eaves: bool,
    /// 長方形と仮定する集計で使う
    pub slope: bool,
}

/// これより急な屋根の面は、鉛直とみなす。勾配を入力できる上限と同じ
pub(crate) const STEEPEST: f64 = 10.0;

/// 同じ値なら、先に書かれた面にする。`near` は計算機の端数とみなす差
fn largest(values: impl Iterator<Item = (f64, String)>, near: f64) -> Option<Found> {
    let larger = |a: Found, b: Found| if b.value > a.value + near { b } else { a };
    values.map(|(value, face)| Found { value, face }).reduce(larger)
}

/// 面の形から求める。屋内が決まってから呼ぶ
pub(crate) fn shape(b: &Building) -> RoofShape {
    let outer = finished(b).into_iter().filter(|f| f.is_outer).map(|f| {
        let z = f.base.iter().chain(&f.surface).map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        (z / 1000.0, f.id)
    });
    let roofs = || b.surfaces.iter().enumerate().filter(|(_, f)| f.role == FaceRole::Roof);
    let gap = b.gap();
    let over: Option<Vec<_>> = roofs().map(|(i, f)| Some((eaves(b, i, f)?, f.id.clone()))).collect();
    RoofShape {
        height: largest(outer, gap / 1000.0),
        eaves: over.and_then(|v| largest(v.into_iter(), gap)),
        slope: largest(roofs().map(|(_, f)| (slope(f), f.id.clone())), 1e-9).filter(|s| s.value <= STEEPEST),
    }
}

fn slope(f: &Face) -> f64 {
    let n = normal(&f.corners());
    n[0].hypot(n[1]) / n[2].abs()
}

/// 屋根の面1枚の軒の出。外皮が書きかけで、測る階の屋内が決まらなければ None。`index` は [`Building::surfaces`] の番号
fn eaves(b: &Building, index: usize, f: &Face) -> Option<f64> {
    let plan: Vec<Point> = f.outline.iter().map(|e| e.at).collect();
    let covers = |i: usize| covers(&plan, &b.indoor(i), b.sliver().0);
    // 下屋の先にある2階の屋根を、1階の外壁から測らないように、屋根がかかる階だけを見る
    let tops = b.enclosure.iter().flat_map(|e| &e.faces[index].tops).enumerate();
    let mut storeys: Vec<usize> = tops.filter(|(_, a)| a.0 > b.sliver().0).map(|(i, _)| i).collect();
    if !storeys.iter().any(|&i| covers(i)) {
        // ポーチの屋根や庇。2階の床より少し高くても、1階の外壁に付くことがあるので、軒先が階の中ほどより低ければ、下の階とする
        let low = f.outline.iter().map(|e| e.height.z.0).fold(f64::INFINITY, f64::min);
        let middle =
            |i: usize| b.storeys[i].layers().map(|l| b.layers[l].beam_level.z.0).iter().sum::<f64>() / 2.0;
        let here = (1..b.storeys.len()).rev().find(|&i| low >= middle(i)).unwrap_or(0);
        if !covers(here) {
            storeys = vec![here];
        }
    }
    let indoor = storeys.iter().map(|&i| b.indoor(i)).fold(Region::default(), Region::joined);
    if indoor.is_empty() {
        return None;
    }
    let walls = Area::of([&indoor], |[here]| here).boundary();
    let posts: Vec<Point> = storeys.iter().flat_map(|&i| b.columns_on_plan(i)).map(|(p, _)| p).collect();
    let out = plan.iter().filter(|p| !indoor.contains_point(p.x.0, p.y.0));
    Some(out.map(|p| reach(*p, &walls, &posts, b.gap())).fold(0.0, f64::max))
}

/// 点から、いちばん近い外壁の線か柱の芯までの距離。距離は、その点にいちばん近い外壁の線の向きで測る。
/// 斜めの外壁の前の点を、隣の外壁の向きで測ると、外壁に直角な距離より短くなるため。
/// 角で2つの線が同じ近さなら、大きい方にする。`near` は計算機の端数とみなす差
fn reach(p: Point, walls: &[[Point; 2]], posts: &[Point], near: f64) -> f64 {
    let straight = |wall: &[Point; 2]| {
        let [along, off] = apart(p, *wall, *wall);
        along.hypot(off)
    };
    let nearest = walls.iter().map(straight).fold(f64::INFINITY, f64::min);
    let here = walls.iter().filter(|w| straight(w) <= nearest + near).map(|w| {
        let supports = posts.iter().map(|q| [*q; 2]).chain([*w]);
        supports.map(|s| distance(p, s, *w)).fold(f64::INFINITY, f64::min)
    });
    here.fold(0.0, f64::max)
}

/// 平面に映した屋根が、範囲に重なるか。どちらの辺も斜めでもよい
fn covers(plan: &[Point], indoor: &Region, sliver: f64) -> bool {
    let plan = [plan].into_iter().collect();
    Area::of([&plan, indoor], |[roof, here]| roof && here).area().0 > sliver
}

/// 点から線分までの、`wall` に直角な向きと平行な向きの距離の大きい方。`s` は `wall` そのものか、長さのない線分(柱)
fn distance(p: Point, s: [Point; 2], wall: [Point; 2]) -> f64 {
    let [along, off] = apart(p, s, wall);
    along.max(off)
}

/// 点から線分までの、`wall` に平行な向きと直角な向きの距離
fn apart(p: Point, [a, b]: [Point; 2], [from, to]: [Point; 2]) -> [f64; 2] {
    let (dx, dy) = (to.x.0 - from.x.0, to.y.0 - from.y.0);
    let [ux, uy] = [dx, dy].map(|v| v / dx.hypot(dy));
    let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
    let along = px * ux + py * uy;
    let length = (b.x.0 - a.x.0).hypot(b.y.0 - a.y.0);
    [(-along).max(along - length).max(0.0), (py * ux - px * uy).abs()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_is_not_measured_diagonally() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} と {b}");
        let p = Point::new;
        let wall = [p(0., 0.), p(3000., 0.)];
        let from = |q: Point, wall: [Point; 2]| distance(q, wall, wall);
        near(from(p(-455., -300.), wall), 455.);
        near(from(p(3100., -300.), wall), 300.);
        near(from(p(1000., -300.), [wall[1], wall[0]]), 300.);
        // 45 度の壁から直角に 500
        let d = 500. / std::f64::consts::SQRT_2;
        let slanted = [p(0., 0.), p(3000., 3000.)];
        near(from(p(1000. + d, 1000. - d), slanted), 500.);
        // 柱。近い外壁の向きで測る
        near(distance(p(400., -900.), [p(0., 0.); 2], wall), 900.);
        near(distance(p(d, -d), [p(0., 0.); 2], slanted), 500.);
    }

    #[test]
    fn a_slanted_wall_is_measured_squarely() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} と {b}");
        let p = Point::new;
        // 南の外壁から 45 度に折れて、東の外壁へ続く
        let walls =
            [[p(0., 0.), p(3000., 0.)], [p(3000., 0.), p(5000., 2000.)], [p(5000., 2000.), p(5000., 6000.)]];
        let posts = [p(3000., 0.), p(5000., 2000.), p(4000., 1000.)];
        let d = 500. / std::f64::consts::SQRT_2;
        // 折れた所、少し入った所、途中の柱の前と、そこから少しずれた所
        for along in [0., 100., 1000., 1100.] {
            near(reach(p(3000. + along + d, along - d), &walls, &posts, 1e-6), 500.);
        }
        // どの外壁からも 500 出した軒の角
        let t = 500. * std::f64::consts::FRAC_PI_8.tan();
        for q in [p(3000. + t, -500.), p(5500., 2000. - t), p(-500., -500.)] {
            near(reach(q, &walls, &posts, 1e-6), 500.);
        }
        // 外壁から離れて立つ柱
        let free = [p(3000. + 4. * d, -4. * d)];
        near(reach(p(3000. + 5. * d, -5. * d), &walls, &free, 1e-6), 500.);
    }

    #[test]
    fn a_roof_over_a_cut_corner_does_not_cover_the_rooms() {
        let p = Point::new;
        let rooms = [p(0., 0.), p(3000., 0.), p(5000., 2000.), p(5000., 6000.), p(0., 6000.)];
        let indoor: Region = [&rooms[..]].into_iter().collect();
        // 斜めに落とした角にだけかかる屋根と、それを屋内へ 100 ずらしたもの
        let cut = [p(3000., 0.), p(5000., 0.), p(5000., 2000.)];
        assert!(!covers(&cut, &indoor, 1e-6));
        assert!(covers(&cut.map(|q| p(q.x.0 - 100., q.y.0)), &indoor, 1e-6));
    }

    #[test]
    fn equal_values_name_the_first_face() {
        let v = [(1.0, "A"), (2.0, "B"), (2.0 + 1e-12, "C")].map(|(v, f)| (v, f.to_string()));
        assert_eq!(largest(v.into_iter(), 1e-9).unwrap().face, "B");
    }
}

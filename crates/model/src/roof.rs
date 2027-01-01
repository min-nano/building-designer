//! 面の形から求める、最高の高さと、屋根の軒の出と勾配。どれも、いちばん大きい所の値にする。
//!
//! 長方形と仮定する集計では、最高の高さ、軒の出、勾配のどれが大きくなっても、ほかの値によらず、
//! 地震力に対する必要壁量は減らない。だから、項目ごとにいちばん大きい値を選べば、いちばん不利になる。

use crate::envelope::{Face, FaceRole, normal};
use crate::finish::finished;
use crate::{Area, Building, Half, Point, Region, area};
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
    // 外皮が書きかけで屋内が決まらなければ、測る相手がない
    let has_rooms = (0..b.storeys.len()).any(|i| !b.indoor(i).is_empty());
    let over = roofs().filter(|_| has_rooms).map(|(i, f)| (eaves(b, i, f), f.id.clone()));
    RoofShape {
        height: largest(outer, gap / 1000.0),
        eaves: largest(over, gap),
        slope: largest(roofs().map(|(_, f)| (slope(f), f.id.clone())), 1e-9).filter(|s| s.value <= STEEPEST),
    }
}

fn slope(f: &Face) -> f64 {
    let n = normal(&f.corners());
    n[0].hypot(n[1]) / n[2].abs()
}

/// 屋根の面1枚の軒の出。`index` は [`Building::surfaces`] の番号
fn eaves(b: &Building, index: usize, f: &Face) -> f64 {
    let plan: Vec<Point> = f.outline.iter().map(|e| e.at).collect();
    let covers = |i: usize| covers(&plan, &b.indoor(i), b.sliver().0);
    let walls = |storeys: &[usize]| -> Vec<[Point; 2]> {
        let indoor = storeys.iter().map(|&i| b.indoor(i)).fold(Region::default(), Region::joined);
        Area::of([&indoor], |[here]| here).boundary()
    };
    let nearest =
        |p: Point, to: &[[Point; 2]]| to.iter().map(|s| distance(p, *s)).fold(f64::INFINITY, f64::min);
    // 下屋の先にある2階の屋根を、1階の外壁から測らないように、屋根がかかる階だけを見る
    let tops = b.enclosure.iter().flat_map(|e| &e.faces[index].tops).enumerate();
    let mut storeys: Vec<usize> = tops.filter(|(_, a)| a.0 > b.sliver().0).map(|(i, _)| i).collect();
    let touches = |i: usize| plan.iter().any(|p| nearest(*p, &walls(&[i])) <= b.gap());
    if !storeys.iter().any(|&i| covers(i) || touches(i)) {
        // 屋内にかからず、外壁にも付かない、ポーチの屋根など。重さが入る階は高さだけで決まり、支える階とは限らないので、
        // 真下に屋内がない階をすべて見る
        storeys = (0..b.storeys.len()).filter(|&i| !covers(i)).collect();
    }
    let posts = storeys.iter().flat_map(|&i| b.columns_on_plan(i)).map(|(p, _)| [p, p]);
    let to: Vec<[Point; 2]> = walls(&storeys).into_iter().chain(posts).collect();
    let is_out = |p: &&Point| !storeys.iter().any(|&i| b.indoor(i).contains_point(p.x.0, p.y.0));
    plan.iter().filter(is_out).map(|p| nearest(*p, &to)).fold(0.0, f64::max)
}

/// 平面に映した屋根が、範囲に重なるか
fn covers(plan: &[Point], indoor: &Region, sliver: f64) -> bool {
    Area::of([indoor], |[here]| here).rectangles().iter().any(|r| {
        let side = |by_x, at, upper| Half { by_x, at, upper };
        let sides = [
            side(true, r.low.x, true),
            side(true, r.high.x, false),
            side(false, r.low.y, true),
            side(false, r.high.y, false),
        ];
        area(&sides.iter().fold(plan.to_vec(), |p, s| s.clip(&p))).0 > sliver
    })
}

/// 点から線分までの、線分に直角な向きと平行な向きの距離の大きい方。長さのない線分では、X方向とY方向
fn distance(p: Point, [a, b]: [Point; 2]) -> f64 {
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    let length = dx.hypot(dy);
    let [ux, uy] = if length > 0.0 { [dx / length, dy / length] } else { [1.0, 0.0] };
    let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
    let along = px * ux + py * uy;
    let past = (-along).max(along - length).max(0.0);
    past.max((py * ux - px * uy).abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_is_not_measured_diagonally() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} と {b}");
        let p = Point::new;
        let wall = [p(0., 0.), p(3000., 0.)];
        near(distance(p(-455., -300.), wall), 455.);
        near(distance(p(3100., -300.), wall), 300.);
        near(distance(p(1000., -300.), [wall[1], wall[0]]), 300.);
        // 45 度の壁から直角に 500
        let d = 500. / std::f64::consts::SQRT_2;
        near(distance(p(1000. + d, 1000. - d), [p(0., 0.), p(3000., 3000.)]), 500.);
        // 柱
        near(distance(p(400., -900.), [p(0., 0.); 2]), 900.);
    }

    #[test]
    fn equal_values_name_the_first_face() {
        let v = [(1.0, "A"), (2.0, "B"), (2.0 + 1e-12, "C")].map(|(v, f)| (v, f.to_string()));
        assert_eq!(largest(v.into_iter(), 1e-9).unwrap().face, "B");
    }
}

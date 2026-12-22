use crate::EPS_MM;
use crate::units::{Mm, SquareMeter};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub x: Mm,
    pub y: Mm,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x: Mm(x), y: Mm(y) }
    }
    pub fn same(self, o: Self) -> bool {
        (self.x.0 - o.x.0).abs() < EPS_MM && (self.y.0 - o.y.0).abs() < EPS_MM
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
pub fn on_segment(p: Point, a: Point, b: Point) -> bool {
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    let len = dx.hypot(dy);
    if len < EPS_MM {
        return p.same(a);
    }
    let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
    let t = (px * dx + py * dy) / len;
    (px * dy - py * dx).abs() / len < EPS_MM && t > -EPS_MM && t < len + EPS_MM
}

/// 線分の全体が多角形の1つの辺の上にあるか
pub fn on_edge(a: Point, b: Point, polygon: &[Point]) -> bool {
    edges(polygon).any(|(p, q)| on_segment(a, p, q) && on_segment(b, p, q))
}

/// 点が多角形の内側にあるか(辺の上は対象にしない)
pub(crate) fn inside(x: f64, y: f64, polygon: &[Point]) -> bool {
    edges(polygon).filter(|(a, b)| (a.y.0 > y) != (b.y.0 > y)).fold(false, |odd, (a, b)| {
        let cross = a.x.0 + (y - a.y.0) / (b.y.0 - a.y.0) * (b.x.0 - a.x.0);
        odd ^ (x < cross)
    })
}

/// 辺が軸に平行な多角形どうしで、inner が outer からはみ出さないか。
/// 全頂点の座標で区切った升目ごとに調べる。
pub fn contains_region(outer: &[Point], inner: &[Point]) -> bool {
    let cuts = |f: fn(&Point) -> f64| {
        let mut v: Vec<f64> = outer.iter().chain(inner).map(f).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < EPS_MM);
        v
    };
    let (xs, ys) = (cuts(|p| p.x.0), cuts(|p| p.y.0));
    xs.windows(2).all(|x| {
        ys.windows(2).all(|y| {
            let (cx, cy) = ((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0);
            !inside(cx, cy, inner) || inside(cx, cy, outer)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn poly(p: &[(f64, f64)]) -> Vec<Point> {
        p.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    #[test]
    fn area_of_l_shape() {
        let l = poly(&[(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 3000.), (0., 3000.)]);
        assert!((area(&l).0 - 10.0).abs() < 1e-12);
    }

    #[test]
    fn region_must_not_stick_out_of_a_notch() {
        let l = poly(&[(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 4000.), (0., 4000.)]);
        assert!(contains_region(&l, &poly(&[(0., 0.), (2000., 0.), (2000., 4000.), (0., 4000.)])));
        // 4つの角のうち3つは内側だが、切り欠きの部分がはみ出す
        assert!(!contains_region(&l, &poly(&[(0., 0.), (4000., 0.), (4000., 4000.), (0., 4000.)])));
        assert!(contains_region(&l, &l));
    }

    #[test]
    fn wall_on_outline() {
        let sq = poly(&[(0., 0.), (3640., 0.), (3640., 3640.), (0., 3640.)]);
        assert!(on_edge(Point::new(910., 0.), Point::new(0., 0.), &sq));
        assert!(!on_edge(Point::new(910., 0.), Point::new(910., 910.), &sq));
    }
}

//! 柱が負担する床面積。階の範囲を、いちばん近い柱に割り振る。
//!
//! 隣り合う柱を結ぶ線の垂直二等分線で範囲を区切ることと同じになる。横架材の架け方は考えない。

use crate::joints::{around, probes};
use bd_model::units::SquareMeter;
use bd_model::{Area, Building, Point, Region, Trapezoid};
use serde::Serialize;

/// 柱1本が負担する範囲
#[derive(Debug, Clone, Serialize)]
pub struct LoadCell {
    /// 柱の位置
    pub position: Point,
    pub area: SquareMeter,
    /// 範囲を覆う、重ならない凸な多角形
    pub outlines: Vec<Vec<Point>>,
    /// 範囲の図心。面積がなければ柱の位置
    pub center: Point,
    /// 外壁に面する柱か
    pub is_outer: bool,
}

/// 1つの階の割り振り
#[derive(Debug, Clone, Serialize)]
pub struct LoadAreas {
    /// 割り振る範囲を覆う、重ならない長方形・台形・三角形
    pub parts: Vec<Trapezoid>,
    /// 範囲の縁
    pub boundary: Vec<[Point; 2]>,
    /// 柱どうしの境
    pub lines: Vec<[Point; 2]>,
    pub cells: Vec<LoadCell>,
    /// 割り振る範囲の面積
    pub area: SquareMeter,
}

impl LoadAreas {
    /// 階の屋内(床面積に入れる屋外床と、1階では2階が張り出した所も)を、`columns` の位置に割り振る。
    /// 範囲の外にある柱には割り振らず、結果にも入れない
    pub(crate) fn of(b: &Building, storey: usize, columns: impl Iterator<Item = Point>) -> Self {
        let above: Vec<Region> = (storey..2).map(|i| b.with_outdoor(i)).collect();
        let empty = Region::default();
        // 屋外床に面する外壁の下の柱も、外周の柱とする
        let inside: Vec<Region> = (storey..2).map(|i| b.indoor(i)).collect();
        let [here, upper] = [above.first(), above.get(1)].map(|r| r.unwrap_or(&empty));
        let area = Area::of([here, upper], |[a, b]| a || b);
        // 境の角は、垂直二等分線の交点として求めるので、外皮の交点と同じだけ端数が増える
        let gap = b.gap();
        let mut positions: Vec<Point> = Vec::new();
        for p in columns {
            let is_held = around(here, p).iter().chain(&around(upper, p)).any(|v| *v);
            if is_held && !positions.iter().any(|o| o.same(p, b.eps)) {
                positions.push(p);
            }
        }
        let (parts, mut lines, mut cells) = (area.pieces(), Vec::new(), Vec::new());
        for (i, &p) in positions.iter().enumerate() {
            let mut outlines = Vec::new();
            let (mut whole, mut moment) = (0.0, [0.0; 2]);
            for r in &parts {
                let mut cell = r.corners().to_vec();
                for q in positions.iter().filter(|q| **q != p) {
                    cell = nearer(&cell, p, *q);
                }
                let (size, center) = size(&cell);
                if size == 0.0 {
                    continue;
                }
                whole += size;
                moment = [moment[0] + size * center.x.0, moment[1] + size * center.y.0];
                // 境は、番号の小さい方の柱の側からだけ拾う
                let is_even = |e: Point| {
                    positions[i + 1..].iter().map(move |q| (distance(e, *q) - distance(e, p)).abs() <= gap)
                };
                for (a, b) in edges(&cell).filter(|(a, b)| distance(*a, *b) > gap) {
                    if is_even(a).zip(is_even(b)).any(|(a, b)| a && b) {
                        lines.push([a, b]);
                    }
                }
                outlines.push(cell);
            }
            // 1階では、上に2階がない所との境にも2階の外壁が載る
            let is_open =
                |q: &Point| !here.contains_point(q.x.0, q.y.0) && !upper.contains_point(q.x.0, q.y.0);
            let is_out = probes(&[here, upper], p).iter().any(is_open);
            let is_outer =
                is_out || is_edge(here, p) || inside.iter().any(|r| is_edge(r, p)) || is_edge(upper, p);
            cells.push(LoadCell {
                position: p,
                outlines,
                area: SquareMeter(whole / 1e6),
                center: if whole > 0.0 { Point::new(moment[0] / whole, moment[1] / whole) } else { p },
                is_outer,
            });
        }
        Self { parts, boundary: area.boundary(), lines, cells, area: area.area() }
    }

    /// `p` にある柱の範囲
    pub(crate) fn at(&self, p: Point, eps: f64) -> Option<&LoadCell> {
        self.cells.iter().find(|c| c.position.same(p, eps))
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x.0 - b.x.0).hypot(a.y.0 - b.y.0)
}

/// 点が範囲の縁にあるか
fn is_edge(region: &Region, p: Point) -> bool {
    let inside = around(region, p);
    inside.contains(&true) && inside.contains(&false)
}

fn edges(polygon: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    polygon.iter().copied().zip(polygon.iter().copied().cycle().skip(1))
}

/// 凸な多角形のうち、`q` より `p` に近い部分
fn nearer(polygon: &[Point], p: Point, q: Point) -> Vec<Point> {
    let (dx, dy) = (q.x.0 - p.x.0, q.y.0 - p.y.0);
    let (mx, my) = ((p.x.0 + q.x.0) / 2.0, (p.y.0 + q.y.0) / 2.0);
    // 垂直二等分線から q の側へ出た距離(に比例する値)
    let over = |a: Point| (a.x.0 - mx) * dx + (a.y.0 - my) * dy;
    let mut out = Vec::new();
    for (a, b) in edges(polygon) {
        let (u, v) = (over(a), over(b));
        if u <= 0.0 {
            out.push(a);
        }
        if (u < 0.0 && v > 0.0) || (u > 0.0 && v < 0.0) {
            let t = u / (u - v);
            out.push(Point::new(a.x.0 + (b.x.0 - a.x.0) * t, a.y.0 + (b.y.0 - a.y.0) * t));
        }
    }
    out
}

/// 多角形の面積 mm² と図心。面積がなければ 0 と原点
fn size(polygon: &[Point]) -> (f64, Point) {
    let Some(&o) = polygon.first() else { return (0.0, Point::new(0.0, 0.0)) };
    let (mut twice, mut x, mut y) = (0.0, 0.0, 0.0);
    // 桁落ちを避けるため、最初の角を原点にする
    for (a, b) in edges(polygon) {
        let (ax, ay, bx, by) = (a.x.0 - o.x.0, a.y.0 - o.y.0, b.x.0 - o.x.0, b.y.0 - o.y.0);
        let cross = ax * by - bx * ay;
        twice += cross;
        x += (ax + bx) * cross;
        y += (ay + by) * cross;
    }
    if twice.abs() < 1e-9 {
        return (0.0, Point::new(0.0, 0.0));
    }
    (twice.abs() / 2.0, Point::new(o.x.0 + x / (3.0 * twice), o.y.0 + y / (3.0 * twice)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_shared_by_the_nearest() {
        let p = Point::new;
        let square = [p(0.0, 0.0), p(1000.0, 0.0), p(1000.0, 1000.0), p(0.0, 1000.0)];
        // 斜めに向かい合う柱では、対角線で分かれる
        let half = nearer(&square, p(0.0, 0.0), p(1000.0, 1000.0));
        let (area, center) = size(&half);
        assert!((area - 5e5).abs() < 1e-6);
        assert!((center.x.0 - 1000.0 / 3.0).abs() < 1e-9 && (center.y.0 - 1000.0 / 3.0).abs() < 1e-9);
        // 遠い柱には何も残らない
        assert!(size(&nearer(&square, p(3000.0, 0.0), p(500.0, 0.0))).0 < 1e-6);
        assert_eq!(size(&[]).0, 0.0);
    }
}

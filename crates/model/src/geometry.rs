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

/// 点が多角形の内側にあるか(辺の上は対象にしない)
fn inside(x: f64, y: f64, polygon: &[Point]) -> bool {
    edges(polygon).filter(|(a, b)| (a.y.0 > y) != (b.y.0 > y)).fold(false, |odd, (a, b)| {
        let cross = a.x.0 + (y - a.y.0) / (b.y.0 - a.y.0) * (b.x.0 - a.x.0);
        odd ^ (x < cross)
    })
}

/// 辺が軸に平行な多角形を合わせた範囲。隣り合う床を1つの外形として扱う
#[derive(Debug, Clone, Default)]
pub struct Region<'a>(Vec<&'a [Point]>);

impl<'a> FromIterator<&'a [Point]> for Region<'a> {
    fn from_iter<T: IntoIterator<Item = &'a [Point]>>(polygons: T) -> Self {
        Self(polygons.into_iter().collect())
    }
}

/// 全頂点の座標で平面を区切った升目
struct Cells {
    xs: Vec<f64>,
    ys: Vec<f64>,
}

impl Cells {
    fn new<'a>(polygons: impl Iterator<Item = &'a [Point]> + Clone) -> Self {
        let cuts = |of: fn(&Point) -> f64| {
            let mut v: Vec<f64> = polygons.clone().flatten().map(of).collect();
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() < EPS_MM);
            v
        };
        Self { xs: cuts(|p| p.x.0), ys: cuts(|p| p.y.0) }
    }
    fn size(&self) -> [usize; 2] {
        [&self.xs, &self.ys].map(|v| v.len().saturating_sub(1))
    }
    fn all(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        let [nx, ny] = self.size();
        (0..nx).flat_map(move |i| (0..ny).map(move |j| [i, j]))
    }
    fn center(&self, [i, j]: [usize; 2]) -> [f64; 2] {
        [(self.xs[i] + self.xs[i + 1]) / 2.0, (self.ys[j] + self.ys[j + 1]) / 2.0]
    }
    /// 4つの隣の升と、間の辺の長さ。升目の外なら None
    fn neighbours(&self, [i, j]: [usize; 2]) -> [(Option<[usize; 2]>, f64); 4] {
        let [nx, ny] = self.size();
        let (dx, dy) = (self.xs[i + 1] - self.xs[i], self.ys[j + 1] - self.ys[j]);
        [
            (i.checked_sub(1).map(|i| [i, j]), dy),
            ((i + 1 < nx).then_some([i + 1, j]), dy),
            (j.checked_sub(1).map(|j| [i, j]), dx),
            ((j + 1 < ny).then_some([i, j + 1]), dx),
        ]
    }
}

impl Region<'_> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn contains_point(&self, x: f64, y: f64) -> bool {
        self.0.iter().any(|p| inside(x, y, p))
    }
    /// 面積の合計。多角形どうしは重ならないものとする
    pub fn area(&self) -> SquareMeter {
        SquareMeter(self.0.iter().map(|p| area(p).0).sum())
    }
    fn cells(&self) -> (Cells, impl Fn([usize; 2]) -> bool) {
        let cells = Cells::new(self.0.iter().copied());
        let filled: Vec<Vec<bool>> = (0..cells.size()[0])
            .map(|i| {
                let at = |j| cells.center([i, j]);
                (0..cells.size()[1]).map(|j| self.contains_point(at(j)[0], at(j)[1])).collect()
            })
            .collect();
        (cells, move |[i, j]: [usize; 2]| filled[i][j])
    }
    /// 合わせた範囲の周長。隣り合う多角形の間の辺は数えない
    pub fn perimeter(&self) -> Mm {
        let (cells, filled) = self.cells();
        let around = cells.all().filter(|c| filled(*c)).flat_map(|c| cells.neighbours(c));
        around.filter(|(next, _)| !next.is_some_and(&filled)).map(|(_, length)| Mm(length)).sum()
    }
    /// 範囲を、自身と `other` の辺で区切った升目に分ける。中心、面積、範囲の外に面する辺の長さ
    pub fn pieces(&self, other: &Region) -> Vec<([f64; 2], SquareMeter, Mm)> {
        let cells = Cells::new(self.0.iter().chain(&other.0).copied());
        let filled = |c: [usize; 2]| {
            let [x, y] = cells.center(c);
            self.contains_point(x, y)
        };
        let piece = |c: [usize; 2]| {
            let outer = cells.neighbours(c).into_iter().filter(|(next, _)| !next.is_some_and(filled));
            let [i, j] = c;
            let area = (cells.xs[i + 1] - cells.xs[i]) * (cells.ys[j + 1] - cells.ys[j]) / 1e6;
            (cells.center(c), SquareMeter(area), outer.map(|(_, length)| Mm(length)).sum())
        };
        cells.all().filter(|c| filled(*c)).map(piece).collect()
    }
    /// まわりを囲まれた、範囲の外の部分があるか
    pub fn has_hole(&self) -> bool {
        let (cells, filled) = self.cells();
        let edge = |c: &[usize; 2]| cells.neighbours(*c).iter().any(|(next, _)| next.is_none());
        let mut open: Vec<[usize; 2]> = cells.all().filter(|c| !filled(*c) && edge(c)).collect();
        let mut reached = open.clone();
        while let Some(c) = open.pop() {
            for next in cells.neighbours(c).into_iter().filter_map(|(next, _)| next) {
                if !filled(next) && !reached.contains(&next) {
                    reached.push(next);
                    open.push(next);
                }
            }
        }
        cells.all().any(|c| !filled(c) && !reached.contains(&c))
    }
    /// `inner` がこの範囲からはみ出さないか
    pub fn contains(&self, inner: &Region) -> bool {
        let cells = Cells::new(self.0.iter().chain(&inner.0).copied());
        cells
            .all()
            .map(|c| cells.center(c))
            .all(|[x, y]| !inner.contains_point(x, y) || self.contains_point(x, y))
    }
    pub fn overlaps(&self, other: &Region) -> bool {
        let cells = Cells::new(self.0.iter().chain(&other.0).copied());
        cells
            .all()
            .map(|c| cells.center(c))
            .any(|[x, y]| self.contains_point(x, y) && other.contains_point(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn poly(p: &[(f64, f64)]) -> Vec<Point> {
        p.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn region<'a>(polygons: &[&'a [Point]]) -> Region<'a> {
        polygons.iter().copied().collect()
    }

    #[test]
    fn area_and_perimeter_of_l_shape() {
        let l = poly(&[(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 3000.), (0., 3000.)]);
        assert!((area(&l).0 - 10.0).abs() < 1e-12);
        assert!((region(&[&l]).perimeter().0 - 14_000.0).abs() < 1e-9);
    }

    #[test]
    fn region_must_not_stick_out_of_a_notch() {
        let l = poly(&[(0., 0.), (4000., 0.), (4000., 2000.), (2000., 2000.), (2000., 4000.), (0., 4000.)]);
        let within = |inner: &[(f64, f64)]| region(&[&l]).contains(&region(&[&poly(inner)]));
        assert!(within(&[(0., 0.), (2000., 0.), (2000., 4000.), (0., 4000.)]));
        // 4つの角のうち3つは内側だが、切り欠きの部分がはみ出す
        assert!(!within(&[(0., 0.), (4000., 0.), (4000., 4000.), (0., 4000.)]));
        assert!(region(&[&l]).contains(&region(&[&l])));
    }

    #[test]
    fn adjoining_polygons_make_one_outline() {
        let square = |x: f64, y: f64, w: f64, h: f64| poly(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
        // 4 m × 3 m を、角の位置をずらして2つに分ける
        let parts = [square(0., 0., 1500., 3000.), square(1500., 0., 2500., 3000.)];
        let whole = region(&[&parts[0], &parts[1]]);
        assert_eq!((whole.area().0, whole.perimeter().0), (12.0, 14_000.0));
        assert!(whole.contains(&region(&[&square(1000., 0., 1000., 3000.)])));
        assert!(!whole.has_hole() && !region(&[&parts[0]]).overlaps(&region(&[&parts[1]])));
        // 離れていれば、それぞれの周長を足す
        let apart = [square(0., 0., 1000., 1000.), square(2000., 0., 1000., 1000.)];
        assert_eq!(region(&[&apart[0], &apart[1]]).perimeter().0, 8_000.0);
        // 4つで真ん中を囲む
        let ring = [
            square(0., 0., 3000., 1000.),
            square(0., 2000., 3000., 1000.),
            square(0., 1000., 1000., 1000.),
            square(2000., 1000., 1000., 1000.),
        ];
        assert!(region(&ring.each_ref().map(|p| p.as_slice())).has_hole());
        assert!(!region(&[&ring[0], &ring[1], &ring[2]]).has_hole());
        // 外から奥まで続く入り組んだ切り欠きは、囲まれた部分ではない
        let bent = poly(&[
            (0., 0.),
            (4000., 0.),
            (4000., 1000.),
            (1000., 1000.),
            (1000., 2000.),
            (2000., 2000.),
            (2000., 3000.),
            (4000., 3000.),
            (4000., 4000.),
            (0., 4000.),
        ]);
        assert!(!region(&[&bent]).has_hole());
        assert!(region(&[&ring[0]]).overlaps(&region(&[&square(500., 500., 3000., 1000.)])));
    }
}

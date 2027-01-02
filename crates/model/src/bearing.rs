use crate::section::SectionShape;
use crate::{Direction, Point};
use serde::{Serialize, Serializer};

/// 平行とみなす、単位ベクトルどうしの角の正弦。座標の端数だけで出る差で、3 m の壁なら端で 0.000003 mm にあたる
const TURN: f64 = 1e-9;

/// まっすぐとみなし、角に数えない縁の折れ 度。作図のずれで、まっすぐな縁を角とみなさないための独自の値
pub const STRAIGHT: f64 = 3.0;

/// 壁の平面での向き。逆向きは区別しない
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bearing {
    /// 単位ベクトル。Y軸に平行なら [0, 1]、そうでなければ x が正
    u: [f64; 2],
}

/// X方向か Y方向なら "x"、"y"、斜めなら X軸からの角度(左回りが正、度)
impl Serialize for Bearing {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.axis() {
            Some(d) => d.serialize(s),
            None => s.serialize_f64(self.angle()),
        }
    }
}

impl From<Direction> for Bearing {
    fn from(d: Direction) -> Self {
        Self { u: if d == Direction::X { [1.0, 0.0] } else { [0.0, 1.0] } }
    }
}

impl Bearing {
    /// 2点を結ぶ向き。`eps` までの差は、軸に平行とみなす。同じ位置なら None
    pub fn between(a: Point, b: Point, eps: f64) -> Option<Self> {
        let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
        match (dx.abs() <= eps, dy.abs() <= eps) {
            (true, true) => None,
            (false, true) => Some(Direction::X.into()),
            (true, false) => Some(Direction::Y.into()),
            (false, false) => {
                let length = dx.hypot(dy) * dx.signum();
                Some(Self { u: [dx / length, dy / length] })
            }
        }
    }
    /// X方向かY方向に平行なら、その方向。斜めなら None
    pub fn axis(&self) -> Option<Direction> {
        match self.u {
            [_, 0.0] => Some(Direction::X),
            [0.0, _] => Some(Direction::Y),
            _ => None,
        }
    }
    /// X軸からの角度。度。左回りが正で、-90 より大きく 90 以下
    pub fn angle(&self) -> f64 {
        self.u[1].atan2(self.u[0]).to_degrees()
    }
    /// 壁に沿う単位ベクトル
    pub fn vector(&self) -> [f64; 2] {
        self.u
    }
    /// 壁に直交する、[`crate::Side::Plus`] の側の単位ベクトル。X方向の壁では +Y、Y方向の壁では +X、斜めの壁では y が正の側
    pub fn normal(&self) -> [f64; 2] {
        match self.axis() {
            Some(Direction::X) => [0.0, 1.0],
            Some(Direction::Y) => [1.0, 0.0],
            None => [-self.u[1], self.u[0]],
        }
    }
    /// 位置の、壁に沿う成分と、直交する成分
    pub fn split(&self, p: Point) -> [f64; 2] {
        let ([ux, uy], [nx, ny]) = (self.u, self.normal());
        [p.x.0 * ux + p.y.0 * uy, p.x.0 * nx + p.y.0 * ny]
    }
    /// 壁に沿う成分と直交する成分で表した位置
    pub fn point(&self, [along, across]: [f64; 2]) -> Point {
        let ([ux, uy], [nx, ny]) = (self.u, self.normal());
        Point::new(along * ux + across * nx, along * uy + across * ny)
    }
    /// もう1つの向きとのなす角の余弦。平行なら 1、直交なら 0 とし、端数を残さない
    pub fn cos(&self, other: Bearing) -> f64 {
        let ([ax, ay], [bx, by]) = (self.u, other.u);
        let (cos, sin) = ((ax * bx + ay * by).abs(), (ax * by - ay * bx).abs());
        match () {
            () if sin <= TURN => 1.0,
            () if cos <= TURN => 0.0,
            () => cos,
        }
    }
    pub fn is_parallel(&self, other: Bearing) -> bool {
        self.cos(other) == 1.0
    }
    /// 壁の耐力のうち、その方向に数える割合。壁とのなす角を θ として cos²θ
    pub fn share(&self, direction: Direction) -> f64 {
        self.cos(direction.into()).powi(2)
    }
    /// 断面の、材軸を通って壁に沿う長さと、壁に直交する向きの幅
    pub fn extent(&self, section: SectionShape) -> [f64; 2] {
        let [w, d] = section.bounds().map(|v| v.0);
        let [ux, uy] = self.u.map(f64::abs);
        match (self.axis(), section) {
            (Some(Direction::X), _) => [w, d],
            (Some(Direction::Y), _) => [d, w],
            (None, SectionShape::Circle { .. }) => [w, w],
            (None, SectionShape::Rectangle { .. }) => [(w / ux).min(d / uy), w * uy + d * ux],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::Mm;

    fn bearing(x: f64, y: f64) -> Bearing {
        Bearing::between(Point::new(0.0, 0.0), Point::new(x, y), 1e-9).unwrap()
    }

    #[test]
    fn shares_of_a_wall_add_up() {
        for (x, y, direction) in [(910.0, 0.0, Direction::X), (0.0, -910.0, Direction::Y)] {
            let b = bearing(x, y);
            assert_eq!((b.axis(), b.share(direction)), (Some(direction), 1.0));
            assert_eq!(b.share(Direction::X) + b.share(Direction::Y), 1.0);
        }
        // 3:4:5
        let b = bearing(4000.0, 3000.0);
        assert!((b.share(Direction::X) - 0.64).abs() < 1e-12 && (b.share(Direction::Y) - 0.36).abs() < 1e-12);
        assert!(b.is_parallel(bearing(-4000.0, -3000.0)) && b.cos(bearing(-3000.0, 4000.0)) == 0.0);
        assert!((b.angle() - 36.869897645844).abs() < 1e-9);
        let p = Point::new(1234.0, -567.0);
        assert!(b.point(b.split(p)).same(p, 1e-9));
    }

    #[test]
    fn a_section_is_measured_along_a_slanted_wall() {
        let square = SectionShape::Rectangle { width: Mm(105.0), depth: Mm(105.0) };
        // 45° では、沿う長さも直交する幅も、対角線の長さ
        let found = bearing(1000.0, 1000.0).extent(square);
        assert!(found.iter().all(|v| (v - 105.0 * 2f64.sqrt()).abs() < 1e-9));
        let flat = SectionShape::Rectangle { width: Mm(120.0), depth: Mm(90.0) };
        assert_eq!(bearing(0.0, 1.0).extent(flat), [90.0, 120.0]);
    }

    #[test]
    fn a_round_column_is_the_same_from_any_side() {
        let round = SectionShape::Circle { diameter: Mm(150.0) };
        assert_eq!(bearing(2.0, 1.0).extent(round), [150.0, 150.0]);
    }
}

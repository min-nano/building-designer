//! 筋かい1組。片側か、たすき掛け。木材と鉄筋は寸法も倍率も違うので、別の種類にする

use bd_model::wall::{
    Brace, BraceClass, Clause, Layer, Paper, Placement, Reduction, Role, Shape, Solid, SpecInput,
    WallElement, WallType,
};
use bd_model::{BraceFoot, LATER_AMENDMENT, LineWidth, Source, round_off};
use std::sync::Arc;

pub const TIMBER: WallType = WallType { key: "timber-brace", read: read_timber };
pub const STEEL_ROD: WallType = WallType { key: "steel-rod-brace", read: read_rod };

/// 倍率を低減する階高 mm
const REDUCTION_HEIGHT: f64 = 3_200.0;

const REDUCTION: Source =
    Source {
        title: "昭56建告1100号 別表第一 備考", checked_on: "2026-12-22", unverified: LATER_AMENDMENT
    };

const TABLE: Source = Source {
    title: "昭56建告1100号 別表第一(二)項〜(六)項",
    checked_on: "2026-12-23",
    unverified: LATER_AMENDMENT,
};

/// 木材の筋かいの厚さ(以上)、片側・たすき掛けの倍率、N値計算での区分。幅はどれも 9 cm 以上。大きい順
const ROWS: [(f64, f64, f64, BraceClass); 4] = [
    (90.0, 3.0, 5.0, BraceClass::Timber90),
    (45.0, 2.0, 4.0, BraceClass::Timber45),
    (30.0, 1.5, 3.0, BraceClass::Timber30),
    (15.0, 1.0, 2.0, BraceClass::Timber15),
];
const WIDTH: f64 = 90.0;

/// 図の三角形の長さ mm(実際の寸法)。モジュール 910 mm の約4分の1
const TRIANGLE: f64 = 910.0 * 0.26;
/// 図の三角形の高さの、柱の幅に対する割合。真壁の面材を両面に張っても間に入る値
const HEIGHT: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrangement {
    Single,
    Crossed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Section {
    /// 木材の厚さ、幅 mm
    Timber([f64; 2]),
    /// 鉄筋の径 mm
    Rod(f64),
}

#[derive(Debug)]
struct Bracing {
    multiplier: f64,
    class: BraceClass,
    section: Section,
    arrangement: Arrangement,
}

fn read_arrangement(t: &SpecInput) -> Option<Arrangement> {
    t.string("arrangement").and_then(|a| match a.as_str() {
        "single" => Some(Arrangement::Single),
        "crossed" => Some(Arrangement::Crossed),
        _ => {
            t.error("arrangement", "\"single\"(片側)か \"crossed\"(たすき掛け)で書いてください");
            None
        }
    })
}

fn read_timber(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    let (arrangement, size) = (read_arrangement(t), t.size("size", 5.0..=300.0));
    let (arrangement, size) = (arrangement?, size?);
    let Some((multiplier, class)) = find(size, arrangement) else {
        t.error(
            "size",
            "告示の筋かいは、厚さ 15 mm 以上、幅 90 mm 以上です。[厚さ, 幅] の順に書いてください",
        );
        return None;
    };
    Some(Arc::new(Bracing { multiplier, class, section: Section::Timber(size), arrangement }))
}

/// 鉄筋の径(以上)mm
const ROD: f64 = 9.0;

fn read_rod(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    let (arrangement, diameter) = (read_arrangement(t), t.number("diameter", 1.0..=100.0));
    let (arrangement, diameter) = (arrangement?, diameter?);
    if diameter < ROD {
        t.error("diameter", "告示の鉄筋の筋かいは、径 9 mm 以上です");
        return None;
    }
    // 告示では、径によらず、厚さ 15 mm の木材と同じ項にある。N値計算の補正の区分も同じ
    let multiplier = match arrangement {
        Arrangement::Single => 1.0,
        Arrangement::Crossed => 2.0,
    };
    let (class, section) = (BraceClass::Timber15, Section::Rod(diameter));
    Some(Arc::new(Bracing { multiplier, class, section, arrangement }))
}

/// 倍率と、N値計算での区分
fn find([thickness, width]: [f64; 2], arrangement: Arrangement) -> Option<(f64, BraceClass)> {
    let row = ROWS.iter().find(|(least, ..)| width >= WIDTH && thickness >= *least)?;
    let multiplier = match arrangement {
        Arrangement::Single => row.1,
        Arrangement::Crossed => row.2,
    };
    Some((multiplier, row.3))
}

impl Bracing {
    fn crossed(&self) -> bool {
        self.arrangement == Arrangement::Crossed
    }

    /// 下端のある側ごとに形を作る。たすき掛けは両方
    fn each<T>(&self, at: &Placement, make: impl Fn(bool) -> T) -> Vec<T> {
        let from = at.foot == Some(BraceFoot::From);
        let feet = [true, false].into_iter().filter(|f| self.crossed() || *f == from);
        feet.map(make).collect()
    }
}

impl WallElement for Bracing {
    fn name(&self) -> String {
        let section = match self.section {
            Section::Timber([thickness, width]) => format!("筋かい {thickness}×{width}"),
            Section::Rod(diameter) => format!("鉄筋筋かい φ{diameter}"),
        };
        format!("{section}{}", if self.crossed() { " たすき掛け" } else { "" })
    }
    fn multiplier(&self) -> Option<f64> {
        Some(self.multiplier)
    }
    fn source(&self) -> Source {
        TABLE
    }
    fn reduction(&self, at: &Placement) -> Option<Reduction> {
        let applies = at.storey_height > REDUCTION_HEIGHT + round_off(at.beam_tops);
        applies.then(|| Reduction {
            symbol: "αh",
            factor: alpha_h(at.length, at.storey_height),
            reason: "階高が 3.2 m を超える階では、筋かいの倍率に αh = 3.5·Ld/Ho(1.0 以下)を掛けて低減します。",
            source: REDUCTION,
        })
    }
    fn layer(&self) -> Layer {
        Layer::Brace
    }
    fn needs_foot(&self) -> bool {
        !self.crossed()
    }
    fn brace(&self) -> Option<Brace> {
        Some(Brace { class: self.class, is_crossed: self.crossed() })
    }
    fn clause(&self) -> Option<Clause> {
        // 落とし込み板などと併用できない筋かいを分ける
        let is_heavy = match self.class {
            BraceClass::Timber90 => true,
            BraceClass::Timber45 => self.crossed(),
            BraceClass::Timber30 | BraceClass::Timber15 => false,
        };
        Some(if is_heavy { Clause::HeavyBrace } else { Clause::Brace })
    }
    /// 柱の幅に収まる細い三角形。とがった先が下端の側を向く。たすき掛けは、先を合わせた2つにする
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        let height = paper.column(at.column_width) * HEIGHT;
        // 小さい三角形では、中の空きがつぶれないように線を細くし、向きが分かるように底辺を柱の幅まで延ばす
        let thin = height < 8.0 * paper.line(LineWidth::ExtraFine);
        let pen = if thin { LineWidth::ExtraFine } else { LineWidth::Fine };
        let half = (height - paper.line(pen)) / 2.0;
        let length = TRIANGLE / at.length;
        let shift = if self.crossed() { 0.0 } else { length / 2.0 };
        let edge = paper.column(at.column_width) / 2.0;
        let shapes = self.each(at, |foot_at_from| {
            let toward = if foot_at_from { 1.0 } else { -1.0 };
            let (tip, base) = (0.5 - toward * shift, 0.5 + toward * (length - shift));
            let mut shapes = vec![Shape::Polygon(pen, vec![[tip, 0.0], [base, -half], [base, half]])];
            if thin {
                shapes.push(Shape::Line(pen, vec![[base, -edge], [base, edge]]));
            }
            shapes
        });
        shapes.into_iter().flatten().collect()
    }
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let ([s0, s1], [z0, z1]) = (at.inner, at.clear);
        let (role, [thickness, depth]) = match self.section {
            Section::Timber(size) => (Role::Brace, size),
            Section::Rod(diameter) => (Role::Rod, [diameter; 2]),
        };
        self.each(at, |foot_at_from| {
            let (low, high) = if foot_at_from { (s0, s1) } else { (s1, s0) };
            Solid { role, from: [low, z0], to: [high, z1], thickness, depth, offset: 0.0 }
        })
    }
}

/// 低減 αh = 3.5·Ld/Ho(1.0 以下)
fn alpha_h(span: f64, height: f64) -> f64 {
    (3.5 * span / height).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::Arrangement::{Crossed, Single};
    use super::*;

    #[test]
    fn reduction_starts_above_3200() {
        let b = Bracing {
            multiplier: 2.0,
            class: BraceClass::Timber45,
            section: Section::Timber([45.0, 90.0]),
            arrangement: Single,
        };
        let at = |length, storey_height| Placement { length, storey_height, ..Placement::sample() };
        assert!(b.reduction(&at(910.0, 3200.0)).is_none());
        assert!((b.reduction(&at(910.0, 3500.0)).unwrap().factor - 0.91).abs() < 1e-12);
        assert_eq!(b.reduction(&at(1820.0, 3500.0)).unwrap().factor, 1.0);
    }

    #[test]
    fn the_triangle_stays_inside_the_columns() {
        let brace = |arrangement| Bracing {
            multiplier: 2.0,
            class: BraceClass::Timber45,
            section: Section::Timber([45.0, 90.0]),
            arrangement,
        };
        for (scale, pen) in
            [(50.0, LineWidth::Fine), (100.0, LineWidth::ExtraFine), (200.0, LineWidth::ExtraFine)]
        {
            let (at, paper) = (Placement::sample(), Paper::new(1.0 / scale, 1.0));
            let shapes = brace(Single).symbol(&at, &paper);
            let [low, high] = shapes[0].extent();
            // 線の太さを含めて、柱の幅の6割
            assert!(
                (high - low - 0.6 * paper.column(at.column_width)).abs() < 1e-9 && (low + high).abs() < 1e-9
            );
            assert!(matches!(&shapes[0], Shape::Polygon(p, _) if *p == pen));
            // 小さい縮尺だけ、底辺を柱の面まで延ばす。柱の幅からは出さない
            let edge = paper.column(at.column_width) / 2.0;
            match &shapes[1..] {
                [] => assert_eq!(pen, LineWidth::Fine),
                [Shape::Line(_, p)] => assert_eq!((p[0][1], p[1][1]), (-edge, edge)),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn the_tip_points_to_the_foot() {
        let tips = |arrangement, foot| {
            let b = Bracing {
                multiplier: 2.0,
                class: BraceClass::Timber45,
                section: Section::Timber([45.0, 90.0]),
                arrangement,
            };
            let shapes = b.symbol(&Placement { foot, ..Placement::sample() }, &Paper::new(0.02, 1.0));
            let of = |s: &Shape| match s {
                // 先が左右どちらを向くかと、先の位置
                Shape::Polygon(_, p) => (p[0][0] < p[1][0], p[0][0]),
                _ => unreachable!(),
            };
            shapes.iter().map(of).collect::<Vec<_>>()
        };
        let single = tips(Single, Some(BraceFoot::From));
        assert!(single.len() == 1 && single[0].0 && (single[0].1 - 0.37).abs() < 1e-9);
        assert!(!tips(Single, Some(BraceFoot::To))[0].0);
        // たすき掛けは、中央で先を合わせる
        assert_eq!(tips(Crossed, None), [(true, 0.5), (false, 0.5)]);
    }

    #[test]
    fn some_braces_cannot_join_drop_in_boards() {
        for (size, arrangement, expected) in [
            ([30.0, 90.0], Crossed, Clause::Brace),
            ([45.0, 90.0], Single, Clause::Brace),
            ([45.0, 90.0], Crossed, Clause::HeavyBrace),
            ([90.0, 90.0], Single, Clause::HeavyBrace),
            ([90.0, 90.0], Crossed, Clause::HeavyBrace),
        ] {
            let (multiplier, class) = find(size, arrangement).unwrap();
            let b = Bracing { multiplier, class, section: Section::Timber(size), arrangement };
            assert_eq!(b.clause(), Some(expected), "{size:?} {arrangement:?}");
        }
    }

    #[test]
    fn follows_the_table() {
        for (size, single, cross) in [
            ([15.0, 90.0], 1.0, 2.0),
            ([30.0, 90.0], 1.5, 3.0),
            ([45.0, 90.0], 2.0, 4.0),
            ([45.0, 105.0], 2.0, 4.0),
            // 9 cm 角のたすき掛けは2倍ではなく 5
            ([90.0, 90.0], 3.0, 5.0),
        ] {
            let of = |arrangement| find(size, arrangement).map(|r| r.0);
            assert_eq!((of(Single), of(Crossed)), (Some(single), Some(cross)));
        }
        assert_eq!(find([45.0, 89.0], Single), None);
        assert_eq!(find([90.0, 45.0], Single), None);
        assert_eq!(find([14.0, 90.0], Single), None);
    }
}

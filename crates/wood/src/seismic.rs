//! 地震力に対する必要壁量。部位の面積あたりの重さを階ごとに集計して求める。
//!
//! 集計の仕方は2つで、式は同じ。違うのは、外周の壁の面積、固有周期に使う高さ、切り上げの3点。
//! 建物の外形から求めるときは途中の値を丸めず、長方形と仮定するときは表計算ツールと同じ段で切り上げる。

use crate::{AI, KN_PER_WALL_CM, LW, PERIOD, Step, TOLERANCE, WEIGHT, ceil_text, step};
use bd_model::seismic::{Aggregation, INNER_WALL_HEIGHT, Loads};
use bd_model::units::{SquareMeter, WallCm};
use bd_model::{Building, EPS_MM, Piece, Source};

const TOOL: Source = Source {
    title: "日本住宅・木材技術センター 表計算ツール(在来軸組工法用)ver1.2",
    checked_on: "2026-12-25",
    unverified: "",
};

/// 長方形と仮定するときの2辺 m
const PLAN: [f64; 2] = [6.0, 16.5];
/// 長方形と仮定するときの、土台と基礎の高さと、屋根部分の高さの半分 m
const BASE_HEIGHT: f64 = 0.5;
const HALF_ROOF_HEIGHT: f64 = 0.9;
/// 長方形と仮定するときに、壁の重さを切り上げる単位 kN/m²
const WALL_UNIT: f64 = 0.01;

/// 1つの階の寸法。m と m²
#[derive(Debug, Clone, Copy)]
pub(crate) struct Storey {
    area: f64,
    perimeter: f64,
    /// 階高。場所で違えば、外形から求めるときは床面積で重み付けした平均、長方形と仮定するときは最大
    height: f64,
    /// 外周の壁の面積。階高が1つで、外周の長さ × 階高になるなら None
    outer_wall: Option<f64>,
}

/// 位を指定して切り上げる。計算機の丸めで生じた端数では繰り上げない。
fn round_up(v: f64, unit: f64) -> f64 {
    let n = v / unit;
    (n - n.abs().max(1.0) * TOLERANCE).ceil() * unit
}

/// 層せん断力分布係数 Ai
pub(crate) fn ai(alpha: f64, t: f64) -> f64 {
    1.0 + (1.0 / alpha.sqrt() - alpha) * 2.0 * t / (1.0 + 3.0 * t)
}

/// 1階、2階の必要壁量と、そこまでの段。`height` は建築物の高さ m
fn calculate(l: &Loads, co: f64, storeys: [Storey; 2], height: f64) -> (Vec<Step>, [f64; 2]) {
    let rectangle = l.aggregation == Aggregation::Rectangle;
    let source = if rectangle { TOOL } else { WEIGHT };
    let mut steps = Vec::new();
    for (i, s) in storeys.iter().enumerate() {
        let n = i + 1;
        steps.push(step(
            format!("area-{n}"),
            format!("{n}階の床面積 Af{n}"),
            "床の外形で囲む面積",
            format!("{n}階の床の外形による"),
            s.area,
            format!("{:.2} [m²]", s.area),
            LW,
        ));
    }

    let roof = (l.roof.0 + l.solar.0) * l.roof_area_ratio + l.ceiling_insulation.0;
    steps.push(step(
        "roof",
        "屋根の床面積あたりの重さ gr",
        "(屋根 G1 + 太陽光 D2)·屋根面の面積の比 + 天井断熱材 D1",
        format!("({} + {})×{} + {}", l.roof.0, l.solar.0, l.roof_area_ratio, l.ceiling_insulation.0),
        roof,
        format!("{} [kN/m²]", ceil_text(roof, 3)),
        source,
    ));

    let [x, y] = PLAN;
    let up = |v: f64| if rectangle { round_up(v, WALL_UNIT) } else { v };
    let walls = [0, 1].map(|i| {
        let (n, s) = (i + 1, storeys[i]);
        let (perimeter, area) = if rectangle { (2.0 * (x + y), x * y) } else { (s.perimeter, s.area) };
        let ratio = s.outer_wall.unwrap_or(perimeter * s.height) / area;
        let formula = if rectangle {
            format!("外周の長さ·階高/床面積、平面を {x} m × {y} m の長方形と仮定")
        } else if s.outer_wall.is_some() {
            format!("外周の長さ·その場所の階高の合計/床面積、外周は {n}階の床の外形による")
        } else {
            format!("外周の長さ·階高/床面積、外周は {n}階の床の外形による")
        };
        let substitution = match s.outer_wall {
            Some(wall) => format!("{wall:.3}/{area:.3}"),
            None => format!("{perimeter:.3}×{:.3}/{area:.3}", s.height),
        };
        steps.push(step(
            format!("wall-area-{n}"),
            format!("{n}階の床面積あたりの外周の壁の面積 r{n}"),
            &formula,
            substitution,
            ratio,
            format!("{ratio:.4} [m²/m²]"),
            source,
        ));
        let solid = 1.0 - l.opening_ratio;
        let outer = up(l.outer_wall.0 * ratio * solid);
        let insulation = up(l.wall_insulation.0 * ratio * solid);
        let window = up(l.window.0 * ratio * l.opening_ratio);
        let inner = l.inner_wall.0 * s.height / INNER_WALL_HEIGHT;
        let sum = outer + insulation + window + inner;
        let mean = if s.outer_wall.is_some() { "(床面積で重み付けした平均)" } else { "" };
        let note = if rectangle { "。内壁のほかは、それぞれ 0.01 kN/m² 単位に切り上げ" } else { "" };
        steps.push(step(
            format!("wall-{n}"),
            format!("{n}階の壁の床面積あたりの重さ g{n}"),
            &format!(
                "外壁 G2·r{n}·(1−w) + 断熱材 D3·r{n}·(1−w) + 窓 D4·r{n}·w + 内壁 G3·階高{mean}/{INNER_WALL_HEIGHT}、w = 開口の比 {}{note}",
                l.opening_ratio
            ),
            format!("{outer:.4} + {insulation:.4} + {window:.4} + {inner:.4}"),
            sum,
            format!("{} [kN/m²]", ceil_text(sum, 3)),
            source,
        ));
        sum
    });

    let [a1, a2] = storeys.map(|s| s.area);
    let floor = l.floor.0 + l.live.0;
    let w2 = (roof + 0.5 * walls[1]) * a2;
    steps.push(step(
        "weight-2",
        "2階が地震時に負担する重さ Σw2",
        "(gr + 0.5·g2)·Af2",
        format!("({roof:.3} + 0.5×{:.3})×{a2:.3}", walls[1]),
        w2,
        format!("{} [kN]", ceil_text(w2, 2)),
        source,
    ));
    let w1 = roof * a1.max(a2) + (walls[1] + floor) * a2 + 0.5 * walls[0] * a1;
    steps.push(step(
        "weight-1",
        "1階が地震時に負担する重さ Σw1",
        "gr·(Af1 と Af2 の大きい方) + (g2 + 床 G4 + 積載 P1)·Af2 + 0.5·g1·Af1",
        format!(
            "{roof:.3}×{:.3} + ({:.3}+{}+{})×{a2:.3} + 0.5×{:.3}×{a1:.3}",
            a1.max(a2),
            walls[1],
            l.floor.0,
            l.live.0,
            walls[0]
        ),
        w1,
        format!("{} [kN]", ceil_text(w1, 2)),
        source,
    ));

    let (t, formula, substitution) = if rectangle {
        let [h1, h2] = storeys.map(|s| s.height);
        (
            0.03 * (BASE_HEIGHT + h1 + h2 + HALF_ROOF_HEIGHT),
            "0.03·h、h = 土台と基礎 0.5 m + 階高の合計 + 屋根部分の半分 0.9 m と仮定",
            format!("0.03×({BASE_HEIGHT}+{h1}+{h2}+{HALF_ROOF_HEIGHT})"),
        )
    } else {
        (0.03 * height, "h·(0.02+0.01α) = 0.03·h", format!("0.03×{height}"))
    };
    steps.push(step(
        "period",
        "固有周期 T",
        formula,
        substitution,
        t,
        format!("{t:.3} [秒]"),
        if rectangle { TOOL } else { PERIOD },
    ));

    let required = [0, 1].map(|i| {
        let (n, w, a) = (i + 1, [w1, w2][i], storeys[i].area);
        let alpha = if w1 > 0.0 { w / w1 } else { 1.0 };
        let ai = ai(alpha, t);
        steps.push(step(
            format!("ai-{n}"),
            format!("{n}階の層せん断力分布係数 A{n}"),
            "Ai = 1 + (1/√αi − αi)·2T/(1+3T)、αi = Σwi/Σw1",
            format!("1 + (1/√{alpha:.4} − {alpha:.4})×2×{t:.3}/(1+3×{t:.3})"),
            ai,
            ceil_text(ai, 3),
            AI,
        ));
        let exact = ai * co * w / (KN_PER_WALL_CM * a);
        let substitution = format!("{ai:.4}×{co}×{w:.3}/(0.0196×{a:.3})");
        let (lw, formula, substitution, result) = if rectangle {
            let lw = round_up(exact, 1.0);
            let formula = "Lw = Ai·Co·Σwi/(0.0196·Afi) を整数に切り上げ";
            (lw, formula, format!("{substitution} = {exact:.3}"), lw.to_string())
        } else {
            (exact, "Lw = Ai·Co·Σwi/(0.0196·Afi)", substitution, ceil_text(exact, 2))
        };
        steps.push(step(
            format!("lw-{n}"),
            format!("{n}階の床面積あたりの必要壁量 Lw{n}"),
            formula,
            substitution,
            lw,
            format!("{result} [cm/m²]"),
            if rectangle { TOOL } else { LW },
        ));
        let quantity = lw * a;
        steps.push(step(
            format!("seismic-{n}"),
            format!("{n}階 地震力に対する必要壁量"),
            "Lw·Afi",
            if rectangle { format!("{lw}×{a:.3}") } else { format!("{lw:.3}×{a:.3}") },
            quantity,
            format!("{} [cm]", ceil_text(quantity, 1)),
            LW,
        ));
        quantity
    });
    (steps, required)
}

/// 重さを集計する階の寸法。決まらなければ、項目と理由を返す
pub(crate) fn sizes(b: &Building) -> Result<[Storey; 2], Vec<(String, String)>> {
    match [0, 1].map(|i| size(b, i)) {
        [Ok(first), Ok(second)] => Ok([first, second]),
        both => Err(both.into_iter().filter_map(Result::err).collect()),
    }
}

fn size(b: &Building, storey: usize) -> Result<Storey, (String, String)> {
    let region = b.storey_region(storey);
    let SquareMeter(area) = region.area();
    let perimeter = region.perimeter().0 / 1000.0;
    let pieces = b.storey_pieces(storey);
    let known = b.storey_heights(storey);
    let highest = pieces.iter().map(|p| p.height.0).fold(0.0, f64::max);
    let undecided = || {
        let name = &b.layers[storey + 1].name;
        let message = format!(
            "{} の階高が決まらない所があります。層 {name} に高さの違うレベルがあり、真上に床がないので、どのレベルまで壁があるか分かりません",
            b.storeys[storey].name
        );
        (format!("layers.{name}"), message)
    };
    let Some([low, high]) = known else { return Err(undecided()) };
    if b.loads.aggregation == Aggregation::Rectangle {
        // 階高を1つしか使わない集計なので、いちばん高い所の値にする。決まらない所も、それより高くはならないこと
        if highest > high.0 + EPS_MM {
            return Err(undecided());
        }
        return Ok(Storey { area, perimeter, height: high.0 / 1000.0, outer_wall: None });
    }
    if pieces.iter().any(|p| !p.known) {
        return Err(undecided());
    }
    if high.0 - low.0 < EPS_MM {
        return Ok(Storey { area, perimeter, height: low.0 / 1000.0, outer_wall: None });
    }
    let sum = |of: fn(&Piece) -> f64| pieces.iter().map(of).sum::<f64>();
    let height = sum(|p| p.area.0 * p.height.0) / area / 1000.0;
    Ok(Storey { area, perimeter, height, outer_wall: Some(sum(|p| p.outer.0 * p.height.0) / 1e6) })
}

/// 地震力に対する必要壁量。結果は1階、2階の順。
pub(crate) fn required(b: &Building, storeys: [Storey; 2]) -> (Vec<Step>, [WallCm; 2]) {
    let (steps, required) = calculate(&b.loads, b.standard_shear_coefficient, storeys, b.height.0);
    (steps, required.map(WallCm))
}

/// 重さと集計の前提
pub(crate) fn assumptions(b: &Building) -> Vec<String> {
    let mut v = vec![
        "荷重、屋根面の面積の比、開口の比は入力値です。仕様や形に合う値かどうかは設計者が確かめてください。"
            .to_string(),
    ];
    v.push(match b.loads.aggregation {
        Aggregation::Outline => {
            "外壁の重さは、床の外形の周長と階高から求めた面積によります。妻壁の三角形の部分、バルコニーやパラペットの重さは加えていません。".into()
        }
        Aggregation::Rectangle => {
            let [x, y] = PLAN;
            format!("地震力に対する必要壁量は、平面を {x} m × {y} m の長方形と仮定する、表計算ツールと同じ集計です。この建物の外壁の長さと、建築物の高さの入力値は使っていません。")
        }
    });
    let varied = |i: usize| b.storey_heights(i).is_some_and(|[low, high]| high.0 - low.0 > EPS_MM);
    if b.loads.aggregation == Aggregation::Rectangle && (0..2).any(varied) {
        v.push("場所によって階高が違うので、地震力に対する必要壁量には、階ごとにいちばん高い所の階高を使っています。".into());
    }
    if (0..2).any(|i| b.is_stepped(i)) {
        v.push("床に段差があります。壁量は建物全体で階ごとに集計しています。段差で分けた部分ごとの壁量、段差の境界での力の伝わり方、境界の柱は確かめていません。".into());
    }
    v
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bd_model::units::KnPerM2;

    /// 実物の表計算ツール(ver1.2)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn rectangle_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let loads = Loads {
                aggregation: Aggregation::Rectangle,
                // ツールの屋根と太陽光の重さは、割増を済ませた床面積あたりの値
                roof_area_ratio: 1.0,
                opening_ratio: 0.09,
                roof: kn(5),
                solar: kn(6),
                ceiling_insulation: kn(7),
                outer_wall: kn(8),
                wall_insulation: kn(9),
                window: KnPerM2(0.4),
                inner_wall: KnPerM2(0.2),
                floor: KnPerM2(0.61),
                live: KnPerM2(0.6),
                aggregation_place: Default::default(),
            };
            // 周長と建築物の高さは使わない
            let storey = |area, height| Storey { area, perimeter: f64::NAN, height, outer_wall: None };
            let (steps, _) = calculate(&loads, c[2], [storey(c[3], c[0]), storey(c[4], c[1])], f64::NAN);
            let value = |id: &str| steps.iter().find(|s| s.id == id).unwrap().value;
            // ツールの重さは1階の床面積あたり
            for (id, expected) in [("weight-1", c[10]), ("weight-2", c[11])] {
                assert!((value(id) / c[3] - expected).abs() < 1e-9, "{line}: {id} {}", value(id));
            }
            assert_eq!([value("lw-1"), value("lw-2")], [c[12], c[13]], "{line}");
            count += 1;
        }
        assert_eq!(count, 60);
    }

    #[test]
    fn rounding_noise_does_not_carry() {
        assert!((round_up(0.7 + 1e-13, 0.01) - 0.7).abs() < 1e-12);
        assert!((round_up(0.7001, 0.01) - 0.71).abs() < 1e-12);
        assert_eq!(round_up(0.0, 0.01), 0.0);
    }
}

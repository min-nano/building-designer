//! 公開されている表計算ツールと同じ仮定・同じ丸めで求める、地震力に対する必要壁量。
//!
//! 建物の平面を決まった大きさの長方形とみなし、外壁などの重さを床面積あたりに直す。
//! 段ごとの切り上げもツールに合わせるので、値は [`crate::loads`] と一致しない。

use crate::{AI, KN_PER_WALL_CM, Step, TOLERANCE, ai, area_steps, ceil_text, step};
use bd_model::seismic::{Insulation, Solar, Spreadsheet};
use bd_model::units::WallCm;
use bd_model::{Building, Source, area, contains_region};

const TOOL: Source = Source {
    title: "日本住宅・木材技術センター 表計算ツール(在来軸組工法用)ver1.2",
    checked_on: "2026-12-25",
    unverified: "",
};

/// 仮定する平面の2辺 m
const PLAN: [f64; 2] = [6.0, 16.5];
/// 外壁に占める開口の割合
const OPENING: f64 = 0.09;
/// 質量 kg を重さ N に直す
const GRAVITY: f64 = 9.8;
/// 土台と基礎の高さ m
const BASE_HEIGHT: f64 = 0.5;
/// 屋根部分の高さの半分 m
const HALF_ROOF_HEIGHT: f64 = 0.9;
/// 階高 2.8 m のときの、内壁の床面積あたりの重さ N/m²
const INNER_WALL: f64 = 200.0;
const INNER_WALL_HEIGHT: f64 = 2.8;
/// 開口部の面積あたりの重さ N/m²
const WINDOW: f64 = 400.0;
/// 床と、地震用の積載の重さ N/m²
const FLOOR: f64 = 610.0;
const LIVE: f64 = 600.0;
/// 太陽光発電設備等の「あり」と、断熱材の初期値 N/m²
const SOLAR: f64 = 260.0;
const CEILING_INSULATION: f64 = 100.0;
const WALL_INSULATION: f64 = 70.0;

/// 位を指定して切り上げる。計算機の丸めで生じた端数では繰り上げない。
fn round_up(v: f64, unit: f64) -> f64 {
    let n = v / unit;
    (n - n.abs().max(1.0) * TOLERANCE).ceil() * unit
}

/// 断熱材の、面積あたりの重さ N/m²
fn insulation(layers: &[Insulation]) -> f64 {
    round_up(layers.iter().map(|l| l.density * l.thickness * GRAVITY / 1000.0).sum(), 10.0)
}

/// 1階の床面積あたり、または階の床面積に乗ずる値を求める段。結果は1階、2階の順。
fn multipliers(input: &Spreadsheet, co: f64, height: [f64; 2], af: [f64; 2]) -> (Vec<Step>, [f64; 2]) {
    let mut steps = Vec::new();
    let larger = af[0].max(af[1]);
    let solar = match input.solar {
        Solar::None => 0.0,
        Solar::Standard => SOLAR,
        Solar::Mass(kg) => kg / larger * GRAVITY,
    };
    let ceiling = input.ceiling_insulation.map_or(CEILING_INSULATION, |l| insulation(&[l]));
    let roof = input.roof.weight + solar + ceiling;
    let solar_text = match input.solar {
        Solar::Mass(kg) => format!("{kg}×{GRAVITY}/{larger:.2}"),
        _ => solar.to_string(),
    };
    steps.push(step(
        "sheet-roof",
        "屋根の床面積あたりの重さ",
        "屋根 + 太陽光発電設備等 + 天井断熱材",
        format!("{} + {solar_text} + {ceiling}", input.roof.weight),
        roof,
        format!("{} [N/m²]", ceil_text(roof, 1)),
        TOOL,
    ));

    let insulation = input.wall_insulation.as_deref().map_or(WALL_INSULATION, insulation);
    let [x, y] = PLAN;
    let wall = [0, 1].map(|i| {
        let (n, h) = (i + 1, height[i]);
        // 床面積 1 m² あたりの外周の壁の面積
        let ratio = (2.0 * x * h + 2.0 * y * h) / (x * y);
        steps.push(step(
            format!("sheet-wall-area-{n}"),
            format!("{n}階の床面積あたりの外周の壁の面積 r{n}"),
            &format!("2·(X+Y)·h{n}/(X·Y)、平面を {x} m × {y} m の長方形と仮定"),
            format!("2×({x}+{y})×{h}/({x}×{y})"),
            ratio,
            format!("{ratio:.4} [m²/m²]"),
            TOOL,
        ));
        let solid = |weight: f64| round_up(weight * ratio * (1.0 - OPENING), 10.0);
        let outer = solid(input.outer_wall.weight);
        let insulated = solid(insulation);
        let window = round_up(WINDOW * ratio * OPENING, 10.0);
        let inner = INNER_WALL * h / INNER_WALL_HEIGHT;
        let sum = outer + inner + insulated + window;
        steps.push(step(
            format!("sheet-wall-{n}"),
            format!("{n}階の壁の床面積あたりの重さ"),
            &format!(
                "外壁 {}·r{n}·(1−{OPENING}) + 内壁 {INNER_WALL}·h{n}/{INNER_WALL_HEIGHT} + 断熱材 {insulation}·r{n}·(1−{OPENING}) + 窓 {WINDOW}·r{n}·{OPENING}(内壁のほかは、それぞれ 10 N/m² 単位に切り上げ)",
                input.outer_wall.weight
            ),
            format!("{outer} + {inner:.2} + {insulated} + {window}"),
            sum,
            format!("{} [N/m²]", ceil_text(sum, 1)),
            TOOL,
        ));
        sum
    });

    let rf = af[1] / af[0];
    steps.push(step(
        "sheet-area-ratio",
        "床面積の比 Rf",
        "Af2/Af1",
        format!("{:.3}/{:.3}", af[1], af[0]),
        rf,
        format!("{rf:.4}"),
        TOOL,
    ));
    let w2 = (roof * rf + 0.5 * wall[1] * rf) / 1000.0;
    steps.push(step(
        "sheet-weight-2",
        "2階が負担する重さ w2(1階の床面積あたり)",
        "(屋根 + 0.5·2階の壁)·Rf",
        format!("({roof:.1} + 0.5×{:.1})×{rf:.4}/1000", wall[1]),
        w2,
        format!("{} [kN/m²]", ceil_text(w2, 3)),
        TOOL,
    ));
    let w1 = (roof * rf.max(1.0) + (wall[1] + FLOOR + LIVE) * rf + 0.5 * wall[0]) / 1000.0;
    steps.push(step(
        "sheet-weight-1",
        "1階が負担する重さ w1(1階の床面積あたり)",
        "屋根·max(1, Rf) + (2階の壁 + 床 + 積載)·Rf + 0.5·1階の壁",
        format!(
            "({roof:.1}×{:.4} + ({:.1}+{FLOOR}+{LIVE})×{rf:.4} + 0.5×{:.1})/1000",
            rf.max(1.0),
            wall[1],
            wall[0]
        ),
        w1,
        format!("{} [kN/m²]", ceil_text(w1, 3)),
        TOOL,
    ));

    let h = HALF_ROOF_HEIGHT + height[1] + height[0] + BASE_HEIGHT;
    let t = 0.03 * h;
    steps.push(step(
        "period",
        "固有周期 T",
        "0.03·h、建物の高さ h = 土台と基礎 0.5 m + 階高の合計 + 屋根部分の半分 0.9 m と仮定",
        format!("0.03×({BASE_HEIGHT}+{}+{}+{HALF_ROOF_HEIGHT})", height[0], height[1]),
        t,
        format!("{t:.4} [秒]"),
        TOOL,
    ));
    // 2階の値は、1階の床面積あたりの重さを Rf で割って2階の床面積あたりに戻す
    let lw = [(w1, 1.0), (w2, rf)].map(|(w, ratio)| (w / w1, w, ratio));
    let lw = [0, 1].map(|i| {
        let (n, (alpha, w, ratio)) = (i + 1, lw[i]);
        let ai = ai(alpha, t);
        steps.push(step(
            format!("ai-{n}"),
            format!("{n}階の層せん断力分布係数 A{n}"),
            "Ai = 1 + (1/√αi − αi)·2T/(1+3T)、αi = wi/w1",
            format!("1 + (1/√{alpha:.4} − {alpha:.4})×2×{t:.4}/(1+3×{t:.4})"),
            ai,
            ceil_text(ai, 3),
            AI,
        ));
        let exact = ai * co * w / (KN_PER_WALL_CM * ratio);
        let lw = round_up(exact, 1.0);
        let (formula, divisor) = if i == 0 {
            ("Lw = Ai·Co·w1/0.0196 を整数に切り上げ", String::new())
        } else {
            ("Lw = Ai·Co·w2/(0.0196·Rf) を整数に切り上げ", format!("×{rf:.4}"))
        };
        steps.push(step(
            format!("lw-{n}"),
            format!("{n}階の床面積に乗ずる値 Lw{n}"),
            formula,
            format!("{ai:.4}×{co}×{w:.4}/(0.0196{divisor}) = {exact:.3}"),
            lw,
            format!("{lw} [cm/m²]"),
            TOOL,
        ));
        lw
    });
    (steps, lw)
}

/// 地震力に対する必要壁量。結果は1階、2階の順。
pub(crate) fn required(b: &Building, input: &Spreadsheet) -> (Vec<Step>, [WallCm; 2]) {
    let af = [0, 1].map(|i| area(&b.floors[i].outline));
    let height = [0, 1].map(|i| b.levels.storey_height(i).0 / 1000.0);
    let mut steps = area_steps(af).to_vec();
    let (more, lw) = multipliers(input, b.standard_shear_coefficient, height, af.map(|a| a.0));
    steps.extend(more);
    let required = [0, 1].map(|i| {
        let quantity = lw[i] * af[i].0;
        steps.push(step(
            format!("seismic-{}", i + 1),
            format!("{}階 地震力に対する必要壁量", i + 1),
            "Lw·Afi",
            format!("{}×{:.3}", lw[i], af[i].0),
            quantity,
            format!("{} [cm]", ceil_text(quantity, 1)),
            crate::LW,
        ));
        WallCm(quantity)
    });
    (steps, required)
}

/// この方法を選んだときの前提
pub(crate) fn assumptions(b: &Building) -> Vec<String> {
    let [x, y] = PLAN;
    let mut v = vec![
        format!(
            "地震力に対する必要壁量は、表計算ツールと同じ計算です。平面を {x} m × {y} m の長方形、開口の割合を {:.0}% と仮定した重さで、この建物の外壁の長さや窓の面積は使っていません。",
            OPENING * 100.0
        ),
        "表計算ツールは、軒の出 600 mm 以下、屋根の勾配 5寸 以下を想定しています。超える場合は割増などの調整が必要ですが、この版は対応していません。".into(),
        "屋根、外壁、断熱材などの選択が、実際の仕様以上の重さになっているかどうかは設計者が確かめてください。".into(),
    ];
    if !contains_region(&b.floors[0].outline, &b.floors[1].outline) {
        v.push("2階が1階の外側に張り出しています。張り出しを支える部材は確かめていません。".into());
    }
    v
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bd_model::seismic::{OUTER_WALLS, ROOFS};

    /// 実物の表計算ツール(ver1.2)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet.csv").lines().skip(1) {
            let c: Vec<&str> = line.split(',').collect();
            let n = |i: usize| c[i].parse::<f64>().unwrap();
            let layers = |text: &str| {
                let layer = |l: &str| {
                    let (d, t) = l.split_once('x').unwrap();
                    Insulation { density: d.parse().unwrap(), thickness: t.parse().unwrap() }
                };
                (text != "standard").then(|| text.split('+').map(layer).collect::<Vec<_>>())
            };
            let input = Spreadsheet {
                roof: *ROOFS.iter().find(|f| f.key == c[5]).unwrap(),
                outer_wall: *OUTER_WALLS.iter().find(|f| f.key == c[6]).unwrap(),
                solar: match c[7] {
                    "none" => Solar::None,
                    "standard" => Solar::Standard,
                    kg => Solar::Mass(kg.parse().unwrap()),
                },
                ceiling_insulation: layers(c[8]).map(|l| l[0]),
                wall_insulation: layers(c[9]),
            };
            let (steps, lw) = multipliers(&input, n(2), [n(0), n(1)], [n(3), n(4)]);
            let value = |id: &str| steps.iter().find(|s| s.id == id).unwrap().value;
            for (id, expected) in [("sheet-weight-1", n(10)), ("sheet-weight-2", n(11))] {
                assert!((value(id) - expected).abs() < 1e-9, "{line}: {id} {}", value(id));
            }
            assert_eq!(lw, [n(12), n(13)], "{line}");
            count += 1;
        }
        assert_eq!(count, 60);
    }

    #[test]
    fn rounding_noise_does_not_carry() {
        assert_eq!(round_up(700.0 + 1e-10, 10.0), 700.0);
        assert_eq!(round_up(700.1, 10.0), 710.0);
        assert_eq!(round_up(0.0, 10.0), 0.0);
    }
}

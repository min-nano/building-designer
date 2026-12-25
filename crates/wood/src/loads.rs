//! 入力した重さから求める、地震力に対する必要壁量。途中の値は丸めない。

use crate::{AI, KN_PER_WALL_CM, LW, PERIOD, Step, WEIGHT, ai, area_steps, ceil_text, step};
use bd_model::units::{KiloNewton, SquareMeter, WallCm};
use bd_model::{Building, Loads, area};

/// この方法を選んだときの前提
pub(crate) const ASSUMPTIONS: [&str; 1] =
    ["荷重は床面積あたりに直した入力値です。仕様に合う値かどうかは設計者が確かめてください。"];

/// 入力した重さによる、地震力に対する必要壁量。結果は1階、2階の順。
pub(crate) fn required(b: &Building, l: &Loads) -> (Vec<Step>, [WallCm; 2]) {
    let af: [SquareMeter; 2] = [area(&b.floors[0].outline), area(&b.floors[1].outline)];
    let roof = l.roof + l.ceiling_insulation + l.solar;
    let wall = l.outer_wall + l.inner_wall + l.wall_insulation + l.window;
    let floor = l.floor + l.live;
    let mut steps = area_steps(af).to_vec();

    let w2: KiloNewton = roof * af[1] + wall * af[1] * 0.5;
    steps.push(step(
        "weight-2",
        "2階が地震時に負担する重さ Σw2",
        "(G1+D1+D2)·Af2 + 0.5·(G2+G3+D3+D4)·Af2",
        format!("{:.3}×{:.3} + 0.5×{:.3}×{:.3}", roof.0, af[1].0, wall.0, af[1].0),
        w2.0,
        format!("{} [kN]", ceil_text(w2.0, 2)),
        WEIGHT,
    ));
    let w1: KiloNewton =
        roof * (af[0] - af[1]) + wall * af[1] * 0.5 + wall * af[0] * 0.5 + floor * af[1] + w2;
    steps.push(step(
        "weight-1",
        "1階が地震時に負担する重さ Σw1",
        "(Af1−Af2)·(G1+D1+D2) + 0.5·(G2+G3+D3+D4)·Af2 + 0.5·(G2+G3+D3+D4)·Af1 + (G4+P1)·Af2 + Σw2",
        format!(
            "{:.3}×{:.3} + 0.5×{:.3}×{:.3} + 0.5×{:.3}×{:.3} + {:.3}×{:.3} + {:.3}",
            af[0].0 - af[1].0,
            roof.0,
            wall.0,
            af[1].0,
            wall.0,
            af[0].0,
            floor.0,
            af[1].0,
            w2.0
        ),
        w1.0,
        format!("{} [kN]", ceil_text(w1.0, 2)),
        WEIGHT,
    ));

    let t = 0.03 * b.height.0;
    steps.push(step(
        "period",
        "固有周期 T",
        "h·(0.02+0.01α) = 0.03·h",
        format!("0.03×{}", b.height.0),
        t,
        format!("{t:.3} [秒]"),
        PERIOD,
    ));
    let mut lw_af = [WallCm(0.0); 2];
    for (i, w) in [w1, w2].into_iter().enumerate() {
        let n = i + 1;
        let alpha = if w1.0 > 0.0 { w.0 / w1.0 } else { 1.0 };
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
        let lw = ai * b.standard_shear_coefficient * w.0 / (KN_PER_WALL_CM * af[i].0);
        steps.push(step(
            format!("lw-{n}"),
            format!("{n}階の床面積あたりの必要壁量 Lw{n}"),
            "Lw = Ai·Co·Σwi/(0.0196·Afi)",
            format!("{ai:.4}×{}×{:.3}/(0.0196×{:.3})", b.standard_shear_coefficient, w.0, af[i].0),
            lw,
            format!("{} [cm/m²]", ceil_text(lw, 2)),
            LW,
        ));
        lw_af[i] = WallCm(lw * af[i].0);
        steps.push(step(
            format!("seismic-{n}"),
            format!("{n}階 地震力に対する必要壁量"),
            "Lw·Afi",
            format!("{lw:.3}×{:.3}", af[i].0),
            lw_af[i].0,
            format!("{} [cm]", ceil_text(lw_af[i].0, 1)),
            LW,
        ));
    }
    (steps, lw_af)
}

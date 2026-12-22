//! 木造の仕様規定の計算。この版は2階建ての壁量計算だけを行う。
//!
//! 計算の各段は [`Step`] に式・代入・結果・根拠として残し、計算書と画面の両方が同じ記録を使う。
//! 途中の値は丸めない。表示だけを丸め、必要量は切り上げ、存在量は切り捨てる。

use bd_catalog::Source;
use bd_model::units::{KiloNewton, Mm, SquareMeter, WallCm};
use bd_model::{Building, Direction, EPS_MM, GridLine, Wall, WallSpec, area, contains_region};
use serde::Serialize;

/// 判定と切り上げで使う、計算機の丸めに対する許容の割合
const TOLERANCE: f64 = 1e-9;

/// 壁倍率 1 の長さ 1 cm あたりの耐力 kN/cm(1.96 kN/m)
const KN_PER_WALL_CM: f64 = 0.0196;

/// 筋かいの倍率を低減する階高 mm
const BRACE_REDUCTION_HEIGHT: f64 = 3_200.0;

/// 併用したときの倍率の上限
const MAX_MULTIPLIER: f64 = 7.0;

const LW: Source = Source {
    title: "昭56建告1100号 第三第一号",
    checked_on: "2026-12-22",
    unverified: bd_catalog::LATER_AMENDMENT,
};
const WEIGHT: Source = Source {
    title: "国土交通省 必要な壁量等の基準に関する補足資料(令和6年7月8日)",
    checked_on: "2026-12-22",
    unverified: "",
};
const AI: Source = Source { title: "昭55建告1793号 第三", checked_on: "2026-12-22", unverified: "" };
const PERIOD: Source =
    Source {
        title: "昭55建告1793号 第二(木造のため α=1)", checked_on: "2026-12-22", unverified: ""
    };
const WIND: Source = Source {
    title: "昭56建告1100号 第三第二号",
    checked_on: "2026-12-22",
    unverified: bd_catalog::LATER_AMENDMENT,
};
const EXISTING: Source = Source {
    title: "昭56建告1100号 第二",
    checked_on: "2026-12-22",
    unverified: bd_catalog::LATER_AMENDMENT,
};
const REDUCTION: Source = Source {
    title: "昭56建告1100号 別表第一 備考",
    checked_on: "2026-12-22",
    unverified: bd_catalog::LATER_AMENDMENT,
};

/// 計算の1段
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub id: String,
    pub title: String,
    pub formula: String,
    pub substitution: String,
    pub value: f64,
    /// 丸めて単位を付けた結果
    pub result: String,
    pub source: Source,
}

/// 使った壁の仕様と倍率
#[derive(Debug, Clone, Serialize)]
pub struct SpecRow {
    /// 入力で付けた id
    pub symbol: String,
    /// 仕様と、倍率の内訳
    pub spec: String,
    /// 入力した倍率。階高による低減の前の値
    pub multiplier: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WallRow {
    pub id: String,
    /// [`SpecRow`] の記号
    pub symbol: String,
    pub direction: Direction,
    pub length_mm: f64,
    /// 計算に使う倍率
    pub multiplier: f64,
    /// 階高が 3.2 m を超える筋かいの低減 αh。低減の対象でなければ None
    pub alpha: Option<f64>,
    pub quantity: WallCm,
}

/// 同じ倍率の壁の長さの合計
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MultiplierGroup {
    pub multiplier: f64,
    pub length_cm: f64,
}

/// 通り1本の上にある耐力壁の集計
#[derive(Debug, Clone, Serialize)]
pub struct WallLine {
    /// 壁の向き。X方向の壁は Y通りごと、Y方向の壁は X通りごとに集計する
    pub direction: Direction,
    /// 通りの名前。通りからずれていれば "Y3+455" のように書く
    pub label: String,
    /// 通りに直交する向きの位置
    pub position: Mm,
    /// 倍率の大きい順
    pub groups: Vec<MultiplierGroup>,
    pub quantity: WallCm,
}

#[derive(Debug, Clone, Serialize)]
pub struct Judgement {
    /// 1 か 2
    pub storey: usize,
    pub direction: Direction,
    pub seismic: WallCm,
    pub wind: WallCm,
    pub required: WallCm,
    pub existing: WallCm,
    /// 壁量充足率 = 存在壁量 ÷ 必要壁量。1 以上で OK。必要壁量が 0 なら None
    pub sufficiency: Option<f64>,
    /// 小数第2位に切り捨てた壁量充足率
    pub sufficiency_text: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WallQuantity {
    /// 荷重から必要壁量までの計算過程
    pub steps: Vec<Step>,
    /// 1階、2階の耐力壁
    pub walls: [Vec<WallRow>; 2],
    /// 使った壁の仕様。入力に書かれた順
    pub specs: Vec<SpecRow>,
    /// 1階、2階の、通りごとの集計。位置の小さい順
    pub lines: [Vec<WallLine>; 2],
    pub judgements: Vec<Judgement>,
    /// 使った根拠(重複なし)
    pub sources: Vec<Source>,
    /// 計算の前提と、この版が確かめないこと
    pub assumptions: Vec<String>,
    pub ok: bool,
}

/// 計算できない理由。入力は読めても、この版の対応範囲の外にある場合など。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stop {
    pub file: String,
    /// 1 から数えた行番号
    pub line: usize,
    /// 該当する項目(例 "floors.1.walls.W1")
    pub item: String,
    pub message: String,
}

/// 切り上げて表示する。計算機の丸めで生じた端数では繰り上げない。
pub fn ceil_text(v: f64, digits: usize) -> String {
    let k = 10f64.powi(digits as i32);
    let scaled = v * k;
    format!("{:.digits$}", (scaled - scaled.abs().max(1.0) * TOLERANCE).ceil() / k + 0.0)
}

/// 切り捨てて表示する
pub fn floor_text(v: f64, digits: usize) -> String {
    let k = 10f64.powi(digits as i32);
    let scaled = v * k;
    format!("{:.digits$}", (scaled + scaled.abs().max(1.0) * TOLERANCE).floor() / k + 0.0)
}

fn step(
    id: impl Into<String>,
    title: impl Into<String>,
    formula: &str,
    substitution: String,
    value: f64,
    result: String,
    source: Source,
) -> Step {
    Step { id: id.into(), title: title.into(), formula: formula.into(), substitution, value, result, source }
}

pub fn wall_quantity(b: &Building) -> Result<WallQuantity, Vec<Stop>> {
    let mut stops = Vec::new();
    let stop = |item: String, message: String| {
        let at = b.place(&item);
        Stop { file: at.file, line: at.line, item, message }
    };
    if !contains_region(&b.floors[0].outline, &b.floors[1].outline) {
        stops.push(stop(
            "floors.2.outline".into(),
            "2階が1階の外側に張り出しています。重さの式が張り出しを想定していないため計算しません".into(),
        ));
    }
    // 使っていない仕様の書き間違いも知らせる
    let mut specs = Vec::new();
    for spec in &b.wall_specs {
        match rate(spec) {
            Ok(rate) => specs.push(rate),
            Err(message) => stops.push(stop(format!("wall_specs.{}", spec.id), message)),
        }
    }
    if !stops.is_empty() {
        return Err(stops);
    }
    let mut used = Vec::new();
    let walls = [0, 1].map(|storey| {
        let row = |w: &Wall| {
            let rate = specs.iter().find(|r| r.spec.id == w.spec)?;
            Some(wall_row(b.levels.storey_height(storey).0, w, rate, &mut used))
        };
        b.floors[storey].walls.iter().filter_map(row).collect::<Vec<_>>()
    });

    let (steps, seismic) = seismic(b);
    let mut steps = steps;
    let mut judgements = Vec::new();
    for storey in [0, 1] {
        for direction in [Direction::X, Direction::Y] {
            let area = b.floors[storey].wind_area;
            let (name, area) = match direction {
                Direction::X => ("X", area.x),
                Direction::Y => ("Y", area.y),
            };
            let wind = WallCm(area.0 * b.wind_factor);
            steps.push(step(
                format!("wind-{}{}", storey + 1, name.to_lowercase()),
                format!("{}階{name}方向 風圧力に対する必要壁量", storey + 1),
                "見付面積 × 見付面積に乗じる値",
                format!("{} [m²] × {} [cm/m²]", area.0, b.wind_factor),
                wind.0,
                format!("{} [cm]", ceil_text(wind.0, 1)),
                WIND,
            ));
            let existing =
                walls[storey].iter().filter(|w| w.direction == direction).map(|w| w.quantity).sum();
            judgements.push(judge(storey, direction, seismic[storey], wind, existing));
        }
    }
    let mut sources = Vec::new();
    for s in steps.iter().map(|s| s.source).chain([EXISTING]).chain(used) {
        if !sources.contains(&s) {
            sources.push(s);
        }
    }
    let ok = judgements.iter().all(|j| j.ok);
    specs.retain(|r| walls.iter().flatten().any(|w| w.symbol == r.spec.id));
    let lines = [0, 1].map(|storey| wall_lines(b, storey, &walls[storey]));
    let assumptions = assumptions(b, &specs);
    let specs = specs
        .into_iter()
        .map(|r| SpecRow { symbol: r.spec.id.clone(), spec: r.text, multiplier: r.spec.multiplier })
        .collect();
    Ok(WallQuantity { steps, walls, specs, lines, judgements, sources, assumptions, ok })
}

/// 耐力壁を通りごとに集計する。`rows` は `walls` と同じ並び
fn wall_lines(b: &Building, storey: usize, rows: &[WallRow]) -> Vec<WallLine> {
    let mut lines: Vec<WallLine> = Vec::new();
    for (w, row) in b.floors[storey].walls.iter().zip(rows) {
        let (position, grid) = match w.direction {
            Direction::X => (w.from.y, &b.grid_y),
            Direction::Y => (w.from.x, &b.grid_x),
        };
        let found = lines
            .iter()
            .position(|l| l.direction == w.direction && (l.position.0 - position.0).abs() < EPS_MM);
        let i = found.unwrap_or_else(|| {
            lines.push(WallLine {
                direction: w.direction,
                label: line_label(grid, position),
                position,
                groups: Vec::new(),
                quantity: WallCm(0.0),
            });
            lines.len() - 1
        });
        let line = &mut lines[i];
        line.quantity = WallCm(line.quantity.0 + row.quantity.0);
        let length_cm = row.length_mm / 10.0;
        match line.groups.iter_mut().find(|g| (g.multiplier - row.multiplier).abs() < TOLERANCE) {
            Some(g) => g.length_cm += length_cm,
            None => line.groups.push(MultiplierGroup { multiplier: row.multiplier, length_cm }),
        }
    }
    for l in &mut lines {
        l.groups.sort_by(|a, b| b.multiplier.total_cmp(&a.multiplier));
    }
    lines.sort_by(|a, b| a.position.0.total_cmp(&b.position.0));
    lines
}

/// 位置を通りの名前で表す。ずれていれば、手前の通り(なければ最初の通り)からの mm を付ける。
fn line_label(grid: &[GridLine], position: Mm) -> String {
    let before = grid.iter().rfind(|g| g.position.0 <= position.0 + EPS_MM).or(grid.first());
    let Some(line) = before else { return String::new() };
    let offset = position.0 - line.position.0;
    if offset.abs() < EPS_MM {
        line.label.clone()
    } else {
        format!("{}{:+}", line.label, (offset * 100.0).round() / 100.0)
    }
}

fn judge(storey: usize, direction: Direction, seismic: WallCm, wind: WallCm, existing: WallCm) -> Judgement {
    let required = WallCm(seismic.0.max(wind.0));
    let sufficiency = (required.0 > 0.0).then(|| existing.0 / required.0);
    Judgement {
        storey: storey + 1,
        direction,
        seismic,
        wind,
        required,
        existing,
        sufficiency,
        sufficiency_text: sufficiency.map_or("—".into(), |r| floor_text(r, 2)),
        ok: sufficiency.is_some_and(|r| r >= 1.0 - TOLERANCE),
    }
}

/// 地震力に対する必要壁量。結果は1階、2階の順。
fn seismic(b: &Building) -> (Vec<Step>, [WallCm; 2]) {
    let l = &b.loads;
    let af: [SquareMeter; 2] = [area(&b.floors[0].outline), area(&b.floors[1].outline)];
    let roof = l.roof + l.ceiling_insulation + l.solar;
    let wall = l.outer_wall + l.inner_wall + l.wall_insulation + l.window;
    let floor = l.floor + l.live;
    let mut steps = Vec::new();

    for (i, a) in af.iter().enumerate() {
        steps.push(step(
            format!("area-{}", i + 1),
            format!("{}階の床面積 Af{}", i + 1, i + 1),
            "床の外形で囲む面積",
            format!("floors.{}.outline による", i + 1),
            a.0,
            format!("{:.2} [m²]", a.0),
            LW,
        ));
    }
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
        let lw = ai * b.co * w.0 / (KN_PER_WALL_CM * af[i].0);
        steps.push(step(
            format!("lw-{n}"),
            format!("{n}階の床面積あたりの必要壁量 Lw{n}"),
            "Lw = Ai·Co·Σwi/(0.0196·Afi)",
            format!("{ai:.4}×{}×{:.3}/(0.0196×{:.3})", b.co, w.0, af[i].0),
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

fn ai(alpha: f64, t: f64) -> f64 {
    1.0 + (1.0 / alpha.sqrt() - alpha) * 2.0 * t / (1.0 + 3.0 * t)
}

/// 仕様の倍率を、登録済みの面材・筋かいの値で確かめた結果
struct Rate<'a> {
    spec: &'a WallSpec,
    /// 仕様と、倍率の内訳
    text: String,
    /// 登録済みの面材の倍率の合計
    panels: f64,
    /// 登録済みの筋かいの倍率。なければ 0
    brace: f64,
    sources: Vec<Source>,
}

/// 入力した倍率を確かめる。小さい倍率も壁の釣り合い(偏心)の検討では安全側と言えないので、
/// 登録済みの仕様だけなら告示の値との一致を求め、登録のない仕様なら入力値をそのまま使う。
fn rate(spec: &WallSpec) -> Result<Rate<'_>, String> {
    let mut parts: Vec<String> = spec.name.iter().cloned().collect();
    let mut sources = Vec::new();
    // 名前を付けた仕様の倍率は全体で1つの入力値なので、内訳の数値を書かない
    let part = |name: String, v: f64| if spec.name.is_some() { name } else { format!("{name} {v:.1}") };
    let mut panels = 0.0;
    for (side, key) in [("屋外側", &spec.outer), ("屋内側", &spec.inner)] {
        let Some(key) = key else { continue };
        let p = bd_catalog::panel(key).ok_or_else(|| {
            let known: Vec<_> = bd_catalog::PANELS.iter().map(|p| p.key).collect();
            format!("面材 \"{key}\" は登録されていません(登録済み: {})", known.join("、"))
        })?;
        panels += p.multiplier;
        sources.push(p.source);
        parts.push(part(format!("{side} {}", p.name), p.multiplier));
    }
    let mut brace = 0.0;
    if let Some(key) = &spec.brace {
        let b = bd_catalog::brace(key).ok_or_else(|| {
            let known: Vec<_> = bd_catalog::BRACES.iter().map(|p| p.key).collect();
            format!("筋かい \"{key}\" は登録されていません(登録済み: {})", known.join("、"))
        })?;
        let how = if spec.cross { "(たすき掛け)" } else { "" };
        brace = if spec.cross { b.double } else { b.single };
        sources.push(b.source);
        parts.push(part(format!("{}{how}", b.name), brace));
    }
    let mut text = parts.join(" + ");
    if spec.name.is_some() {
        // 倍率の根拠は設計者が示すので、登録済みの仕様の根拠を挙げない
        sources.clear();
    } else {
        let sum = panels + brace;
        let total = sum.min(MAX_MULTIPLIER);
        if (spec.multiplier - total).abs() > TOLERANCE {
            return Err(format!(
                "倍率 {} が、この仕様の告示の値 {total:.1} と違います。登録のない仕様なら name に名前を書いてください",
                spec.multiplier
            ));
        }
        if sum > MAX_MULTIPLIER {
            text += &format!("(合計 {sum:.1}、上限 {MAX_MULTIPLIER:.0})");
        }
    }
    Ok(Rate { spec, text, panels, brace, sources })
}

fn wall_row(height: f64, w: &Wall, rate: &Rate, used: &mut Vec<Source>) -> WallRow {
    used.extend(&rate.sources);
    // 登録のない仕様は、低減の扱いも設計者が決める
    let reduced = rate.spec.name.is_none() && rate.brace > 0.0 && height > BRACE_REDUCTION_HEIGHT + EPS_MM;
    let alpha = reduced.then(|| brace_reduction(w.length().0, height));
    let multiplier = match alpha {
        None => rate.spec.multiplier,
        // 筋かいだけを低減してから足し、最後に上限をかける(第二第十三号)
        Some(alpha) => {
            used.push(REDUCTION);
            (rate.panels + rate.brace * alpha).min(MAX_MULTIPLIER)
        }
    };
    WallRow {
        id: w.id.clone(),
        symbol: rate.spec.id.clone(),
        direction: w.direction,
        length_mm: w.length().0,
        multiplier,
        alpha,
        quantity: w.length().wall_quantity(multiplier),
    }
}

/// 高さが 3.2 m を超える筋かいの低減 αh = 3.5·Ld/Ho(1.0 以下)
fn brace_reduction(span: f64, height: f64) -> f64 {
    if height > BRACE_REDUCTION_HEIGHT + bd_model::EPS_MM { (3.5 * span / height).min(1.0) } else { 1.0 }
}

fn assumptions(b: &Building, specs: &[Rate]) -> Vec<String> {
    let mut v: Vec<String> = [
        "確かめたのは壁量だけです。壁の配置(四分割法)、柱の小径、柱頭・柱脚の接合部、基礎、横架材は、この版では計算していません。",
        "床面積は outline で囲む面積です。小屋裏の物置等の面積は加えていません。該当する場合は使えません。",
        "見付面積は入力値です。各階の床から 1.35 m 以下を除き、上の階を含めた値かどうかは設計者が確かめてください。",
        "荷重は床面積あたりに直した入力値です。仕様に合う値かどうかは設計者が確かめてください。",
        "壁の倍率は入力値です。登録済みの面材と筋かいは、告示の値の合計(上限 7)と一致することを確かめました。その組み合わせを併用できるか、くぎ・受材・最小寸法などの構造方法を満たすかは確かめていません。",
        "準耐力壁等は存在壁量に算入していません。",
        "積雪荷重は、地震時の重さに含めていません。",
        "構造計算の認定や評定を受けたプログラムではありません。確認申請に使う前に、別の方法で照合してください。",
    ]
    .map(String::from)
    .into();
    if b.co < 0.3 {
        v.push(format!(
            "標準せん断力係数は {} です。特定行政庁が指定する軟弱地盤の区域では 0.3 が必要です。",
            b.co
        ));
    }
    let named: Vec<&str> =
        specs.iter().filter(|r| r.spec.name.is_some()).map(|r| r.spec.id.as_str()).collect();
    if !named.is_empty() {
        v.push(format!(
            "壁の仕様 {} は登録のない仕様です。倍率の根拠(大臣認定など)は設計者が示してください。",
            named.join("、")
        ));
        let tall = [0, 1].iter().any(|s| b.levels.storey_height(*s).0 > BRACE_REDUCTION_HEIGHT + EPS_MM);
        if tall && specs.iter().any(|r| r.spec.name.is_some() && r.brace > 0.0) {
            v.push(
                "登録のない仕様では、階高が 3.2 m を超える筋かいの低減を行わず、入力した倍率をそのまま使いました。"
                    .into(),
            );
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_on_the_safe_side() {
        assert_eq!(ceil_text(0.991, 2), "1.00");
        assert_eq!(ceil_text(1.0000000000002, 2), "1.00");
        assert_eq!(ceil_text(1.0001, 2), "1.01");
        assert_eq!(ceil_text(0.1 + 0.2, 1), "0.3");
        assert_eq!(floor_text(2.4999999999999996, 1), "2.5");
        assert_eq!(floor_text(2.49, 1), "2.4");
        assert_eq!(ceil_text(0.0, 1), "0.0");
    }

    #[test]
    fn names_positions_between_grid_lines() {
        let line = |label: &str, v| GridLine { label: label.into(), position: Mm(v) };
        let grid = [line("X1", 0.0), line("X2", 910.0)];
        for (v, name) in
            [(0.0, "X1"), (910.0, "X2"), (455.0, "X1+455"), (1000.5, "X2+90.5"), (-300.0, "X1-300")]
        {
            assert_eq!(line_label(&grid, Mm(v)), name);
        }
    }

    #[test]
    fn judgement_and_shown_sufficiency_agree() {
        let j = |r, e| judge(0, Direction::X, WallCm(r), WallCm(0.0), WallCm(e));
        assert!(j(100.0, 100.0).ok);
        assert_eq!(j(100.0, 100.0).sufficiency_text, "1.00");
        // わずかな不足を 1.00 と表示しない
        let short = j(100.01, 100.0);
        assert!(!short.ok);
        assert_eq!(short.sufficiency_text, "0.99");
        assert_eq!(j(100.0, 150.0).sufficiency_text, "1.50");
        assert_eq!(j(100.0, 0.0).sufficiency_text, "0.00");
        let none = j(0.0, 0.0);
        assert!(!none.ok && none.sufficiency.is_none());
    }

    #[test]
    fn brace_reduction_starts_above_3200() {
        assert_eq!(brace_reduction(910.0, 3200.0), 1.0);
        assert!((brace_reduction(910.0, 3500.0) - 0.91).abs() < 1e-12);
        assert_eq!(brace_reduction(1820.0, 3500.0), 1.0);
    }

    #[test]
    fn ai_is_one_at_the_ground_floor() {
        assert_eq!(ai(1.0, 0.21), 1.0);
        // 手計算: 1 + (1/√0.25 − 0.25)×2×0.2/(1+0.6) = 1 + 1.75×0.25
        assert!((ai(0.25, 0.2) - 1.4375).abs() < 1e-12);
    }
}

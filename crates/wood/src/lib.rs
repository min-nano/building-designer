//! 木造の仕様規定の計算。この版は2階建ての壁量計算だけを行う。
//!
//! 計算の各段は [`Step`] に式・代入・結果・根拠として残し、計算書と画面の両方が同じ記録を使う。
//! 途中の値は丸めない。表示だけを丸め、必要量は切り上げ、存在量は切り捨てる。

use bd_model::units::{KiloNewton, Mm, SquareMeter, WallCm};
use bd_model::{
    Building, Direction, EPS_MM, Element, GridLine, Wall, WallCombination, WallSpec, area, contains_region,
    floor_item,
};
use serde::Serialize;

/// 判定と切り上げで使う、計算機の丸めに対する許容の割合
const TOLERANCE: f64 = 1e-9;

/// 壁倍率 1 の長さ 1 cm あたりの耐力 kN/cm(1.96 kN/m)
const KN_PER_WALL_CM: f64 = 0.0196;

/// 筋かいの倍率を低減する階高 mm
const BRACE_REDUCTION_HEIGHT: f64 = 3_200.0;

/// 併用したときの倍率の上限
const MAX_MULTIPLIER: f64 = 7.0;

/// 計算の根拠。確かめられていない点を必ず付ける
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Source {
    /// 法令・告示・資料の名前と条項
    pub title: &'static str,
    /// 確かめた日
    pub checked_on: &'static str,
    /// 確かめられていない点。空でも、確かめた資料の範囲は docs/sources.md による
    pub unverified: &'static str,
}

/// 昭56建告1100号の、令和6年国土交通省告示第447号より後の改正について
const LATER_AMENDMENT: &str =
    "令和6年告示第447号までの条文で確認。令和7年告示第976号による改正の内容は未確認";

const LW: Source =
    Source {
        title: "昭56建告1100号 第三第一号", checked_on: "2026-12-22", unverified: LATER_AMENDMENT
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
const WIND: Source =
    Source {
        title: "昭56建告1100号 第三第二号", checked_on: "2026-12-22", unverified: LATER_AMENDMENT
    };
const EXISTING: Source =
    Source { title: "昭56建告1100号 第二", checked_on: "2026-12-22", unverified: LATER_AMENDMENT };
const COMBINATION: Source = Source {
    title: "昭56建告1100号 第一第十三号、第十四号(別表第十一、第十二)、第二第十三号",
    checked_on: "2026-12-23",
    unverified: LATER_AMENDMENT,
};
const REDUCTION: Source =
    Source {
        title: "昭56建告1100号 別表第一 備考", checked_on: "2026-12-22", unverified: LATER_AMENDMENT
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
    /// 仕様の名前と認定番号
    pub spec: String,
    /// 入力した倍率。階高による低減の前の値
    pub multiplier: f64,
}

/// 配置した壁の要素1つ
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
}

/// 同じ要素が重なっている区間。壁量はこの単位で求める
#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    pub direction: Direction,
    /// 通りの名前
    pub line: String,
    /// 両端の位置の名前(小さい順)
    pub ends: [String; 2],
    /// 壁に沿う向きの両端の位置 mm
    pub span: [f64; 2],
    /// 通りに直交する向きの位置
    pub position: Mm,
    /// 重なっている要素の id と記号。仕様が入力に書かれた順
    pub walls: Vec<String>,
    pub symbols: Vec<String>,
    /// 倍率の和
    pub sum: f64,
    /// 上限をかけた倍率
    pub multiplier: f64,
    /// 使った `wall_combinations` の id
    pub combination: Option<String>,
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
    /// 1階、2階に配置した要素
    pub walls: [Vec<WallRow>; 2],
    /// 1階、2階の、要素の重なりが同じ区間
    pub segments: [Vec<Segment>; 2],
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
    if !stops.is_empty() {
        return Err(stops);
    }
    let mut used = Vec::new();
    let walls = [0, 1].map(|storey| {
        let row = |w: &Wall| {
            let row = wall_row(b.levels.storey_height(storey).0, w, b.wall_spec(&w.spec)?);
            if row.alpha.is_some() {
                used.push(REDUCTION);
            }
            Some(row)
        };
        b.floors[storey].walls.iter().filter_map(row).collect::<Vec<_>>()
    });

    let mut segments: [Vec<Segment>; 2] = Default::default();
    for (storey, out) in segments.iter_mut().enumerate() {
        match find_segments(b, storey, &walls[storey]) {
            Ok(v) => *out = v,
            Err(e) => {
                stops.extend(e.into_iter().map(|(id, m)| stop(floor_item(storey, "walls", &id), m)));
            }
        }
    }
    if !stops.is_empty() {
        return Err(stops);
    }
    if segments.iter().flatten().any(|s| s.walls.len() > 1 && s.combination.is_none()) {
        used.push(COMBINATION);
    }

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
                segments[storey].iter().filter(|s| s.direction == direction).map(|s| s.quantity).sum();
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
    let placed = |s: &&WallSpec| walls.iter().flatten().any(|w| w.symbol == s.id);
    let specs: Vec<&WallSpec> = b.wall_specs.iter().filter(placed).collect();
    let lines = [0, 1].map(|storey| wall_lines(&segments[storey]));
    let assumptions = assumptions(b, &specs, &segments);
    let specs = specs
        .into_iter()
        .map(|s| SpecRow {
            symbol: s.id.clone(),
            spec: match &s.approval {
                Some(number) => format!("{}(大臣認定 {number})", s.name),
                None => s.name.clone(),
            },
            multiplier: s.multiplier,
        })
        .collect();
    Ok(WallQuantity { steps, walls, segments, specs, lines, judgements, sources, assumptions, ok })
}

/// 1つの線の上にある壁を、要素の重なりが変わる位置で区切る。`rows` は `walls` と同じ並び。
/// 許可されていない重なりがあれば、壁の id と理由を返す。
fn find_segments(
    b: &Building,
    storey: usize,
    rows: &[WallRow],
) -> Result<Vec<Segment>, Vec<(String, String)>> {
    let walls = &b.floors[storey].walls;
    let mut lines: Vec<(Direction, f64)> = Vec::new();
    for w in walls {
        let line = w.span().1;
        if !lines.iter().any(|l| l.0 == w.direction && (l.1 - line).abs() < EPS_MM) {
            lines.push((w.direction, line));
        }
    }
    lines.sort_by(|a, b| a.1.total_cmp(&b.1));

    let order = |id: &str| b.wall_specs.iter().position(|s| s.id == id);
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    for (direction, position) in lines {
        let (across, along) = match direction {
            Direction::X => (&b.grid_y, &b.grid_x),
            Direction::Y => (&b.grid_x, &b.grid_y),
        };
        let mut on_line: Vec<(&Wall, &WallRow)> = walls
            .iter()
            .zip(rows)
            .filter(|(w, _)| w.direction == direction && (w.span().1 - position).abs() < EPS_MM)
            .collect();
        on_line.sort_by_key(|(w, _)| order(&w.spec));
        let mut cuts: Vec<f64> = on_line.iter().flat_map(|(w, _)| w.span().0).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < EPS_MM);
        for (start, end) in cuts.iter().zip(cuts.iter().skip(1)) {
            let middle = (start + end) / 2.0;
            let here: Vec<_> = on_line
                .iter()
                .filter(|(w, _)| {
                    let [from, to] = w.span().0;
                    from < middle && middle < to
                })
                .collect();
            let Some((first, _)) = here.first() else { continue };
            let symbols: Vec<String> = here.iter().map(|(w, _)| w.spec.clone()).collect();
            let ends = [*start, *end].map(|v| line_label(along, Mm(v)));
            let (combination, max) = match limit(b, &symbols) {
                Ok(v) => v,
                Err(m) => {
                    let special =
                        here.iter().find(|(w, _)| !is_standard(b, &w.spec)).map_or(*first, |(w, _)| *w);
                    errors.push((special.id.clone(), format!("{}〜{} の {m}", ends[0], ends[1])));
                    continue;
                }
            };
            let sum: f64 = here.iter().map(|(_, r)| r.multiplier).sum();
            let multiplier = max.map_or(sum, |max| sum.min(max));
            out.push(Segment {
                direction,
                line: line_label(across, Mm(position)),
                ends,
                span: [*start, *end],
                position: Mm(position),
                walls: here.iter().map(|(w, _)| w.id.clone()).collect(),
                symbols,
                sum,
                multiplier,
                combination: combination.map(|c| c.id.clone()),
                quantity: Mm(end - start).wall_quantity(multiplier),
            });
        }
    }
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

fn is_standard(b: &Building, id: &str) -> bool {
    b.wall_spec(id).is_some_and(WallSpec::is_standard)
}

/// 重なりを許す根拠になる入力(告示の決まりによるなら None)と、倍率の和の上限(1つだけなら None)
fn limit<'a>(b: &'a Building, ids: &[String]) -> Result<(Option<&'a WallCombination>, Option<f64>), String> {
    if ids.len() < 2 {
        return Ok((None, None));
    }
    // 認定によらない要素は、両面の面材と筋かい1組までが告示の別表第十一、第十二にある。
    // それより多い重なりは、同じ面の面材か筋かいの重複として、入力の検査で誤りにしてある
    if ids.iter().all(|id| is_standard(b, id)) {
        return Ok((None, Some(MAX_MULTIPLIER)));
    }
    let mut found = b.wall_combinations.iter().filter(|c| matches(&c.specs, ids));
    let name = ids.join(" + ");
    let Some(first) = found.next() else {
        return Err(format!(
            "{name} は、認定の仕様か、面材・筋かい以外を含む重なりです。認めてよければ wall_combinations に書いてください"
        ));
    };
    if let Some(other) = found.find(|c| (c.max - first.max).abs() > TOLERANCE) {
        return Err(format!(
            "{name} が、上限の違う2つの組み合わせ {} と {} に当てはまります",
            first.id, other.id
        ));
    }
    Ok((Some(first), Some(first.max)))
}

/// `ids` の1つずつを、別々の枠に過不足なく入れられるか
fn matches(slots: &[Vec<String>], ids: &[String]) -> bool {
    let Some((id, rest)) = ids.split_first() else { return slots.is_empty() };
    slots.len() == ids.len()
        && slots.iter().enumerate().filter(|(_, slot)| slot.contains(id)).any(|(i, _)| {
            let left: Vec<_> =
                slots.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect();
            matches(&left, rest)
        })
}

/// 区間を通りごとに集計する。`segments` は位置の順
fn wall_lines(segments: &[Segment]) -> Vec<WallLine> {
    let mut lines: Vec<WallLine> = Vec::new();
    for s in segments {
        let same = |l: &WallLine| l.direction == s.direction && (l.position.0 - s.position.0).abs() < EPS_MM;
        let i = lines.iter().position(same).unwrap_or_else(|| {
            lines.push(WallLine {
                direction: s.direction,
                label: s.line.clone(),
                position: s.position,
                groups: Vec::new(),
                quantity: WallCm(0.0),
            });
            lines.len() - 1
        });
        let line = &mut lines[i];
        line.quantity = WallCm(line.quantity.0 + s.quantity.0);
        let length_cm = (s.span[1] - s.span[0]) / 10.0;
        match line.groups.iter_mut().find(|g| (g.multiplier - s.multiplier).abs() < TOLERANCE) {
            Some(g) => g.length_cm += length_cm,
            None => line.groups.push(MultiplierGroup { multiplier: s.multiplier, length_cm }),
        }
    }
    for l in &mut lines {
        l.groups.sort_by(|a, b| b.multiplier.total_cmp(&a.multiplier));
    }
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

/// 倍率は入力値を使う。階高による低減は、告示の筋かいだけに行う(認定の仕様の扱いは認定書による)。
fn wall_row(height: f64, w: &Wall, spec: &WallSpec) -> WallRow {
    let brace = matches!(spec.element, Element::Brace { .. }) && spec.is_standard();
    let alpha =
        (brace && height > BRACE_REDUCTION_HEIGHT + EPS_MM).then(|| brace_reduction(w.length().0, height));
    WallRow {
        id: w.id.clone(),
        symbol: spec.id.clone(),
        direction: w.direction,
        length_mm: w.length().0,
        multiplier: spec.multiplier * alpha.unwrap_or(1.0),
        alpha,
    }
}

/// 高さが 3.2 m を超える筋かいの低減 αh = 3.5·Ld/Ho(1.0 以下)
fn brace_reduction(span: f64, height: f64) -> f64 {
    if height > BRACE_REDUCTION_HEIGHT + bd_model::EPS_MM { (3.5 * span / height).min(1.0) } else { 1.0 }
}

fn assumptions(b: &Building, specs: &[&WallSpec], segments: &[Vec<Segment>; 2]) -> Vec<String> {
    let mut v: Vec<String> = [
        "確かめたのは壁量だけです。壁の配置(四分割法)、柱の小径、柱頭・柱脚の接合部、基礎、横架材は、この版では計算していません。",
        "床面積は outline で囲む面積です。小屋裏の物置等の面積は加えていません。該当する場合は使えません。",
        "見付面積は入力値です。各階の床から 1.35 m 以下を除き、上の階を含めた値かどうかは設計者が確かめてください。",
        "荷重は床面積あたりに直した入力値です。仕様に合う値かどうかは設計者が確かめてください。",
        "壁の仕様の名前と倍率は入力値です。告示の値や認定書と一致するか、くぎ・受材・最小寸法などの構造方法を満たすかは、設計者が確かめてください。",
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
    let approved: Vec<&str> = specs.iter().filter(|s| !s.is_standard()).map(|s| s.id.as_str()).collect();
    let tall = [0, 1].iter().any(|s| b.levels.storey_height(*s).0 > BRACE_REDUCTION_HEIGHT + EPS_MM);
    if !approved.is_empty() && tall {
        v.push(format!(
            "壁の仕様 {} では、階高が 3.2 m を超えるときの低減を行わず、入力した倍率をそのまま使いました。",
            approved.join("、")
        ));
    }
    let used = |c: &&WallCombination| {
        segments.iter().flatten().any(|s| s.combination.as_deref() == Some(c.id.as_str()))
    };
    for c in b.wall_combinations.iter().filter(used) {
        let specs: Vec<String> = c.specs.iter().map(|s| s.join("か")).collect();
        v.push(format!(
            "組み合わせ {}({}、倍率の和の上限 {})は設計者の入力です。併用できる根拠は設計者が示してください。",
            c.id,
            specs.join(" + "),
            c.max
        ));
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

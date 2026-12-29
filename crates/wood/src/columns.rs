//! 柱の小径。横架材の間の距離と、柱が負担する荷重から必要な小径を求め、柱ごと、方向ごとに確かめる。
//!
//! 求め方は2つ。告示の算定式と、座屈の理論式(公開されている表計算ツールの方法)。どちらも積雪を含まない長期の荷重による。

use crate::seismic::{self, FloorWeights, Purpose, SurfaceLoad, TOOL};
use crate::{Step, Stop, TOLERANCE, ceil_text, position_name, step};
use bd_model::column::ColumnMethod;
use bd_model::seismic::Weights;
use bd_model::units::{Mm, NPerMm2, SquareMeter};
use bd_model::wall::Layer;
use bd_model::{
    Alignment, Area, Building, Direction, EPS_MM, FloorLayer, Member, MemberRole, Point, SectionShape,
    Source, on_segment,
};
use serde::Serialize;

const AMENDED: &str = "令和6年国交告第447号による改正後の本文で確認。その後の改正の有無は未確認";
const RATIO: Source = Source {
    title: "建築基準法施行令 第43条第1項、平12建告1349号 第一第1項",
    checked_on: "2026-12-29",
    unverified: AMENDED,
};
/// 告示の第2項は、柱が負担する荷重を実況に応じて計算してよいとだけ定めるので、式はツールによる
const BUCKLING: Source = Source {
    title: "平12建告1349号 第一第2項、日本住宅・木材技術センター 表計算ツール(在来軸組工法用)ver1.2 の座屈の理論式",
    checked_on: "2026-12-29",
    unverified: AMENDED,
};
const SLENDERNESS: Source =
    Source { title: "建築基準法施行令 第43条第6項", checked_on: "2026-12-29", unverified: "" };
const LOAD: Source = Source {
    title: "平12建告1349号 第一第1項、国土交通省 意見募集の結果(令和6年5月31日)No.47、No.48",
    checked_on: "2026-12-29",
    unverified: "面ごとの荷重を階に分けて合計する方法は、必要壁量と同じで、独自の解釈",
};

/// 有効細長比の上限
const MAX_SLENDERNESS: f64 = 150.0;

/// 記号と式と根拠。どの柱でも同じなので、1度だけ書く
#[derive(Debug, Clone, Serialize)]
pub struct Rule {
    pub symbol: &'static str,
    pub formula: &'static str,
    pub source: Source,
}

const FORMULA_RULES: [Rule; 1] = [Rule {
    symbol: "必要な小径 de [mm]",
    formula: "(0.027 + 22.5·Wdi/l²)·l、l は横架材の間の垂直距離 [mm]",
    source: RATIO,
}];
const BUCKLING_RULES: [Rule; 2] = [
    Rule {
        symbol: "a [mm]",
        formula: "√(Wdi·Ae/(1.1/3·Fc))。Ae は柱1本が負担する床面積 [m²]、Fc は圧縮の基準強度 [N/mm²]",
        source: BUCKLING,
    },
    Rule {
        symbol: "必要な小径 de [mm]",
        formula: "l/52.7 > a のとき (12·l²·a²/3000)^(1/4)、l/8.66 < a のとき a、ほかは l/75.05 + √((l/75.05)² + a²/1.3)。l は横架材の間の垂直距離 [mm]",
        source: BUCKLING,
    },
];
const SLENDERNESS_RULE: Rule = Rule {
    symbol: "有効細長比 λ",
    formula: "l/i ≦ 150。i は断面二次半径 [mm] で、長方形では d/√12、円では d/4。d は柱のその方向の寸法 [mm]",
    source: SLENDERNESS,
};

/// 1方向の検討
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SizeCheck {
    pub direction: Direction,
    /// この方向の柱の寸法
    pub size: Mm,
    /// 必要な小径と比べる大きさ。座屈の理論式は正方形の柱の式なので、
    /// 断面積も断面二次半径も柱を超えない、いちばん大きい正方形の1辺とする。正方形の柱と、長方形の短い方の辺では `size` と同じ
    pub effective_size: Mm,
    /// 面材の耐力壁がこの方向に取り付くか。取り付けば、必要な小径の検討を要しない
    pub is_braced: bool,
    /// 有効細長比
    pub slenderness: f64,
    pub ok: bool,
}

/// 柱1本の、1つの階の検討
#[derive(Debug, Clone, Serialize)]
pub struct ColumnCheck {
    /// 部材の id
    pub column: String,
    /// X通りとY通りの名前
    pub at: [String; 2],
    pub position: Point,
    pub section: SectionShape,
    /// 横架材の間の垂直距離
    pub length: Mm,
    /// 木材の名前と基準強度。座屈の理論式だけで使う
    pub material: Option<(String, NPerMm2)>,
    /// 求めた必要な小径。有効細長比による分は含まない
    pub required: Mm,
    /// X方向とY方向
    pub checks: [SizeCheck; 2],
    pub ok: bool,
}

/// 柱の小径の検討
#[derive(Debug, Clone, Serialize)]
pub struct Columns {
    pub method: ColumnMethod,
    /// 柱1本が負担する床面積。座屈の理論式だけで使う
    pub load_area: Option<SquareMeter>,
    /// 階が負担する、床面積あたりの荷重 Wd までの計算過程
    pub steps: Vec<Step>,
    pub rules: Vec<Rule>,
    /// 1階、2階の柱。図の左上から順
    pub storeys: [Vec<ColumnCheck>; 2],
    /// 確かめられない柱や、足りない入力
    pub undecided: Vec<Stop>,
    pub sources: Vec<Source>,
    pub assumptions: Vec<String>,
    /// すべての柱を確かめられて、足りているか
    pub ok: bool,
}

/// 告示の算定式による、必要な小径 mm。`wd` は N/m²、`l` は mm
fn by_formula(wd: f64, l: f64) -> f64 {
    0.027 * l + 22.5 * wd / l
}

/// 座屈の理論式による、必要な小径 mm。正方形の柱が、`area` m² 分の荷重を支えられる大きさ。
/// 長期の許容圧縮応力度 1.1/3·Fc に、細長比で決まる座屈の低減 η を掛ける。
/// η は、λ ≦ 30 で 1、λ ≦ 100 で 1.3 − 0.01λ、それを超えれば 3000/λ²
fn by_buckling(wd: f64, area: f64, strength: f64, l: f64) -> f64 {
    let a = (wd * area / (1.1 / 3.0 * strength)).sqrt();
    if l / 52.7 > a {
        (12.0 * l * l * a * a / 3000.0).powf(0.25)
    } else if l / 8.66 < a {
        a
    } else {
        let k = l / 75.05;
        k + (k * k + a * a / 1.3).sqrt()
    }
}

/// 層の横架材のうち、柱の芯が幅の中に入るものの、[下端, 天端] の高さ mm。
/// 層のレベルを基準に書いた横架材は、レベルからずらしてあっても、その層のものとする
fn beams_at(b: &Building, layer: usize, p: Point) -> Vec<[f64; 2]> {
    let [low, high] = b.layer_range(layer);
    let FloorLayer { levels, floor_level, .. } = &b.layers[layer];
    let is_based = |level| levels.contains(&level) || floor_level.is_some_and(|f| f.level == level);
    let beams = b.members.iter().filter(|m| matches!(m.role, MemberRole::Beam(_)) && m.is_horizontal());
    let range = |m: &Member| {
        let [width, depth] = m.size().map(|v| v.0);
        let top = m.from.height.z.0 + if m.alignment == Alignment::Center { depth / 2.0 } else { 0.0 };
        let is_within = low.0 - EPS_MM < top && top < high.0 + EPS_MM;
        let is_here = is_within || is_based(m.from.height.level);
        (is_here && is_on(m, p, width / 2.0)).then_some([top - depth, top])
    };
    beams.filter_map(range).collect()
}

/// 点が、水平な部材の芯から `half` までの範囲にあるか
fn is_on(m: &Member, p: Point, half: f64) -> bool {
    let (a, b) = (m.from.at, m.to.at);
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    let length = dx.hypot(dy);
    let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
    let (along, across) = ((px * dx + py * dy) / length, (px * dy - py * dx) / length);
    across.abs() < half + EPS_MM && -half - EPS_MM < along && along < length + half + EPS_MM
}

/// 階の柱の、横架材の間の垂直距離 mm。高さの違う横架材が集まる所では、いちばん長くなる組み合わせ
fn clear_length(b: &Building, storey: usize, m: &Member) -> Result<f64, String> {
    let [bottom, top] = m.range().map(|v| v.0);
    let [lower, upper] = b.storeys[storey].layers();
    let name = |layer: usize| &b.layers[layer].name;
    let under = |layer| {
        let beams = beams_at(b, layer, m.from.at).into_iter();
        beams.map(|[_, top]| top).filter(|z| *z > bottom - EPS_MM).reduce(f64::min)
    };
    let over = beams_at(b, upper, m.from.at).into_iter().map(|[low, _]| low);
    // 柱が届かない高さの横架材には、支えられていない
    let over = over.filter(|z| bottom < *z && *z < top + EPS_MM).reduce(f64::max);
    let Some(high) = over else {
        return Err(format!(
            "層 {} の高さで、柱を支える横架材が見つからないので、横架材の間の距離を決められません。横架材まで届かない柱や、横架材のない所(吹抜けなど)を通る柱には、まだ対応していません",
            name(upper)
        ));
    };
    // 土台のない柱脚は、柱の下端から測る
    let [low, _] = b.layer_range(lower);
    let foot = under(lower).or_else(|| (bottom > low.0 - EPS_MM && storey == 0).then_some(bottom));
    let Some(foot) = foot else {
        return Err(format!(
            "層 {} の高さで、柱を支える横架材が見つからないので、横架材の間の距離を決められません。横架材のない所(吹抜けなど)を通る柱には、まだ対応していません",
            name(lower)
        ));
    };
    Ok(high - foot)
}

/// 面材の耐力壁が、階の高さいっぱいに、`direction` の向きで柱に取り付くか
fn is_braced(b: &Building, storey: usize, p: Point, direction: Direction) -> bool {
    let is_face = |spec: &str| b.wall_spec(spec).is_some_and(|s| s.element.layer() == Layer::Face);
    b.storey_walls(storey)
        .any(|w| w.direction == direction && on_segment(p, w.from, w.to) && is_face(&w.spec))
}

const ITEM: &str = "column_size";

/// 長方形と仮定するときの、1階、2階が負担する床面積あたりの荷重。`floor` は2階の床の自重と積載。
/// 外周の壁の重さを含むので、内部の柱には大きめの値になる。表計算ツールも、この値を1つだけ使う
fn per_floor_area(w: FloorWeights, floor: f64) -> [f64; 2] {
    let [g1, g2] = w.walls;
    [w.roof + g2 + floor + 0.5 * g1, w.roof + 0.5 * g2]
}

/// 1階、2階が負担する、床面積あたりの荷重 kN/m² と、そこまでの段。決められなければ理由
fn unit_loads(b: &Building, loads: &[SurfaceLoad]) -> Result<(Vec<Step>, [f64; 2]), Vec<String>> {
    let sizes = seismic::sizes(b);
    let mut steps = Vec::new();
    let title = "床面積あたりの荷重 Wdi";
    let result = |v: f64| format!("{} [N/m²]", ceil_text(v * 1000.0, 0));
    let values = match &b.loads.weights {
        Weights::Actual(_) => {
            let mut lacking: Vec<&String> =
                loads.iter().filter(|l| l.frame_weight.is_none()).filter_map(|l| l.live.as_ref()).collect();
            lacking.sort();
            lacking.dedup();
            if !lacking.is_empty() {
                let message = |id| {
                    format!(
                        "loads.actual.live の \"{id}\" に、架構用の積載 frame がありません。柱の小径の検討に使うので、書いてください"
                    )
                };
                return Err(lacking.into_iter().map(message).collect());
            }
            let purpose = Purpose {
                title: "負担する固定荷重と架構用の積載 Wci",
                formula: "Wti + 0.5·Wwi + 上の階の (Wc + 0.5·Ww)。最上階では、上の階の分は 0。積載には架構用の値を使う",
                source: LOAD,
                weight: |l| l.frame_weight.unwrap_or_default(),
            };
            let total = seismic::weights_by_surfaces(loads, &purpose, &mut steps);
            [1, 0].map(|i| {
                let value = total[i] / sizes[i].area;
                let text = format!("{:.3}×1000/{:.3}", total[i], sizes[i].area);
                let formula = "Wci·1000/Afi。Afi は床面積";
                steps.push(step("load", title, formula, text, value * 1000.0, result(value), LOAD).on(i + 1));
                value
            })
        }
        Weights::Rectangle(l) => {
            let Some(live) = l.frame_live else {
                return Err(vec!["loads.rectangle に、架構用の積載 frame_live がありません。柱の小径の検討に使うので、書いてください".into()]);
            };
            if sizes[1].area > sizes[0].area * (1.0 + TOLERANCE) {
                return Err(vec!["2階の床面積が1階より大きいので、長方形と仮定する集計では、柱が負担する荷重が小さく出ます。この場合には対応していません。aggregation を \"actual\" にしてください".into()]);
            }
            // 屋根と壁の値は、地震力の計算の段と同じなので、段には残さない
            let FloorWeights { roof, walls: [g1, g2] } =
                seismic::weights_per_floor_area(l, sizes, &mut Vec::new());
            let floor = l.floor.0;
            let formula = "(gr + 上の階の (g + 床 G4 + 架構用の積載 P2) + 0.5·gi)·1000。最上階では、上の階の分は 0。gr と gi は地震力の計算と同じ";
            let [w1, w2] = per_floor_area(FloorWeights { roof, walls: [g1, g2] }, floor + live.0);
            let mut load = |n: usize, text, value: f64| {
                steps.push(step("load", title, formula, text, value * 1000.0, result(value), TOOL).on(n));
            };
            load(2, format!("({roof:.3} + 0.5×{g2:.3})×1000"), w2);
            load(1, format!("({roof:.3} + ({g2:.3} + {floor} + {}) + 0.5×{g1:.3})×1000", live.0), w1);
            [w2, w1]
        }
    };
    let [w2, w1] = values;
    Ok((steps, [w1, w2]))
}

/// 柱の小径の検討。入力に `[column_size]` がなければ None
pub(crate) fn columns(b: &Building, loads: &[SurfaceLoad]) -> Option<Columns> {
    let sizing = b.column_sizing.as_ref()?;
    let is_formula = sizing.method == ColumnMethod::Formula;
    let mut undecided = Vec::new();
    let mut stop = |item: String, message: String| {
        let at = b.place(&item);
        undecided.push(Stop { file: at.file, line: at.line, item, message });
    };
    let (steps, unit) = match unit_loads(b, loads) {
        Ok((steps, unit)) => (steps, Some(unit)),
        Err(messages) => {
            messages.into_iter().for_each(|m| stop(ITEM.into(), m));
            (Vec::new(), None)
        }
    };
    for m in b.members.iter().filter(|m| m.role == MemberRole::Column && !m.is_vertical()) {
        let message = "傾いた柱です。柱の小径の検討は、鉛直な柱だけに対応しています";
        stop(format!("members.{}", m.id), message.into());
    }
    let mut storeys: [Vec<ColumnCheck>; 2] = Default::default();
    for (i, out) in storeys.iter_mut().enumerate() {
        let Some(wd) = unit.map(|u| u[i] * 1000.0) else { continue };
        if b.storey_columns(i).next().is_none() {
            stop(ITEM.into(), format!("{}階に、鉛直な柱がありません", i + 1));
        }
        for m in b.storey_columns(i) {
            let length = match clear_length(b, i, m) {
                Ok(v) => v,
                Err(message) => {
                    stop(format!("members.{}", m.id), format!("{}階: {message}", i + 1));
                    continue;
                }
            };
            let material = m.material.as_ref().and_then(|c| b.materials.iter().find(|x| x.id == c.id));
            let shape = m.section.shape;
            let required = match (material, sizing.load_area) {
                _ if is_formula && matches!(shape, SectionShape::Circle { .. }) => Err(
                    "断面が円です。告示の算定式の小径を、円のどの寸法とするかを確かめられていないので、まだ対応していません。column_size の method を \"buckling\" にすると、座屈の理論式で確かめられます",
                ),
                _ if is_formula => Ok(by_formula(wd, length)),
                (Some(x), Some(area)) => Ok(by_buckling(wd, area.0, x.compressive_strength.0, length)),
                _ => Err(
                    "木材の名前 material がありません。座屈の理論式には圧縮の基準強度を使うので、materials の名前を選んで書いてください",
                ),
            };
            let required = match required {
                Ok(v) => v,
                Err(message) => {
                    // 通し柱でも、1度だけ知らせる
                    if i == 0 || !b.storey_columns(0).any(|o| o.id == m.id) {
                        stop(format!("members.{}", m.id), message.into());
                    }
                    continue;
                }
            };
            let check = |direction, size: Mm, radius: f64| {
                let slenderness = length / radius;
                let is_braced = is_braced(b, i, m.from.at, direction);
                let square = shape.area().sqrt().min(12f64.sqrt() * radius);
                let effective = if is_formula { size.0 } else { square };
                let is_thick = effective >= required * (1.0 - TOLERANCE);
                let is_stocky = slenderness <= MAX_SLENDERNESS * (1.0 + TOLERANCE);
                SizeCheck {
                    direction,
                    size,
                    effective_size: Mm(effective),
                    is_braced,
                    slenderness,
                    ok: (is_braced || is_thick) && is_stocky,
                }
            };
            let ([width, depth], [x, y]) = (m.size(), shape.radii_of_gyration());
            let checks = [check(Direction::X, width, x), check(Direction::Y, depth, y)];
            out.push(ColumnCheck {
                column: m.id.clone(),
                at: position_name(b, m.from.at),
                position: m.from.at,
                section: shape,
                length: Mm(length),
                material: material.filter(|_| !is_formula).map(|x| (x.id.clone(), x.compressive_strength)),
                required: Mm(required),
                ok: checks.iter().all(|c| c.ok),
                checks,
            });
        }
        out.sort_by(|a, b| {
            let (a, b) = (a.position, b.position);
            b.y.0.total_cmp(&a.y.0).then(a.x.0.total_cmp(&b.x.0))
        });
    }
    let rules: Vec<Rule> = if is_formula { FORMULA_RULES.to_vec() } else { BUCKLING_RULES.to_vec() }
        .into_iter()
        .chain([SLENDERNESS_RULE])
        .collect();
    let mut sources: Vec<Source> = Vec::new();
    for s in steps.iter().map(|s| s.source).chain(rules.iter().map(|r| r.source)) {
        if !sources.contains(&s) {
            sources.push(s);
        }
    }
    let ok = undecided.is_empty() && storeys.iter().flatten().all(|c| c.ok);
    let load_area = sizing.load_area.filter(|_| !is_formula);
    let assumptions = assumptions(b, load_area, &storeys);
    Some(Columns {
        method: sizing.method,
        load_area,
        steps,
        rules,
        storeys,
        undecided,
        sources,
        assumptions,
        ok,
    })
}

fn assumptions(b: &Building, load_area: Option<SquareMeter>, storeys: &[Vec<ColumnCheck>; 2]) -> Vec<String> {
    let mut v = vec![
        "柱の小径は、固定荷重と架構用の積載による長期の荷重だけで確かめています。積雪荷重は、令和6年の改正に関する国の資料のとおり、含めていません。架構用の積載が、施行令第85条の表で大ばり、柱、基礎の計算に使う値かどうかは、設計者が確かめてください。".to_string(),
        "柱の小径に使う長さは、下の横架材の天端から、上の横架材の下端までの距離です。天端やせいの違う横架材が集まる所では、いちばん長くなる組み合わせで測り、向きによらず両方向に使っています。複数の横架材が集まる所の扱いは独自の解釈です。".into(),
        "柱の小径について、柱の切り欠き(施行令第43条第4項)、2階建ての隅柱を通し柱とすること(同第5項)、柱の下の横架材のめり込みは確かめていません。".into(),
    ];
    if storeys.iter().flatten().flat_map(|c| &c.checks).any(|c| c.is_braced) {
        v.push("階の高さいっぱいの面材の耐力壁が取り付く柱は、告示のただし書きにより、その壁の向きには必要な小径の検討を要しないとしています。有効細長比は、壁によらず確かめています。片面だけの面材や、柱の片側だけに付く壁も同じに扱うことは、独自の解釈です。筋かいと、耐力壁でない壁(面だけを書いた外壁や間仕切壁)は、取り付いていても検討を省いていません。".into());
    }
    if let Some(area) = load_area {
        v.push(format!(
            "座屈の理論式では、どの柱も {} m² の床面積の荷重を負担すると仮定しています。負担する床面積がこれを超える柱がないかと、木材の基準強度が樹種と等級に合うかは、設計者が確かめてください。",
            area.0
        ));
        let is_wide = |c: &SizeCheck| c.effective_size.0 < c.size.0 - EPS_MM;
        if storeys.iter().flatten().flat_map(|c| &c.checks).any(is_wide) {
            v.push("座屈の理論式は正方形の柱の式です。長方形の柱の長い方の辺の向きと、円の柱は、断面積も断面二次半径も柱を超えない、いちばん大きい正方形の1辺を、必要な小径と比べています。長方形では同じ断面積の正方形、円では同じ断面二次半径の正方形(直径の 0.866 倍)です。この扱いは独自の解釈です。".into());
        }
    }
    let lean_to = Area::of([&b.indoor(0), &b.indoor(1)], |[here, above]| here && !above);
    if matches!(b.loads.weights, Weights::Actual(_)) && !lean_to.is_empty() {
        v.push(format!(
            "1階のうち {:.2} m² は、上に2階がありません。柱の小径に使う1階の荷重は、階の全体の床面積で割った平均なので、2階のある部分の柱では、実際より小さくなることがあります。",
            lean_to.area().0
        ));
    }
    if matches!(b.loads.weights, Weights::Rectangle(_)) && seismic::sizes(b).iter().any(seismic::has_void) {
        v.push("吹抜けがあります。長方形と仮定する集計では、柱の小径に使う荷重にも、吹抜けの分の屋根と外壁の重さが入らず、小さく出ます。".into());
    }
    v
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6 * b.abs(), "{a} と {b}");
    }

    /// 理論式は、許容できる荷重がちょうど負担する荷重になる大きさを返す
    #[test]
    fn buckling_size_just_carries_the_load() {
        // 低減のない太い柱、中間、細長い柱
        for (wd, area, l) in [(60_000.0, 5.0, 900.0), (3_500.0, 5.0, 2_700.0), (300.0, 5.0, 3_000.0)] {
            let d = by_buckling(wd, area, 17.7, l);
            let slenderness = 12f64.sqrt() * l / d;
            let eta = match slenderness {
                s if s <= 30.0 => 1.0,
                s if s <= 100.0 => 1.3 - 0.01 * s,
                s => 3000.0 / (s * s),
            };
            // 式の係数は、表計算ツールに合わせて丸めてある
            let ratio = 1.1 / 3.0 * eta * 17.7 * d * d / (wd * area);
            assert!((ratio - 1.0).abs() < 1e-3, "{ratio}");
        }
    }

    /// 実物の表計算ツール(ver1.2)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn buckling_matches_the_published_tool() {
        use bd_model::seismic::RectangleWeights;
        use bd_model::units::KnPerM2;
        let mut count = 0;
        for line in include_str!("../tests/columns.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let weights = RectangleWeights {
                roof_area_ratio: 1.0,
                opening_ratio: 0.09,
                roof: kn(2),
                solar: kn(3),
                ceiling_insulation: kn(4),
                outer_wall: kn(5),
                wall_insulation: kn(6),
                window: KnPerM2(0.4),
                inner_wall: KnPerM2(0.2),
                floor: KnPerM2(0.61),
                live: KnPerM2(0.6),
                frame_live: None,
            };
            let storeys = [c[0], c[1]].map(|height| seismic::Storey { height, ..Default::default() });
            let per_area = seismic::weights_per_floor_area(&weights, storeys, &mut Vec::new());
            let loads = per_floor_area(per_area, 0.61 + 1.3);
            for (i, depth) in [120.0, 105.0].into_iter().enumerate() {
                assert!((loads[i] - c[9 + i]).abs() < 1e-9, "{line}: {}", loads[i]);
                // ツールは、階高から決まった寸法を引いて横架材の間の距離とする
                let l = storeys[i].height * 1000.0 - depth;
                let slender = 12f64.sqrt() * l / MAX_SLENDERNESS;
                for (strength, expected) in [(17.7, c[11 + i]), (c[7 + i], c[13 + i])] {
                    let size = by_buckling(loads[i] * 1000.0, 5.0, strength, l).max(slender);
                    assert_eq!(ceil_text(size, 0), expected.to_string(), "{line}");
                }
                count += 1;
            }
        }
        assert_eq!(count, 60);
    }

    #[test]
    fn formula_follows_the_notification() {
        near(by_formula(4_000.0, 2_800.0), 0.027 * 2_800.0 + 22.5 * 4_000.0 / 2_800.0);
    }
}

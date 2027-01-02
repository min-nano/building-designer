//! 柱の小径。横架材の間の距離と、柱が負担する荷重から、柱ごと、方向ごとに確かめる。
//!
//! 確かめ方は2つ。告示の算定式は必要な小径を、座屈の理論式(公開されている表計算ツールの方法)は、
//! 実際の断面の柱が負担できる床面積を求める。どちらも積雪を含まない長期の荷重による。

use crate::load_area::LoadAreas;
use crate::seismic::{self, FloorWeights, Purpose, SurfaceLoad, TOOL};
use crate::{Step, Stop, TOLERANCE, ceil_text, position_name, step};
use bd_model::column::{ColumnMethod, LoadArea};
use bd_model::envelope::FaceRole;
use bd_model::seismic::Weights;
use bd_model::units::{Mm, NPerMm2, SquareMeter};
use bd_model::wall::Layer;
use bd_model::{
    Alignment, Area, Building, Direction, FloorLayer, Member, MemberRole, Point, Section, Source, on_segment,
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
/// 負担する床面積の割り振り。資料の3番目の方法
const NEAREST: Source = Source {
    title: "日本住宅・木材技術センター 「柱が負担する床面積」の確認方法(例) 8〜9頁(最も距離の近い柱に負担させる方法)",
    checked_on: "2026-12-30",
    unverified: "",
};
/// 外周の柱と内部の柱で、荷重に含める壁を分ける
const BY_PLACE: Source = Source {
    title: "日本住宅・木材技術センター 表計算ツール(在来軸組工法用)ver1.2 の、柱の小径別に負担可能面積を求める方法",
    checked_on: "2026-12-30",
    unverified: "面ごとに拾った外壁の重さを、内部の柱の荷重から除くことは、この方法を当てはめた独自の解釈",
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
    formula: "(0.027 + 22.5·Wdi/l²)·l、l はその方向の、横架材の間の垂直距離 [mm]",
    source: RATIO,
}];
const BUCKLING_RULES: [Rule; 2] = [
    Rule {
        symbol: "座屈の低減 η",
        formula: "λ ≦ 30 のとき 1、30 < λ ≦ 100 のとき 1.3 − 0.01·λ、λ > 100 のとき 3000/λ²",
        source: BUCKLING,
    },
    Rule {
        symbol: "負担できる床面積 Aa [m²]",
        formula: "1.1/3·η·Fc·A/Wdi。Fc は圧縮の基準強度 [N/mm²]、A は柱の断面積 [mm²]。Aa ≧ Ae で OK",
        source: BUCKLING,
    },
];
const NEAREST_RULE: Rule = Rule {
    symbol: "負担する床面積 Ae [m²]",
    formula: "階の床のうち、その柱がいちばん近い柱になる所の面積",
    source: NEAREST,
};
const SLENDERNESS_RULE: Rule = Rule {
    symbol: "有効細長比 λ",
    formula: "l/i ≦ 150。l はその方向の、横架材の間の垂直距離 [mm]、i は断面二次半径 [mm] で、長方形では d/√12、円では d/4。d は柱のその方向の寸法 [mm]",
    source: SLENDERNESS,
};

/// 1方向の検討
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SizeCheck {
    pub direction: Direction,
    /// この方向の柱の寸法。円では直径
    pub size: Mm,
    /// この方向の、横架材の間の垂直距離
    pub length: Mm,
    /// 必要な小径。告示の算定式だけで求める。有効細長比による分は含まない
    pub required: Option<Mm>,
    /// 有効細長比
    pub slenderness: f64,
    /// 有効細長比が上限以下か。面材の耐力壁によらず確かめる
    pub is_stocky: bool,
    /// 柱が負担できる床面積。座屈の理論式だけで求める
    pub allowable: Option<SquareMeter>,
    /// 小径か、負担できる床面積が足りるか。面材の耐力壁がこの方向に取り付けば、検討を要しないので `None`
    pub is_enough: Option<bool>,
    /// どちらの検討も満たすか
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
    /// 断面の名前と形
    pub section: Section,
    /// 木材の名前と基準強度。座屈の理論式だけで使う
    pub material: Option<(String, NPerMm2)>,
    /// 柱が負担する床面積。座屈の理論式だけで使う
    pub load_area: Option<SquareMeter>,
    /// 外壁に面する柱か。柱ごとに床面積を割り振るときだけ分ける
    pub is_outer: Option<bool>,
    /// X方向とY方向
    pub checks: [SizeCheck; 2],
    pub ok: bool,
}

/// 柱の小径の検討
#[derive(Debug, Clone, Serialize)]
pub struct Columns {
    pub method: ColumnMethod,
    /// どの柱も同じと仮定した、負担する床面積。柱ごとに割り振るときと、告示の算定式では None
    pub load_area: Option<SquareMeter>,
    /// 1階、2階の、床を柱に割り振った結果
    pub load_areas: Option<[LoadAreas; 2]>,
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

impl Columns {
    /// 対応している階数の建物か。対応していなければ、`undecided` に理由だけがある
    pub fn is_supported(&self) -> bool {
        !self.rules.is_empty()
    }
}

/// 告示の算定式による、必要な小径 mm。`wd` は N/m²、`l` は mm
fn by_formula(wd: f64, l: f64) -> f64 {
    0.027 * l + 22.5 * wd / l
}

/// 座屈の理論式による、柱が負担できる床面積 m²。`section` は断面積 mm²、`wd` は N/m²。
/// 長期の許容圧縮応力度 1.1/3·Fc に、有効細長比で決まる座屈の低減を掛ける
fn allowable_area(wd: f64, section: f64, strength: f64, slenderness: f64) -> f64 {
    let reduction = match slenderness {
        v if v <= 30.0 => 1.0,
        v if v <= 100.0 => 1.3 - 0.01 * v,
        v => 3000.0 / (v * v),
    };
    1.1 / 3.0 * reduction * strength * section / wd
}

/// 柱の芯が幅の中に入る横架材
struct Beam {
    /// `Building::members` の番号
    index: usize,
    /// 下端と天端の高さ mm
    low: f64,
    top: f64,
    /// X方向とY方向に延びるか。斜めなら両方
    runs: [bool; 2],
}

/// 層の横架材のうち、柱の芯が幅の中に入るもの。
/// 層のレベルを基準に書いた横架材は、レベルからずらしてあっても、その層のものとする
fn beams_at(b: &Building, layer: usize, p: Point) -> Vec<Beam> {
    let [low, high] = b.layer_range(layer);
    let FloorLayer { levels, floor_level, .. } = &b.layers[layer];
    let is_based = |level| levels.contains(&level) || floor_level.is_some_and(|f| f.level == level);
    let beams = b.members.iter().enumerate();
    let beams = beams.filter(|(_, m)| matches!(m.role, MemberRole::Beam(_)) && m.is_horizontal());
    let beam = |(index, m): (usize, &Member)| {
        let [width, depth] = m.size().map(|v| v.0);
        let top = m.from.height.z.0 + if m.alignment == Alignment::Center { depth / 2.0 } else { 0.0 };
        let is_within = low.0 - b.eps < top && top < high.0 + b.eps;
        let is_here = is_within || is_based(m.from.height.level);
        let (from, to) = (m.from.at, m.to.at);
        let runs = [to.x.0 - from.x.0, to.y.0 - from.y.0].map(|d| d.abs() > b.eps);
        (is_here && is_on(m, p, width / 2.0, b.eps)).then_some(Beam { index, low: top - depth, top, runs })
    };
    beams.filter_map(beam).collect()
}

/// 点が、水平な部材の芯から `half` までの範囲にあるか
fn is_on(m: &Member, p: Point, half: f64, eps: f64) -> bool {
    let (a, b) = (m.from.at, m.to.at);
    let (dx, dy) = (b.x.0 - a.x.0, b.y.0 - a.y.0);
    let length = dx.hypot(dy);
    let (px, py) = (p.x.0 - a.x.0, p.y.0 - a.y.0);
    let (along, across) = ((px * dx + py * dy) / length, (px * dy - py * dx) / length);
    across.abs() < half + eps && -half - eps < along && along < length + half + eps
}

/// X方向とY方向の、柱を止める高さ。柱の端がそこで終わるなら、その横架材の面がどちらの向きにも止める。
/// 柱が通り抜けるなら、向きごとに、その向きに延びる横架材が止める。その向きになければ、ほかの向きの横架材で測る。
/// 高さの違う横架材があれば、`farther` で長くなる方を選ぶ
fn held_at(
    beams: &[Beam],
    ends_at: impl Fn(&Beam) -> bool,
    height: impl Fn(&Beam) -> f64,
    farther: fn(f64, f64) -> f64,
) -> Option<[f64; 2]> {
    let far =
        |is_used: &dyn Fn(&Beam) -> bool| beams.iter().filter(|x| is_used(x)).map(&height).reduce(farther);
    let whole = far(&|_| true)?;
    let end = far(&ends_at);
    Some([0, 1].map(|d| end.or_else(|| far(&|x| x.runs[d])).unwrap_or(whole)))
}

/// 階の柱の、座屈する長さ mm。X方向とY方向の、上下の横架材の面の間の垂直距離
fn clear_lengths(b: &Building, storey: usize, index: usize) -> Result<[f64; 2], String> {
    let (m, trimmed) = (&b.members[index], &b.trimmed[index]);
    let [bottom, top] = m.range().map(|v| v.0);
    let [lower, upper] = b.storeys[storey].layers();
    let name = |layer: usize| &b.layers[layer].name;
    let loses = |x: &Beam| trimmed.loses_to.contains(&x.index);
    let mut over = beams_at(b, upper, m.from.at);
    // 柱が届かない高さの横架材には、支えられていない
    over.retain(|x| bottom < x.low && x.low < top + b.eps);
    let mut under = beams_at(b, lower, m.from.at);
    // この階から立つ柱は、柱の下端に掛かる横架材だけが足元になる。途中の高さの横架材(窓台など)では測らない
    let is_from_here = storey == 0 || b.storey_columns(0).all(|o| o.id != m.id);
    under.retain(|x| x.top > bottom - b.eps && !(is_from_here && x.low > bottom + b.eps));
    if let Some(x) = over.iter().chain(&under).find(|x| trimmed.undecided.contains(&x.index)) {
        return Err(format!(
            "横架材 {} との勝ち負けが決まらないので、横架材の間の距離を決められません。端を書いた位置を、警告に従って直してください",
            b.members[x.index].id
        ));
    }
    let Some(high) = held_at(&over, |x| loses(x) || (x.low - top).abs() < b.eps, |x| x.low, f64::max) else {
        return Err(format!(
            "層 {} の高さで、柱を支える横架材が見つからないので、横架材の間の距離を決められません。横架材まで届かない柱や、横架材のない所(吹抜けなど)を通る柱には、まだ対応していません",
            name(upper)
        ));
    };
    // 土台のない柱脚は、柱の下端から測る
    let [low, _] = b.layer_range(lower);
    let foot = held_at(&under, |x| loses(x) || (x.top - bottom).abs() < b.eps, |x| x.top, f64::min)
        .or_else(|| (bottom > low.0 - b.eps && storey == 0).then_some([bottom; 2]));
    let Some(foot) = foot else {
        return Err(format!(
            "層 {} の高さで、柱を支える横架材が見つからないので、横架材の間の距離を決められません。横架材のない所(吹抜けなど)を通る柱には、まだ対応していません",
            name(lower)
        ));
    };
    Ok([high[0] - foot[0], high[1] - foot[1]])
}

/// 面材の耐力壁が、階の高さいっぱいに、`direction` の向きで柱に取り付くか
fn is_braced(b: &Building, storey: usize, p: Point, direction: Direction) -> bool {
    let is_face = |spec: &str| b.wall_spec(spec).is_some_and(|s| s.element.layer() == Layer::Face);
    b.storey_walls(storey).any(|w| {
        w.bearing.is_parallel(direction.into()) && on_segment(p, w.from, w.to, b.eps) && is_face(&w.spec)
    })
}

const ITEM: &str = "column_size";

/// 長方形と仮定するときの、1階、2階が負担する床面積あたりの荷重。`walls` は床面積あたりの壁の重さ、
/// `floor` は2階の床の自重と積載
fn per_floor_area(roof: f64, [g1, g2]: [f64; 2], floor: f64) -> [f64; 2] {
    [roof + g2 + floor + 0.5 * g1, roof + 0.5 * g2]
}

/// 床面積あたりの荷重 N/m²。外壁に面する柱と、内部の柱の値
#[derive(Debug, Clone, Copy)]
struct UnitLoad {
    outer: f64,
    inner: f64,
}

/// 1階、2階が負担する、床面積あたりの荷重と、そこまでの段。決められなければ理由。
/// `is_split` なら、内部の柱の荷重から外壁の重さを除く。そうでなければ、どの柱も外壁を含む値にする
fn unit_loads(
    b: &Building,
    loads: &[SurfaceLoad],
    is_split: bool,
) -> Result<(Vec<Step>, [UnitLoad; 2]), Vec<String>> {
    let sizes = seismic::sizes(b);
    let mut steps = Vec::new();
    let title = if is_split {
        "外周の柱の、床面積あたりの荷重 Wdi"
    } else {
        "床面積あたりの荷重 Wdi"
    };
    let inner_title = "内部の柱の、床面積あたりの荷重 Wni";
    // `value` は kN/m²
    let load = |id, title, formula, text, value: f64, source| {
        step(
            id,
            title,
            formula,
            text,
            value * 1000.0,
            format!("{} [N/m²]", ceil_text(value * 1000.0, 0)),
            source,
        )
    };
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
            let total = seismic::weights_by_surfaces(loads, sizes.len(), &purpose, &mut steps);
            // 外壁の重さも、全体と同じように、階の高さの中央より上を集める
            let walls = |i: usize| {
                let walls = loads.iter().filter(|l| l.role == FaceRole::Wall.label());
                let weight = |l: &SurfaceLoad| {
                    let above = if i == 0 { l.tops[1].0 + l.rooms[1].0 } else { 0.0 };
                    l.frame_weight.unwrap_or_default().0 * (l.tops[i].0 + 0.5 * l.rooms[i].0 + above)
                };
                walls.map(weight).sum::<f64>()
            };
            [1, 0].map(|i| {
                let area = sizes[i].area;
                let outer = total[i] / area;
                let text = format!("{:.3}×1000/{area:.3}", total[i]);
                steps.push(load("load", title, "Wci·1000/Afi。Afi は床面積", text, outer, LOAD).on(i + 1));
                if !is_split {
                    return [outer; 2];
                }
                let wall = walls(i);
                let formula = "外壁の Σ g·(階の上の面積 + 0.5·階の壁の面積 + 上の階の、階の上と階の壁の面積)";
                let result = format!("{} [kN]", ceil_text(wall, 2));
                let name = "負担する荷重のうち、外壁の分 Wei";
                steps.push(
                    step("outer-wall", name, formula, format!("{wall:.3}"), wall, result, BY_PLACE).on(i + 1),
                );
                let inner = (total[i] - wall) / area;
                let text = format!("({:.3} − {wall:.3})×1000/{area:.3}", total[i]);
                let formula = "(Wci − Wei)·1000/Afi";
                steps.push(load("load-inner", inner_title, formula, text, inner, BY_PLACE).on(i + 1));
                [outer, inner]
            })
        }
        Weights::Rectangle(l) => {
            let Some(live) = l.frame_live else {
                return Err(vec!["loads.rectangle に、架構用の積載 frame_live がありません。柱の小径の検討に使うので、書いてください".into()]);
            };
            // 2階の張り出しを、離れた所の屋外床で埋め合わせない
            let under = [&b.indoor(0), &b.with_outdoor(0), &b.with_outdoor(1)];
            let apart = Area::of(under, |[indoor, first, above]| first && !indoor && !above).area().0;
            if sizes[1].area > (sizes[0].area - apart) * (1.0 + TOLERANCE) {
                return Err(vec!["2階の床面積が1階より大きいので、長方形と仮定する集計では、柱が負担する荷重が小さく出ます。この場合には対応していません。aggregation を \"actual\" にしてください".into()]);
            }
            // 屋根と壁の値は、地震力の計算の段と同じなので、段には残さない
            let FloorWeights { roof, walls, inner_walls } =
                seismic::weights_per_floor_area(l, [sizes[0], sizes[1]], &mut Vec::new());
            let floor = l.floor.0;
            let whole = "(gr + 上の階の (g + 床 G4 + 架構用の積載 P2) + 0.5·gi)·1000。最上階では、上の階の分は 0。gr と gi は地震力の計算と同じ";
            let inner = "Wdi の式の、壁の重さ gi を、内壁だけの gni に替える";
            let mut values = [walls, inner_walls].map(|g| per_floor_area(roof, g, floor + live.0));
            let texts = [walls, inner_walls].map(|[g1, g2]| {
                [
                    format!("({roof:.3} + ({g2:.3} + {floor} + {}) + 0.5×{g1:.3})×1000", live.0),
                    format!("({roof:.3} + 0.5×{g2:.3})×1000"),
                ]
            });
            for i in [1, 0] {
                let [outer, within] = texts.each_ref().map(|t| t[i].clone());
                steps.push(load("load", title, whole, outer, values[0][i], TOOL).on(i + 1));
                if is_split {
                    steps.push(load("load-inner", inner_title, inner, within, values[1][i], TOOL).on(i + 1));
                }
            }
            if !is_split {
                values[1] = values[0];
            }
            [1, 0].map(|i| [values[0][i], values[1][i]])
        }
    };
    let [w2, w1] = values.map(|v| v.map(|v| v * 1000.0)).map(|[outer, inner]| UnitLoad { outer, inner });
    Ok((steps, [w1, w2]))
}

/// 柱の小径の検討。入力に `[column_size]` がなければ None
pub(crate) fn columns(b: &Building, loads: &[SurfaceLoad]) -> Option<Columns> {
    let sizing = b.column_sizing.as_ref()?;
    let load_area = sizing.load_area.filter(|_| sizing.method == ColumnMethod::Buckling);
    let is_nearest = load_area == Some(LoadArea::Nearest);
    let mut undecided = Vec::new();
    let mut stop = |item: String, message: String| {
        let at = b.place(&item);
        undecided.push(Stop { file: at.file, line: at.line, item, message });
    };
    if b.storeys.len() != 2 {
        stop(
            ITEM.into(),
            "柱の小径の検討は、2階建てだけに対応しています。3階建てでは、別に検討してください".into(),
        );
        return Some(Columns {
            method: sizing.method,
            load_area: None,
            load_areas: None,
            steps: Vec::new(),
            rules: Vec::new(),
            storeys: Default::default(),
            undecided,
            sources: Vec::new(),
            assumptions: Vec::new(),
            ok: false,
        });
    }
    let load_areas =
        is_nearest.then(|| [0, 1].map(|i| LoadAreas::of(b, i, b.storey_columns(i).map(|m| m.from.at))));
    let has_inner = load_areas.iter().flatten().flat_map(|a| &a.cells).any(|c| !c.is_outer);
    let (steps, unit) = match unit_loads(b, loads, has_inner) {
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
    for m in b.members.iter().filter(|m| m.role == MemberRole::Column && m.is_vertical()) {
        if (0..2).all(|i| b.storey_columns(i).all(|o| o.id != m.id)) {
            let message = "1階にも2階にもかからない柱です。柱の小径の検討は、階の柱だけに対応しています";
            stop(format!("members.{}", m.id), message.into());
        }
    }
    let mut storeys: [Vec<ColumnCheck>; 2] = Default::default();
    for (i, out) in storeys.iter_mut().enumerate() {
        let Some(unit) = unit.map(|u| u[i]) else { continue };
        if b.storey_columns(i).next().is_none() {
            stop(ITEM.into(), format!("{}階に、鉛直な柱がありません", i + 1));
        }
        for m in b.storey_columns(i) {
            let mut stop = |message: String| stop(format!("members.{}", m.id), message);
            let Some(index) = b.members.iter().position(|x| x.id == m.id) else { continue };
            let lengths = match clear_lengths(b, i, index) {
                Ok(v) => v,
                Err(message) => {
                    stop(format!("{}階: {message}", i + 1));
                    continue;
                }
            };
            let material = m.material.as_ref().and_then(|c| b.materials.iter().find(|x| x.id == c.id));
            if load_area.is_some() && material.is_none() {
                // 通し柱でも、1度だけ知らせる
                if i == 0 || !b.storey_columns(0).any(|o| o.id == m.id) {
                    stop("木材の名前 material がありません。座屈の理論式には圧縮の基準強度を使うので、materials の名前を選んで書いてください".into());
                }
                continue;
            }
            // 負担する床面積と、外壁に面するか
            let held = match (load_area, &load_areas) {
                (Some(LoadArea::Fixed(area)), _) => Some((area, None)),
                (Some(LoadArea::Nearest), Some(all)) => {
                    let Some(cell) = all[i].at(m.from.at, b.eps) else {
                        stop(format!(
                            "{}階: 屋内と、床面積に入れる屋外床の範囲の外にある柱です。負担する床面積は、その範囲だけを割り振ります。外壁と柱の芯で囲まれた所の柱なら、その範囲を、役割を屋外床として surfaces に書いてください",
                            i + 1
                        ));
                        continue;
                    };
                    Some((cell.area, Some(cell.is_outer)))
                }
                _ => None,
            };
            let is_inner = held.is_some_and(|(_, is_outer)| is_outer == Some(false));
            let wd = if is_inner { unit.inner } else { unit.outer };
            let shape = m.section.shape;
            let check = |direction, size: Mm, radius: f64, length: f64| {
                let required = load_area.is_none().then(|| by_formula(wd, length));
                let slenderness = length / radius;
                let allowable = material.filter(|_| held.is_some()).map(|x| {
                    SquareMeter(allowable_area(wd, shape.area(), x.compressive_strength.0, slenderness))
                });
                let is_thick = required.is_none_or(|v| size.0 >= v * (1.0 - TOLERANCE));
                let is_strong =
                    allowable.zip(held).is_none_or(|(most, (area, _))| area.0 <= most.0 * (1.0 + TOLERANCE));
                let is_stocky = slenderness <= MAX_SLENDERNESS * (1.0 + TOLERANCE);
                let is_enough = (!is_braced(b, i, m.from.at, direction)).then_some(is_thick && is_strong);
                let ok = is_stocky && is_enough != Some(false);
                SizeCheck {
                    direction,
                    size,
                    length: Mm(length),
                    required: required.map(Mm),
                    slenderness,
                    is_stocky,
                    allowable,
                    is_enough,
                    ok,
                }
            };
            let ([width, depth], [x, y]) = (m.size(), shape.radii_of_gyration());
            let checks =
                [check(Direction::X, width, x, lengths[0]), check(Direction::Y, depth, y, lengths[1])];
            out.push(ColumnCheck {
                column: m.id.clone(),
                at: position_name(b, m.from.at),
                position: m.from.at,
                section: m.section.clone(),
                material: material.filter(|_| held.is_some()).map(|x| (x.id.clone(), x.compressive_strength)),
                load_area: held.map(|(area, _)| area),
                is_outer: held.and_then(|(_, is_outer)| is_outer),
                ok: checks.iter().all(|c| c.ok),
                checks,
            });
        }
        out.sort_by(|a, b| {
            let (a, b) = (a.position, b.position);
            b.y.0.total_cmp(&a.y.0).then(a.x.0.total_cmp(&b.x.0))
        });
    }
    let mut rules = vec![SLENDERNESS_RULE];
    if load_area.is_none() {
        rules.extend(FORMULA_RULES);
    } else {
        rules.extend(BUCKLING_RULES);
        rules.extend(is_nearest.then_some(NEAREST_RULE));
    }
    let mut sources: Vec<Source> = Vec::new();
    for s in steps.iter().map(|s| s.source).chain(rules.iter().map(|r| r.source)) {
        if !sources.contains(&s) {
            sources.push(s);
        }
    }
    let ok = undecided.is_empty() && storeys.iter().flatten().all(|c| c.ok);
    let assumptions = assumptions(b, load_area, &storeys);
    Some(Columns {
        method: sizing.method,
        load_area: match load_area {
            Some(LoadArea::Fixed(area)) => Some(area),
            _ => None,
        },
        load_areas,
        steps,
        rules,
        storeys,
        undecided,
        sources,
        assumptions,
        ok,
    })
}

fn assumptions(b: &Building, load_area: Option<LoadArea>, storeys: &[Vec<ColumnCheck>; 2]) -> Vec<String> {
    let mut v = vec![
        "柱の小径は、固定荷重と架構用の積載による長期の荷重だけで確かめています。積雪荷重は、令和6年の改正に関する国の資料のとおり、含めていません。架構用の積載が、施行令第85条の表で大ばり、柱、基礎の計算に使う値かどうかは、設計者が確かめてください。".to_string(),
        "柱の小径に使う長さは、下の横架材の天端から、上の横架材の下端までの距離です。横架材に切られて終わる柱は、切った面の間の距離を両方向に使います。横架材の高さで切れずに通る柱(通し柱など)は、向きごとに、その向きに延びる横架材の間で測ります。その向きに横架材がなければ、ほかの向きの横架材で測ります。高さやせいの違う横架材があれば、長くなる方を使います。この測り方は独自の解釈です。".into(),
        "柱の小径について、柱の切り欠き(施行令第43条第4項)、2階建ての隅柱を通し柱とすること(同第5項)、柱の下の横架材のめり込みは確かめていません。".into(),
    ];
    if storeys.iter().flatten().flat_map(|c| &c.checks).any(|c| c.is_enough.is_none()) {
        v.push("階の高さいっぱいの面材の耐力壁が取り付く柱は、告示のただし書きにより、その壁の向きには小径の検討を要しないとしています。有効細長比は、壁によらず確かめています。片面だけの面材や、柱の片側だけに付く壁も同じに扱うことは、独自の解釈です。筋かいと、耐力壁でない壁(面だけを書いた外壁や間仕切壁)は、取り付いていても検討を省いていません。".into());
    }
    match load_area {
        Some(LoadArea::Fixed(area)) => v.push(format!(
            "座屈の理論式では、どの柱も {} m² の床面積の荷重を負担すると仮定しています。負担する床面積がこれを超える柱がないかは、設計者が確かめてください。",
            area.0
        )),
        Some(LoadArea::Nearest) => {
            v.push("柱が負担する床面積は、階の屋内の範囲(吹抜けと床面積に入れた屋外床と、1階では2階が張り出した所を含む)を、いちばん近い柱に割り振って求めています。横架材の架け方と、真下に柱のない2階の柱から梁を伝わる荷重の偏りは考えていません。傾いた柱と屋内の範囲の外にある柱には割り振らず、その分は近くの柱に加えています。".into());
            v.push("外周の柱は外壁に面する柱(芯から 300 mm の4か所のどれかが外壁の向こうに出る柱。1階では、2階の外壁の下の柱も含む)、内部の柱はほかの柱です。".into());
            if storeys.iter().flatten().any(|c| c.is_outer == Some(false)) {
                v.push("外周の柱の荷重に使う外壁の重さは、表計算ツールと同じように、階の全体の床面積で割った平均です。内部の柱がある階では、外周の柱が実際に支える外壁より軽いことがあります。".into());
            }
        }
        None => {}
    }
    if load_area.is_some() {
        v.push("柱の小径に使う木材の基準強度が、樹種と等級に合うかは、設計者が確かめてください。".into());
    }
    let lean_to = Area::of([&b.with_outdoor(0), &b.with_outdoor(1)], |[here, above]| here && !above);
    if matches!(b.loads.weights, Weights::Actual(_)) && !lean_to.is_empty() {
        v.push(format!(
            "1階のうち {:.2} m² は、上に2階がありません。柱の小径に使う1階の荷重は、階の全体の床面積で割った平均なので、2階のある部分の柱では、実際より小さくなることがあります。",
            lean_to.area().0
        ));
    }
    if matches!(b.loads.weights, Weights::Rectangle(_)) && seismic::sizes(b).iter().any(seismic::has_void) {
        v.push("吹抜けがあります。長方形と仮定する集計では、柱の小径に使う床面積あたりの荷重は、吹抜けの所にも、床、積載、屋根、外壁の重さがあるものとした値です。".into());
    }
    if matches!(b.loads.weights, Weights::Rectangle(_)) && !b.lofts.is_empty() {
        v.push("役割が小屋裏の面があります。長方形と仮定する集計では、柱の小径に使う床面積あたりの荷重に、小屋裏の床と積載の重さは入っていません。".into());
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

    /// 低減の式は λ = 30 と 100 でつながる
    #[test]
    fn slender_columns_carry_less() {
        for (slenderness, reduction) in
            [(10.0, 1.0), (30.0, 1.0), (60.0, 0.7), (100.0, 0.3), (120.0, 0.208_333_333_333)]
        {
            near(allowable_area(1100.0, 3000.0, 17.7, slenderness), reduction * 17.7);
        }
    }

    /// 実物の表計算ツール(在来軸組工法用 ver1.2。多機能版 ver1.2.1 も同じ)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn buckling_matches_the_published_tool() {
        use bd_model::seismic::{RectangleWeights, RoofArea};
        use bd_model::units::KnPerM2;
        let mut count = 0;
        for line in include_str!("../tests/columns.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let weights = RectangleWeights {
                roof_area: RoofArea::Ratio { roof_area_ratio: 1.0 },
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
            let loads = per_floor_area(per_area.roof, per_area.walls, 0.61 + 1.3);
            for (i, depth) in [120.0, 105.0].into_iter().enumerate() {
                assert!((loads[i] - c[9 + i]).abs() < 1e-9, "{line}: {}", loads[i]);
                // ツールは、階高から決まった寸法を引いて横架材の間の距離とする
                let l = storeys[i].height * 1000.0 - depth;
                // ツールは必要な小径を mm で切り上げるので、その大きさなら足りて、1 mm 細ければ足りない。
                // ツールの係数は丸めてあるので、境い目では 0.1% まで許す
                for (strength, expected) in [(17.7, c[11 + i]), (c[7 + i], c[13 + i])] {
                    let is_enough = |d: f64, margin: f64| {
                        let slenderness = 12f64.sqrt() * l / d;
                        allowable_area(loads[i] * 1000.0, d * d, strength, slenderness) >= 5.0 * margin
                            && slenderness <= MAX_SLENDERNESS
                    };
                    assert!(is_enough(expected, 0.999), "{line}");
                    assert!(!is_enough(expected - 1.0, 1.001), "{line}");
                }
                count += 1;
            }
        }
        assert_eq!(count, 60);
    }

    /// 同じツールの、柱の小径別に負担可能面積を求める表と比べる。外周の柱と内部の柱、正方形と長方形
    #[test]
    fn allowable_areas_match_the_published_tool() {
        use bd_model::seismic::{RectangleWeights, RoofArea};
        use bd_model::units::KnPerM2;
        let mut count = 0;
        for line in include_str!("../tests/column-areas.csv").lines().skip(1) {
            let c: Vec<Option<f64>> = line.split(',').map(|v| v.parse().ok()).collect();
            let at = |i: usize| c[i].unwrap();
            let kn = |i: usize| KnPerM2(at(i) / 1000.0);
            let weights = RectangleWeights {
                roof_area: RoofArea::Ratio { roof_area_ratio: 1.0 },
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
            let storeys = [at(0), at(1)].map(|height| seismic::Storey { height, ..Default::default() });
            let g = seismic::weights_per_floor_area(&weights, storeys, &mut Vec::new());
            let [outer, inner] =
                [g.walls, g.inner_walls].map(|walls| per_floor_area(g.roof, walls, 0.61 + 1.3));
            // ツールの並びは、2階外周、2階内部、1階外周、1階内部
            for (k, (load, storey, below)) in
                [(outer[1], 1, 105.0), (inner[1], 1, 105.0), (outer[0], 0, 120.0), (inner[0], 0, 120.0)]
                    .into_iter()
                    .enumerate()
            {
                let first = 13 + 5 * k;
                assert!((load - at(first)).abs() < 1e-9, "{line}: {load}");
                let l = storeys[storey].height * 1000.0 - below;
                let sizes = [[105.0; 2], [120.0; 2], [at(11), at(12)], [150.0; 2]];
                for (j, [x, y]) in sizes.into_iter().enumerate() {
                    let slenderness = 12f64.sqrt() * l / f64::min(x, y);
                    let area = allowable_area(load * 1000.0, x * y, at(7 + k), slenderness);
                    // 細長比が 150 を超える大きさには、ツールは値を出さない
                    let Some(expected) = c[first + 1 + j] else {
                        assert!(slenderness > MAX_SLENDERNESS, "{line}");
                        continue;
                    };
                    // ツールは小数第1位で切り捨て、√12 を 3.46 に丸める。低減は細長比の差より大きく変わる
                    assert!(expected <= area * 1.005 && area < (expected + 0.1) * 1.001, "{line}: {area}");
                    count += 1;
                }
            }
        }
        assert!(count > 400, "{count}");
    }

    #[test]
    fn formula_follows_the_notification() {
        near(by_formula(4_000.0, 2_800.0), 0.027 * 2_800.0 + 22.5 * 4_000.0 / 2_800.0);
    }
}

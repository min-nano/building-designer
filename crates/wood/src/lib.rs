//! 木造の仕様規定の計算。この版は2階建てと3階建ての壁量計算と壁の配置(四分割法)、2階建ての柱の小径、柱頭・柱脚の接合部の検討を行う。
//!
//! 計算の各段は [`Step`] に式・代入・結果・根拠として残し、計算書と画面の両方が同じ記録を使う。
//! 途中の値は丸めない(重さの集計で長方形と仮定するときの必要壁量を除く)。表示だけを丸め、必要量は切り上げ、存在量は切り捨てる。

mod balance;
mod columns;
mod combination;
mod floor_area;
mod foundation;
mod joints;
mod load_area;
mod seismic;
mod wind;

pub use balance::{BALANCE, Balance, BalanceCheck, BalanceSide, UNCAPPED};
pub use columns::{ColumnCheck, Columns, Rule, SizeCheck};
pub use floor_area::{FloorArea, meters, part_formula};
pub use foundation::{FoundationCheck, FoundationItem, FoundationSection};
pub use joints::{Check, ColumnJoint, Connection, End, Joints, METHODS, Method, Side, Term, Undecided};
pub use load_area::{LoadAreas, LoadCell};
pub use seismic::{SurfaceLoad, eaves_text, height_text, number, slope_text, storeys_name};
pub use wind::{EXCLUDED_HEIGHT, ProjectedFace, Projection};

use bd_model::envelope::{Blank, FloorSpace, FloorUse, SLIP, StoreySpace, narrow_faces, shown};
use bd_model::seismic::Aggregation;
use bd_model::shape::placement;
use bd_model::units::{Mm, SquareMeter, WallCm};
use bd_model::wall::{Clause, Condition, Formula, Reduction};
use bd_model::{
    Area, Bearing, Building, Direction, FloorRole, GridLine, Member, MemberRole, Point, STOREY_HEIGHTS,
    STRAIGHT, SectionShape, Source, Wall, WallCombination, WallSpec, WindArea, on_segment,
};
use serde::Serialize;
use std::collections::BTreeMap;

/// 判定と切り上げで使う、計算機の丸めに対する許容の割合
const TOLERANCE: f64 = 1e-9;

/// 壁倍率 1 の長さ 1 cm あたりの耐力 kN/cm(1.96 kN/m)
const KN_PER_WALL_CM: f64 = 0.0196;

/// 併用したときの倍率の上限
const MAX_MULTIPLIER: f64 = 7.0;

pub const LW: Source =
    Source { title: "昭56建告1100号 第三第一号", checked_on: "2027-01-01", unverified: "" };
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
    Source { title: "昭56建告1100号 第三第二号", checked_on: "2027-01-01", unverified: "" };
/// 面の形から求めた見付面積。告示には、どの面で測るかまでは書かれていない
pub const PROJECTED: Source = Source {
    unverified: "見付面積を仕上げ面で測ることと、面の厚みの取り方は、告示に記載が見つからず、独自の解釈",
    ..WIND
};
/// 存在壁量の求め方の根拠
pub const EXISTING: Source =
    Source { title: "昭56建告1100号 第二", checked_on: "2027-01-01", unverified: "" };
/// 要素を重ねたときの倍率の足し方と上限の根拠
pub const COMBINATION: Source = Source {
    title: "昭56建告1100号 第一第十三号〜第十五号(別表第十一〜第十三)、第二第十三号",
    checked_on: "2027-01-01",
    unverified: "",
};
/// 平面で斜めの耐力壁を、X方向と Y方向に分けて数える根拠
pub const SLANTED: Source = Source {
    title: "国土交通省 平成24年度 建築基準整備促進事業「木造建築物の基準の整備に資する検討」48〜55頁(斜め壁の剛性 K・cos²θ、有効長さ L・cos²θ と L・sin²θ)",
    checked_on: "2027-01-01",
    unverified: "告示の条文には、斜めの壁の扱いが見つからない",
};
/// 直交する壁に対する斜めの壁の壁量の割合。[`SLANTED`] は、この程度までなら問題は少ないとしている
const SLANTED_SHARE: f64 = 0.1;
/// 計算の1段
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub id: String,
    /// 階ごとに同じ式で求める段の、階(1から)。題名と式は階によらず同じで、計算書では1つの行にまとめる
    pub storey: Option<usize>,
    /// 建物より階数の少ない側端部分に使う段の、みなす階数。建物全体の段なら None
    pub as_storeys: Option<usize>,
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
    /// 仕様の名前
    pub spec: String,
    /// 条件ごとの行に分けるときに、条件の左に書く短い名前と印(例 "土塗りの垂れ壁※")。
    /// 表の下に、同じ印を付けて `spec` を書く。分けないなら None
    pub heading: Option<Heading>,
    /// 階高による低減の前の倍率。柱の間隔などで変わるなら None
    pub multiplier: Option<f64>,
    /// 倍率が None のとき、配置した壁の条件ごとの倍率の式(重複なし)
    pub variants: Vec<SpecVariant>,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Heading {
    pub title: String,
    /// "※"。2つ以上あれば "※1" のように番号を付ける
    pub mark: String,
}

/// 同じ仕様のうち、柱の太さや間隔の条件で倍率が分かれるもの
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpecVariant {
    pub condition: &'static str,
    /// 言葉の式(例 "0.3÷柱間長さ")
    pub formula: String,
}

/// 配置した壁の要素1つ
#[derive(Debug, Clone, Serialize)]
pub struct WallRow {
    pub id: String,
    /// [`SpecRow`] の記号
    pub symbol: String,
    #[serde(rename = "direction")]
    pub bearing: Bearing,
    pub length_mm: f64,
    /// 計算に使う倍率
    pub multiplier: f64,
    /// 倍率を配置から求めたときの式。種類だけで決まるなら None
    pub formula: Option<Formula>,
    /// 配置による低減。なければ None
    pub reduction: Option<Reduction>,
}

/// 同じ要素が重なっている区間。壁量はこの単位で求める
#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    #[serde(rename = "direction")]
    pub bearing: Bearing,
    /// 通りの名前。斜めの壁では、X軸からの角度
    pub line: String,
    /// 両端の位置の名前(小さい順)。斜めの壁では、X通りと Y通りの両方の名前
    pub ends: [String; 2],
    /// 両端の位置。`ends` と同じ順
    pub points: [Point; 2],
    /// 壁に沿う向きの両端の位置 mm
    pub span: [f64; 2],
    /// 壁に直交する向きの位置
    pub position: Mm,
    /// 重なっている要素の id と記号。仕様が入力に書かれた順
    pub walls: Vec<String>,
    pub symbols: Vec<String>,
    /// 倍率の和
    pub sum: f64,
    /// 上限をかけた倍率
    pub multiplier: f64,
    /// 倍率を配置から求めた壁があるときの、倍率の式(例 "0.3/0.91")。上限をかけたときは None
    pub formula: Option<String>,
    /// 使った `wall_combinations` の id
    pub combination: Option<String>,
    /// 壁に沿う向きの壁量
    pub quantity: WallCm,
    /// X方向と Y方向に数える壁量。斜めの壁では、壁とのなす角を θ として cos²θ を掛ける
    pub counted: [WallCm; 2],
}

impl Segment {
    /// その方向に数える壁量
    pub fn quantity_in(&self, direction: Direction) -> WallCm {
        let [x, y] = self.counted;
        if direction == Direction::X { x } else { y }
    }
}

/// X方向か Y方向の集計での、斜めの耐力壁の角度
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Slant {
    /// 集計する方向と壁のなす角。度。0 から 90
    pub angle: f64,
    /// 壁量に掛ける cos²θ
    pub share: f64,
}

/// 同じ倍率の壁の長さの合計
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MultiplierGroup {
    pub multiplier: f64,
    /// [`Segment::formula`] と同じ。式の違う壁はまとめない
    pub formula: Option<String>,
    pub length_cm: f64,
}

/// 通り1本の上にある耐力壁の集計
#[derive(Debug, Clone, Serialize)]
pub struct WallLine {
    /// 壁の向き。X方向の壁は Y通りごと、Y方向の壁は X通りごとに集計する
    pub direction: Direction,
    /// 通りの名前。通りからずれていれば "Y3+455"、斜めの壁では "Y2〜Y3" のように書く
    pub label: String,
    /// 通りに直交する向きの位置。斜めの壁では、両端の中央
    pub position: Mm,
    /// 斜めの壁なら、その角度。斜めの壁は1本ずつ集計し、通りにはまとめない
    pub slant: Option<Slant>,
    /// 倍率の大きい順。長さは壁に沿う長さ
    pub groups: Vec<MultiplierGroup>,
    /// 斜めの壁では、cos²θ を掛けたあとの値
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
    /// 存在壁量のうち、斜めの耐力壁の分
    pub slanted: WallCm,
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
    /// 1階からの階ごとの、床面積に入れた範囲
    pub floor_areas: Vec<FloorArea>,
    /// X方向、Y方向から見た建物の投影と、面の形から求めた見付面積
    pub projections: [Projection; 2],
    /// 実荷重を拾うときの、面の荷重と面積
    pub surface_loads: Vec<SurfaceLoad>,
    /// 1階からの階ごとに配置した要素。上下端がその場所の階の床と天井にそろうもの
    pub walls: Vec<Vec<WallRow>>,
    /// 階の途中で終わるか階をまたぐので、存在壁量に算入していない壁の id
    pub uncounted: Vec<String>,
    /// 1階からの階ごとの、要素の重なりが同じ区間
    pub segments: Vec<Vec<Segment>>,
    /// 使った壁の仕様。入力に書かれた順
    pub specs: Vec<SpecRow>,
    /// 1階からの階ごとの、通りごとの集計。位置の小さい順
    pub lines: Vec<Vec<WallLine>>,
    pub judgements: Vec<Judgement>,
    /// 柱の小径の検討。求め方が入力になければ None。壁量の判定(`ok`)には入れない
    pub columns: Option<Columns>,
    /// 階と方向ごとの壁の配置の検討(四分割法)
    pub balances: Vec<Balance>,
    /// 建物より階数の少ない側端部分の必要壁量の計算過程
    pub balance_steps: Vec<Step>,
    /// 柱頭・柱脚の接合部。壁量の判定(`ok`)には入れない
    pub joints: Joints,
    /// 基礎の仕様。入力に基礎がなければ None
    pub foundation: Option<FoundationCheck>,
    /// 使った根拠(重複なし)
    pub sources: Vec<Source>,
    /// 計算の前提と、この版が確かめないこと
    pub assumptions: Vec<String>,
    /// 壁量と壁の配置、基礎の仕様(書いてあれば)が、どれもよいか
    pub ok: bool,
}

/// 計算できない理由か、計算はできても確かめてほしい点。入力は読めても、この版の対応範囲の外にある場合など。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stop {
    pub file: String,
    /// 1 から数えた行番号
    pub line: usize,
    /// 該当する項目(例 "walls.W1")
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
    let (id, title, formula) = (id.into(), title.into(), formula.into());
    Step { id, storey: None, as_storeys: None, title, formula, substitution, value, result, source }
}

impl Step {
    /// 階ごとに同じ式で求める段にする。`id` には階を付ける
    fn on(self, storey: usize) -> Step {
        Step { id: format!("{}-{storey}", self.id), storey: Some(storey), ..self }
    }

    /// `storeys` 階建てとみなす側端部分に使う段にする。`id` には、階より先に、みなす階数を付ける
    fn on_lower(self, storeys: usize, storey: usize) -> Step {
        let id = format!("side-{}-{storeys}", self.id);
        Step { id, as_storeys: Some(storeys), ..self }.on(storey)
    }
}

/// 式に書く見付面積。入力した値は書いたとおりに、求めた値は小数第3位まで切り上げる
fn area_text(area: SquareMeter, is_given: bool) -> String {
    if is_given { area.0.to_string() } else { ceil_text(area.0, 3) }
}

/// 計算は止めないが、書き誤りかもしれない所。計算できないときも調べる。
/// 何を見つけたか、それをどう扱って計算するか、どこを確かめるかの順に書く
pub fn warnings(b: &Building) -> Vec<Stop> {
    let is_actual = b.loads.aggregation == Aggregation::Actual;
    let warning = |item: String, message: String| {
        let at = b.place(&item);
        Stop { file: at.file, line: at.line, item, message }
    };
    let is_wind_found = b.storeys.iter().any(|s| s.wind_area.is_none());
    let overlaps = b.enclosure.iter().flat_map(|e| &e.overlaps).map(|[a, other]| {
        let weight = if is_actual {
            "2枚の別の面として、重さは両方を足して計算します"
        } else {
            "重さは床面積から求めるので、2枚あっても変わりません"
        };
        let is_outer = b.surfaces.iter().any(|f| (f.id == *a || f.id == *other) && f.role.is_envelope());
        let shape = match (is_outer, is_wind_found) {
            (true, true) => "。屋内外の判定と見付面積では、重なりを1枚と同じに扱います",
            (true, false) => "。屋内外の判定では、重なりを1枚と同じに扱います",
            _ => "",
        };
        let message = format!(
            "面 {other} と、同じ所で重なっています。{weight}{shape}。二重に書いたのなら片方を消し、向きの誤りなら outline の順を直してください"
        );
        warning(format!("surfaces.{a}"), message)
    });
    let narrow = narrow_faces(b).into_iter().map(|(id, width)| {
        let message = format!(
            "辺の長さか、辺と辺の間が {} mm しかない所があります({SLIP} mm 未満)。近い角を1つにまとめたり、狭い所を省いたりはせず、書いた形のまま計算します。角の位置とずれを確かめてください",
            shown(width)
        );
        warning(format!("surfaces.{id}"), message)
    });
    let strays = b.enclosure.iter().flat_map(|e| &e.strays).map(|s| {
        let to = format!("{}{}", b.storeys[s.storey].name, if s.attic { "の小屋裏" } else { "" });
        let weight = if is_actual {
            format!("書いた位置のまま階の境で分け、突き出した部分の重さは {to} の壁として、残りは元の階の壁として計算します")
        } else {
            "重さは床面積から求めるので、突き出していても変わりません".to_string()
        };
        let message = format!(
            "{to}へ {} mm だけ突き出しています({SLIP} mm 未満)。{weight}。端の位置と高さを確かめてください",
            shown(s.by)
        );
        warning(format!("surfaces.{}", s.face), message)
    });
    let grids = [("x", &b.grid_x), ("y", &b.grid_y)].into_iter().flat_map(|(axis, lines)| {
        lines.windows(2).filter_map(move |w| match w {
            [a, b] if b.position.0 - a.position.0 < SLIP => Some((format!("grid.{axis}.{}", b.label), a, b)),
            _ => None,
        })
    });
    let close = grids.map(|(item, a, next)| {
        let message = format!(
            "通り芯 {} と {} の間が {} mm しかありません({SLIP} mm 未満)。1本にまとめず別々の通り芯とし、それぞれの通りの耐力壁は、書いた位置で別々に集計します。位置を確かめてください",
            a.label,
            next.label,
            shown(next.position.0 - a.position.0)
        );
        warning(item, message)
    });
    // X方向か Y方向から、わずかに傾いた線。傾きの幅が `SLIP` 未満のもの
    let tilt = |a: Point, c: Point| {
        let [dx, dy] = [a.x.0 - c.x.0, a.y.0 - c.y.0].map(f64::abs);
        let by = dx.min(dy);
        (by > b.eps && by < SLIP && dx.max(dy) >= SLIP).then_some(by)
    };
    let tilted = b.walls.iter().filter_map(|w| Some((w, tilt(w.from, w.to)?))).map(|(w, by)| {
        let message = format!(
            "両端の位置が、X方向か Y方向の線から {} mm だけずれています({SLIP} mm 未満)。まっすぐな壁には直さず、斜めの耐力壁として、X方向と Y方向に分けて数えます。両端の位置を確かめてください",
            shown(by)
        );
        warning(format!("walls.{}", w.id), message)
    });
    let tall = blanks(b).into_iter().filter(|(_, is_tall, _)| *is_tall);
    let tall = tall.map(|(i, _, text)| warning(format!("storeys.{}", b.storeys[i].name), text));
    let askew = askew_walls(b).into_iter().map(|(item, message)| warning(item, message));
    let outlines = b.floors.iter().chain(&b.voids).map(|f| (&f.id, f.outline.clone()));
    let outlines =
        outlines.chain(b.surfaces.iter().map(|f| (&f.id, f.outline.iter().map(|e| e.at).collect())));
    let leaning = outlines.filter_map(|(id, p): (_, Vec<Point>)| {
        let next = p.iter().cycle().skip(1);
        let by = p.iter().zip(next).filter_map(|(a, c)| tilt(*a, *c)).reduce(f64::max)?;
        let message = format!(
            "X方向か Y方向の線から {} mm だけ傾いた辺があります({SLIP} mm 未満)。まっすぐには直さず、書いた形のまま、斜めの辺として計算します。角の位置を確かめてください",
            shown(by)
        );
        Some(warning(format!("surfaces.{id}"), message))
    });
    let trims = b.trim_notes.iter().map(|n| warning(format!("members.{}", n.id), n.message.clone()));
    overlaps
        .chain(narrow)
        .chain(strays)
        .chain(close)
        .chain(tilted)
        .chain(askew)
        .chain(leaning)
        .chain(trims)
        .chain(tall)
        .collect()
}

/// 斜めの耐力壁と、わずかに線のずれた壁や柱。斜めの線の上の位置は、桁を切って書くとずれやすい
fn askew_walls(b: &Building) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // 壁の線からの離れと、壁に沿う向きの位置
    let from_line = |w: &Wall, p: Point| {
        let [along, across] = w.bearing.split(p);
        (along, (across - w.span().1).abs())
    };
    let crosses = |[a, c]: [Mm; 2], [d, e]: [Mm; 2]| c.0.min(e.0) - a.0.max(d.0) > b.eps;
    for (i, w) in b.walls.iter().enumerate() {
        let [start, end] = w.span().0;
        for other in &b.walls[i + 1..] {
            let ends = [other.from, other.to].map(|p| from_line(w, p));
            let by = ends[0].1.max(ends[1].1);
            let shared = end.min(ends[0].0.max(ends[1].0)) - start.max(ends[0].0.min(ends[1].0));
            let is_slanted = [w, other].iter().any(|w| w.bearing.axis().is_none());
            if is_slanted
                && by < SLIP
                && shared > SLIP
                && crosses([w.bottom.z, w.top.z], [other.bottom.z, other.top.z])
                && !w.is_in_line(other, b.eps)
            {
                out.push((
                    format!("walls.{}", other.id),
                    format!(
                        "壁 {} と重なりますが、線が {} mm だけずれています({SLIP} mm 未満)。同じ所に重ねた壁とはみなさず、別々の壁として両方の壁量を足し、重ねたときの倍率の上限は掛けません。重ねる壁なら、位置を同じ線の上に直してください。割り切れない寸法は、\"1820/3\" のように式で書けます",
                        w.id,
                        shown(by)
                    ),
                ));
            }
        }
        if w.bearing.axis().is_some() {
            continue;
        }
        for m in b.members.iter().filter(|m| m.role == MemberRole::Column && m.is_vertical()) {
            let (along, by) = from_line(w, m.from.at);
            let [low, high] = m.low_high();
            if by < SLIP
                && start + b.eps < along
                && along < end - b.eps
                && !on_segment(m.from.at, w.from, w.to, b.eps)
                && crosses([w.bottom.z, w.top.z], [low.height.z, high.height.z])
            {
                out.push((
                    format!("members.{}", m.id),
                    format!(
                        "斜めの耐力壁 {} の線から、柱の芯が {} mm だけずれています({SLIP} mm 未満)。この壁は付いていない柱として、接合部を計算します。壁の線の上の柱なら、位置を直してください。割り切れない寸法は、\"1820/3\" のように式で書けます",
                        w.id,
                        shown(by)
                    ),
                ));
            }
        }
    }
    out
}

/// 3階建てで、各階の壁量充足率比を確かめなければならなくなる高さ(これを超えるとき)m。昭56建告1100号 第五
const STIFFNESS_CHECK_HEIGHT: f64 = 13.0;

pub fn wall_quantity(b: &Building) -> Result<WallQuantity, Vec<Stop>> {
    let mut stops = Vec::new();
    let stop = |item: String, message: String| {
        let at = b.place(&item);
        Stop { file: at.file, line: at.line, item, message }
    };
    // 層の名前の書き間違いでもこうなるので、つながらない階を示す
    let detached = |s: &&bd_model::Storey| !b.storeys.iter().any(|o| o.upper_layer == s.lower_layer);
    if let Some(s) = b.storeys.iter().skip(1).find(detached) {
        let message = format!(
            "{} の下の層 {} を、上の層とする階がありません。下の階とつながらない棟のある建物の壁量計算には、まだ対応していません",
            s.name, b.layers[s.lower_layer].name
        );
        return Err(vec![stop(format!("storeys.{}", s.name), message)]);
    }
    if !b.is_single_stack() {
        let message = "上の階が棟に分かれた建物の壁量計算には、まだ対応していません(棟ごとの集計が要るため)";
        return Err(vec![stop("storeys".into(), message.into())]);
    }
    let count = b.storeys.len();
    if !(2..=3).contains(&count) {
        let message = format!("{count}階建てです。この版の壁量計算は2階建てと3階建てだけに対応しています");
        return Err(vec![stop("storeys".into(), message)]);
    }
    if count == 3 && b.loads.aggregation == Aggregation::Rectangle {
        let message = "3階建てです。長方形と仮定する集計は2階建てだけに対応しています。aggregation を actual にしてください";
        return Err(vec![stop("loads".into(), message.into())]);
    }
    // 形から求めた高さの端数は、超えたとみなさない
    if count == 3 && b.height.0 > STIFFNESS_CHECK_HEIGHT + bd_model::round_off([STIFFNESS_CHECK_HEIGHT]) {
        let message = format!(
            "高さが {} の3階建てです。高さが {STIFFNESS_CHECK_HEIGHT} m を超える3階建てに要る、各階の壁量充足率比の確認(昭56建告1100号 第五)には、まだ対応していません",
            height_text(b.height.0)
        );
        return Err(vec![stop("height".into(), message)]);
    }
    stops.extend(b.undecided.iter().map(|(item, message)| stop(item.clone(), message.clone())));
    stops.extend(check_floors(b).into_iter().map(|(item, message)| stop(item, message)));
    // 段差の境界では、低い床から高い床までのように、階高と言えない高さの壁も、層と層の間になる
    for w in (0..count).flat_map(|i| b.storey_walls(i)) {
        let height = w.top.z.0 - w.bottom.z.0;
        if !STOREY_HEIGHTS.contains(&height) {
            stops.push(stop(
                format!("walls.{}", w.id),
                format!("壁の高さが {height} mm で、階高の範囲(2000〜6000 mm)にないので、1つの階の耐力壁として数えられるか決められません"),
            ));
        }
    }
    // 屋外の耐力壁も、柱と横架材に囲まれていれば数える。両端の柱は、入力を読むときに確かめている
    if stops.is_empty() {
        for i in 0..count {
            let [lower, upper] = b.storeys[i].layers();
            for w in outdoor_walls(b, i) {
                let ends = [("下端", lower, w.bottom), ("上端", upper, w.top)];
                let open = ends.into_iter().filter(|(_, layer, end)| !b.has_beam_along(w, *layer, end.z));
                let open: Vec<&str> = open.map(|(name, ..)| name).collect();
                if open.is_empty() && b.is_crossed(w, [lower, upper]) {
                    let message = format!(
                        "{}階の屋内の範囲に接していない部分があり、壁の途中の高さを、土台か梁が横切っています。1つの階の耐力壁として数えられるか決められません。壁の上下端を、囲む横架材に合わせてください",
                        i + 1
                    );
                    stops.push(stop(format!("walls.{}", w.id), message));
                }
                if !open.is_empty() {
                    stops.push(stop(
                        format!("walls.{}", w.id),
                        format!(
                            "{}階の屋内の範囲に接していない部分があり、{}に、壁の端から端まで続く横架材がありません。屋外の耐力壁は、両端の柱と上下の横架材で囲んでください。屋内の壁なら、外皮、床、吹抜け、小屋梁面の書き方を確かめてください",
                            i + 1,
                            open.join("と")
                        ),
                    ));
                }
            }
        }
    }
    // 半階ずれた段差の境界では、1階の壁と2階の壁が、同じ線の上で高さも重なりうる
    for (n, upper) in (1..count).flat_map(|n| b.storey_walls(n).map(move |w| (n, w))) {
        if let Some(lower) = b.storey_walls(n - 1).find(|w| w.overlaps(upper, b.eps)) {
            stops.push(stop(
                format!("walls.{}", upper.id),
                format!(
                    "{n}階の壁 {} と、同じ位置で高さも重なっています。段差の境界の壁を、両方の階で数えてよいか決められません",
                    lower.id
                ),
            ));
        }
    }
    if !stops.is_empty() {
        return Err(stops);
    }
    let mut used = Vec::new();
    let rows = |storey: usize| {
        let row = |w: &Wall| {
            let row = wall_row(b, w)?;
            used.extend(b.wall_spec(&w.spec).map(|s| s.element.source()));
            used.extend(row.reduction.as_ref().map(|r| r.source));
            Some(row)
        };
        b.storey_walls(storey).filter_map(row).collect::<Vec<_>>()
    };
    let walls: Vec<Vec<WallRow>> = (0..count).map(rows).collect();

    let mut segments: Vec<Vec<Segment>> = vec![Vec::new(); count];
    for (storey, out) in segments.iter_mut().enumerate() {
        match find_segments(b, storey, &walls[storey]) {
            Ok(v) => *out = v,
            Err(e) => {
                stops.extend(e.into_iter().map(|(id, m)| stop(format!("walls.{id}"), m)));
            }
        }
    }
    if !stops.is_empty() {
        return Err(stops);
    }
    if segments.iter().flatten().any(|s| s.walls.len() > 1 && s.combination.is_none()) {
        used.push(COMBINATION);
    }

    let foundation = foundation::foundation(b).map_err(|(item, message)| vec![stop(item, message)])?;
    let surface_loads = seismic::surface_loads(b);
    let floor_areas = floor_area::floor_areas(b);
    let (mut steps, seismic) = seismic::required(b, &floor_areas, &surface_loads);
    let mut judgements = Vec::new();
    let projections = wind::projections(b);
    for (storey, given) in b.storeys.iter().map(|s| s.wind_area).enumerate() {
        for found in &projections {
            let direction = found.direction;
            let name = if direction == Direction::X { "X" } else { "Y" };
            let area = wind::area_of(given, found, storey);
            if given.is_none() {
                steps.push(step(
                    format!("wind-area-{}{}", storey + 1, name.to_lowercase()),
                    format!("{}階{name}方向 見付面積", storey + 1),
                    "外側の面の仕上げ面までの鉛直投影面積。その階の床面から 1.35 m 以下を除き、上の階を含む",
                    format!("設計GLから {} [mm] より上", found.bottoms[storey].0),
                    area.0,
                    format!("{} [m²]", ceil_text(area.0, 2)),
                    PROJECTED,
                ));
            }
            let wind = WallCm(area.0 * b.wind_wall_quantity_per_area);
            steps.push(step(
                format!("wind-{}{}", storey + 1, name.to_lowercase()),
                format!("{}階{name}方向 風圧力に対する必要壁量", storey + 1),
                "見付面積 × 見付面積に乗じる値",
                format!(
                    "{} [m²] × {} [cm/m²]",
                    area_text(area, given.is_some()),
                    b.wind_wall_quantity_per_area
                ),
                wind.0,
                format!("{} [cm]", ceil_text(wind.0, 1)),
                WIND,
            ));
            let here = || segments[storey].iter().filter(|s| s.bearing.share(direction) > 0.0);
            let existing = here().map(|s| s.quantity_in(direction)).sum();
            let slanted = here().filter(|s| s.bearing.axis().is_none());
            let slanted = WallCm(slanted.fold(0.0, |sum, s| sum + s.quantity_in(direction).0));
            judgements
                .push(Judgement { slanted, ..judge(storey, direction, seismic[storey], wind, existing) });
        }
    }
    let lines: Vec<Vec<WallLine>> = segments.iter().map(|s| wall_lines(b, s)).collect();
    let (balances, balance_steps) = balance::balances(b, &steps, &segments, &floor_areas);
    if balances.iter().any(|x| x.checks.len() > 1) {
        used.push(UNCAPPED);
    }
    if segments.iter().flatten().any(|s| s.bearing.axis().is_none()) {
        used.push(SLANTED);
    }
    let mut sources = Vec::new();
    let calculated = steps.iter().chain(&balance_steps).map(|s| s.source);
    for s in calculated.chain([EXISTING, BALANCE]).chain(used) {
        if !sources.contains(&s) {
            sources.push(s);
        }
    }
    let ok = judgements.iter().all(|j| j.ok)
        && balances.iter().all(|x| x.ok)
        && foundation.as_ref().is_none_or(|f| f.ok);
    let placed = |s: &&WallSpec| walls.iter().flatten().any(|w| w.symbol == s.id);
    let specs: Vec<&WallSpec> = b.wall_specs.iter().filter(placed).collect();
    let columns = columns::columns(b, &surface_loads);
    let joints = joints::joints(b, &walls);
    let counted = |w: &Wall| walls.iter().flatten().any(|r| r.id == w.id);
    let uncounted: Vec<String> = b.walls.iter().filter(|w| !counted(w)).map(|w| w.id.clone()).collect();
    let mut assumptions = assumptions(b, &specs, &segments, &uncounted, &projections, columns.as_ref());
    assumptions.extend(slanted_note(&segments, &judgements, columns.is_some()));
    assumptions.extend(balance::assumptions(b, &balances, &floor_areas));
    let mut specs: Vec<SpecRow> = specs
        .into_iter()
        .map(|s| SpecRow {
            variants: variants(&walls, &s.id),
            heading: None,
            symbol: s.id.clone(),
            spec: s.element.name(),
            multiplier: s.element.multiplier(),
            source: s.element.source(),
        })
        .collect();
    let split: Vec<&mut SpecRow> = specs.iter_mut().filter(|x| !x.variants.is_empty()).collect();
    let is_single = split.len() == 1;
    for (i, x) in split.into_iter().enumerate() {
        let mark = if is_single { "※".into() } else { format!("※{}", i + 1) };
        x.heading = b.wall_spec(&x.symbol).map(|s| Heading { title: s.element.title(), mark });
    }
    Ok(WallQuantity {
        steps,
        floor_areas,
        projections,
        surface_loads,
        walls,
        uncounted,
        segments,
        specs,
        lines,
        judgements,
        columns,
        balances,
        balance_steps,
        joints,
        foundation,
        sources,
        assumptions,
        ok,
    })
}

/// 階の耐力壁のうち、屋内の範囲に接していない部分のあるもの
fn outdoor_walls(b: &Building, storey: usize) -> impl Iterator<Item = &Wall> {
    let (indoor, gap) = (b.indoor(storey), b.gap());
    b.storey_walls(storey).filter(move |w| !indoor.is_beside(w.from, w.to, gap))
}

/// 1つの線の上にある壁を、要素の重なりが変わる位置で区切る。`rows` は `walls` と同じ並び。
/// 許可されていない重なりがあれば、壁の id と理由を返す。
fn find_segments(
    b: &Building,
    storey: usize,
    rows: &[WallRow],
) -> Result<Vec<Segment>, Vec<(String, String)>> {
    let walls: Vec<&Wall> = b.storey_walls(storey).collect();
    // 線ごとの、最初の壁
    let mut lines: Vec<&Wall> = Vec::new();
    for w in &walls {
        if !lines.iter().any(|l| l.is_in_line(w, b.eps)) {
            lines.push(w);
        }
    }
    // 斜めの壁は、通りに沿う壁のあとに並べる
    lines.sort_by(|a, b| {
        let is_slanted = |w: &Wall| w.bearing.axis().is_none();
        is_slanted(a).cmp(&is_slanted(b)).then(a.span().1.total_cmp(&b.span().1))
    });

    let order = |id: &str| b.wall_specs.iter().position(|s| s.id == id);
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    for line in lines {
        let (bearing, position) = (line.bearing, line.span().1);
        let mut on_line: Vec<(&Wall, &WallRow)> =
            walls.iter().copied().zip(rows).filter(|(w, _)| line.is_in_line(w, b.eps)).collect();
        on_line.sort_by_key(|(w, _)| order(&w.spec));
        let mut cuts: Vec<f64> = on_line.iter().flat_map(|(w, _)| w.span().0).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|p, q| (*p - *q).abs() <= b.eps);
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
            let apart = |w: &Wall| !w.bottom.same(first.bottom.z, b.eps) || !w.top.same(first.top.z, b.eps);
            if let Some((other, _)) = here.iter().find(|(w, _)| apart(w)) {
                errors.push((
                    other.id.clone(),
                    format!(
                        "同じ階の壁 {} と、上下端の高さが違うまま重なっています。段差の境界の壁を、どちらの高さの壁として数えるか決められません",
                        first.id
                    ),
                ));
                continue;
            }
            let symbols: Vec<String> = here.iter().map(|(w, _)| w.spec.clone()).collect();
            let points = [*start, *end].map(|v| bearing.point([v, position]));
            let ends = match bearing.axis() {
                Some(Direction::X) => points.map(|p| line_label(&b.grid_x, p.x, b.eps)),
                Some(Direction::Y) => points.map(|p| line_label(&b.grid_y, p.y, b.eps)),
                None => points.map(|p| position_name(b, p).join(" ")),
            };
            let (combination, max) = match limit(b, &symbols) {
                Ok(v) => v,
                Err(m) => {
                    let special =
                        here.iter().find(|(w, _)| !by_notification(b, &w.spec)).map_or(*first, |(w, _)| *w);
                    errors.push((special.id.clone(), format!("{}〜{} の {m}", ends[0], ends[1])));
                    continue;
                }
            };
            let sum: f64 = here.iter().map(|(_, r)| r.multiplier).sum();
            let multiplier = max.map_or(sum, |max| sum.min(max));
            let quantity = Mm(end - start).wall_quantity(multiplier);
            let rows: Vec<&WallRow> = here.iter().map(|(_, r)| *r).collect();
            let formula = (sum - multiplier <= TOLERANCE).then(|| sum_formula(&rows)).flatten();
            out.push(Segment {
                bearing,
                line: match bearing.axis() {
                    Some(Direction::X) => line_label(&b.grid_y, Mm(position), b.eps),
                    Some(Direction::Y) => line_label(&b.grid_x, Mm(position), b.eps),
                    None => direction_name(bearing),
                },
                ends,
                points,
                span: [*start, *end],
                position: Mm(position),
                walls: here.iter().map(|(w, _)| w.id.clone()).collect(),
                symbols,
                sum,
                multiplier,
                formula,
                combination: combination.map(|c| c.id.clone()),
                quantity,
                counted: [Direction::X, Direction::Y].map(|d| WallCm(quantity.0 * bearing.share(d))),
            });
        }
    }
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

fn by_notification(b: &Building, id: &str) -> bool {
    b.wall_spec(id).is_some_and(|s| s.element.clause().is_some())
}

/// 重なりを許す根拠になる入力(告示の決まりによるなら None)と、倍率の和の上限(1つだけなら None)
fn limit<'a>(b: &'a Building, ids: &[String]) -> Result<(Option<&'a WallCombination>, Option<f64>), String> {
    if ids.len() < 2 {
        return Ok((None, None));
    }
    let name = ids.join(" + ");
    // 同じ面の面材と、筋かいの重複は、入力の検査で誤りにしてある
    let clauses: Option<Vec<Clause>> = ids.iter().map(|id| b.wall_spec(id)?.element.clause()).collect();
    if let Some(clauses) = clauses {
        return if combination::is_listed(&clauses) {
            Ok((None, Some(MAX_MULTIPLIER)))
        } else {
            Err(format!(
                "{name} は、告示の別表第十一〜第十三にない組み合わせなので、倍率を足せません。どちらかを壁から外してください"
            ))
        };
    }
    let mut found = b.wall_combinations.iter().filter(|c| matches(&c.specs, ids));
    let Some(first) = found.next() else {
        return Err(format!(
            "{name} は、告示にない仕様を含む重なりです。認めてよければ wall_combinations に書いてください"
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
fn matches<T: Clone + PartialEq>(slots: &[Vec<T>], ids: &[T]) -> bool {
    let Some((id, rest)) = ids.split_first() else { return slots.is_empty() };
    slots.len() == ids.len()
        && slots.iter().enumerate().filter(|(_, slot)| slot.contains(id)).any(|(i, _)| {
            let left: Vec<_> =
                slots.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect();
            matches(&left, rest)
        })
}

/// 壁の向きの名前。斜めなら、X軸からの角度(左回りが正)
pub fn direction_name(bearing: Bearing) -> String {
    match bearing.axis() {
        Some(Direction::X) => "X".into(),
        Some(Direction::Y) => "Y".into(),
        None => format!("斜め{:.1}°", bearing.angle()),
    }
}

/// 重なった壁の倍率の和を、配置から求めた倍率だけ式のままで書く。式のある壁がなければ None
fn sum_formula(rows: &[&WallRow]) -> Option<String> {
    let of = |r: &WallRow| Some((r.formula.as_ref()?.substitution.clone(), r.reduction.is_none()));
    if !rows.iter().any(|r| of(r).is_some()) {
        return None;
    }
    // 低減した倍率は、式だけでは値が合わない
    let term = |r: &&WallRow| of(r).filter(|x| x.1).map_or_else(|| floor_text(r.multiplier, 2), |x| x.0);
    let terms: Vec<String> = rows.iter().map(term).collect();
    Some(if terms.len() > 1 { format!("({})", terms.join(" + ")) } else { terms.concat() })
}

/// 区間を通りごとに集計する。`segments` は位置の順。斜めの壁は区間ごとに分け、X方向と Y方向のそれぞれに1本ずつ、
/// 区間の中央の位置で入れる
fn wall_lines(b: &Building, segments: &[Segment]) -> Vec<WallLine> {
    let mut lines: Vec<WallLine> = Vec::new();
    for s in segments {
        for direction in [Direction::X, Direction::Y] {
            let share = s.bearing.share(direction);
            if share == 0.0 {
                continue;
            }
            let quantity = s.quantity_in(direction).0;
            let group = MultiplierGroup {
                multiplier: s.multiplier,
                formula: s.formula.clone(),
                length_cm: (s.span[1] - s.span[0]) / 10.0,
            };
            if share < 1.0 {
                let (grid, [from, to]) = match direction {
                    Direction::X => (&b.grid_y, s.points.map(|p| p.y)),
                    Direction::Y => (&b.grid_x, s.points.map(|p| p.x)),
                };
                let position = Mm((from.0 + to.0) / 2.0);
                lines.push(WallLine {
                    direction,
                    label: center_label(grid, position, b.eps),
                    position,
                    slant: Some(Slant { angle: s.bearing.cos(direction.into()).acos().to_degrees(), share }),
                    groups: vec![group],
                    quantity: WallCm(quantity),
                });
                continue;
            }
            let same = |l: &&mut WallLine| {
                l.direction == direction && l.slant.is_none() && (l.position.0 - s.position.0).abs() <= b.eps
            };
            let Some(line) = lines.iter_mut().find(same) else {
                lines.push(WallLine {
                    direction,
                    label: s.line.clone(),
                    position: s.position,
                    slant: None,
                    groups: vec![group],
                    quantity: WallCm(quantity),
                });
                continue;
            };
            line.quantity = WallCm(line.quantity.0 + quantity);
            match line
                .groups
                .iter_mut()
                .find(|g| g.formula == s.formula && (g.multiplier - s.multiplier).abs() < TOLERANCE)
            {
                Some(g) => g.length_cm += group.length_cm,
                None => line.groups.push(group),
            }
        }
    }
    lines.sort_by(|a, b| a.position.0.total_cmp(&b.position.0));
    for l in &mut lines {
        l.groups.sort_by(|a, b| b.multiplier.total_cmp(&a.multiplier));
    }
    lines
}

/// 斜めの壁の中央の位置を通りの名前で表す。割り切れない位置にもなるので、ずれは 0.1 mm まで書く
fn center_label(grid: &[GridLine], position: Mm, eps: f64) -> String {
    let before = grid.iter().rfind(|g| g.position.0 <= position.0 + eps).or(grid.first());
    before.map_or(String::new(), |line| {
        let offset = ((position.0 - line.position.0) * 10.0).round() / 10.0;
        if offset == 0.0 { line.label.clone() } else { format!("{}{offset:+}", line.label) }
    })
}

/// 平面の位置を、X通りとY通りの名前で表す
pub fn position_name(b: &Building, at: Point) -> [String; 2] {
    [line_label(&b.grid_x, at.x, b.eps), line_label(&b.grid_y, at.y, b.eps)]
}

/// 位置を通りの名前で表す。ずれていれば、手前の通り(なければ最初の通り)からの mm を付ける。
fn line_label(grid: &[GridLine], position: Mm, eps: f64) -> String {
    let before = grid.iter().rfind(|g| g.position.0 <= position.0 + eps).or(grid.first());
    let Some(line) = before else { return String::new() };
    let offset = position.0 - line.position.0;
    if offset.abs() <= eps {
        line.label.clone()
    } else {
        // 違う通りとみなした位置が、丸めて同じ名前にならないようにする
        format!("{}{:+}", line.label, (offset * 1e8).round() / 1e8)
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
        slanted: WallCm(0.0),
        sufficiency,
        sufficiency_text: sufficiency.map_or("—".into(), |r| floor_text(r, 2)),
        ok: sufficiency.is_some_and(|r| r >= 1.0 - TOLERANCE),
    }
}

/// その仕様の壁が当たる条件と、言葉の式。重複を除き、告示の表の順に並べる
fn variants(walls: &[Vec<WallRow>], spec: &str) -> Vec<SpecVariant> {
    let rows = walls.iter().flatten().filter(|w| w.symbol == spec);
    let found: BTreeMap<Condition, &str> =
        rows.filter_map(|w| w.formula.as_ref()).map(|f| (f.condition, &*f.general)).collect();
    let variant = |(condition, formula): (Condition, &str)| SpecVariant {
        condition: condition.text,
        formula: formula.into(),
    };
    found.into_iter().map(variant).collect()
}

fn wall_row(b: &Building, w: &Wall) -> Option<WallRow> {
    let element = &b.wall_spec(&w.spec)?.element;
    let at = placement(b, w);
    let placed = element.placed(&at).ok()?;
    let reduction = element.reduction(&at);
    Some(WallRow {
        id: w.id.clone(),
        symbol: w.spec.clone(),
        bearing: w.bearing,
        length_mm: w.length().0,
        multiplier: placed.value * reduction.as_ref().map_or(1.0, |r| r.factor),
        formula: placed.formula,
        reduction,
    })
}

/// 層と外皮から、床、小屋梁面、吹抜けを判別できない所と、重さを集計できない所
fn check_floors(b: &Building) -> Vec<(String, String)> {
    let mut stops = Vec::new();
    let on = |id: &str| format!("surfaces.{id}");
    for f in b.floors.iter().filter(|f| b.layer_of(f.height).is_none()) {
        let message = "どの層にもない高さの床(小屋裏など)の面積と重さは、まだ計算できません。段差のある床や下屋の小屋梁面なら、その高さに名前を付けて layers に入れてください";
        stops.push((on(&f.id), message.into()));
    }
    let last = b.storeys.len() - 1;
    let floors = b.storeys.iter().enumerate().map(|(i, s)| (i, "床", s.lower_layer));
    let layers: Vec<_> = floors.chain([(last, "小屋梁面", b.storeys[last].upper_layer)]).collect();
    let missing: Vec<_> = layers.iter().filter(|(_, _, layer)| b.layer_region(*layer).is_empty()).collect();
    for (storey, what, layer) in &missing {
        let (storey, layer) = (&b.storeys[*storey].name, &b.layers[*layer].name);
        let message = format!(
            "{storey} の{what}がありません。層 {layer} のレベルで、役割が床(屋外なら屋外床)の面を surfaces に書いてください"
        );
        stops.push((format!("storeys.{storey}"), message));
    }
    if !missing.is_empty() {
        return stops;
    }
    let Some(found) = &b.enclosure else {
        let message = "外皮がありません。屋内の範囲は外皮で決めるので、外壁と屋根のすべての面を surfaces に書いてください";
        stops.push(("surfaces".into(), message.into()));
        return stops;
    };
    let place = |p: bd_model::shape::Vec3| {
        let [x, y, z] = p.map(|v| v.round() + 0.0);
        format!("X = {x} mm、Y = {y} mm、設計GLからの高さ {z} mm のあたり")
    };
    // 計算機の端数の分は数えない
    let sliver = b.sliver().0;
    for s in found.storeys.iter().filter(|s| s.floor.0 - s.outdoor.0 <= sliver) {
        stops.push(match s.leak {
            Some(at) => {
                // 外皮が1階の床まで囲んでいれば、床のない所から床下を通って屋外に出る
                let is_floor = at[2] <= b.layer_range(b.storeys[0].lower_layer)[1].0;
                let hint = if is_floor { "。1階の床の書き忘れなら、土間なども床として surfaces に書いてください" } else { "" };
                let message = format!("外皮が閉じていないので、{} が屋外とつながっています。{}に、面のない所があります。接する面の角は、同じ値で書いてください(わずかでも離れていれば、すき間とみなします){hint}", s.name, place(at));
                ("surfaces".into(), message)
            }
            None => (
                format!("storeys.{}", s.name),
                format!("{} の床に、屋内の所がありません。外皮で囲まれた所の、上の層の面(上の階の床か小屋梁面)の下に、床を書いてください", s.name),
            ),
        });
    }
    if !stops.is_empty() {
        return stops;
    }
    let actual = b.loads.aggregation == Aggregation::Actual;
    let floors = b.floors.iter().map(|f| (&f.id, &f.loads));
    for (id, _) in floors.chain(b.surfaces.iter().map(|f| (&f.id, &f.loads))).filter(|x| x.1.dead.is_empty())
    {
        if actual {
            let message = "固定荷重 dead_load がありません。loads.actual.dead の名前を選んで書いてください。重さを見込まない面でも、0 の荷重を作って選びます";
            stops.push((on(id), message.into()));
        }
    }
    for (id, area) in &found.partitions_outside {
        let message = format!(
            "{}のうち {} m² が、外壁の外、1階の床の下、屋根の上など、屋内でない所にあります。外壁なら role を外壁にし、そうでなければ範囲を直してください",
            b.surfaces.iter().find(|f| f.id == *id).map_or("", |f| f.role.label()),
            ceil_text(area.0, 2)
        );
        stops.push((format!("surfaces.{id}"), message));
    }
    for id in &found.reversed {
        let message = "表と裏が逆です。角は、表(外壁と屋根では屋外、内壁では部屋の中)から見て左回りに並べます。outline の順を逆にしてください";
        stops.push((on(id), message.into()));
    }
    // 外壁などの書き忘れで屋根の裏まで屋外になっているときは、そちらを先に知らせる
    let open = |f: &FloorSpace| f.open_below.0 + f.area(FloorUse::Terrace).0 + f.area(FloorUse::Outdoor).0;
    let mut floors = found.floors.iter().zip(&b.floors).filter(|(_, floor)| floor.role == FloorRole::Floor);
    let is_open = floors.any(|(f, floor)| {
        let is_first = b.layer_of(floor.height) == Some(b.storeys[0].lower_layer);
        open(f) - if is_first { f.open_below.0 } else { 0.0 } > sliver
    });
    for (id, area) in found.bare.iter().filter(|_| !is_open) {
        let message = format!(
            "裏が屋外に出ている所が {} m² あります。軒、けらば、ポーチの屋根の裏には、軒天として、下向きの外壁の面を書いてください。屋根と同じ所に書くか、離すなら、鼻隠しや破風も外壁として書いて、間を囲みます",
            ceil_text(area.0, 2)
        );
        stops.push((on(id), message));
    }
    let some = |area: SquareMeter| area.0 > sliver;
    let size = |area: SquareMeter| format!("{} m²", ceil_text(area.0, 2));
    for (f, floor) in found.floors.iter().zip(&b.floors) {
        let layer = b.layer_of(floor.height);
        let part = |of| Some(f.area(of)).filter(|a| some(*a));
        let opening =
            f.opening.map(|at| format!("。{}で屋外とつながっています", place(at))).unwrap_or_default();
        let is_floor = floor.role == FloorRole::Floor;
        let is_first = layer == Some(b.storeys[0].lower_layer);
        let inside = SquareMeter(f.area(FloorUse::Floor).0 + f.area(FloorUse::UnderAttic).0);
        if !is_floor && some(inside) {
            let message = format!(
                "屋外床なのに、上が屋内の所が {} あります。屋内の床か小屋梁面なら、role を床にしてください",
                size(inside)
            );
            stops.push((on(&f.id), message));
        }
        // 1階の屋外床は地盤が受けるので、裏の軒天も、重さの集計も要らない
        if is_first && !is_floor {
            continue;
        }
        if is_first {
            if let Some(area) = part(FloorUse::UnderAttic) {
                let message = format!(
                    "外皮で囲まれているのに、上に2階の床も小屋梁面もなく、1階の部屋ともつながっていない所が {} あります。その上の小屋梁面(下屋は2階の床の層、2階の屋根の下は小屋の層のレベル)を、役割を床として surfaces に書いてください",
                    size(area)
                );
                stops.push((on(&f.id), message));
            }
            // 外壁の書き忘れと、屋外のポーチなどを区別できない
            let outdoor = SquareMeter(f.area(FloorUse::Terrace).0 + f.area(FloorUse::Outdoor).0);
            if some(outdoor) {
                let message = format!(
                    "外皮で囲まれていない所が {} あります。屋内なら、外壁か屋根の書き忘れです。屋外なら、1階の床から除きます。ポーチやデッキなどは、別の面に分けて、role を屋外床にしてください{opening}",
                    size(outdoor)
                );
                stops.push((on(&f.id), message));
            }
            continue;
        }
        if actual && is_floor {
            let live = floor.loads.live.is_some();
            let n = b.storeys.iter().position(|s| Some(s.lower_layer) == layer).unwrap_or(last) + 1;
            stops.extend(check_live(f, live, n, sliver).into_iter().map(|message| (on(&f.id), message)));
        }
        // 囲む面に数えるのは、外壁、屋根、屋外床と1階の床だけ。ほかの床の片側だけが屋外なら、外側の面が足りない
        if some(f.open_below) && !is_floor {
            let message = format!(
                "真下が屋外の所が {} あります。バルコニーなどの裏には、軒天として、下向きの外壁の面を書いてください。屋外床と同じ所に書くか、下に離すなら、側面も外壁として書いて、間を囲みます",
                size(f.open_below)
            );
            stops.push((on(&f.id), message));
        } else if some(f.open_below) {
            let message = format!(
                "上が屋内で、真下が屋外の所が {} あります。2階が張り出しているなら、裏(軒天)に、下向きの外壁の面を書いてください。下が屋内なら、1階の床か外壁の書き忘れです。軒の出やポーチの屋根なら、床の面から除いて、屋根と軒天の面を書いてください",
                size(f.open_below)
            );
            stops.push((on(&f.id), message));
        }
        if is_floor {
            let outside = SquareMeter(f.area(FloorUse::Terrace).0 + f.area(FloorUse::Outdoor).0);
            if some(outside) {
                let message = format!(
                    "上が屋外の所が {} あります。屋内なら、屋根か外壁の書き忘れです。屋上やバルコニーなら、その範囲を別の面に分けて、role を屋外床にしてください。軒の出やポーチの屋根なら、床の面から除いて、屋根と軒天の面を書いてください{opening}",
                    size(outside)
                );
                stops.push((on(&f.id), message));
            }
            continue;
        }
        // 床面積に入れる屋外床の重さは、屋内の床と同じように、床面積あたりの値で入る
        if !actual && !(0..b.storeys.len()).any(|s| b.counted_outdoor(s).any(|c| c.id == f.id)) {
            let message = "床面積に入れない屋外床(屋上や、外壁と柱の芯で囲まれていないバルコニーなど)の重さは、長方形と仮定する集計では、まだ計算できません";
            stops.push((on(&f.id), message.into()));
        }
    }
    let blank = |s: &StoreySpace| SquareMeter(s.blanks.iter().map(|x| x.area.0).sum());
    let ground = blank(&found.storeys[0]);
    if some(ground) {
        let message = format!(
            "1階の屋内に、床のない所が {} あります。土間なども、1階の床として surfaces に書いてください",
            size(ground)
        );
        stops.push((b.storey_floors(0).next().map_or(String::new(), |f| on(&f.id)), message));
    }
    for (n, s) in found.storeys.iter().enumerate().skip(1) {
        // 下に階がないので、下の階だけの部分とは考えられない
        let beyond = SquareMeter(s.blanks.iter().map(|x| beyond(b, n, x)).sum());
        if some(beyond) {
            let message = format!(
                "{}階の屋内で、{n}階より外へ張り出した所のうち {} に、床も吹抜けも書かれていません。床の書き忘れなら役割を床として、床のない所なら役割を吹抜けとして、surfaces に書いてください",
                n + 1,
                size(beyond)
            );
            stops.push((format!("storeys.{}", s.name), message));
        }
        // 上に階があるので、下の階だけの部分とは考えられない
        if let Some(upper) = b.storeys.get(n + 1) {
            let here = s.blanks.iter().flat_map(|x| &x.outline).map(Vec::as_slice).collect();
            let under = Area::of([&here, &b.indoor(n + 1)], |[here, above]| here && above).area();
            if some(under) {
                let message = format!(
                    "{}階の屋内で、{} の下にある所のうち {} に、床も吹抜けも書かれていません。床の書き忘れなら役割を床として、床のない所なら役割を吹抜けとして、surfaces に書いてください",
                    n + 1,
                    upper.name,
                    size(under)
                );
                stops.push((format!("storeys.{}", s.name), message));
            }
        }
        if some(s.open_void) {
            let layer = Some(b.storeys[n].lower_layer);
            let void = b.voids.iter().find(|v| b.layer_of(v.height) == layer);
            let message = format!(
                "吹抜けのうち {} の上に、屋根も上の階もありません。中庭などの空に開いた所には書けません",
                size(s.open_void)
            );
            stops.push((void.map_or(String::new(), |v| on(&v.id)), message));
        }
    }
    stops
}

/// 階 `storey` の、床も吹抜けも書かれていない所のうち、下のどの階の上にもない面積 m²
fn beyond(b: &Building, storey: usize, blank: &Blank) -> f64 {
    let here = blank.outline.iter().map(Vec::as_slice).collect();
    let below = (0..storey).map(|i| b.with_outdoor(i)).reduce(bd_model::Region::joined).unwrap_or_default();
    Area::of([&here, &below], |[here, below]| here && !below).area().0
}

/// 床も吹抜けも書かれていない所の小屋梁の上端が、階高に対してこれ以上の高さなら、吹抜けの書き忘れとみて警告する。独自の値
const TALL: f64 = 0.5;

/// 階 `storey` の、床も吹抜けも書かれていない所に架かる軒桁と小屋梁のうち、いちばん高いものの上端。階の床の高さから測る。
/// 階の床との境に架かるものと、屋根より上にあるものは除く。なければ None
fn roof_beam_top(b: &Building, storey: usize, blank: &Blank) -> Option<Mm> {
    let low = b.layer_range(b.storeys[storey].lower_layer)[0].0;
    let here: bd_model::Region = blank.outline.iter().map(Vec::as_slice).collect();
    let indoor = b.indoor(storey);
    let corners: Vec<Point> = here.corners().chain(indoor.corners()).collect();
    let edges: Vec<[Point; 2]> = [&here, &indoor]
        .into_iter()
        .flat_map(|region| Area::of([region], |[inside]| inside).boundary())
        .collect();
    let is_roof_beam =
        |m: &&bd_model::Member| matches!(m.role, MemberRole::Beam("軒桁" | "小屋梁")) && m.is_horizontal();
    let tops = b.members.iter().filter(is_roof_beam).filter_map(|m| {
        let [width, depth] = m.size().map(|v| v.0);
        let is_centered = m.alignment == bd_model::Alignment::Center;
        let top = m.from.height.z.0 + if is_centered { depth / 2.0 } else { 0.0 } - low;
        let (a, c) = (m.from.at, m.to.at);
        let [dx, dy] = [c.x.0 - a.x.0, c.y.0 - a.y.0];
        let length = dx.hypot(dy);
        let [ux, uy] = [dx / length, dy / length];
        // 部材に沿う位置と、部材からの離れ
        let split = |p: Point| {
            let [x, y] = [p.x.0 - a.x.0, p.y.0 - a.y.0];
            [x * ux + y * uy, y * ux - x * uy]
        };
        // 範囲の縁をまたぐ位置で区切り、その間の中央で確かめる
        let crossings = edges.iter().filter_map(|e| {
            let [[s, d], [t, f]] = e.map(split);
            (d * f < 0.0).then(|| s + (t - s) * d / (d - f))
        });
        let mut cuts: Vec<f64> = corners.iter().map(|p| split(*p)[0]).chain(crossings).collect();
        cuts.retain(|t| *t > b.eps && *t < length - b.eps);
        cuts.extend([0.0, length]);
        cuts.sort_by(f64::total_cmp);
        let is_over = cuts.windows(2).filter(|w| w[1] - w[0] > b.eps).any(|w| {
            let t = (w[0] + w[1]) / 2.0;
            let sides =
                [-width / 2.0, width / 2.0].map(|o| [a.x.0 + t * ux - o * uy, a.y.0 + t * uy + o * ux]);
            sides.iter().any(|[x, y]| here.contains_point(*x, *y))
                && !sides.iter().any(|[x, y]| indoor.contains_point(*x, *y))
        });
        (is_over && top > b.eps && top - depth < blank.heights[1].0).then_some(top)
    });
    tops.reduce(f64::max).map(Mm)
}

/// 階の部屋とつながるのに、床も吹抜けも書かれていない所。階の番号、階高に対して高いか、知らせる文
fn blanks(b: &Building) -> Vec<(usize, bool, String)> {
    let storeys = b.enclosure.iter().flat_map(|e| &e.storeys).enumerate().skip(1);
    let all = storeys.flat_map(|(i, s)| s.blanks.iter().map(move |x| (i, x)));
    all.map(|(i, x)| {
        let whole = b.storey_height(i).0;
        // 梁が書かれていなければ、屋根のいちばん低い所を、軒桁の上端の代わりにする
        let (name, top) = match roof_beam_top(b, i, x) {
            Some(top) => ("軒桁か小屋梁の上端", top.0),
            None => ("屋根のいちばん低い所", x.heights[0].0),
        };
        let is_tall = top >= TALL * whole - b.eps;
        let guess = if is_tall { "階高の半分以上なので、吹抜けか床の書き忘れではありませんか。" } else { "" };
        let weight = if b.loads.aggregation == Aggregation::Actual {
            format!("上の屋根と、まわりの外壁の重さは、{}階に入れています。", i + 1)
        } else {
            String::new()
        };
        let text = format!(
            "{}階の部屋とつながる所のうち {:.2} m² に、床も吹抜けも書かれていません({name}は床の高さから {:.2} m、階高は {:.2} m)。{guess}下の階だけの部分とみなし、{}階の床面積にも、四分割法の範囲にも入れていません。{weight}書き忘れなら、必要壁量が小さく出ています。床か吹抜けなら、その役割の面を surfaces に書いてください。",
            i + 1,
            x.area.0,
            top / 1000.0,
            whole / 1000.0,
            i + 1
        );
        (i, is_tall, text)
    })
    .collect()
}

/// 屋外床を床面積に入れる根拠
const OUTDOOR_BASIS: &str = "国の木造軸組構法の確認申請・審査マニュアル(2024年11月、86頁)は、建築基準法上の床面積にポーチの面積が見込まれていないことへの配慮が望まれるとし、ポーチを加える床面積を参考に挙げています。義務ではありません。和泉市の解説資料(2025年12月、26頁)は、表計算ツールに入れる床面積を、ポーチやバルコニーでも、外壁か、それに代わる柱の中心線で囲まれた面積としています。四分割法の両端もこの屋外床の端とするのは、独自の解釈です。";

/// 実荷重を拾うときに、1階の床より上の面 `f` の積載を決められない理由。`live` は積載を選んでいるか。
/// 部屋の床と小屋梁面にまたがる面は、使われ方で区切って集計する
fn check_live(f: &FloorSpace, live: bool, storey: usize, sliver: f64) -> Option<String> {
    let has = |of| Some(f.area(of).0).filter(|a| *a > sliver);
    match (has(FloorUse::Floor), has(FloorUse::UnderAttic)) {
        (Some(area), _) if !live => Some(format!(
            "{storey}階の床の積載 live_load がありません。{storey}階の部屋の床になる所が {} m² あるので、loads.actual.live の名前を選んで書いてください。下屋の小屋梁面のつもりなら、{storey}階の外壁の位置までにしてください",
            ceil_text(area, 2)
        )),
        (None, Some(_)) if live => Some(
            "上が小屋裏なので、小屋梁面とみなします。小屋裏収納などの積載には、まだ対応していないので、live_load は書けません".into(),
        ),
        _ => None,
    }
}

/// 確かめたことの並びの終わり。接合部と基礎の仕様のうち、確かめたものをつなぐ
fn last_checked(joints: Option<&str>, foundation: bool) -> String {
    match (joints, foundation) {
        (Some(joints), true) => format!("、{joints}と、基礎の仕様"),
        (Some(joints), false) => format!("と、{joints}"),
        (None, true) => "と、基礎の仕様".into(),
        (None, false) => String::new(),
    }
}

impl WallQuantity {
    /// 確かめたことの並び。「…だけです」に続ける
    pub fn checked(&self) -> String {
        let sizing =
            if self.columns.as_ref().is_some_and(Columns::is_supported) { "、柱の小径" } else { "" };
        let joints = self.joints.unsupported.is_none().then_some("柱頭・柱脚の接合部");
        format!("壁量、壁の配置{sizing}{}", last_checked(joints, self.foundation.is_some()))
    }
}

fn assumptions(
    b: &Building,
    specs: &[&WallSpec],
    segments: &[Vec<Segment>],
    uncounted: &[String],
    projections: &[Projection; 2],
    columns: Option<&Columns>,
) -> Vec<String> {
    let sizing = if columns.is_some_and(Columns::is_supported) { "、柱の小径" } else { "" };
    let unsized_columns = if columns.is_some() {
        ""
    } else {
        "柱の小径は、入力に column_size がないので計算していません。"
    };
    let two = b.storeys.len() == 2;
    let rest = last_checked(two.then_some("N値計算法で求めた柱頭・柱脚の接合部"), b.foundation.is_some());
    let foundation = if b.foundation.is_some() { "基礎の強さ" } else { "基礎" };
    let checked = format!(
        "確かめたのは壁量、壁の配置(四分割法){sizing}{rest}だけです。{unsized_columns}筋かい端部の接合部、{foundation}、横架材は、この版では計算していません。"
    );
    let mut v: Vec<String> = [
        &checked,
        "屋内の範囲は、surfaces に書いた外壁、屋根、屋外床の面で囲まれた所です。床面積は、役割が床の面のうち屋内の部分と、屋根か上の階の下の屋外床のうち外壁と柱の芯で囲まれた面の、面積の合計です。小屋梁面は入れていません。小屋裏の物置等の面積は加えていません。該当する場合は使えません。",
        "面材と筋かいの倍率は、入力した寸法とくぎから告示の表で決めました。受材、くぎの打ち方、合板の種類(屋外は特類)など、ほかの条件は確かめていません。",
        "準耐力壁等は存在壁量に算入していません。",
        "積雪荷重は、地震時の重さに含めていません。",
        "構造計算の認定や評定を受けたプログラムではありません。確認申請に使う前に、別の方法で照合してください。",
    ]
    .map(String::from)
    .into();
    let is_auto = |s: &&bd_model::Storey| s.wind_area.is_none();
    if b.storeys.iter().any(|s| is_auto(&s)) {
        v.push("見付面積は、surfaces の外側の面(外壁、屋根、屋外床)を、厚み(thickness)の分だけ表の側へずらした仕上げ面までの形を投影して求めています。面として書いていないもの(太陽光パネル、煙突、格子の手すりなど)は入っていません。1.35 m は、層に書いた床の高さ(floor_level)から測っています。".into());
    }
    let given: Vec<_> = b.storeys.iter().enumerate().filter_map(|(i, s)| Some((i, s.wind_area?))).collect();
    if !given.is_empty() {
        let text = |(i, a): &(usize, WindArea)| {
            let [x, y] = [0, 1].map(|k| ceil_text(projections[k].areas[*i].0, 2));
            format!("{} は X方向 {}、Y方向 {}(形から求めると {x}、{y})", b.storeys[*i].name, a.x.0, a.y.0)
        };
        let list: Vec<String> = given.iter().map(text).collect();
        v.push(format!("見付面積は入力値を使っています。{} [m²]。各階の床から 1.35 m 以下を除き、上の階を含めた値かどうかは設計者が確かめてください。", list.join("、")));
    }
    if !uncounted.is_empty() {
        v.insert(
            0,
            format!(
                "壁 {} は、階の途中で終わるか、階をまたぐか、上下端がその場所の床の高さにも横架材にもそろっていないため、存在壁量に算入せず、図にも描いていません。",
                uncounted.join("、")
            ),
        );
    }
    let unknown: Vec<&str> = (0..b.storeys.len())
        .flat_map(|i| b.storey_walls(i).filter(move |w| b.fits(w, i).is_none()))
        .map(|w| w.id.as_str())
        .collect();
    if !unknown.is_empty() {
        v.push(format!(
            "壁 {} は、段差のある層の、床のない所にあります。上下端がその場所の横架材に届いているかは確かめていません。",
            unknown.join("、")
        ));
    }
    let outdoor: Vec<&str> =
        (0..b.storeys.len()).flat_map(|i| outdoor_walls(b, i)).map(|w| w.id.as_str()).collect();
    if !outdoor.is_empty() {
        v.push(format!(
            "壁 {} は、屋内の範囲に接していない部分があります。両端の柱と上下の横架材で囲まれているので、屋内の壁と同じように、存在壁量と四分割法に入れています。",
            outdoor.join("、")
        ));
    }
    let apart = |i: usize| {
        let (counted, gap) = (b.with_outdoor(i), b.gap());
        outdoor_walls(b, i).filter(move |w| !counted.is_beside(w.from, w.to, gap)).map(|w| w.id.as_str())
    };
    let apart: Vec<&str> = (0..b.storeys.len()).flat_map(apart).collect();
    if !apart.is_empty() {
        v.push(format!(
            "壁 {} のそばの屋外は、床面積に入れていません。屋根の下で、外壁と柱の芯で囲まれた所なら、役割を屋外床として surfaces に書くと、床面積に入ります。",
            apart.join("、")
        ));
    }
    for (i, found) in b.enclosure.iter().flat_map(|e| &e.storeys).enumerate() {
        let n = i + 1;
        let ids: Vec<&str> = b.counted_outdoor(i).map(|f| f.id.as_str()).collect();
        if !ids.is_empty() {
            v.push(format!(
                "{n}階の屋外床 {} の {:.2} m² を、屋根か上の階の下で外壁と柱の芯に囲まれた範囲として、{n}階の床面積に入れています。壁量計算のための床面積で、確認申請書に書く建築基準法上の床面積(ポーチや吹きさらしのバルコニーは原則として算入しない)とは違うことがあります。{OUTDOOR_BASIS}外形の縁の {STRAIGHT}° 以下の折れは、作図のずれとみなして角に数えず、柱があるかを確かめていません(独自の値です)。",
                ids.join("、"),
                found.outdoor.0
            ));
        }
        for (floor, at) in &found.open_floors {
            let id = &b.floors[*floor].id;
            let Some(at) = *at else {
                v.push(format!(
                    "{n}階の屋外床 {id} は、上に屋根も上の階もない所があるので、床面積に入れていません。一部が屋根の下にあるなら、その範囲を別の面に分けてください。"
                ));
                continue;
            };
            let place = position_name(b, at).join(" ");
            // 柱の断面の中で芯から外れた角は、書き誤りかもしれない
            let is_near = |c: &&Member| {
                let [x, y] = c.section.shape.bounds().map(|d| d.0 / 2.0);
                !c.from.at.same(at, b.gap())
                    && (c.from.at.x.0 - at.x.0).abs() <= x
                    && (c.from.at.y.0 - at.y.0).abs() <= y
            };
            if let Some(c) = b.storey_columns(i).find(is_near) {
                v.insert(0, format!(
                    "{n}階の屋外床 {id} は、角 {place} が柱 {} の芯({})からずれているので、床面積に入れていません。柱の芯までの範囲なら、角を柱の芯に合わせてください。",
                    c.id,
                    position_name(b, c.from.at).join(" ")
                ));
                continue;
            }
            // 斜めの外壁の途中の位置は、丸めて書くとずれやすい
            if b.indoor(i).is_slanted_near(at, SLIP) {
                v.insert(0, format!(
                    "{n}階の屋外床 {id} は、角 {place} が斜めの外壁の線からわずかにずれている({SLIP} mm 未満)ので、床面積に入れていません。外壁に接する角なら、位置の桁を増やして、外壁の線に合わせてください。"
                ));
                continue;
            }
            v.push(format!(
                "{n}階の屋外床 {id} は、角 {place} に{n}階の柱がなく、屋内の範囲にも接していないので、床面積に入れていません。一部が外壁と柱の芯で囲まれているなら、その範囲を別の面に分けると、床面積に入ります。"
            ));
        }
    }
    let ids = |role, inclined: bool| {
        let of = b.members.iter().filter(|m| m.role == role && (!inclined || !m.is_vertical()));
        of.map(|m| m.id.as_str()).collect::<Vec<_>>().join("、")
    };
    let (columns, diagonals) = (ids(MemberRole::Column, true), ids(MemberRole::Diagonal, false));
    if !columns.is_empty() {
        v.push(format!("傾いた柱 {columns} は、耐力壁の端の柱として扱っていません。図では、その階でいちばん低い所の位置に描いています。"));
    }
    if !diagonals.is_empty() {
        v.push(format!("斜材 {diagonals} は、存在壁量に算入せず、図にも描いていません。"));
    }
    // 告示の壁の仕様が丸い柱にも使えるかは確かめていない。倍率を黙って変えず、設計者に知らせる
    let on_round = |w: &&Wall| {
        let mut columns = b.columns_between([w.bottom.z, w.top.z]);
        columns.any(|c| is_round(c) && on_segment(c.from.at, w.from, w.to, b.eps))
    };
    let on_round = b.walls.iter().filter(|w| !uncounted.contains(&w.id)).filter(on_round);
    let on_round: Vec<&str> = on_round.map(|w| w.id.as_str()).collect();
    if !on_round.is_empty() {
        v.push(format!(
            "壁 {} は、断面が円の柱に取り付きます。倍率は四角い柱のときと同じ値です。丸い柱に、告示の仕様どおり壁を留め付けられるかは確かめていません。",
            on_round.join("、")
        ));
    }
    if b.storeys.len() > 2 {
        v.insert(0, "3階建ての木造建築物には、壁量計算と四分割法のほかに、許容応力度計算などの構造計算が必要です。この計算書はそれに代わりません。".into());
    }
    v.extend(seismic::assumptions(b));
    for n in 1..b.storeys.len() {
        let overhang = Area::of([&b.indoor(n), &b.indoor(n - 1)], |[here, below]| here && !below);
        if overhang.is_empty() {
            continue;
        }
        v.push(format!(
            "{}階の屋内のうち {:.2} m² は、真下が屋外なので、{n}階の外側への張り出しとみなしています。張り出しを支える部材は確かめていません。",
            n + 1,
            overhang.area().0
        ));
    }
    for (.., text) in blanks(b) {
        v.insert(0, text);
    }
    if b.standard_shear_coefficient < 0.3 {
        v.push(format!(
            "標準せん断力係数は {} です。特定行政庁が指定する軟弱地盤の区域では 0.3 が必要です。",
            b.standard_shear_coefficient
        ));
    }
    let as_is: Vec<&str> =
        specs.iter().filter(|s| s.element.clause().is_none()).map(|s| s.id.as_str()).collect();
    if !as_is.is_empty() {
        v.push(format!(
            "壁の仕様 {} には、告示の併用と階高による低減の決まりを当てはめていません。",
            as_is.join("、")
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

/// 斜めの耐力壁の数え方と、直交する壁に対する割合
fn slanted_note(segments: &[Vec<Segment>], judgements: &[Judgement], is_sized: bool) -> Vec<String> {
    let slanted = || segments.iter().flatten().filter(|s| s.bearing.axis().is_none());
    let mut names: Vec<String> = Vec::new();
    for s in slanted() {
        let name = format!("{}({})", s.walls.join("、"), direction_name(s.bearing));
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    let mut v = vec![format!(
        "斜めの耐力壁 {} の壁量は、集計する方向と壁のなす角を θ として cos²θ を掛け、X方向と Y方向の両方に数えています。国の平成24年度の建築基準整備促進事業の報告では、剛性は cos²θ 倍、耐力は cosθ 倍で、耐力も cos²θ 倍とするのは小さめの見積もりです。",
        names.join("、")
    )];
    if is_sized {
        v.push(
            "斜めの耐力壁の面材は、柱の小径の検討で、X方向と Y方向の座屈を止めるものとは数えていません。"
                .into(),
        );
    }
    // 斜めの壁だけで、比べる壁がない方向も知らせる
    let ratio = |j: &Judgement| j.slanted.0 / (j.existing.0 - j.slanted.0).max(0.0);
    let over = judgements.iter().filter(|j| j.slanted.0 > 0.0 && ratio(j) > SLANTED_SHARE + TOLERANCE);
    let over: Vec<String> = over
        .map(|j| {
            let name = direction_name(j.direction.into());
            let r = ratio(j);
            let share = if r.is_finite() {
                format!("{} %", ceil_text(r * 100.0, 1))
            } else {
                "斜めの壁だけ".into()
            };
            format!("{}階{name}方向({share})", j.storey)
        })
        .collect();
    if !over.is_empty() {
        v.push(format!(
            "斜めの耐力壁の壁量が、その方向に平行な耐力壁の壁量の {} % を超える所があります: {}。同じ報告は、斜めの壁には直交する壁が十分に要り、{0} % 程度までなら問題は少ないとしています。この方法で数えてよいかは設計者が判断してください。",
            SLANTED_SHARE * 100.0,
            over.join("、")
        ));
    }
    v
}

/// 断面が円か
fn is_round(m: &Member) -> bool {
    matches!(m.section.shape, SectionShape::Circle { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 配置から求めた倍率だけ式のままにし、低減があれば値で書く
    #[test]
    fn sums_keep_the_formula_of_placed_walls() {
        let row = |multiplier, formula: Option<&str>, reduction| WallRow {
            id: String::new(),
            symbol: String::new(),
            bearing: Direction::X.into(),
            length_mm: 910.0,
            multiplier,
            formula: formula.map(|x| Formula {
                condition: Condition { order: 0, text: "" },
                general: String::new(),
                substitution: x.into(),
            }),
            reduction,
        };
        let (plain, placed) = (row(2.5, None, None), row(0.3 / 0.91, Some("0.3/0.91"), None));
        let reduction = Reduction { factor: 0.5, symbol: "α", reason: "", source: EXISTING };
        let reduced = row(0.15, Some("0.3/1"), Some(reduction));
        assert_eq!(sum_formula(&[&plain]), None);
        assert_eq!(sum_formula(&[&placed]).unwrap(), "0.3/0.91");
        assert_eq!(sum_formula(&[&plain, &placed]).unwrap(), "(2.50 + 0.3/0.91)");
        assert_eq!(sum_formula(&[&reduced]).unwrap(), "0.15");
    }
    use crate::seismic::ai;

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
            assert_eq!(line_label(&grid, Mm(v), 1e-9), name);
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
    fn ai_is_one_at_the_ground_floor() {
        assert_eq!(ai(1.0, 0.21), 1.0);
        // 手計算: 1 + (1/√0.25 − 0.25)×2×0.2/(1+0.6) = 1 + 1.75×0.25
        assert!((ai(0.25, 0.2) - 1.4375).abs() < 1e-12);
    }
}

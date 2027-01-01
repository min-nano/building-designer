//! 地震力の計算に使う重さと、その集計の仕方。

use crate::Place;
use crate::doc::Table;
use crate::parse::Names;
use crate::roof::{Auto, RoofShape, STEEPEST};
use crate::units::{KnPerM2, Mm};
use serde::Serialize;
use std::ops::RangeInclusive;

/// 面積あたりの重さから、階ごとの重さを集計する仕方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Aggregation {
    /// 実荷重。面ごとに選んだ固定荷重と積載に、面の面積を掛ける
    Actual,
    /// 平面を決まった大きさの長方形とみなす。公開されている表計算ツールの方法
    Rectangle,
}

/// 重さと、選んだ集計の仕方。重さは集計の仕方ごとの表に書き、1つの入力で切り替えられるようにする
#[derive(Debug, Clone, Serialize)]
pub struct Loads {
    pub aggregation: Aggregation,
    /// 重さの表が書かれている集計の仕方。`aggregation` は、このどれかに切り替えられる
    pub written: Vec<Aggregation>,
    /// 選んだ集計の仕方で使う重さ
    pub weights: Weights,
    /// `aggregation` が書かれた場所
    #[serde(skip)]
    pub aggregation_place: Place,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Weights {
    Actual(ActualLoads),
    Rectangle(RectangleWeights),
}

/// 実荷重を拾うときの荷重。面([`crate::Building::surfaces`] と [`crate::Building::floors`])から、名前で選ぶ
#[derive(Debug, Clone, Serialize)]
pub struct ActualLoads {
    /// 固定荷重。書かれた順
    pub dead: Vec<DeadLoad>,
    /// 積載。書かれた順
    pub live: Vec<LiveLoad>,
}

/// 固定荷重
#[derive(Debug, Clone, Serialize)]
pub struct DeadLoad {
    pub id: String,
    /// 面の面積(開口を除かない)あたりの重さ
    pub weight: KnPerM2,
}

/// 室の用途ごとに決まる積載。構造計算の対象ごとに違う値を持つ
#[derive(Debug, Clone, Serialize)]
pub struct LiveLoad {
    pub id: String,
    /// 地震用
    pub seismic: KnPerM2,
    /// 架構用(大ばり、柱、基礎の計算に使う値)。柱の小径の検討に要る
    pub frame: Option<KnPerM2>,
}

/// 長方形と仮定するときに、単位面積あたりの必要壁量に掛ける床面積へ、吹抜けの面積を含めるか
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VoidArea {
    /// 含める。見上げの面積
    Include,
    /// 含めない。施行令第2条の床面積
    Exclude,
}

/// 長方形と仮定するときの、床面積に対する屋根面の面積の比の決め方
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RoofArea {
    /// 比を直接書く
    Ratio { roof_area_ratio: f64 },
    /// 軒の出(壁の芯から軒先まで)と、勾配(水平に対する高さの比)から、表計算ツールの式で求める
    Shape { eaves: Mm, roof_slope: f64 },
}

/// 長方形と仮定するときの、部位の面積あたりの重さ。建物全体で1つずつ。記号は国土交通省の補足資料に合わせる
#[derive(Debug, Clone, Serialize)]
pub struct RectangleWeights {
    /// 掛ける床面積での、吹抜けの面積の扱い。重さの集計と単位面積あたりの必要壁量には、いつも含めない。書かれていなければ含める
    pub void_area: VoidArea,
    #[serde(flatten)]
    pub roof_area: RoofArea,
    /// 外壁の面積に対する開口の面積の比
    pub opening_ratio: f64,
    /// G1 屋根(屋根面)
    pub roof: KnPerM2,
    /// D2 太陽光発電設備等(屋根面)
    pub solar: KnPerM2,
    /// D1 天井断熱材(床面積)
    pub ceiling_insulation: KnPerM2,
    /// G2 外壁(壁面)
    pub outer_wall: KnPerM2,
    /// D3 外壁断熱材(壁面)
    pub wall_insulation: KnPerM2,
    /// D4 窓(開口面)
    pub window: KnPerM2,
    /// G3 内壁(床面積。階高 [`INNER_WALL_HEIGHT`] のとき)
    pub inner_wall: KnPerM2,
    /// G4 床の自重(床面積)
    pub floor: KnPerM2,
    /// P1 積載(床面積)。地震用
    pub live: KnPerM2,
    /// 架構用の積載(床面積)。柱の小径の検討に要る
    pub frame_live: Option<KnPerM2>,
}

/// 内壁の重さが表す階高 m。ほかの階高では比例させる
pub const INNER_WALL_HEIGHT: f64 = 2.8;

/// 面から選べる荷重の名前
pub(crate) struct LoadNames<'a> {
    pub dead: Names<'a>,
    pub live: Names<'a>,
}

const DEAD: &str = "loads.actual.dead";
const LIVE: &str = "loads.actual.live";

impl Default for LoadNames<'_> {
    /// 荷重の表が読めず、どの名前も誤りと言えないとき
    fn default() -> Self {
        Self { dead: Names::unknown(DEAD), live: Names::unknown(LIVE) }
    }
}

impl Loads {
    pub(crate) fn read<'a>(t: &Table<'a>) -> (Option<Self>, LoadNames<'a>) {
        const KEY: &str = "aggregation";
        let aggregation = t.string(KEY).and_then(|text| match text {
            "actual" => Some(Aggregation::Actual),
            "rectangle" => Some(Aggregation::Rectangle),
            _ => {
                t.error(KEY, "\"actual\"(実荷重)か \"rectangle\"(長方形と仮定)で書いてください");
                None
            }
        });
        let [actual, rectangle] = ["actual", "rectangle"].map(|key| t.optional_table(key));
        let mut written = Vec::new();
        written.extend(actual.is_some().then_some(Aggregation::Actual));
        written.extend(rectangle.is_some().then_some(Aggregation::Rectangle));
        // 使わない方の表も、誤りは確かめる。表ごと省いたときは、面に書いた名前を確かめられない
        let (actual, names) = actual.map_or_else(Default::default, |t| ActualLoads::read(&t));
        let rectangle = rectangle.and_then(|t| RectangleWeights::read(&t));
        let read = |aggregation: Aggregation| {
            let (weights, table) = match aggregation {
                Aggregation::Actual => (actual.map(Weights::Actual), "actual"),
                Aggregation::Rectangle => (rectangle.map(Weights::Rectangle), "rectangle"),
            };
            if !written.contains(&aggregation) && !t.is_broken() {
                t.error(
                    KEY,
                    format!("\"{table}\" で集計するときの重さがありません。[loads.{table}] に書いてください"),
                );
            }
            Some(Self { aggregation, written, weights: weights?, aggregation_place: t.place_of(KEY) })
        };
        let loads = aggregation.and_then(read);
        t.finish();
        (loads, names)
    }
}

impl ActualLoads {
    fn read<'a>(t: &Table<'a>) -> (Option<Self>, LoadNames<'a>) {
        let (dead, live) = (t.table("dead"), t.optional_table("live"));
        let names = LoadNames {
            dead: Names::new(DEAD, dead.as_ref(), t.is_broken() || dead.is_none()),
            live: Names::new(LIVE, live.as_ref(), t.is_broken()),
        };
        let live = live.map_or_else(Vec::new, |t| {
            t.rows(&mut Default::default(), |id, l| {
                let (seismic, frame) = (l.weight("seismic"), l.optional_weight("frame"));
                Some(LiveLoad { id: id.to_string(), seismic: seismic?, frame })
            })
        });
        t.finish();
        let dead = dead.map(|t| {
            let read = |id: &str| Some(DeadLoad { id: id.to_string(), weight: t.weight(id)? });
            t.keys().into_iter().filter_map(read).collect()
        });
        (dead.map(|dead| Self { dead, live }), names)
    }
}

const RATIO: &str = "roof_area_ratio";
const EAVES: &str = "eaves";
const SLOPE: &str = "roof_slope";

/// 軒の出として受け付ける範囲 mm
const EAVES_RANGE: RangeInclusive<f64> = 0.0..=3000.0;

impl RoofArea {
    /// 書かれていない軒の出と勾配は、仮に 0 とし、面を読んでから [`Self::fill`] で埋める
    fn read(t: &Table) -> Option<Self> {
        if t.optional(RATIO).is_some() {
            // どちらも読んだことにして、知らない項目とは知らせない
            if [EAVES, SLOPE].map(|key| t.optional(key).is_some()).contains(&true) {
                t.error_here("屋根面の面積の比は、roof_area_ratio か、軒の出 eaves と屋根の勾配 roof_slope の、どちらかで書いてください");
                return None;
            }
            return t.number(RATIO, 1.0..=3.0).map(|roof_area_ratio| Self::Ratio { roof_area_ratio });
        }
        let given = |key: &str, range| if t.is_auto(key) { Some(0.0) } else { t.number(key, range) };
        let (eaves, roof_slope) = (given(EAVES, EAVES_RANGE), given(SLOPE, 0.0..=STEEPEST));
        // 寸の値をそのまま書いた間違い。1 は1寸勾配とも10寸勾配とも読めるので、受け付けない
        if roof_slope.is_some_and(|v| v >= 1.0) {
            t.error(
                SLOPE,
                "急すぎます。4寸勾配なら \"4/10\" か 0.4 のように、水平に対する高さの比で書いてください。10寸勾配以上の屋根は、\"auto\" として面の形から求めるか、roof_area_ratio に屋根面の面積の比を書いてください",
            );
            return None;
        }
        // 0 でない軒の出が 10 mm より短いことはなく、m で書いた間違い
        if eaves.is_some_and(|v| v > 0.0 && v < 10.0) {
            t.error(EAVES, "短すぎます。mm で書いてください");
            return None;
        }
        Some(Self::Shape { eaves: Mm(eaves?), roof_slope: roof_slope? })
    }

    /// 書かれていない軒の出と勾配を、面の形から求めた値で埋める。どれを埋めたかと、決まらない項目とその理由を返す
    pub(crate) fn fill(&mut self, found: &RoofShape, t: &Table) -> (Auto, Vec<(&'static str, String)>) {
        let Self::Shape { eaves, roof_slope } = self else { return Default::default() };
        let auto = Auto { eaves: t.is_auto(EAVES), slope: t.is_auto(SLOPE), ..Default::default() };
        let mut undecided = Vec::new();
        if auto.eaves {
            match &found.eaves {
                Some(f) if EAVES_RANGE.contains(&f.value) => *eaves = Mm(f.value),
                Some(f) => undecided.push((EAVES, format!("屋根の面 {} の先が、外壁の線から {:.0} mm 出ているので、軒の出とみなせません。軒の出を mm で書いてください", f.face, f.value))),
                None => undecided.push((EAVES, "屋根の面がないか、外皮が閉じていなくて外壁の線が決まらないので、軒の出を求められません。面を直すか、mm で書いてください".into())),
            }
        }
        if auto.slope {
            match &found.slope {
                Some(f) => *roof_slope = f.value,
                None => undecided.push((SLOPE, "屋根の面がないか、鉛直に近い屋根の面があるので、勾配を求められません。面を直すか、\"4/10\" のように書いてください".into())),
            }
        }
        (auto, undecided)
    }
}

impl RectangleWeights {
    fn read(t: &Table) -> Option<Self> {
        let void_area = void_area(t);
        let roof_area = RoofArea::read(t);
        let opening_ratio = t.number("opening_ratio", 0.0..=0.9);
        let v = |k: &str| t.weight(k);
        let (roof, solar, ceiling_insulation) = (v("roof"), v("solar"), v("ceiling_insulation"));
        let (outer_wall, wall_insulation, window) = (v("outer_wall"), v("wall_insulation"), v("window"));
        let (inner_wall, floor, live) = (v("inner_wall"), v("floor"), v("live"));
        let frame_live = t.optional_weight("frame_live");
        t.finish();
        Some(Self {
            void_area: void_area?,
            roof_area: roof_area?,
            opening_ratio: opening_ratio?,
            roof: roof?,
            solar: solar?,
            ceiling_insulation: ceiling_insulation?,
            outer_wall: outer_wall?,
            wall_insulation: wall_insulation?,
            window: window?,
            inner_wall: inner_wall?,
            floor: floor?,
            live: live?,
            frame_live,
        })
    }
}

/// 誤った値なら、知らせて None
fn void_area(t: &Table) -> Option<VoidArea> {
    const KEY: &str = "void_area";
    let Some(item) = t.optional(KEY) else { return Some(VoidArea::Include) };
    match item.as_str() {
        Some("include") => Some(VoidArea::Include),
        Some("exclude") => Some(VoidArea::Exclude),
        _ => {
            t.error(KEY, "\"include\"(掛ける床面積に吹抜けを含める)か \"exclude\"(含めない)で書いてください");
            None
        }
    }
}

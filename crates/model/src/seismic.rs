//! 地震力の計算に使う重さと、その集計の仕方。

use crate::Place;
use crate::doc::Table;
use crate::parse::Names;
use crate::units::KnPerM2;
use serde::Serialize;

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
    /// 開口を除いた部分の重さ
    pub weight: KnPerM2,
    /// 面に、重さの違う開口があるとき
    pub opening: Option<Opening>,
    /// 開口をならした、面の全体の面積あたりの重さ
    pub average: KnPerM2,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Opening {
    /// 面の面積に対する開口の面積の比
    pub ratio: f64,
    /// 開口面の重さ
    pub weight: KnPerM2,
}

/// 室の用途ごとに決まる積載。床用、架構用の値とは別に、地震用の値を持つ
#[derive(Debug, Clone, Serialize)]
pub struct LiveLoad {
    pub id: String,
    /// 地震用
    pub seismic: KnPerM2,
}

/// 長方形と仮定するときの、部位の面積あたりの重さ。建物全体で1つずつ。記号は国土交通省の補足資料に合わせる
#[derive(Debug, Clone, Serialize)]
pub struct RectangleWeights {
    /// 床面積に対する屋根面の面積の比。勾配と軒の出による
    pub roof_area_ratio: f64,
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
    /// P1 積載(床面積)
    pub live: KnPerM2,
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
                Some(LiveLoad { id: id.to_string(), seismic: l.weight("seismic")? })
            })
        });
        t.finish();
        let dead = dead.map(|t| t.keys().into_iter().filter_map(|id| DeadLoad::read(&t, id)).collect());
        (dead.map(|dead| Self { dead, live }), names)
    }
}

impl DeadLoad {
    /// 重さだけなら数、開口があるときは表で書く
    fn read(t: &Table, id: &str) -> Option<Self> {
        let id_text = id.to_string();
        if t.optional(id)?.as_table_like().is_none() {
            let weight = t.weight(id)?;
            return Some(Self { id: id_text, weight, opening: None, average: weight });
        }
        let row = t.optional_table(id)?;
        let weight = row.weight("weight");
        // 片方だけなら、もう片方がないことを知らせる
        let has_opening = row.has("opening_ratio") || row.has("opening_weight");
        let opening =
            has_opening.then(|| (row.number("opening_ratio", 0.0..=1.0), row.weight("opening_weight")));
        row.finish();
        let weight = weight?;
        let Some((ratio, opening)) = opening else {
            return Some(Self { id: id_text, weight, opening: None, average: weight });
        };
        let opening = Opening { ratio: ratio?, weight: opening? };
        let average = KnPerM2(weight.0 * (1.0 - opening.ratio) + opening.weight.0 * opening.ratio);
        Some(Self { id: id_text, weight, opening: Some(opening), average })
    }
}

impl RectangleWeights {
    fn read(t: &Table) -> Option<Self> {
        let roof_area_ratio = t.number("roof_area_ratio", 1.0..=3.0);
        let opening_ratio = t.number("opening_ratio", 0.0..=0.9);
        let v = |k: &str| t.weight(k);
        let (roof, solar, ceiling_insulation) = (v("roof"), v("solar"), v("ceiling_insulation"));
        let (outer_wall, wall_insulation, window) = (v("outer_wall"), v("wall_insulation"), v("window"));
        let (inner_wall, floor, live) = (v("inner_wall"), v("floor"), v("live"));
        t.finish();
        Some(Self {
            roof_area_ratio: roof_area_ratio?,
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
        })
    }
}

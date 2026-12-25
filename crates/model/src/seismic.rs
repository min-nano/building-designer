//! 地震力に対する必要壁量を求める方法と、方法ごとの入力。

use crate::Loads;
use crate::doc::Table;
use serde::Serialize;

/// 必要壁量のもとになる重さの決め方
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub enum SeismicMethod {
    /// 設計者が床面積あたりに直した重さを使う
    Loads(Loads),
    /// 公開されている表計算ツールと同じ仮定・同じ丸めで求める
    Spreadsheet(Spreadsheet),
}

/// 表計算ツールで選ぶ仕様。重さは N/m²
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Finish {
    /// 入力での書き方
    pub key: &'static str,
    /// 表計算ツールでの呼び名
    pub name: &'static str,
    pub weight: f64,
}

/// 屋根。床面積あたりの重さ(勾配と軒の出の割増 1.3 を含む)
pub const ROOFS: [Finish; 3] = [
    Finish { key: "tile", name: "瓦屋根(ふき土無)", weight: 1300.0 },
    Finish { key: "slate", name: "スレート屋根", weight: 1000.0 },
    Finish { key: "metal", name: "金属板ぶき", weight: 650.0 },
];

/// 外壁。壁の面積あたりの重さ
pub const OUTER_WALLS: [Finish; 5] = [
    Finish { key: "mud", name: "土塗り壁等", weight: 1000.0 },
    Finish { key: "mortar", name: "モルタル等", weight: 890.0 },
    Finish { key: "siding", name: "サイディング", weight: 600.0 },
    Finish { key: "metal", name: "金属板張", weight: 500.0 },
    Finish { key: "clapboard", name: "下見板張", weight: 350.0 },
];

/// 太陽光発電設備等
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Solar {
    None,
    /// 表計算ツールの「あり」
    Standard,
    /// 設備の全質量 kg
    Mass(f64),
}

/// 断熱材1層。密度 kg/m³ と厚さ mm
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Insulation {
    pub density: f64,
    pub thickness: f64,
}

/// 表計算ツールの入力欄のうち、建物の形から決まらないもの
#[derive(Debug, Clone, Serialize)]
pub struct Spreadsheet {
    pub roof: Finish,
    pub outer_wall: Finish,
    pub solar: Solar,
    /// `None` は表計算ツールの初期値
    pub ceiling_insulation: Option<Insulation>,
    /// `None` は表計算ツールの初期値。付加断熱があれば2層
    pub wall_insulation: Option<Vec<Insulation>>,
}

impl SeismicMethod {
    /// 使わない方の表も、書いてあれば検査する。方法を切り替えたときに初めて誤りが出るのを防ぐ。
    pub(crate) fn read(root: &Table, read_loads: impl Fn(&Table) -> Option<Loads>) -> Option<Self> {
        const KEY: &str = "seismic_wall_quantity_method";
        let method = root.string(KEY);
        let table = |key: &str| {
            if method == Some(key) { root.table(key) } else { root.optional_table(key) }
        };
        let loads = table("loads").and_then(|t| read_loads(&t));
        let spreadsheet = table("spreadsheet").and_then(|t| Spreadsheet::read(&t));
        match method? {
            "loads" => loads.map(Self::Loads),
            "spreadsheet" => spreadsheet.map(Self::Spreadsheet),
            _ => {
                root.error(
                    KEY,
                    "\"loads\"(入力した重さ)か \"spreadsheet\"(表計算ツールと同じ計算)で書いてください",
                );
                None
            }
        }
    }
}

impl Spreadsheet {
    fn read(t: &Table) -> Option<Self> {
        let roof = finish(t, "roof", &ROOFS);
        let outer_wall = finish(t, "outer_wall", &OUTER_WALLS);
        let solar = match t.required("solar") {
            Some(item) if item.is_table_like() => t.optional_table("solar").and_then(|s| {
                let mass = s.number("mass", 0.0..=20_000.0).map(Solar::Mass);
                s.finish();
                mass
            }),
            Some(item) => match item.as_str() {
                Some("none") => Some(Solar::None),
                Some("standard") => Some(Solar::Standard),
                _ => {
                    t.error("solar", "\"none\"、\"standard\"、{ mass = 全質量 kg } のどれかで書いてください");
                    None
                }
            },
            None => None,
        };
        let ceiling = insulation(t, "ceiling_insulation", false);
        let wall = insulation(t, "wall_insulation", true);
        t.finish();
        Some(Self {
            roof: roof?,
            outer_wall: outer_wall?,
            solar: solar?,
            ceiling_insulation: ceiling?.map(|layers| layers[0]),
            wall_insulation: wall?,
        })
    }
}

fn finish(t: &Table, key: &str, list: &[Finish]) -> Option<Finish> {
    let text = t.string(key)?;
    let found = list.iter().find(|f| f.key == text).copied();
    if found.is_none() {
        let names: Vec<String> = list.iter().map(|f| format!("\"{}\"({})", f.key, f.name)).collect();
        t.error(key, format!("{} のどれかで書いてください", names.join("、")));
    }
    found
}

/// 断熱材。外側の `None` は誤り、内側の `None` は初期値
fn insulation(t: &Table, key: &str, additional: bool) -> Option<Option<Vec<Insulation>>> {
    let item = t.required(key)?;
    if item.as_str() == Some("standard") {
        return Some(None);
    }
    if !item.is_table_like() {
        t.error(key, "\"standard\" か { density = 密度 kg/m³, thickness = 厚さ mm } で書いてください");
        return None;
    }
    let layer = |t: &Table| {
        let (density, thickness) = (t.number("density", 0.0..=2_000.0), t.number("thickness", 0.0..=1_000.0));
        Some(Insulation { density: density?, thickness: thickness? })
    };
    let table = t.optional_table(key)?;
    let mut layers = vec![layer(&table)];
    if additional && let Some(more) = table.optional_table("additional") {
        layers.push(layer(&more));
        more.finish();
    }
    table.finish();
    layers.into_iter().collect::<Option<Vec<_>>>().map(Some)
}

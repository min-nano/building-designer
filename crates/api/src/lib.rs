//! 画面・コマンド・AI が共通で呼ぶ入口。結果は JSON にできる型で返す。

pub use bd_ifc::Timestamp;
pub use bd_model::edit::{add_value, remove_value, set_value};
pub use bd_model::{Building, Diagnostic, Direction, ENTRY, Files, input_hash, is_entry, load};
pub use bd_wood::{Stop, WallQuantity, ceil_text, floor_text};

use bd_model::shape::{Bar, Panel};
use serde::Serialize;
use std::collections::BTreeMap;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 入力1式を調べた結果。入力に誤りがあれば `diagnostics`、計算できなければ `stops` に理由が入る。
/// 計算を止めない注意は `warnings` に入る。
#[derive(Debug, Serialize)]
pub struct Analysis {
    pub version: &'static str,
    pub input_hash: String,
    /// 計算に使うファイル。最初のファイルから読み込みをたどった順
    pub files: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub stops: Vec<Stop>,
    pub warnings: Vec<Stop>,
    /// `[report]` が書かれた場所。画面からの編集に使う
    pub report_place: Option<bd_model::Place>,
    /// 重さの集計の仕方が書かれた場所。画面からの編集に使う
    pub aggregation_place: Option<bd_model::Place>,
    /// 柱の小径の求め方が書かれた場所。`[column_size]` がなければ None。画面からの編集に使う
    pub column_method_place: Option<bd_model::Place>,
    /// 基礎の種類と地耐力が書かれた場所。`[foundation]` がなければ None。画面からの編集に使う
    pub foundation_places: Option<[bd_model::Place; 2]>,
    /// 凍結深度が書かれた場所
    pub frost_place: Option<bd_model::Place>,
    /// 面の id と、荷重を選んだ場所。画面からの編集に使う
    pub load_places: BTreeMap<String, LoadPlaces>,
    pub building: Option<Building>,
    pub bars: Vec<Bar>,
    /// 外壁、屋根、間仕切壁の面
    pub panels: Vec<Panel>,
    pub wall_quantity: Option<WallQuantity>,
}

/// 面の荷重が書かれた場所
#[derive(Debug, Serialize)]
pub struct LoadPlaces {
    /// 固定荷重。書かれた順
    pub dead: Vec<bd_model::Place>,
    /// 積載。書かれていなければ None
    pub live: Option<bd_model::Place>,
}

pub fn analyze(files: &Files) -> Analysis {
    let mut out = Analysis {
        version: VERSION,
        input_hash: input_hash(files),
        files: bd_model::used_files(files),
        diagnostics: Vec::new(),
        stops: Vec::new(),
        warnings: Vec::new(),
        report_place: None,
        aggregation_place: None,
        column_method_place: None,
        foundation_places: None,
        frost_place: None,
        load_places: BTreeMap::new(),
        building: None,
        bars: Vec::new(),
        panels: Vec::new(),
        wall_quantity: None,
    };
    match bd_model::parse(files, bd_walls::TYPES) {
        Err(e) => out.diagnostics = e,
        Ok(b) => {
            out.report_place = b.report.place.clone();
            out.aggregation_place = Some(b.loads.aggregation_place.clone());
            out.column_method_place = b.column_sizing.as_ref().map(|c| c.method_place.clone());
            out.foundation_places = b.foundation.as_ref().map(|f| f.places.clone());
            out.frost_place = b.foundation.as_ref().and_then(|f| f.frost_place.clone());
            let places = |id: &String, of: &bd_model::SurfaceLoads| {
                let dead = of.dead.iter().map(|c| c.place.clone()).collect();
                (id.clone(), LoadPlaces { dead, live: of.live.as_ref().map(|c| c.place.clone()) })
            };
            out.load_places = (b.floors.iter().map(|f| places(&f.id, &f.loads)))
                .chain(b.lofts.iter().map(|l| places(&l.floor.id, &l.floor.loads)))
                .chain(b.surfaces.iter().map(|f| places(&f.id, &f.loads)))
                .collect();
            out.warnings = bd_wood::warnings(&b);
            match bd_wood::wall_quantity(&b) {
                Ok(w) => out.wall_quantity = Some(w),
                Err(s) => out.stops = s,
            }
            out.bars = bd_model::shape::bars(&b);
            out.panels = bd_model::shape::panels(&b);
            out.building = Some(b);
        }
    }
    out
}

/// 書き出しができない理由
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refused {
    Diagnostics(Vec<Diagnostic>),
    Stops(Vec<Stop>),
}

/// 計算できる入力だけを書き出す。判定が NG でも書き出す(作図は検討の途中でも使うため)。
pub fn ifc(files: &Files, now: Timestamp) -> Result<String, Refused> {
    let b = bd_model::parse(files, bd_walls::TYPES).map_err(Refused::Diagnostics)?;
    bd_wood::wall_quantity(&b).map_err(Refused::Stops)?;
    Ok(bd_ifc::write(&b, now))
}

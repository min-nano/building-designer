//! 建物データの型と、TOML からの読み取り・検査。
//!
//! 入力は `project.toml` から始まり、どの表も `import` で別のファイルに分けられる([`load`])。
//! 「ファイル名 → 本文」の組で受け取る。ファイルを読む処理はここに置かない
//! (ブラウザでも同じ処理を使うため)。

mod diag;
mod doc;
pub mod edit;
mod geometry;
mod line;
mod parse;
pub mod report;
pub mod seismic;
pub mod shape;
mod source;
pub mod units;
pub mod wall;

pub use diag::Diagnostic;
pub use doc::{ENTRY, load, used_files};
pub use geometry::{Point, area, contains_region, on_segment};
pub use line::LineWidth;
pub use parse::parse;
pub use source::{LATER_AMENDMENT, Source};

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;
use units::{KnPerM2, Meter, Mm, SquareMeter};
use wall::WallElement;

/// 長さの一致とみなす許容差 mm
pub const EPS_MM: f64 = 0.01;

/// この版が読める入力形式
pub const FORMAT: i64 = 1;

/// 物件1件の入力ファイル(ファイル名 → 本文)
pub type Files = BTreeMap<String, String>;

/// 項目が書かれた場所
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub file: String,
    /// 1 から数えた行番号
    pub line: usize,
    /// ファイルの中での場所(例 `["columns", "C1"]`)
    pub path: Vec<String>,
}

/// 階の中の部材の場所。`storey` は 0 = 1階
pub fn floor_item(storey: usize, table: &str, id: &str) -> String {
    format!("floors.{}.{table}.{id}", storey + 1)
}

/// 計算に使う入力ファイル全体の SHA-256。計算書に印字し、どの入力の結果かを後から確かめられるようにする。
pub fn input_hash(files: &Files) -> String {
    let mut h = Sha256::new();
    for name in used_files(files) {
        if let Some(text) = files.get(&name) {
            h.update((name.len() as u64).to_le_bytes());
            h.update(&name);
            h.update((text.len() as u64).to_le_bytes());
            h.update(text);
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Building {
    /// IFC の番号(GUID)の元になる。物件ごとに変え、途中で変えない。
    pub id: String,
    pub name: String,
    /// 標準せん断力係数 Co
    pub standard_shear_coefficient: f64,
    /// 見付面積に乗じる値 cm/m²
    pub wind_wall_quantity_per_area: f64,
    /// 建築物の高さ
    pub height: Meter,
    /// 地震力に対する必要壁量の求め方と、そのための重さ
    pub seismic: seismic::SeismicMethod,
    /// 求め方を選ぶ項目が書かれた場所
    #[serde(skip)]
    pub seismic_place: Place,
    pub grid_x: Vec<GridLine>,
    pub grid_y: Vec<GridLine>,
    pub levels: Levels,
    /// 壁の仕様。書かれた順
    pub wall_specs: Vec<WallSpec>,
    pub wall_combinations: Vec<WallCombination>,
    /// 1階、2階の順
    pub floors: [Floor; 2],
    pub roof_beams: Vec<Beam>,
    /// 計算書の用紙と縮尺
    pub report: report::ReportSetup,
    /// 部材の場所(例 "floors.1.columns.C1")→ 書かれたファイルと行
    #[serde(skip)]
    pub places: BTreeMap<String, Place>,
}

/// 床面積あたりの重さ。記号は国土交通省の補足資料に合わせる。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Loads {
    /// G1 屋根
    pub roof: KnPerM2,
    /// D1 天井(屋根)断熱材
    pub ceiling_insulation: KnPerM2,
    /// D2 太陽光発電設備等
    pub solar: KnPerM2,
    /// G2 外壁
    pub outer_wall: KnPerM2,
    /// G3 内壁
    pub inner_wall: KnPerM2,
    /// D3 外壁断熱材
    pub wall_insulation: KnPerM2,
    /// D4 高断熱窓
    pub window: KnPerM2,
    /// G4 床
    pub floor: KnPerM2,
    /// P1 積載(地震用)
    pub live: KnPerM2,
}

#[derive(Debug, Clone, Serialize)]
pub struct GridLine {
    pub label: String,
    pub position: Mm,
}

/// 設計GLからの高さ
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Levels {
    pub floor_1: Mm,
    pub floor_2: Mm,
    /// 軒高(小屋の横架材の天端)
    pub eaves: Mm,
    /// 床の仕上げ面から横架材の天端までの下がり
    pub beam_top_drop: Mm,
}

impl Levels {
    /// 横架材の天端の高さ。0 = 土台、1 = 2階の床梁、2 = 小屋梁
    pub fn beam_top(&self, level: usize) -> Mm {
        match level {
            0 => self.floor_1 - self.beam_top_drop,
            1 => self.floor_2 - self.beam_top_drop,
            _ => self.eaves,
        }
    }
    /// 横架材の天端どうしの垂直距離。0 = 1階、1 = 2階
    pub fn storey_height(&self, storey: usize) -> Mm {
        self.beam_top(storey + 1) - self.beam_top(storey)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Floor {
    /// 床の外形(閉じる点は書かない)
    pub outline: Vec<Point>,
    pub wind_area: WindArea,
    pub columns: Vec<Column>,
    pub walls: Vec<Wall>,
    /// この階の床の高さにある横架材(1階は土台)
    pub beams: Vec<Beam>,
}

/// 見付面積。この階の床から 1.35 m 以下の部分を除き、上の階を含む。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct WindArea {
    /// X方向の壁で受ける風に対するもの
    pub x: SquareMeter,
    /// Y方向の壁で受ける風に対するもの
    pub y: SquareMeter,
}

#[derive(Debug, Clone, Serialize)]
pub struct Column {
    pub id: String,
    pub at: Point,
    /// X方向、Y方向の寸法
    pub size: [Mm; 2],
    /// 通し柱(1階に書く)
    pub through: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    X,
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BraceFoot {
    From,
    To,
}

/// 入力に書いた壁の仕様1つ。面材1面、筋かい1組ごとに作り、同じ場所に重ねて配置する
#[derive(Debug, Clone)]
pub struct WallSpec {
    /// 図に書く符号を兼ねる
    pub id: String,
    /// 種類([`wall::WallType`])の名前
    pub kind: &'static str,
    pub element: Arc<dyn WallElement>,
}

impl Serialize for WallSpec {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = s.serialize_struct("WallSpec", 6)?;
        out.serialize_field("id", &self.id)?;
        out.serialize_field("type", self.kind)?;
        out.serialize_field("name", &self.element.name())?;
        out.serialize_field("multiplier", &self.element.multiplier())?;
        out.serialize_field("layer", &self.element.layer())?;
        out.serialize_field("needs_foot", &self.element.needs_foot())?;
        out.end()
    }
}

/// 告示の併用の決まりによらない仕様を含む、重ねてよい組み合わせ
#[derive(Debug, Clone, Serialize)]
pub struct WallCombination {
    pub id: String,
    /// 重ねる要素。それぞれ、並べた仕様のうちのどれか1つ
    pub specs: Vec<Vec<String>>,
    /// 倍率の和の上限
    pub max: f64,
}

/// 面材を張る側。壁に直交する軸の向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Plus,
    Minus,
}

#[derive(Debug, Clone, Serialize)]
pub struct Wall {
    pub id: String,
    /// [`WallSpec`] の id
    pub spec: String,
    pub from: Point,
    pub to: Point,
    pub direction: Direction,
    /// 面材を張る側。面材でなければ None
    pub side: Option<Side>,
    /// 下端のある側。向きのない要素なら None
    pub foot: Option<BraceFoot>,
}

impl Wall {
    pub fn length(&self) -> Mm {
        Mm((self.to.x.0 - self.from.x.0).hypot(self.to.y.0 - self.from.y.0))
    }
    /// 壁に沿う向きの両端の位置(小さい順)と、直交する向きの位置
    pub fn span(&self) -> ([f64; 2], f64) {
        let (a, b, line) = match self.direction {
            Direction::X => (self.from.x.0, self.to.x.0, self.from.y.0),
            Direction::Y => (self.from.y.0, self.to.y.0, self.from.x.0),
        };
        ([a.min(b), a.max(b)], line)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Beam {
    pub id: String,
    /// 土台、大引、胴差、床大梁、床小梁、軒桁、小屋梁
    pub kind: String,
    pub from: Point,
    pub to: Point,
    /// 幅、せい
    pub size: [Mm; 2],
}

pub const BEAM_KINDS: [&str; 7] = ["土台", "大引", "胴差", "床大梁", "床小梁", "軒桁", "小屋梁"];

impl Building {
    /// 項目が書かれた場所。分からなければ `project.toml` の先頭
    pub fn place(&self, item: &str) -> Place {
        let unknown = || Place { file: ENTRY.into(), line: 1, path: Vec::new() };
        self.places.get(item).cloned().unwrap_or_else(unknown)
    }
    pub fn wall_spec(&self, id: &str) -> Option<&WallSpec> {
        self.wall_specs.iter().find(|s| s.id == id)
    }
    /// その階に立つ柱(2階は1階からの通し柱を含む)
    pub fn columns_on(&self, storey: usize) -> impl Iterator<Item = &Column> {
        let through = self.floors[0].columns.iter().filter(move |c| storey == 1 && c.through);
        self.floors[storey].columns.iter().chain(through)
    }
    /// 横架材。0 = 土台、1 = 2階の床梁、2 = 小屋梁
    pub fn beams_at(&self, level: usize) -> &[Beam] {
        match level {
            0 | 1 => &self.floors[level].beams,
            _ => &self.roof_beams,
        }
    }
}

//! 建物データの型と、TOML からの読み取り・検査。
//!
//! 入力は `project.toml` から始まり、どの表も `import` で別のファイルに分けられる([`load`])。
//! 「ファイル名 → 本文」の組で受け取る。ファイルを読む処理はここに置かない
//! (ブラウザでも同じ処理を使うため)。

mod diag;
mod doc;
pub mod edit;
mod geometry;
mod parse;
pub mod shape;
pub mod units;

pub use diag::Diagnostic;
pub use doc::{ENTRY, load, used_files};
pub use geometry::{Point, area, contains_region, on_segment};
pub use parse::parse;

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use units::{KnPerM2, Meter, Mm, SquareMeter};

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
    pub co: f64,
    /// 見付面積に乗じる値 cm/m²
    pub wind_factor: f64,
    /// 建築物の高さ
    pub height: Meter,
    pub loads: Loads,
    pub grid_x: Vec<GridLine>,
    pub grid_y: Vec<GridLine>,
    pub levels: Levels,
    /// 壁の仕様。書かれた順
    pub wall_specs: Vec<WallSpec>,
    pub wall_combinations: Vec<WallCombination>,
    pub wall_symbols: Vec<WallSymbol>,
    /// 1階、2階の順
    pub floors: [Floor; 2],
    pub roof_beams: Vec<Beam>,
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
    /// たすき掛け
    Both,
}

/// 壁を作る要素1つの仕様。両面の面材や筋かいは別の仕様にし、同じ場所に重ねて配置する。
/// 特定の製品や材料の値は、プログラムではなく入力が持つ
#[derive(Debug, Clone, Serialize)]
pub struct WallSpec {
    /// 図に書く記号を兼ねる
    pub id: String,
    pub name: String,
    pub multiplier: f64,
    /// 大臣認定の番号。なければ告示の仕様として扱う
    pub approval: Option<String>,
    /// [`WallSymbol`] の id。なければ太い線で描く
    pub symbol: Option<String>,
    #[serde(flatten)]
    pub element: Element,
}

/// 計算書の平面図に描く壁の形。点は [壁に沿う位置, 壁からの距離] で書く。
/// 沿う位置は、壁の片方の端を 0、もう片方を 1 とする割合。距離は紙の上の mm。
/// 筋かいでは下端のある側が 0、面材では張る側が正になる。
#[derive(Debug, Clone, Default, Serialize)]
pub struct WallSymbol {
    pub id: String,
    /// 折れ線
    pub lines: Vec<Vec<[f64; 2]>>,
    /// 閉じた形の輪郭
    pub polygons: Vec<Vec<[f64; 2]>>,
    /// 塗りつぶす形
    pub filled: Vec<Vec<[f64; 2]>>,
    /// 円。沿う位置、距離、半径 mm
    pub circles: Vec<[f64; 3]>,
}

impl WallSymbol {
    /// 壁からの距離の範囲(0 を含む)
    pub fn extent(&self) -> [f64; 2] {
        let points =
            self.lines.iter().chain(&self.polygons).chain(&self.filled).flatten().map(|p| [p[1], p[1]]);
        let circles = self.circles.iter().map(|c| [c[1] - c[2], c[1] + c[2]]);
        points.chain(circles).fold([0.0, 0.0], |a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }
}

/// 要素の種類と、形を描くための寸法
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Element {
    /// 片面に張る面材
    Panel { thickness: Mm },
    /// 筋かい1組。`size` は厚さ、幅
    Brace { size: [Mm; 2] },
    /// 軸組の中に納まるもの(制振ダンパーなど)
    Other,
}

impl WallSpec {
    /// 告示の併用と低減の決まりを当てはめられる面材か筋かいか
    pub fn is_standard(&self) -> bool {
        self.approval.is_none() && !matches!(self.element, Element::Other)
    }
}

/// 認定の仕様や面材・筋かい以外を含む、重ねてよい組み合わせ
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
    /// 筋かいの下端がある側。筋かいでなければ None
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
    /// 仕様に付けた図の形
    pub fn symbol_of(&self, spec: &WallSpec) -> Option<&WallSymbol> {
        let id = spec.symbol.as_ref()?;
        self.wall_symbols.iter().find(|s| s.id == *id)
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

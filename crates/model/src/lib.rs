//! 建物データの型と、TOML からの読み取り・検査。
//!
//! 入力は `format` を書いたファイル(名前は自由)から始まり、どの表も `import` で別のファイルに分けられる([`load`])。
//! 「ファイル名 → 本文」の組で受け取る。ファイルを読む処理はここに置かない
//! (ブラウザでも同じ処理を使うため)。

mod bearing;
pub mod column;
mod diag;
mod doc;
pub mod edit;
pub mod envelope;
pub mod finish;
mod formula;
mod foundation;
mod geometry;
mod line;
mod parse;
mod position;
pub mod report;
pub mod roof;
mod section;
pub mod seismic;
pub mod shape;
mod slabs;
mod source;
mod storey;
pub mod trim;
pub mod units;
pub mod wall;

pub use bearing::{Bearing, STRAIGHT};
pub use diag::Diagnostic;
pub use doc::{ENTRY, Files, is_entry, load, used_files};
pub use foundation::{Foundation, FoundationKind};
pub use geometry::{Area, Half, Point, Rectangle, Region, Trapezoid, area, on_segment};
pub use line::LineWidth;
pub use parse::parse;
pub use section::{Section, SectionShape};
pub use source::{LATER_AMENDMENT, Source};
pub use storey::{STOREY_HEIGHTS, is_within};

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;
use units::{Meter, Mm, SquareMeter};
use wall::WallElement;

/// 計算機の端数とみなす差 mm。`values` は、比べる長さの元になった座標と高さ。寸法の許容差は設けず、小数の寸法も書いたとおりに扱う。
/// 計算機イプシロンは値の大きさに対する比なので、いちばん大きい値を掛け、足し算と割り算の数回分として 16 倍する
pub fn round_off(values: impl IntoIterator<Item = f64>) -> f64 {
    16.0 * f64::EPSILON * values.into_iter().fold(0.0, |most, v| v.abs().max(most))
}

/// この版が読める入力形式
pub const FORMAT: i64 = 1;

/// 項目が書かれた場所
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Place {
    pub file: String,
    /// 1 から数えた行番号
    pub line: usize,
    /// ファイルの中での場所(例 `["members", "C1"]`)
    pub path: Vec<String>,
}

/// 計算に使う入力ファイル全体の SHA-256。計算書に印字し、どの入力の結果かを後から確かめられるようにする。
/// 最初に読むファイルの名前は結果に影響しないので、名前を変えても値が変わらないように、いつも [`ENTRY`] として数える。
pub fn input_hash(files: &Files) -> String {
    let mut h = Sha256::new();
    for name in used_files(files) {
        let text = &files[&name];
        let name = if name == files.entry { ENTRY } else { &name };
        h.update((name.len() as u64).to_le_bytes());
        h.update(name);
        h.update((text.len() as u64).to_le_bytes());
        h.update(text);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Building {
    /// 最初に読むファイル
    #[serde(skip)]
    pub entry: String,
    /// IFC の番号(GUID)の元になる。物件ごとに変え、途中で変えない。
    pub id: String,
    pub name: String,
    /// 標準せん断力係数 Co
    pub standard_shear_coefficient: f64,
    /// 見付面積に乗じる値 cm/m²
    pub wind_wall_quantity_per_area: f64,
    /// 建築物の高さ。入力した値か、面の形から求めた値
    pub height: Meter,
    /// 面の形から求めた、最高の高さ、軒の出、勾配
    pub roof_shape: roof::RoofShape,
    /// 計算に使う値を、入力でなく、面の形から求めたか
    pub auto: roof::Auto,
    /// 面の形から求めるはずの値が決まらない項目(例 "loads.rectangle.eaves")と、その理由。あれば、壁量は計算できない
    #[serde(skip)]
    pub undecided: Vec<(String, String)>,
    pub loads: seismic::Loads,
    pub grid_x: Vec<GridLine>,
    pub grid_y: Vec<GridLine>,
    /// 名前の付いた高さ。書かれた順
    pub levels: Vec<Level>,
    /// 層。書かれた順
    pub layers: Vec<FloorLayer>,
    /// 階。低い順。棟に分かれていれば、棟ごとにある
    pub storeys: Vec<Storey>,
    pub floors: Vec<Floor>,
    /// 吹抜け。書かれた順。重さのない範囲なので、`floors` とは分けて持つ
    pub voids: Vec<Floor>,
    /// 物置などに使う小屋裏の床。書かれた順。層も階もつくらないので、`floors` とは分けて持つ
    pub lofts: Vec<Loft>,
    /// 外壁、屋根、内壁、間仕切壁の面。書かれた順
    pub surfaces: Vec<envelope::Face>,
    /// 外皮から決めた屋内と屋外。外皮が書かれていなければ None
    pub enclosure: Option<envelope::Enclosure>,
    /// 壁の仕様。書かれた順
    pub wall_specs: Vec<WallSpec>,
    pub wall_combinations: Vec<WallCombination>,
    /// 木材。書かれた順
    pub materials: Vec<column::Material>,
    /// 柱の小径の求め方。書かれていなければ、柱の小径は計算しない
    pub column_sizing: Option<column::ColumnSizing>,
    /// 線材の断面。書かれた順
    pub sections: Vec<Section>,
    /// 柱、斜材、横架材。書かれた順
    pub members: Vec<Member>,
    pub walls: Vec<Wall>,
    /// 基礎。書かれていなければ、基礎の仕様は確かめない
    pub foundation: Option<Foundation>,
    /// 計算書の用紙と縮尺
    pub report: report::ReportSetup,
    /// 項目の場所(例 "members.C1")→ 書かれたファイルと行
    #[serde(skip)]
    pub places: BTreeMap<String, Place>,
    /// 同じ長さ、同じ位置とみなす差 mm。入力に出てくるいちばん大きい座標から [`round_off`] で決める
    #[serde(skip)]
    pub eps: f64,
    /// 線材の、勝ち負けで切ったあとの形。`members` と同じ順
    #[serde(skip)]
    pub trimmed: Vec<trim::Trimmed>,
    /// 線材の勝ち負けについての注意
    #[serde(skip)]
    pub trim_notes: Vec<trim::Note>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GridLine {
    pub label: String,
    pub position: Mm,
}

/// 名前の付いた高さ。階とは別に、いくつでも決められる
#[derive(Debug, Clone, Serialize)]
pub struct Level {
    /// 例 "1FL"、"2F梁"
    pub name: String,
    /// 設計GLからの高さ
    pub z: Mm,
    /// 属する階の番号。いちばん上の階より上は、階の数([`Building::storey_levels`] の番号)
    pub storey: usize,
}

/// 層。一体の床か小屋の、横架材の天端のレベルの集まり。棟に分かれた床は別の層にする。
/// 段差のある所では、高さの違うレベルが1つの層に入る
#[derive(Debug, Clone, Serialize)]
pub struct FloorLayer {
    /// 例 "2F床"
    pub name: String,
    /// 横架材の天端の代表の高さ。階高を決める。レベルからずらして書け、実際の横架材の高さでなくてもよい
    pub beam_level: Height,
    /// 実際の横架材の天端のレベル([`Building::levels`] の番号)。先頭は `beam_level` の基準のレベル
    pub levels: Vec<usize>,
    /// 床の代表の高さ。IFC の階の高さになる。階の床にならない層(小屋)では、なくてもよい
    pub floor_level: Option<Height>,
}

/// 階。下の層と上の層の間
#[derive(Debug, Clone, Serialize)]
pub struct Storey {
    /// 例 "1F"
    pub name: String,
    /// 下の層([`Building::layers`] の番号)
    pub lower_layer: usize,
    /// 上の層
    pub upper_layer: usize,
    /// 入力した見付面積。None なら、面の形から求める
    pub wind_area: Option<WindArea>,
}

/// 層の面の役割
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorRole {
    /// 屋内の床か小屋梁面。どちらかは、書かずに外皮と層から決める
    Floor,
    /// 屋外の床。屋上、張り出すバルコニーと、1階のポーチやデッキなど。下が屋内の所は、外皮として屋内を囲む
    Outdoor,
    /// 階の床がなく、下の階とつながる所。掛ける床面積に足す範囲を示すだけで、形も重さも持たない
    Void,
    /// 物置などに使う小屋裏、天井裏、ロフトの床。層にも階の床面積にも影響せず、告示の小屋裏面積と重さだけに使う
    Loft,
}

impl FloorRole {
    pub const ALL: [Self; 4] = [Self::Floor, Self::Outdoor, Self::Void, Self::Loft];
    /// 入力に書く名前
    pub fn label(self) -> &'static str {
        match self {
            Self::Floor => "床",
            Self::Outdoor => "屋外床",
            Self::Void => "吹抜け",
            Self::Loft => "小屋裏",
        }
    }
}

impl Serialize for FloorRole {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

/// 床、小屋梁面、屋外床、吹抜けの面1枚
#[derive(Debug, Clone, Serialize)]
pub struct Floor {
    pub id: String,
    pub role: FloorRole,
    /// 下にある横架材の天端
    pub height: Height,
    /// 床の外形(閉じる点は書かない)
    pub outline: Vec<Point>,
    /// 屋外床の、横架材の天端から仕上げ面までの距離。ほかでは None
    pub thickness: Option<Mm>,
    pub loads: SurfaceLoads,
}

/// 面に載せる荷重。どちらも面積(傾いた面では勾配なり)に掛ける
#[derive(Debug, Clone, Serialize)]
pub struct SurfaceLoads {
    /// [`seismic::DeadLoad`] の id。足し合わせる。実荷重を拾うときは必須で、空なら書かれていない
    pub dead: Vec<Choice>,
    /// [`seismic::LiveLoad`] の id
    pub live: Option<Choice>,
}

/// ほかの表の行を選ぶ id
#[derive(Debug, Clone, Serialize)]
#[serde(transparent)]
pub struct Choice {
    pub id: String,
    /// 選んだ項目が書かれた場所。面のほかの項目と違うファイルのこともある
    #[serde(skip)]
    pub place: Place,
}

/// 物置などに使う小屋裏、天井裏、ロフトの床1枚
#[derive(Debug, Clone, Serialize)]
pub struct Loft {
    #[serde(flatten)]
    pub floor: Floor,
    /// 内法高さの平均
    pub average_ceiling_height: Mm,
}

impl Floor {
    pub fn region(&self) -> Region<'_> {
        Region::from_iter([self.outline.as_slice()])
    }
}

/// 部材の端の高さ
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Height {
    /// 基準にしたレベルの、[`Building::levels`] の中での番号
    pub level: usize,
    /// 設計GLからの高さ。基準からのずれを足した値
    pub z: Mm,
}

impl Height {
    pub fn same(self, z: Mm, eps: f64) -> bool {
        (self.z.0 - z.0).abs() <= eps
    }
    /// 基準のレベルも高さも同じか
    fn is(self, other: Height, eps: f64) -> bool {
        self.level == other.level && self.same(other.z, eps)
    }
}

impl End {
    fn coordinates(&self) -> [f64; 3] {
        [self.at.x.0, self.at.y.0, self.height.z.0]
    }
}

/// 上下の範囲が、端で触れるだけでなく重なっているか
fn overlaps(a: [Mm; 2], b: [Mm; 2], eps: f64) -> bool {
    a[1].0.min(b[1].0) - a[0].0.max(b[0].0) > eps
}

/// 見付面積。この階の床から 1.35 m 以下の部分を除き、上の階を含む。
#[derive(Debug, Clone, Copy, Serialize)]
pub struct WindArea {
    /// X方向の壁で受ける風に対するもの
    pub x: SquareMeter,
    /// Y方向の壁で受ける風に対するもの
    pub y: SquareMeter,
}

/// 線材。柱、斜材、横架材を同じ形で表し、位置と断面のほかの扱いは役割([`MemberRole`])で決める
#[derive(Debug, Clone, Serialize)]
pub struct Member {
    pub id: String,
    pub role: MemberRole,
    pub from: End,
    pub to: End,
    /// from と to を結ぶ線が断面のどこを通るか。鉛直な部材では、いつも断面の中心
    pub alignment: Alignment,
    /// [`Building::sections`] から選んだもの
    pub section: Section,
    /// [`column::Material`] の id。書かれていなければ None
    pub material: Option<Choice>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct End {
    pub at: Point,
    pub height: Height,
}

/// 線材の役割。仕様規定で柱とみなすかどうかなど、形からは決められない設計者の判断を表す
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRole {
    Column,
    /// 柱にも横架材にも数えない斜めの部材
    Diagonal,
    /// 横架材。種類の名前を持つ
    Beam(&'static str),
}

impl MemberRole {
    pub const ALL: [Self; 9] = [
        Self::Column,
        Self::Diagonal,
        Self::Beam("土台"),
        Self::Beam("大引"),
        Self::Beam("胴差"),
        Self::Beam("床大梁"),
        Self::Beam("床小梁"),
        Self::Beam("軒桁"),
        Self::Beam("小屋梁"),
    ];
    /// 入力に書く名前
    pub fn label(self) -> &'static str {
        match self {
            Self::Column => "柱",
            Self::Diagonal => "斜材",
            Self::Beam(name) => name,
        }
    }
}

impl Serialize for MemberRole {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    Center,
    /// 上面の幅の中央(水平な部材では天端)
    Top,
}

impl Member {
    /// 断面を囲む長方形の寸法([`SectionShape::bounds`])。断面積などを、ここから求めない
    pub fn size(&self) -> [Mm; 2] {
        self.section.shape.bounds()
    }
    pub fn is_vertical(&self) -> bool {
        self.from.at == self.to.at
    }
    pub fn is_horizontal(&self) -> bool {
        self.from.height.z == self.to.height.z
    }
    /// 低い方の端と高い方の端。水平なら from、to の順
    pub fn low_high(&self) -> [End; 2] {
        let turned = self.to.height.z.0 < self.from.height.z.0;
        if turned { [self.to, self.from] } else { [self.from, self.to] }
    }
    /// 両端の高さ。低い順
    pub fn range(&self) -> [Mm; 2] {
        self.low_high().map(|e| e.height.z)
    }
    /// 高さ `z` での位置。端より外なら端の位置
    fn at_height(&self, z: Mm) -> Point {
        let [low, high] = self.low_high();
        let rise = high.height.z.0 - low.height.z.0;
        let t = if rise == 0.0 { 0.0 } else { ((z.0 - low.height.z.0) / rise).clamp(0.0, 1.0) };
        let between = |a: Mm, b: Mm| a.0 + (b.0 - a.0) * t;
        Point::new(between(low.at.x, high.at.x), between(low.at.y, high.at.y))
    }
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

/// 面材を張る側。壁に直交する軸の向き([`Bearing::normal`])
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
    pub bottom: Height,
    pub top: Height,
    #[serde(rename = "direction")]
    pub bearing: Bearing,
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
        let [[a, line], [b, _]] = [self.from, self.to].map(|p| self.bearing.split(p));
        ([a.min(b), a.max(b)], line)
    }
    /// もう1枚の壁の両端が、この壁を通る線の上にあるか
    pub fn is_in_line(&self, other: &Wall, eps: f64) -> bool {
        let length = self.length().0;
        let line = self.span().1;
        self.bearing.is_parallel(other.bearing)
            && [other.from, other.to].iter().all(|p| {
                // 斜めの壁の向きは端の座標から求めるので、離れた所ほど端数が大きくなる
                let reach = (p.x.0 - self.from.x.0).hypot(p.y.0 - self.from.y.0);
                let grown = if self.bearing.axis().is_some() { 1.0 } else { 1.0 + reach / length };
                (self.bearing.split(*p)[1] - line).abs() <= eps * grown
            })
    }
    /// 同じ線の上で、長さも高さも重なるか
    pub fn overlaps(&self, other: &Wall, eps: f64) -> bool {
        let ([a0, a1], [b0, b1]) = (self.span().0, other.span().0);
        self.is_in_line(other, eps)
            && a1.min(b1) - a0.max(b0) > eps
            && overlaps([self.bottom.z, self.top.z], [other.bottom.z, other.top.z], eps)
    }
}

impl Building {
    /// 入力に出てくる座標と高さのうち、絶対値がいちばん大きいもの mm
    pub fn farthest(&self) -> f64 {
        self.coordinates().fold(0.0, |most, v| v.abs().max(most))
    }
    /// 入力に出てくる座標と高さのすべて
    fn coordinates(&self) -> impl Iterator<Item = f64> {
        let lines = self.grid_x.iter().chain(&self.grid_y).map(|l| l.position.0);
        let levels = self.levels.iter().map(|l| l.z.0);
        let floors = self.floors.iter().chain(&self.voids).chain(self.lofts.iter().map(|l| &l.floor));
        let floors = floors.flat_map(|f| f.outline.iter().map(|at| End { at: *at, height: f.height }));
        let faces = self.surfaces.iter().flat_map(|f| f.outline.iter().copied());
        let members = self.members.iter().flat_map(|m| [m.from, m.to]);
        let walls = self
            .walls
            .iter()
            .flat_map(|w| [End { at: w.from, height: w.bottom }, End { at: w.to, height: w.top }]);
        let ends = floors.chain(faces).chain(members).chain(walls);
        lines.chain(levels).chain(ends.flat_map(|e| e.coordinates()))
    }
    /// 項目が書かれた場所。表の名前なら、その最初の行。分からなければ最初に読むファイルの先頭
    pub fn place(&self, item: &str) -> Place {
        let unknown = || Place { file: self.entry.clone(), line: 1, path: Vec::new() };
        let first_row = || {
            let rows =
                self.places.iter().filter(|(k, _)| k.strip_prefix(item).is_some_and(|k| k.starts_with('.')));
            rows.map(|(_, place)| place).min_by_key(|p| (&p.file, p.line))
        };
        self.places.get(item).or_else(first_row).cloned().unwrap_or_else(unknown)
    }
    pub fn wall_spec(&self, id: &str) -> Option<&WallSpec> {
        self.wall_specs.iter().find(|s| s.id == id)
    }
    /// 層を代表する高さ(重複なし)。階の床の代表の高さに、上に階のない層の高さが続く。
    /// 名前は基準のレベルの名前。IFC の番号のもとになるので、代表の高さをずらしても変えない。
    /// 同じレベルを基準にした違う高さがあるときと、離れたレベルを基準にしたときだけ、「2FL-150」のようにずれを付ける
    pub fn storey_levels(&self) -> Vec<Level> {
        let heights = storey::reference_heights(&self.layers, &self.storeys);
        let level = |(storey, height): (usize, &Height)| {
            let base = &self.levels[height.level];
            let shared = heights.iter().filter(|h| h.level == height.level).count() > 1;
            let mut name = base.name.clone();
            let offset = ((height.z.0 - base.z.0) * 100.0).round() / 100.0;
            if (shared || offset.abs() > storey::MAX_FLOOR_DEPTH) && !height.same(base.z, self.eps) {
                name = format!("{name}{offset:+}");
                while self.levels.iter().any(|l| l.name == name) {
                    name.push('\'');
                }
            }
            Level { name, z: height.z, storey }
        };
        heights.iter().enumerate().map(level).collect()
    }
    /// 階高が、実際の横架材の天端の間の距離と違うことがあるか。段差があるか、代表の高さをずらしている
    pub fn has_representative_heights(&self) -> bool {
        let shifted = |l: &FloorLayer| !l.beam_level.same(self.levels[l.beam_level.level].z, self.eps);
        self.layers.iter().enumerate().any(|(i, l)| self.is_stepped(i) || shifted(l))
    }
    /// 高さの基準にしたレベルが属する階([`Building::storey_levels`] の番号)
    pub fn storey_of(&self, height: Height) -> usize {
        self.levels[height.level].storey
    }
    /// 層にある床
    pub fn layer_floors(&self, layer: usize) -> impl Iterator<Item = &Floor> {
        self.floors.iter().filter(move |f| self.layer_of(f.height) == Some(layer))
    }
    /// 層の床を合わせた範囲
    pub fn layer_region(&self, layer: usize) -> Region<'_> {
        self.layer_floors(layer).map(|f| f.outline.as_slice()).collect()
    }
    /// 階の下の層にある床
    pub fn storey_floors(&self, storey: usize) -> impl Iterator<Item = &Floor> {
        self.layer_floors(self.storeys[storey].lower_layer)
    }
    /// 層より上の層の面(床か小屋梁面)を、すべて投影した範囲。屋内かどうかは、外皮から [`Building::covered`] で決める
    pub(crate) fn under(&self, layer: usize) -> Region<'_> {
        let above = (0..self.layers.len()).filter(|&l| l != layer && self.leads(layer, l));
        above.flat_map(|l| self.layer_floors(l)).map(|f| f.outline.as_slice()).collect()
    }
    /// 階の吹抜けの範囲
    pub fn void_region(&self, storey: usize) -> Region<'_> {
        let layer = self.storeys[storey].lower_layer;
        let here = self.voids.iter().filter(|v| self.layer_of(v.height) == Some(layer));
        here.map(|v| v.outline.as_slice()).collect()
    }
    /// 層を下の層とする階の、層の高さでの屋内の範囲。床と、`吹抜け` と書いた所。どちらも書いていない所は、下の階だけの部分とみなして除く。外皮がなければ空
    pub fn covered(&self, layer: usize) -> Region<'_> {
        let found = self.enclosure.iter().flat_map(|e| &e.storeys).zip(&self.storeys);
        let here = found.filter(|(_, s)| s.lower_layer == layer).flat_map(|(found, _)| &found.indoor);
        here.map(Vec::as_slice).collect()
    }
    /// 階の屋内の範囲
    pub fn indoor(&self, storey: usize) -> Region<'_> {
        self.covered(self.storeys[storey].lower_layer)
    }
    /// 階の部屋の広がり。屋内の範囲に、床も吹抜けも書かれていない所を加えたもの。上の屋根がかかる範囲を見るときに使う
    pub fn rooms(&self, storey: usize) -> Region<'_> {
        let blanks = self.enclosure.iter().flat_map(|e| &e.storeys[storey].blanks);
        self.indoor(storey).joined(blanks.flat_map(|x| &x.outline).map(Vec::as_slice).collect())
    }
    /// 階の屋内と、床面積に入れる屋外床と、屋外の吹抜けの範囲
    pub fn with_outdoor(&self, storey: usize) -> Region<'_> {
        let outdoor = self.counted_outdoor(storey).map(|f| f.outline.as_slice()).collect();
        self.indoor(storey).joined(outdoor).joined(self.void_region(storey))
    }
    /// 階の床面積に入れる屋外床。ポーチやインナーバルコニーなど。外皮がなければない
    pub fn counted_outdoor(&self, storey: usize) -> impl Iterator<Item = &Floor> {
        let found = self.enclosure.iter().flat_map(move |e| &e.storeys[storey].outdoor_floors);
        found.map(|&i| &self.floors[i])
    }
    /// 1枚の面のうち、床になる部分。床面積に入れる屋外床は全体。階の部屋の外は小屋梁面(下屋か小屋)などで、床ではない。
    /// 外皮がなければ決められないので、面の全体
    pub fn floor_parts(&self, floor: &Floor) -> Vec<Vec<Point>> {
        let Some(layer) = self.layer_of(floor.height) else { return Vec::new() };
        let above = self.covered(layer);
        let is_counted = (0..self.storeys.len()).any(|s| self.counted_outdoor(s).any(|f| f.id == floor.id));
        if self.enclosure.is_none() || is_counted {
            return vec![floor.outline.clone()];
        }
        // 切り取らない面は、入力の角の順のままにする
        if above.contains(&floor.region()) {
            return vec![floor.outline.clone()];
        }
        Area::of([&floor.region(), &above], |[here, above]| here && above).outlines()
    }
    /// 上下の範囲の中に少しでもある、鉛直な柱。耐力壁の端や途中の柱になれるもの
    pub fn columns_between(&self, range: [Mm; 2]) -> impl Iterator<Item = &Member> {
        self.members.iter().filter(move |m| {
            m.role == MemberRole::Column && m.is_vertical() && overlaps(m.range(), range, self.eps)
        })
    }
    /// 階に少しでもかかる部材か。端が層にあれば層で、階の途中にあれば、その位置の床と天井の高さで決める
    fn passes(&self, m: &Member, storey: usize) -> bool {
        let [low, high] = m.low_high();
        let [lower, upper] = self.storeys[storey].layers();
        let from = self.layer_of(low.height).map_or_else(
            || self.layer_near(upper, low)[1].0 > low.height.z.0 + self.eps,
            |layer| self.leads(layer, lower),
        );
        let to = self.layer_of(high.height).map_or_else(
            || self.layer_near(lower, high)[0].0 < high.height.z.0 - self.eps,
            |layer| self.leads(upper, layer),
        );
        from && to
    }
    /// 階にかかる、鉛直な柱。通し柱は、かかるすべての階に入る
    pub fn storey_columns(&self, storey: usize) -> impl Iterator<Item = &Member> {
        let columns = self.members.iter().filter(|m| m.role == MemberRole::Column && m.is_vertical());
        columns.filter(move |m| self.passes(m, storey))
    }
    /// 平面図に描く柱の位置と、図の X方向を幅、Y方向をせいとした断面。傾いた柱は、その階でいちばん低い所で表す
    pub fn columns_on_plan(&self, storey: usize) -> impl Iterator<Item = (Point, SectionShape)> {
        let layers = self.storeys[storey].layers();
        let stepped = layers.iter().any(|&l| self.is_stepped(l));
        let lowest = move |m: &Member| {
            if let Some(here) = self.holds_step(m, storey) {
                return here.then(|| m.low_high()[0].height.z);
            }
            if stepped && !m.is_vertical() {
                return self.lowest_inside(m, storey);
            }
            self.passes(m, storey).then(|| self.layer_range(layers[0])[0])
        };
        let columns = self.members.iter().filter(|m| m.role == MemberRole::Column);
        columns.filter_map(move |m| Some((m, lowest(m)?))).map(|(m, bottom)| {
            let (a, b) = (m.from.at, m.to.at);
            // 傾いた柱の幅は、傾く向きに直交する
            let turned = (b.x.0 - a.x.0).abs() > (b.y.0 - a.y.0).abs();
            let shape = m.section.shape;
            (m.at_height(bottom), if turned { shape.turned() } else { shape })
        })
    }
    /// 下端がその階の下の層、上端が上の層にあり、上下の横架材に囲まれているか、その場所の床から外れていない壁。1つの階の耐力壁として数えられるもの
    pub fn storey_walls(&self, storey: usize) -> impl Iterator<Item = &Wall> {
        let layers = move |w: &Wall| [w.bottom, w.top].map(|h| self.layer_of(h));
        self.walls.iter().filter(move |w| {
            layers(w) == self.storeys[storey].layers().map(Some) && self.fits(w, storey) != Some(false)
        })
    }
}

//! 壁の種類(プラグイン)と本体の取り決め。
//!
//! 本体は `type` の名前で [`WallType`] を探し、[`WallElement`] の答えだけを使う。
//! 特定の材料や製品の扱いは、すべてプラグインの側に書く。

use crate::doc::Table;
use crate::{BraceFoot, LineWidth, Mm, Source};
use std::fmt::Debug;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// 壁の種類1つ。入力の `type = "…"` に対応する
#[derive(Debug, Clone, Copy)]
pub struct WallType {
    /// `type` に書く名前
    pub key: &'static str,
    /// 仕様に書かれた項目を読む。読まなかった項目は、本体が「知らない項目」として知らせる。
    /// 誤りは [`SpecInput`] が記録するので、値がそろわなければ None を返すだけでよい
    pub read: fn(&SpecInput) -> Option<Arc<dyn WallElement>>,
}

/// 仕様1つ分の入力。`id` と `type` は本体が読む
pub struct SpecInput<'t, 'a>(pub(crate) &'t Table<'a>);

impl SpecInput<'_, '_> {
    /// `key` の行を示して誤りを記録する。このあと None を返す
    pub fn error(&self, key: &str, message: &str) {
        self.0.error(key, message);
    }
    /// 必ず書く文字列
    pub fn string(&self, key: &str) -> Option<String> {
        self.0.string(key).map(str::to_string)
    }
    /// 必ず書く数値
    pub fn number(&self, key: &str, range: RangeInclusive<f64>) -> Option<f64> {
        self.0.number(key, range)
    }
    /// 必ず書く寸法 `[a, b]` mm
    pub fn size(&self, key: &str, range: RangeInclusive<f64>) -> Option<[f64; 2]> {
        self.0.size(key, range).map(|s| s.map(|Mm(v)| v))
    }
}

/// 壁の要素1つの仕様。面材1面、筋かい1組のように、重ねて配置する単位で作る。
///
/// 返す図形は出力の形式によらない。画面・計算書・IFC への変換は本体が行う。
pub trait WallElement: Debug + Send + Sync {
    /// 計算書に書く名前
    fn name(&self) -> String;

    /// 仕様の表を条件ごとの行に分けるときに、条件の左に書く短い名前。全部の名前は表の下に書く
    fn title(&self) -> String {
        self.name()
    }

    /// 倍率。配置による低減の前の値。入力には書かせず、寸法や留め方から種類が決める。
    /// 柱の間隔などで変わるなら None とし、[`WallElement::placed`] で返す
    fn multiplier(&self) -> Option<f64>;

    /// 配置した壁の倍率。配置による低減の前の値。柱の間隔や太さが種類の条件に合わなければ、その理由。
    /// 条件や、配置で変わる倍率のある種類だけが書く
    fn placed(&self, _at: &Placement) -> Result<Placed, String> {
        let value = self.multiplier().ok_or("倍率が決まりません")?;
        Ok(Placed { value, formula: None })
    }

    /// 倍率の根拠
    fn source(&self) -> Source;

    /// 配置による倍率の低減。黙って小さくせず、理由と根拠を付ける
    fn reduction(&self, _at: &Placement) -> Option<Reduction> {
        None
    }

    /// 壁の中で占める場所。同じ場所の重なりを本体が誤りにする
    fn layer(&self) -> Layer;

    /// 配置に `foot`(下端のある側)を書く必要があるか
    fn needs_foot(&self) -> bool {
        false
    }

    /// 筋かいの種類。柱の引抜き力は、筋かいの傾く向きで変わるので、N値計算の補正に使う。筋かいでなければ None
    fn brace(&self) -> Option<Brace> {
        None
    }

    /// 告示の併用の表(昭56建告1100号 別表第十一〜第十三)での区分。告示の壁や筋かいでなければ None で、
    /// 重ねるには入力の `wall_combinations` がいる
    fn clause(&self) -> Option<Clause> {
        None
    }

    /// 取り付く柱の、壁の向きの小径の検討を省いてよい壁か(平12建告1349号 第一のただし書き)
    fn restrains_columns(&self) -> bool {
        false
    }

    /// 計算書の平面図に描く形。寸法は `paper` で紙の上の長さに直す。何も決めなければ壁の芯の中線
    fn symbol(&self, _at: &Placement, _paper: &Paper) -> Vec<Shape> {
        vec![Shape::Line(LineWidth::Medium, vec![[0.0, 0.0], [1.0, 0.0]])]
    }

    /// 3D と IFC に描く立体。描かないものは空
    fn solids(&self, _at: &Placement) -> Vec<Solid> {
        Vec::new()
    }
}

/// 配置した壁の倍率
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub value: f64,
    /// 配置から求めたときの式。種類だけで決まるなら None
    pub formula: Option<Formula>,
}

/// 倍率を配置から求めた式。計算書に書く
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Formula {
    /// 告示の表の、どの条件に当たるか。仕様の表を条件ごとの行に分ける
    pub condition: Condition,
    /// 仕様の倍率の欄に書く、言葉の式(例 "0.3÷柱間長さ")
    pub general: String,
    /// 配置した壁の数値を入れた式(例 "0.3/1.82")
    pub substitution: String,
}

/// 倍率を決める、柱の太さや間隔の条件
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct Condition {
    /// 告示の表での並び順
    pub order: u8,
    pub text: &'static str,
}

/// 告示の併用の表での、壁と筋かいの区分。表に並ぶ条項が同じものをまとめる
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clause {
    /// 第一第二号、第三号。軸組の片面に、直接か胴縁を介して張る面材
    Sheathing,
    /// 第一第四号〜第六号。受材か貫に張る面材
    BattenedSheathing,
    /// 別表第一(一)項の木ずりの片面。両面にあれば(二)項になる
    WoodLath,
    /// 別表第一(一)項の土塗壁
    PlainMudWall,
    /// 第一第七号の土塗壁
    MudWall,
    /// 第一第十号の格子壁
    Lattice,
    /// 第一第十一号の落とし込み板の壁
    DropInBoards,
    /// 別表第一(二)項〜(六)項の筋かいのうち、次のほかのもの
    Brace,
    /// 9 cm 角の筋かいと、厚さ 4.5 cm 以上の筋かいのたすき掛け。落とし込み板などと併用できない
    HeavyBrace,
    /// 併用の表にないもの(第一第八号、第九号の垂れ壁など)
    Alone,
}

/// 倍率に掛ける低減
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Reduction {
    /// 計算書に書く記号(例 "αh")
    pub symbol: &'static str,
    /// 掛ける値(1 以下)
    pub factor: f64,
    /// 計算書に書く理由
    pub reason: &'static str,
    pub source: Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// 片面に張るもの。配置に `side` を書く
    Face,
    /// 筋かい。1組だけ入り、柱と柱の間ごとに配置する
    Brace,
    /// 軸組の中に納まる、そのほかのもの
    Frame,
}

/// N値計算で見る、筋かいの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Brace {
    pub class: BraceClass,
    pub is_crossed: bool,
}

/// 筋かいの断面の区分。N値計算の補正値の表の欄に当たる
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BraceClass {
    /// 木材 15×90 以上か、径 9 mm 以上の鉄筋
    Timber15,
    /// 木材 30×90 以上
    Timber30,
    /// 木材 45×90 以上
    Timber45,
    /// 木材 90×90 以上
    Timber90,
}

/// 平面図の縮尺と、つぶれないように決めた大きさの下限
#[derive(Debug, Clone, Copy)]
pub struct Paper {
    /// 実際の 1 mm が紙の上で何 mm か
    scale: f64,
    /// 図をあとで縮める率。下限は、縮めたあとの大きさで守る
    fit: f64,
}

/// 柱の断面を描く大きさの下限 mm(紙の上)
const MIN_COLUMN: f64 = 1.0;

impl Paper {
    pub fn new(scale: f64, fit: f64) -> Self {
        Self { scale, fit }
    }
    /// 縮尺どおりの長さ
    pub fn length(&self, mm: f64) -> f64 {
        mm * self.scale
    }
    /// 柱の幅。小さい縮尺では下限の大きさにする。面材の位置もこれに合わせる
    pub fn column(&self, mm: f64) -> f64 {
        self.length(mm).max(MIN_COLUMN / self.fit)
    }
    /// 面材の厚さ。細線より細くしない
    pub fn thickness(&self, mm: f64) -> f64 {
        self.length(mm).max(self.line(LineWidth::Fine))
    }
    /// 線の太さ。図を縮めても変わらない分だけ、先に大きくしておく
    pub fn line(&self, width: LineWidth) -> f64 {
        width.mm() / self.fit
    }
}

/// 配置された壁の寸法。長さは mm、壁に沿う位置は `from` の柱の芯から、高さは設計GLから測る
#[derive(Debug, Clone)]
pub struct Placement {
    /// 柱の芯から芯までの長さ
    pub length: f64,
    /// 横架材の天端から天端まで
    pub storey_height: f64,
    /// 下と上の横架材の天端の高さ
    pub beam_tops: [f64; 2],
    /// 両端の柱の内面の位置
    pub inner: [f64; 2],
    /// 柱と柱の間ごとの、内面から内面までの範囲。途中に柱がなければ1つで、`inner` と同じ
    pub bays: Vec<[f64; 2]>,
    /// 下の横架材の天端と、上の横架材の下端の高さ
    pub clear: [f64; 2],
    /// 両端の柱の、壁に直交する方向の寸法の大きい方
    pub column_width: f64,
    /// 両端の柱の小径の、小さい方
    pub least_column: f64,
    /// 下端のある側。[`WallElement::needs_foot`] が true のときだけある
    pub foot: Option<BraceFoot>,
}

impl Placement {
    /// 仕様の表の凡例やテストで使う、標準的な配置
    pub fn sample() -> Self {
        Self {
            length: 910.0,
            storey_height: 2_800.0,
            beam_tops: [500.0, 3_300.0],
            inner: [52.5, 857.5],
            bays: vec![[52.5, 857.5]],
            clear: [500.0, 3_120.0],
            column_width: 105.0,
            least_column: 105.0,
            foot: Some(BraceFoot::From),
        }
    }
}

/// 平面図の形。点は [壁に沿う位置, 壁からの距離] で、沿う位置は `from` を 0、`to` を 1 とする割合、
/// 距離は紙の上の mm(実際の寸法は [`Paper`] で直す)。面材では張る側が、ほかでは記号の文字と反対の側が正になる
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// 折れ線
    Line(LineWidth, Vec<[f64; 2]>),
    /// 閉じた形の輪郭
    Polygon(LineWidth, Vec<[f64; 2]>),
    /// 塗りつぶした形。面材のように、実際の厚さで描くもの
    Fill(Vec<[f64; 2]>),
    /// 円。中心と半径 mm
    Circle(LineWidth, [f64; 2], f64),
}

impl Shape {
    /// 壁からの距離の範囲。線の太さを含む
    pub fn extent(&self) -> [f64; 2] {
        match self {
            Shape::Circle(width, [_, away], r) => [away - r - width.mm() / 2.0, away + r + width.mm() / 2.0],
            Shape::Line(width, p) | Shape::Polygon(width, p) => range(p, width.mm() / 2.0),
            Shape::Fill(p) => range(p, 0.0),
        }
    }
    /// 壁に沿う範囲。円は中心だけで、線の太さは含まない
    pub fn along(&self) -> [f64; 2] {
        let of = |points: &[[f64; 2]]| {
            let all = points.iter().map(|p| p[0]);
            all.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| [a.min(v), b.max(v)])
        };
        match self {
            Shape::Circle(_, center, _) => of(&[*center]),
            Shape::Line(_, p) | Shape::Polygon(_, p) | Shape::Fill(p) => of(p),
        }
    }
}

fn range(points: &[[f64; 2]], half: f64) -> [f64; 2] {
    let all = points.iter().map(|p| p[1]);
    all.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| [a.min(v - half), b.max(v + half)])
}

/// 立体の役割。3D の色分けと、IFC の種類・名前を決める
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// 面材
    Panel,
    /// 柱と横架材の間をふさぐ、面材でない壁。IFC に書く名前(例 "土塗壁")
    Infill(&'static str),
    /// 両端を柱と横架材の面で切り落とす
    Brace,
    /// 丸い棒の筋かい。柱と横架材の内側の角から角まで
    Rod,
    /// そのほか。IFC に書く部品の名前(例 "ダンパー")
    Device(&'static str),
}

/// 直方体の部品1つ。中心線は壁の面の中にある
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    pub role: Role,
    /// 中心線の両端 [壁に沿う位置, 高さ]
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// 壁に直交する方向の寸法
    pub thickness: f64,
    /// 壁の面の中で、中心線に直交する方向の寸法
    pub depth: f64,
    /// 壁の芯から中心線までの距離。面材では張る側、ほかでは X・Y の大きい側が正
    pub offset: f64,
}

/// 仕様1行(`A = { type = "…" }`)だけを読む。種類のテストに使う
pub fn read_spec(types: &[WallType], line: &str) -> Result<crate::WallSpec, Vec<crate::Diagnostic>> {
    crate::parse::read_one_spec(types, line)
}

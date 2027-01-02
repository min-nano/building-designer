//! 耐力壁の図と、図のまわりの集計表。Typst の図形で描く。
//!
//! X方向の壁は Y通りの並びで図の右に、Y方向の壁は X通りの並びで図の上に、横向きで集計する。
//! 最後の行の先に方向ごとの合計を置き、壁量の列にそろえる。値は [`bd_wood::WallLine`] のもので、ここでは計算しない。
//! 四分割法の図([`balance_plan`])も同じ割り付けで描き、側端部分ごとに分けて集計する。

mod area;
mod balance;
mod callout;
mod foundation;
mod joint;
mod load_area;
mod projection;
mod section;
mod sides;

pub use area::area_plan;
pub use balance::{balance_plan, on_paper};
pub use foundation::foundation_section;
pub use joint::joint_plans;
pub use load_area::load_area_plans;
pub use projection::projection_plan;
pub use section::{section_figure, section_scale};
pub use sides::{per_area_text, required, side_area_plan};

use crate::direction;
use crate::labels::{self, Rect, Request};
use crate::typeset::{self, text};
use bd_model::shape::placement;
use bd_model::units::Mm;
use bd_model::wall::{Paper, Placement, Shape, WallElement};
use bd_model::{Bearing, Building, Direction, LineWidth, Point, SectionShape, Side, Wall, round_off};
use bd_wood::{
    Balance, Judgement, MultiplierGroup, Segment, Slant, WallLine, WallQuantity, ceil_text, floor_text,
};
use std::fmt::{Result, Write};

// 紙の上の寸法 mm
/// 用紙の端から本文までの余白(左右、上、下)
pub const MARGIN: [f64; 3] = [18.0, 20.0, 18.0];
/// 図の上に置く、階の名前と縮尺の行の高さ
const CAPTION: f64 = 12.0;
/// 自動で選ぶ縮尺の分母
const SCALES: [u32; 15] = [20, 30, 50, 100, 150, 200, 250, 300, 400, 500, 600, 1_000, 2_000, 5_000, 10_000];
/// 文字の大きさの下限 pt。図を縮めたあとの大きさで守る
const MIN_TEXT: f64 = typeset::MIN_SIZE;
/// 図全体(平面の縮尺と線の太さを除く)を縮めてよい限度。集計表の小さい文字が下限になる率
const LEAST_FIT: f64 = MIN_TEXT / SMALL_TEXT;
/// 通り名を囲む丸の直径。長い名前が入らなければ、すべての丸を同じ大きさまで広げる
const BUBBLE: f64 = 5.5;
/// 丸の直径と、中の文字の幅との差
const BUBBLE_PADDING: f64 = 0.9;
/// 通り名の丸どうしの空き
const BUBBLE_GAP: f64 = 0.4;
/// 壁の記号の文字の大きさ pt と、枠の高さ
const LABEL_TEXT: f64 = 7.0;
const LABEL: f64 = 2.5;
/// 寸法の文字の1段の高さ。文字は下限の大きさで書く
const DIMENSION_LINE: f64 = 2.5;
/// 基準線が平面の端から出る長さと、その先で引き出し線が始まるまでの空き
const OVERRUN: f64 = 2.0;
const LEADER_GAP: f64 = 1.0;
/// 引き出し線が、折れるまで通りと平行に延びる長さと、折れたあと集計表までの長さ
const STUB: [f64; 2] = [6.0, 0.5];
/// 引き出し線を斜めに引く幅の範囲。行が通りから離れるほど広く取り、線どうしの空きを保つ
const BEND: [f64; 2] = [3.5, 7.5];
/// 上の集計表と、右の集計表の見出しの間
const CLEAR: f64 = 6.0;
/// 集計表の見出し。欄の幅は表ごとに、見出しと値のうち一番長い文字に合わせる
const HEADS: [&str; 3] = ["通り", "倍率 × 長さ [cm]", "壁量 [cm]"];
/// 集計表の見出しと計算式、通り名と壁量と合計の文字の大きさ pt
const SMALL_TEXT: f64 = 6.5;
const TEXT: f64 = 7.5;
/// 集計表の欄どうしの空きと、表の左右の余白
const FIELD_GAP: f64 = 4.0;
const SIDE: f64 = 1.0;
/// 文字の枠に持たせるゆとり。幅の誤差で折り返さないようにする
const SLACK: f64 = 0.2;
/// 合計欄の、壁量充足率と判定の空き
const VERDICT_GAP: f64 = 1.5;
/// 集計表の1行の高さと、行の上下の余白
const LINE: f64 = 3.1;
const PADDING: f64 = 1.3;
/// 分数を組む行の高さ mm と、分数の線から上下の中身までの空き、2乗の数字が文字の上に出る高さ、線が中身より左右に出る長さ
const FRACTION: f64 = 6.2;
const BAR: [f64; 3] = [0.5, 0.35, 0.3];
/// 根号の記号の幅 mm、根号の線から2乗の数字までの空き、中の文字の高さ
const ROOT: [f64; 3] = [1.6, 0.25, 1.7];
/// 見出しの行の高さ
const HEADER: f64 = LINE + PADDING;
/// 通りと通りの間の空き(約0.7行分)。平面の長さに収まらなくても狭めず、はみ出させる
const SPACING: f64 = 2.2;
/// 合計欄(合計、必要壁量、壁量充足率)の1行の高さ
const TOTAL_LINE: f64 = 3.9;
/// 側端部分ごとの集計どうしの、狭めない空き
const GROUP_GAP: f64 = 4.0;
/// 最後の行の下線と合計欄の間。文字どうしの空きが、見出しと最初の行の間と同じになる値
const TOTAL_GAP: f64 = 1.67;

/// 壁の記号の文字。中心、枠の大きさ、本文
type Label = (At, [f64; 2], String);

/// 線の種類
#[derive(Clone, Copy)]
enum Dash {
    Solid,
    /// 一点鎖線
    Chain,
    /// 二点鎖線
    DoubleChain,
    /// 破線
    Dashed,
}

/// 線の太さ、色、種類
#[derive(Clone, Copy)]
struct Pen(LineWidth, &'static str, Dash);

/// 寸法線
const DIMENSION_PEN: Pen = Pen(LineWidth::Fine, "#999999", Dash::Solid);
/// 基準線と寸法補助線
const GRID: Pen = Pen(LineWidth::Fine, "#999999", Dash::Chain);
const LEADER: Pen = Pen(LineWidth::Fine, "#777777", Dash::Solid);
/// 柱の輪郭。対角線がつぶれるほど小さい柱では、輪郭も極細線にする
const COLUMN: Pen = Pen(LineWidth::Fine, "#000000", Dash::Solid);
const SMALL_COLUMN: Pen = Pen(LineWidth::ExtraFine, "#000000", Dash::Solid);
/// 小さい柱とみなす幅 mm(紙の上)
const SMALL: f64 = 1.5;
const DIAGONAL: Pen = Pen(LineWidth::ExtraFine, "#000000", Dash::Solid);
/// 床の色
const FLOOR: &str = "#f8f2e9";
/// 壁の形の色
const WALL: &str = "#d7191c";
/// 集計に入れていない壁の色
const LEFT_OUT: &str = "#8c8c8c";
/// 形と記号の文字の間 mm
const CLEARANCE: f64 = 0.2;

type At = (f64, f64);

/// 縮尺 1/`scale` で描いた、存在壁量の図。平面は縮尺どおりに描き、集計表と文字だけを、用紙に収まるように縮める
pub fn plan(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> String {
    figure(b, w, &Content::existing(b, w, storey), scale)
}

fn figure(b: &Building, w: &WallQuantity, content: &Content, scale: u32) -> String {
    let fit = fit(b, w, content, scale);
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut s, b, w, content, &Layout::new(b, w, content, scale, fit));
    s
}

/// 図の縮尺の分母。どの階の、どの図も同じにする。入力で選んだ縮尺が用紙に収まらなければ、理由を返す
pub fn scale(b: &Building, w: &WallQuantity) -> std::result::Result<u32, String> {
    let contents: Vec<Content> =
        (0..b.storeys.len()).flat_map(|i| [Content::existing(b, w, i), balance::content(w, i)]).collect();
    let smallest = |scale: u32| contents.iter().map(|c| fit(b, w, c, scale)).fold(1.0, f64::min);
    let find = |least: f64| SCALES.into_iter().find(|n| smallest(*n) >= least);
    // 文字を縮めずに収まる縮尺を先に探す
    let auto = find(1.0).or_else(|| find(LEAST_FIT));
    let paper = b.report.paper.name;
    match (b.report.scale, auto) {
        (Some(chosen), _) if smallest(chosen) >= LEAST_FIT => Ok(chosen),
        (Some(chosen), Some(auto)) => Err(format!(
            "縮尺 1/{chosen} の図は {paper} の用紙に収まりません。小さい縮尺(自動なら 1/{auto})か、大きい用紙を選んでください"
        )),
        (None, Some(auto)) => Ok(auto),
        (_, None) => Err(format!(
            "壁のある通りが多く、文字を {MIN_TEXT} ポイントより小さくしないと {paper} の用紙に収まりません。大きい用紙か、別の向きを選んでください"
        )),
    }
}

/// 集計表と文字を縮める率。1 以下で、図が用紙に収まる一番大きい値。限度まで縮めても収まらなければ 0
fn fit(b: &Building, w: &WallQuantity, content: &Content, scale: u32) -> f64 {
    let [width, height] = b.report.paper.size;
    let room = [width - 2.0 * MARGIN[0], height - MARGIN[1] - MARGIN[2] - CAPTION];
    let fits = |fit: f64| {
        let size = Layout::new(b, w, content, scale, fit).size;
        size[0] * fit <= room[0] && size[1] * fit <= room[1]
    };
    if fits(1.0) {
        return 1.0;
    }
    if !fits(LEAST_FIT) {
        return 0.0;
    }
    let (mut low, mut high) = (LEAST_FIT, 1.0);
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if fits(middle) { low = middle } else { high = middle }
    }
    low
}

fn row_height(l: &WallLine) -> f64 {
    l.groups.iter().map(|g| step(l, g)).sum::<f64>() + PADDING
}

/// 倍率ごとの1行の高さ mm。斜めの壁と、倍率を式で書く壁の行には、分数を組む
fn step(l: &WallLine, g: &MultiplierGroup) -> f64 {
    if l.slant.is_some() || g.formula.is_some() { FRACTION } else { LINE }
}

/// 集計表の中身。側端部分のように分けて合計するときは、組を並べる
struct Group<'w> {
    /// 組の中心を合わせる位置(実際の寸法)。なければ、行だけを平面の中央に置く
    center: Option<f64>,
    /// 通りごとの行。紙の上の並びの順
    lines: Vec<&'w WallLine>,
    totals: Vec<Total>,
}

/// 合計欄の1行
struct Total {
    heading: String,
    value: String,
    /// 見出しのあとに添える判定
    verdict: Option<bool>,
}

impl Total {
    fn new(heading: impl Into<String>, value: impl Into<String>) -> Self {
        Self { heading: heading.into(), value: value.into(), verdict: None }
    }
}

/// 図に描くもの
struct Content<'w> {
    storey: usize,
    /// 寸法を押さえる X と Y の位置
    held: [Vec<f64>; 2],
    /// 図の右に置く X方向の壁と、上に置く Y方向の壁の集計
    rows: Vec<Group<'w>>,
    columns: Vec<Group<'w>>,
    /// 四分割法の図では、この階の X方向と Y方向の検討。存在壁量の図では空
    balances: &'w [Balance],
}

impl<'w> Content<'w> {
    /// 存在壁量の図
    fn existing(b: &Building, w: &'w WallQuantity, storey: usize) -> Self {
        let group = |d| {
            let totals = judgement(w, storey, d).map(totals).into_iter().flatten().collect();
            vec![Group { center: None, lines: lines_on_paper(w, storey, d), totals }]
        };
        Self {
            storey,
            held: [held(b, storey, |p| p.x.0), held(b, storey, |p| p.y.0)],
            rows: group(Direction::X),
            columns: group(Direction::Y),
            balances: &[],
        }
    }

    /// 壁を集計に入れているか。入れていない壁は灰色で描く
    fn counts(&self, bearing: Bearing, ends: [Point; 2]) -> bool {
        let mut here = self.balances.iter().filter(|x| bearing.share(x.direction) > 0.0).peekable();
        here.peek().is_none() || here.any(|x| x.sides.iter().any(|s| s.holds(ends)))
    }
}

/// 通りごとの集計を、紙の上の並びの順にする。Y の大きい通りが上に来る
fn lines_on_paper(w: &WallQuantity, storey: usize, d: Direction) -> Vec<&WallLine> {
    let mut lines: Vec<&WallLine> = w.lines[storey].iter().filter(|l| l.direction == d).collect();
    if d == Direction::X {
        lines.reverse();
    }
    lines
}

/// 並べた行と合計欄の中心の位置。平面の左上を原点とする
struct Stack {
    /// 行のある組ごとの見出し
    heads: Vec<f64>,
    lines: Vec<f64>,
    totals: Vec<f64>,
    /// 最初の見出しの始まりと、最後の合計欄の終わり
    start: f64,
    end: f64,
}

/// 行と合計欄を並べる。組の中では、1つの表に見えるように、通りの位置によらずまとめる。
/// `to` は、実際の位置を紙の上の位置に直す
fn stack(length: f64, groups: &[Group], to: &dyn Fn(f64) -> f64) -> Stack {
    // 組ごとの、始まりから測った行と合計欄の位置、望む始まり、長さ
    let mut parts = Vec::new();
    let (mut starts, mut lengths) = (Vec::new(), Vec::new());
    for g in groups {
        let mut at = if g.lines.is_empty() { 0.0 } else { HEADER };
        let first = at;
        let mut lines = Vec::new();
        for (k, l) in g.lines.iter().enumerate() {
            let h = row_height(l);
            at += if k > 0 { SPACING } else { 0.0 };
            lines.push(at + h / 2.0);
            at += h;
        }
        let middle = (first + at) / 2.0;
        at += if g.lines.is_empty() { 0.0 } else { TOTAL_GAP };
        let h = TOTAL_LINE * g.totals.len() as f64;
        parts.push((lines, at + h / 2.0));
        at += h;
        starts.push(g.center.map_or(length / 2.0 - middle, |v| to(v) - at / 2.0));
        lengths.push(at);
    }
    let starts = spread(&starts, &lengths, GROUP_GAP);
    let mut out = Stack {
        heads: Vec::new(),
        lines: Vec::new(),
        totals: Vec::new(),
        start: starts.first().copied().unwrap_or(0.0),
        end: starts.last().zip(lengths.last()).map_or(0.0, |(a, b)| a + b),
    };
    for ((lines, total), start) in parts.into_iter().zip(starts) {
        if !lines.is_empty() {
            out.heads.push(start + HEADER / 2.0);
        }
        out.lines.extend(lines.into_iter().map(|v| v + start));
        out.totals.push(total + start);
    }
    out
}

/// 並びの順を保ち、`gap` より近づかないように始まりの位置をずらす。ずらすのは近すぎる所だけで、両側へ同じだけ分ける
fn spread(starts: &[f64], lengths: &[f64], gap: f64) -> Vec<f64> {
    // 前にあるものの長さと空きを引けば、始まりが小さくならないように平均でまとめるだけになる
    let mut before = 0.0;
    let mut offsets = Vec::new();
    // まとめたものの、位置の合計と数
    let mut merged: Vec<(f64, usize)> = Vec::new();
    for (start, length) in starts.iter().zip(lengths) {
        offsets.push(before);
        merged.push((start - before, 1));
        before += length + gap;
        while let [.., (a, m), (b, n)] = merged[..] {
            if a / m as f64 <= b / n as f64 {
                break;
            }
            merged.truncate(merged.len() - 2);
            merged.push((a + b, m + n));
        }
    }
    let placed = merged.into_iter().flat_map(|(sum, n)| std::iter::repeat_n(sum / n as f64, n));
    placed.zip(offsets).map(|(v, before)| v + before).collect()
}

/// 引き出し線の斜めの部分の幅。`ends` は通りと、つなぐ行の下線の位置
fn bend(ends: impl Iterator<Item = (f64, f64)>) -> f64 {
    let farthest = ends.map(|(line, under)| (under - line).abs()).fold(0.0, f64::max);
    (farthest / 2.0).clamp(BEND[0], BEND[1])
}

/// 寸法を押さえる位置。その階の柱と壁の端を、小さい順に並べる
fn held(b: &Building, storey: usize, of: fn(&Point) -> f64) -> Vec<f64> {
    let columns = b.columns_on_plan(storey).map(|(at, _)| of(&at));
    let ends = b.storey_walls(storey).flat_map(|w| [of(&w.from), of(&w.to)]);
    in_order(columns.chain(ends).collect())
}

/// 位置を、重なりを除いて小さい順に並べる
fn in_order(mut all: Vec<f64>) -> Vec<f64> {
    let eps = round_off(all.iter().copied());
    all.sort_by(f64::total_cmp);
    all.dedup_by(|a, b| (*a - *b).abs() <= eps);
    all
}

/// 平面の1辺に沿う寸法線。距離はどれも平面の端から外へ測る
struct Dimensions {
    /// 文字の大きさ pt と、1段の高さ
    text: f64,
    row: f64,
    /// 通り名の丸の直径
    bubble: f64,
    /// 柱と壁の端の位置 mm(実際の寸法)
    held: Vec<f64>,
    /// 間隔ごとの、文字を置く段
    levels: Vec<usize>,
    /// 下の辺か(左の辺では文字を縦に書く)
    below: bool,
    /// 寸法線と、全体の寸法線の距離
    line: f64,
    total: f64,
    /// 通り名の丸の段(通り芯の順)。間隔が狭い通りは外側の段へ送る
    names: Vec<usize>,
    /// 0 段目の丸の中心の距離
    label: f64,
}

impl Dimensions {
    /// `margin` は壁の記号が出る距離、`k` は縮尺、`fit` は図をあとで縮める率
    fn new(held: Vec<f64>, grid: &[bd_model::GridLine], k: f64, fit: f64, below: bool, margin: f64) -> Self {
        let (text, row) = (MIN_TEXT / fit, DIMENSION_LINE / fit);
        let longest = grid.iter().map(|g| typeset::width(text, false, &g.label)).fold(0.0, f64::max);
        let bubble = BUBBLE.max(longest + BUBBLE_PADDING);
        let levels = levels(&held, k, text);
        let count = levels.iter().max().map_or(0, |l| l + 1) as f64;
        // 文字は、読む向きで寸法線の上に書く。下の辺では平面の側、左の辺では外の側になる
        let (line, total, end) = if below {
            let line = margin + row;
            let total = line + count * row + 1.2;
            (line, total, total)
        } else {
            let total = margin + count * row + 1.0;
            (margin, total, total + row)
        };
        let label = end + 1.5 + bubble / 2.0;
        let names = bubble_levels(grid.iter().map(|g| g.position.0 * k), bubble);
        Self { text, row, bubble, held, levels, below, line, total, names, label }
    }

    /// 全体の寸法線を引くか。間隔が1つだけなら、同じ寸法になるので引かない
    fn has_total(&self) -> bool {
        self.held.len() > 2
    }

    /// 位置 `at` の補助線が届く距離。両端は全体の寸法線まで、途中は内側の寸法線まで
    fn reach(&self, at: f64) -> f64 {
        let is_end = [self.held.first(), self.held.last()].contains(&Some(&at));
        if is_end && self.has_total() { self.total } else { self.line }
    }

    /// 段の丸の中心の距離
    fn name(&self, level: usize) -> f64 {
        self.label + level as f64 * (self.bubble + BUBBLE_GAP)
    }

    /// 一番外の丸の端の距離
    fn end(&self) -> f64 {
        self.name(self.names.iter().copied().max().unwrap_or(0)) + self.bubble / 2.0
    }

    /// 段の文字の中心の距離
    fn level(&self, level: usize) -> f64 {
        match (self.below, level) {
            (true, 0) => self.line - self.row / 2.0,
            (true, l) => self.line + (l as f64 - 0.5) * self.row,
            (false, l) => self.line + (l as f64 + 0.5) * self.row,
        }
    }

    /// `at` は位置(実際の寸法)と平面の端からの距離を、紙の上の点に直す
    fn draw(&self, c: &mut Canvas, at: impl Fn(f64, f64) -> At) -> Result {
        let mut chain = |points: &[f64], distance: f64, text: &dyn Fn(usize) -> f64| {
            for (i, pair) in points.windows(2).enumerate() {
                c.line(at(pair[0], distance), at(pair[1], distance), DIMENSION_PEN)?;
                let t = length_text(pair[1] - pair[0]);
                let size = [text_width(self.text, &t), self.row];
                let center = at((pair[0] + pair[1]) / 2.0, text(i));
                // 文字の下の基準線は隠す
                let t = format!("box(fill: white, outset: (x: 0.3mm, y: 0.25mm), {})", plain(self.text, &t));
                c.cell(center, size, "center", !self.below, &t)?;
            }
            for p in points {
                c.dot(at(*p, distance))?;
            }
            Ok(())
        };
        chain(&self.held, self.line, &|i| self.level(self.levels[i]))?;
        if let ([first, .., last], true) = (&self.held[..], self.has_total()) {
            let side = if self.below { -0.5 } else { 0.5 };
            chain(&[*first, *last], self.total, &|_| self.total + side * self.row)?;
        }
        Ok(())
    }
}

fn length_text(mm: f64) -> String {
    format!("{}", (mm * 10.0).round() / 10.0)
}

fn text_width(size: f64, t: &str) -> f64 {
    typeset::width(size, false, t) + 0.6
}

/// 寸法の文字を置く段。間隔に入る文字は 0 段目、入らない文字は重ならない段へ送る
fn levels(held: &[f64], k: f64, size: f64) -> Vec<usize> {
    // 段ごとの、文字が埋まっている端
    let mut filled: Vec<f64> = Vec::new();
    let pairs = held.windows(2).map(|p| {
        let width = text_width(size, &length_text(p[1] - p[0]));
        if width <= (p[1] - p[0]) * k {
            return 0;
        }
        let start = (p[0] + p[1]) / 2.0 * k - width / 2.0;
        let free = filled.iter().position(|end| *end <= start).unwrap_or(filled.len());
        if free == filled.len() {
            filled.push(0.0);
        }
        filled[free] = start + width;
        free + 1
    });
    pairs.collect()
}

/// 通り名の丸を置く段。`positions` は紙の上の位置(小さい順)で、丸が重ならない一番内側の段を選ぶ
fn bubble_levels(positions: impl Iterator<Item = f64>, bubble: f64) -> Vec<usize> {
    let mut last: Vec<f64> = Vec::new();
    let level = |at: f64| {
        let free = last.iter().position(|v| at - v >= bubble + BUBBLE_GAP).unwrap_or(last.len());
        if free == last.len() {
            last.push(at);
        }
        last[free] = at;
        free
    };
    positions.map(level).collect()
}

struct Canvas<'s> {
    s: &'s mut String,
    /// 図全体を縮める率。線は縮めず、紙の上の太さを保つ
    fit: f64,
}

impl Canvas<'_> {
    fn stroke(&self, Pen(width, color, dash): Pen) -> String {
        let dash = match dash {
            Dash::Solid => "none",
            Dash::Chain => "(array: (4mm, 0.7mm, 0.5mm, 0.7mm), phase: 0mm)",
            Dash::DoubleChain => "(array: (4mm, 0.7mm, 0.5mm, 0.7mm, 0.5mm, 0.7mm), phase: 0mm)",
            Dash::Dashed => "(array: (2mm, 1mm), phase: 0mm)",
        };
        format!("(thickness: {:.3}mm, paint: rgb(\"{color}\"), dash: {dash})", width.mm() / self.fit)
    }

    fn line(&mut self, a: At, b: At, pen: Pen) -> Result {
        let stroke = self.stroke(pen);
        writeln!(
            self.s,
            "place(line(start: ({:.3}mm, {:.3}mm), end: ({:.3}mm, {:.3}mm), stroke: {stroke}))",
            a.0, a.1, b.0, b.1
        )
    }

    /// 基準線、寸法補助線、1/4 の線。縦か横に引き、壁の記号の文字の所は空ける
    fn guide(&mut self, a: At, b: At, pen: Pen, labels: &[Label]) -> Result {
        let vertical = a.0 == b.0;
        let split = |(x, y): At| if vertical { (y, x) } else { (x, y) };
        let ((from, across), (to, _)) = (split(a), split(b));
        let mut gaps: Vec<[f64; 2]> = labels
            .iter()
            .filter_map(|(center, [w, h], _)| {
                let ((along, side), (long, wide)) = (split(*center), split((*w, *h)));
                ((side - across).abs() < wide / 2.0).then_some([along - long / 2.0, along + long / 2.0])
            })
            .collect();
        gaps.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for [start, end] in without(from.min(to), from.max(to), &gaps) {
            self.line(split((start, across)), split((end, across)), pen)?;
        }
        Ok(())
    }

    /// 縁のない塗り
    fn fill(&mut self, points: &[At], color: &str) -> Result {
        let points: Vec<String> = points.iter().map(|p| format!("({:.3}mm, {:.3}mm)", p.0, p.1)).collect();
        writeln!(self.s, "place(polygon(fill: rgb(\"{color}\"), {}))", points.join(", "))
    }

    /// 寸法線の端の点
    fn dot(&mut self, at: At) -> Result {
        self.disc(at, 0.35)
    }

    /// 塗りつぶした丸
    fn disc(&mut self, (x, y): At, r: f64) -> Result {
        writeln!(self.s, "place(dx: {:.3}mm, dy: {:.3}mm, circle(radius: {r}mm, fill: black))", x - r, y - r)
    }

    /// 白抜きの丸
    fn circle(&mut self, (x, y): At, r: f64, pen: Pen) -> Result {
        let (stroke, dx, dy) = (self.stroke(pen), x - r, y - r);
        let circle = format!("circle(radius: {r:.3}mm, fill: white, stroke: {stroke})");
        writeln!(self.s, "place(dx: {dx:.3}mm, dy: {dy:.3}mm, {circle})")
    }

    /// 丸で囲んだ通り名
    fn bubble(&mut self, (x, y): At, diameter: f64, label: &str) -> Result {
        self.circle((x, y), diameter / 2.0, DIMENSION_PEN)?;
        // 長い名前は、丸に入るように下限の大きさまで縮める
        let room = (diameter - BUBBLE_PADDING) / typeset::width(SMALL_TEXT, false, label);
        let size = (SMALL_TEXT * room.min(1.0)).max(MIN_TEXT / self.fit);
        self.cell((x, y), [diameter, diameter], "center", false, &plain(size, label))
    }

    /// 折れ線
    fn path(&mut self, points: &[At], pen: Pen) -> Result {
        let stroke = self.stroke(pen);
        let parts: Vec<String> = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let to = if i == 0 { "move" } else { "line" };
                format!("curve.{to}(({:.3}mm, {:.3}mm))", p.0, p.1)
            })
            .collect();
        writeln!(self.s, "place(curve(stroke: {stroke}, {}))", parts.join(", "))
    }

    /// 閉じた形。`fill` は塗る色
    fn polygon(&mut self, points: &[At], fill: &str, pen: Pen) -> Result {
        let stroke = self.stroke(pen);
        let points: Vec<String> = points.iter().map(|p| format!("({:.3}mm, {:.3}mm)", p.0, p.1)).collect();
        writeln!(self.s, "place(polygon(fill: {fill}, stroke: {stroke}, {}))", points.join(", "))
    }

    /// 柱。白抜きの四角か丸に対角線。`size` は紙の上の寸法で、輪郭の線の外側がこの寸法になる
    fn column(&mut self, (x, y): At, shape: SectionShape, size: [f64; 2]) -> Result {
        let [w, h] = size;
        let pen = if w.min(h) * self.fit < SMALL { SMALL_COLUMN } else { COLUMN };
        let line = pen.0.mm() / self.fit;
        let (dx, dy) = ((w - line) / 2.0, (h - line) / 2.0);
        let corners = |k: f64| {
            let (dx, dy) = (dx * k, dy * k);
            [(x - dx, y - dy), (x + dx, y - dy), (x + dx, y + dy), (x - dx, y + dy)]
        };
        let corners = match shape {
            SectionShape::Rectangle { .. } => {
                self.polygon(&corners(1.0), "white", pen)?;
                corners(1.0)
            }
            SectionShape::Circle { .. } => {
                self.circle((x, y), dx, pen)?;
                corners(std::f64::consts::FRAC_1_SQRT_2)
            }
        };
        self.line(corners[0], corners[2], DIAGONAL)?;
        self.line(corners[1], corners[3], DIAGONAL)
    }

    /// `center` を中心とする枠に文字を置く。`up` なら下から上へ読む向きにする。
    fn cell(&mut self, center: At, size: [f64; 2], align: &str, up: bool, body: &str) -> Result {
        let [w, h] = size;
        let boxed = format!("box(width: {w:.3}mm, height: {h:.3}mm, align({align} + horizon, {body}))");
        let boxed = if up { format!("rotate(-90deg, {boxed})") } else { boxed };
        writeln!(self.s, "place(dx: {:.3}mm, dy: {:.3}mm, {boxed})", center.0 - w / 2.0, center.1 - h / 2.0)
    }

    /// 集計表の1行。`v` は行の中心
    fn row(&mut self, f: Frame, v: f64, h: f64, bodies: [(&str, String); 3]) -> Result {
        let mut u = 0.0;
        for (width, (align, body)) in f.fields.into_iter().zip(bodies) {
            self.cell(f.at(u + width / 2.0, v), [width - 2.0 * SIDE, h], align, f.up, &body)?;
            u += width;
        }
        Ok(())
    }
}

/// 壁の形を描く。`from` は沿う位置 0、`across` は壁からの距離 1 mm の向き(紙の上)
fn draw_shapes(
    c: &mut Canvas,
    shapes: &[Shape],
    [from, to]: [At; 2],
    across: At,
    color: &'static str,
) -> Result {
    let at = |[along, away]: [f64; 2]| {
        (
            from.0 + (to.0 - from.0) * along + across.0 * away,
            from.1 + (to.1 - from.1) * along + across.1 * away,
        )
    };
    let path = |points: &[[f64; 2]]| points.iter().map(|p| at(*p)).collect::<Vec<At>>();
    for shape in shapes {
        match shape {
            Shape::Polygon(width, p) => c.polygon(&path(p), "none", Pen(*width, color, Dash::Solid))?,
            Shape::Fill(p) => c.fill(&path(p), color)?,
            Shape::Line(width, p) => c.path(&path(p), Pen(*width, color, Dash::Solid))?,
            Shape::Circle(width, center, r) => c.circle(at(*center), *r, Pen(*width, color, Dash::Solid))?,
        }
    }
    Ok(())
}

/// 形が壁から離れる範囲 mm(0 を含む)
fn extent(shapes: &[Shape]) -> [f64; 2] {
    let all = shapes.iter().map(Shape::extent);
    all.fold([0.0, 0.0], |a, b| [a[0].min(b[0]), a[1].max(b[1])])
}

/// 仕様の表に載せる形の見本と、その高さ mm。図と同じ縮尺 1/`scale` で、1モジュールの壁を描く
pub fn symbol_sample(element: &dyn WallElement, scale: u32) -> (String, f64) {
    let at = Placement::sample();
    let paper = Paper::new(1.0 / f64::from(scale), 1.0);
    let length = paper.length(at.length);
    let shapes = element.symbol(&at, &paper);
    let half = paper.column(at.column_width) / 2.0;
    let [low, high] = extent(&shapes);
    let (low, high) = (low.min(-half), high.max(half));
    let mut s = String::new();
    let mut c = Canvas { s: &mut s, fit: 1.0 };
    let (from, to) = ((half, high + 0.4), (half + length, high + 0.4));
    // String への書き込みは失敗しない。両端の柱を添えて、大壁と真壁を見分けられるようにする
    let _ = draw_shapes(&mut c, &shapes, [from, to], (0.0, -1.0), WALL);
    for center in [from, to] {
        let width = Mm(at.column_width);
        let _ = c.column(center, SectionShape::Rectangle { width, depth: width }, [half * 2.0; 2]);
    }
    let (width, height) = (length + half * 2.0, high - low + 0.8);
    (format!("box(width: {width:.3}mm, height: {height:.3}mm, {{\n{s}}})"), height)
}

/// `from` から `to` までの範囲から、`gaps`(始まりの小さい順)を除いた残り
fn without(from: f64, to: f64, gaps: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let mut start = from;
    for [a, b] in gaps {
        if *a > start {
            out.push([start, a.min(to)]);
        }
        start = start.max(*b);
    }
    out.push([start, to]);
    // 点にしか見えない切れ端は引かない
    out.retain(|[a, b]| b - a > 0.3);
    out
}

/// 壁の芯から記号の中心までの距離。`reach` は、文字の側に出る形の大きさ
fn symbol_offset(reach: f64) -> f64 {
    let half = LABEL / 2.0;
    half + reach.max(0.3) + CLEARANCE
}

/// 区間の形が、軸の正の側(`toward` が true)か負の側に出る大きさ mm。
/// 面材でない要素は、文字をいつも置く側(`usual`)の反対に描くので、いつもの側には負の距離の形だけが出る
fn reach(b: &Building, paper: &Paper, storey: usize, segment: &Segment, toward: bool, usual: bool) -> f64 {
    let walls = b.storey_walls(storey).filter(|w| segment.walls.contains(&w.id));
    walls
        .filter_map(|w| {
            let [low, high] = extent(&b.wall_spec(&w.spec)?.element.symbol(&placement(b, w), paper));
            let positive = w.side.map_or(!usual, |s| (s == Side::Plus) == toward);
            Some(if positive { high } else { -low })
        })
        .fold(0.0, f64::max)
}

/// 式の中の「数/数」を、横線の分数に組む。中身と、その幅 mm
fn with_fractions(t: &str) -> (String, f64) {
    let width = |t: &str| typeset::width(SMALL_TEXT, false, t);
    let is_number = |c: char| c.is_ascii_digit() || c == '.';
    let ([gap, _, overhang], pen) = (BAR, LineWidth::ExtraFine.mm());
    let mut cells: Vec<(f64, String)> = Vec::new();
    let mut rest = t;
    while let Some((left, right)) = rest.split_once('/') {
        let (text, over) = left.split_at(left.trim_end_matches(is_number).len());
        let (under, after) = right.split_at(right.find(|c| !is_number(c)).unwrap_or(right.len()));
        cells.push(text_cell(text));
        let bar = width(over).max(width(under)) + SLACK + 2.0 * overhang;
        let [over, under] = [over, under].map(|t| plain(SMALL_TEXT, t));
        let fraction = format!(
            "grid(columns: 100%, row-gutter: {gap}mm, align: center, {over}, line(length: 100%, stroke: {pen}mm), {under})"
        );
        cells.push((bar, fraction));
        rest = after;
    }
    if cells.is_empty() {
        return (plain(SMALL_TEXT, t), width(t));
    }
    cells.push(text_cell(rest));
    let columns: String = cells.iter().map(|(w, _)| format!("{w:.3}mm, ")).collect();
    let bodies: Vec<&str> = cells.iter().map(|(_, body)| &**body).collect();
    let body = format!("grid(columns: ({columns}), align: left + horizon, {})", bodies.join(", "));
    (body, cells.iter().map(|(w, _)| w).sum())
}

/// 分数の前後の文字の、幅 mm と中身。頭と終わりの空白は組むと消えるので、幅と余白で空ける
fn text_cell(t: &str) -> (f64, String) {
    let width = |t: &str| typeset::width(SMALL_TEXT, false, t);
    let space = width("0 0") - width("00");
    let [before, after] = [t.trim_start(), t.trim_end()].map(|x| (t.len() - x.len()) as f64 * space);
    let text = t.trim();
    if text.is_empty() {
        return (before, "[]".into());
    }
    let body = format!("pad(left: {before:.3}mm, {})", plain(SMALL_TEXT, text));
    (before + width(text) + after + SLACK, body)
}

/// 倍率 × 長さの欄の中身と、その幅 mm。斜めの壁の長さは cos²θ を掛けたものを、図の寸法で確かめられるように、
/// 集計する方向の長さ p と直交する方向の長さ q の分数 p²/√(p² + q²) で書く
fn formula(g: &MultiplierGroup, slant: Option<Slant>) -> (String, f64) {
    let width = |t: &str| typeset::width(SMALL_TEXT, false, t);
    let multiplier = format!("{} × ", g.formula.clone().unwrap_or_else(|| floor_text(g.multiplier, 2)));
    let Some(Slant { share, .. }) = slant else {
        return with_fractions(&(multiplier + &floor_text(g.length_cm, 1)));
    };
    let [p, q] = [share, 1.0 - share].map(|v| centimeters(g.length_cm * v.sqrt()));
    let (over, under) = (format!("{p}²"), format!("{p}² + {q}²"));
    let ([gap, rise, overhang], [sign, clear, tall]) = (BAR, ROOT);
    let root = sign + width(&under) + SLACK;
    let (multiplier, lead) = with_fractions(&multiplier);
    let (lead, bar) = (lead + SLACK, root + 2.0 * overhang);
    let (top, pen) = (rise + clear, LineWidth::ExtraFine.mm());
    let bottom = top + tall;
    // 根号は、記号と上の線をひと続きの線で描く
    let points = [(0.0, 0.62), (0.2, 0.55), (0.52, 1.0), (0.9, 0.0)].map(|(x, y)| (x * sign, y * bottom));
    let mut steps = String::new();
    for (i, (x, y)) in points.into_iter().chain([(root, 0.0)]).enumerate() {
        let to = if i == 0 { "move" } else { "line" };
        steps += &format!(", curve.{to}(({x:.3}mm, {y:.3}mm))");
    }
    let body = format!(
        "grid(columns: ({lead:.3}mm, {bar:.3}mm), align: (left + horizon, center + horizon), {}, \
         grid(columns: 100%, row-gutter: {gap}mm, align: center, pad(top: {top}mm, {}), \
         line(length: 100%, stroke: {pen}mm), \
         box(width: {root:.3}mm, height: {bottom:.3}mm, align(left + top, {{ \
         place(curve(stroke: {pen}mm{steps})); place(dx: {sign}mm, dy: {top}mm, {}) }}))))",
        multiplier,
        plain(SMALL_TEXT, &over),
        plain(SMALL_TEXT, &under),
    );
    (body, lead + bar)
}

/// 図の寸法(mm、小数第1位まで)を cm で書く。ほかの長さにそろえて、小数第1位は省かない
fn centimeters(cm: f64) -> String {
    let t = format!("{cm:.2}");
    t.strip_suffix('0').map_or(t.clone(), str::to_string)
}

/// 図の上で、横より縦に近い向きか
fn is_up(bearing: Bearing) -> bool {
    let [x, y] = bearing.vector();
    y.abs() > x.abs()
}

/// 壁に直交する、紙の上の単位ベクトル。縦に近い壁では右、横に近い壁では下を向く
fn paper_normal(bearing: Bearing) -> At {
    // 紙の上では Y の正の側が上になる
    let [x, y] = bearing.normal();
    let (x, y) = (x, -y);
    if (if is_up(bearing) { x } else { y }) < 0.0 { (0.0 - x, 0.0 - y) } else { (x, y) }
}

/// [`Side::Plus`] の側が、[`paper_normal`] の向きか
fn is_plus(bearing: Bearing) -> bool {
    let ([x, y], (px, py)) = (bearing.normal(), paper_normal(bearing));
    x * px - y * py > 0.0
}

/// 壁の文字を添える側を決める位置
fn anchor(bearing: Bearing, [from, to]: [At; 2]) -> At {
    if bearing.axis().is_some() { from } else { ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0) }
}

/// 壁の文字を添える側。[`paper_normal`] の向きなら 1、逆なら -1。平面の端にある壁では外側、ほかでは平面の中央に近い側
fn label_side(bearing: Bearing, (x, y): At, (left, top): At, [width, height]: [f64; 2]) -> f64 {
    let (v, start, length) = if is_up(bearing) { (x, left, width) } else { (y, top, height) };
    let is_low = v < start + length / 2.0;
    let is_edge = bearing.axis().is_some() && (v < start + 0.1 || v > start + length - 0.1);
    if is_low == is_edge { -1.0 } else { 1.0 }
}

/// 存在壁量の合計欄
fn totals(j: &Judgement) -> [Total; 3] {
    let sufficiency = Total::new("壁量充足率", &j.sufficiency_text);
    [
        Total::new(format!("{}方向の存在壁量合計", direction(j.direction)), floor_text(j.existing.0, 1)),
        Total::new("必要壁量", ceil_text(j.required.0, 1)),
        Total { verdict: Some(j.ok), ..sufficiency },
    ]
}

fn judgement(w: &WallQuantity, storey: usize, d: Direction) -> Option<&Judgement> {
    w.judgements.iter().find(|j| j.storey == storey + 1 && j.direction == d)
}

/// 合計欄の見出しと判定の、一番長いものの幅 mm。なければ 0
fn heading_width(groups: &[Group]) -> f64 {
    let strong = |t: &str| typeset::width(TEXT, true, t);
    let width = |t: &Total| {
        let verdict = t.verdict.map_or(0.0, |_| VERDICT_GAP + strong("NG"));
        strong(&t.heading) + verdict + SLACK
    };
    groups.iter().flat_map(|g| &g.totals).map(width).fold(0.0, f64::max)
}

/// 集計表の3つの欄の幅 mm。左右の余白を含む
fn fields(groups: &[Group]) -> [f64; 3] {
    let strong = |t: &str| typeset::width(TEXT, true, t);
    let [mut name, mut length, mut quantity] = HEADS.map(|t| typeset::width(SMALL_TEXT, true, t));
    for l in groups.iter().flat_map(|g| &g.lines) {
        name = name.max(typeset::width(TEXT, false, &l.label));
        length = l.groups.iter().map(|g| formula(g, l.slant).1).fold(length, f64::max);
        quantity = quantity.max(strong(&floor_text(l.quantity.0, 1)));
    }
    // 合計欄の値は壁量の欄、見出しは壁量の欄より前に収める。表のほうが狭ければ、真ん中の欄を広げる
    quantity = groups.iter().flat_map(|g| &g.totals).map(|t| strong(&t.value)).fold(quantity, f64::max);
    let heading = heading_width(groups) + 2.0 * SIDE;
    let (name, quantity) = (name + FIELD_GAP, quantity + SLACK + 2.0 * SIDE);
    [name, (length + FIELD_GAP).max(heading - name), quantity]
}

fn plain(size: f64, t: &str) -> String {
    format!("text(size: {size}pt, {})", text(t))
}

/// 集計表の向き。表の中の位置(読む向きに沿って `u`、行の並ぶ向きに `v`)を紙の上に直す。
#[derive(Clone, Copy)]
struct Frame {
    /// 表が始まる位置(平面の側)
    start: f64,
    /// 平面の端から表の始まりまでの距離
    reach: f64,
    /// 引き出し線の斜めの部分の幅
    bend: f64,
    /// 通り、倍率 × 長さ、壁量の欄の幅
    fields: [f64; 3],
    up: bool,
}

impl Frame {
    /// 表の幅
    fn width(self) -> f64 {
        self.fields.iter().sum()
    }

    fn at(self, u: f64, v: f64) -> At {
        if self.up { (v, self.start - u) } else { (self.start + u, v) }
    }
}

/// 平面の置き方と、まわりの寸法線と通り名
struct Plane {
    /// 実際の 1 mm の、縮める前の紙の上での長さ
    k: f64,
    /// 平面の左上の、実際の位置
    origin: At,
    /// 平面の左上の、紙の上の位置
    corner: At,
    /// 平面の大きさ
    plan: [f64; 2],
    dims_x: Dimensions,
    dims_y: Dimensions,
}

impl Plane {
    fn at(&self, p: Point) -> At {
        let ((x0, y1), (left, top)) = (self.origin, self.corner);
        (left + (p.x.0 - x0) * self.k, top + (y1 - p.y.0) * self.k)
    }

    /// 基準線と通り名、寸法線と補助線。`labels` の文字の所は線を空ける
    fn guides(&self, c: &mut Canvas, b: &Building, labels: &[Label]) -> Result {
        let Self { k, origin: (x0, y1), corner: (left, top), plan: [width, height], dims_x, dims_y } = self;
        // 線をすべて引いてから丸を描き、外側の段へ向かう線が内側の丸を横切らないようにする
        let mut bubbles = Vec::new();
        for (l, level) in b.grid_x.iter().zip(&dims_x.names) {
            let center = (left + (l.position.0 - x0) * k, top + height + dims_x.name(*level));
            c.guide((center.0, top - OVERRUN), (center.0, center.1 - dims_x.bubble / 2.0), GRID, labels)?;
            bubbles.push((center, dims_x.bubble, &l.label));
        }
        for (l, level) in b.grid_y.iter().zip(&dims_y.names) {
            let center = (left - dims_y.name(*level), top + (y1 - l.position.0) * k);
            c.guide(
                (center.0 + dims_y.bubble / 2.0, center.1),
                (left + width + OVERRUN, center.1),
                GRID,
                labels,
            )?;
            bubbles.push((center, dims_y.bubble, &l.label));
        }
        for (center, diameter, label) in bubbles {
            c.bubble(center, diameter, label)?;
        }
        // 通り芯にない柱と壁の端にも、基準線と同じように反対側まで補助線を引く。こちらは寸法線で止める
        let off = |grid: &[bd_model::GridLine], v: f64| grid.iter().all(|g| (g.position.0 - v).abs() > b.eps);
        for at in dims_x.held.iter().filter(|x| off(&b.grid_x, **x)) {
            let x = left + (at - x0) * k;
            c.guide((x, top - OVERRUN), (x, top + height + dims_x.reach(*at)), GRID, labels)?;
        }
        for at in dims_y.held.iter().filter(|y| off(&b.grid_y, **y)) {
            let y = top + (y1 - at) * k;
            c.guide((left + width + OVERRUN, y), (left - dims_y.reach(*at), y), GRID, labels)?;
        }
        dims_x.draw(c, |x, away| (left + (x - x0) * k, top + height + away))?;
        dims_y.draw(c, |y, away| (left - away, top + (y1 - y) * k))?;
        Ok(())
    }
}

/// 通り芯、床、柱、耐力壁がすべて入る範囲。柱と耐力壁は、床の外(屋外)にもある。X方向とY方向の、小さい方と大きい方
fn plan_range(b: &Building, storey: usize) -> [(f64, f64); 2] {
    let corners = || b.storey_floors(storey).flat_map(|f| &f.outline);
    let range = |grid: &[bd_model::GridLine], of: fn(&Point) -> f64| {
        let all = grid.iter().map(|g| g.position.0).chain(corners().map(of)).chain(held(b, storey, of));
        all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))
    };
    [range(&b.grid_x, |p| p.x.0), range(&b.grid_y, |p| p.y.0)]
}

/// 図の割り付け。長さは、集計表と文字を縮める前の紙の上の mm
struct Layout {
    fit: f64,
    paper: Paper,
    plane: Plane,
    /// 上と右の集計表の、行と合計欄の位置
    columns: Stack,
    rows: Stack,
    above: Frame,
    beside: Frame,
    size: [f64; 2],
}

impl Layout {
    fn new(b: &Building, w: &WallQuantity, content: &Content, scale: u32, fit: f64) -> Self {
        let storey = content.storey;
        let [(x0, x1), (y0, y1)] = plan_range(b, storey);
        let k = 1.0 / (f64::from(scale) * fit);
        let paper = Paper::new(k, fit);
        let (width, height) = ((x1 - x0) * k, (y1 - y0) * k);

        // 平面の左上を原点として行の位置を決め、あとで全体をずらす
        let place = |groups: &[Group], length: f64, to: &dyn Fn(f64) -> f64| {
            let stack = stack(length, groups, to);
            let lines = groups.iter().flat_map(|g| &g.lines);
            let ends = lines.zip(&stack.lines).map(|(l, c)| (to(l.position.0), c + row_height(l) / 2.0));
            let bend = bend(ends);
            (stack, bend)
        };
        let (columns, bend_above) = place(&content.columns, width, &|v| (v - x0) * k);
        let (rows, bend_beside) = place(&content.rows, height, &|v| (y1 - v) * k);

        // 寸法線と通り名は、壁に添える記号より外側に書く
        let margin = |d: Direction| {
            let of = w.segments[storey].iter().filter(move |s| s.bearing.axis() == Some(d));
            of.map(|s| symbol_offset(reach(b, &paper, storey, s, false, true)) + LABEL / 2.0 + 1.5)
                .fold(3.5, f64::max)
        };
        let [held_x, held_y] = content.held.clone();
        let dims_y = Dimensions::new(held_y, &b.grid_y, k, fit, false, margin(Direction::Y));
        let dims_x = Dimensions::new(held_x, &b.grid_x, k, fit, true, margin(Direction::X));
        let left = dims_y.end().max(-columns.start);
        let bottom = dims_x.end();
        let right = left + width + STUB[0] + bend_beside + STUB[1];
        // 右の集計表の見出しは平面より上に出るので、上の集計表をその分だけ離す
        let gap_above = (STUB[0] + bend_above + STUB[1]).max(CLEAR - rows.start);
        let beside = Frame {
            start: right,
            reach: right - left - width,
            bend: bend_beside,
            fields: fields(&content.rows),
            up: false,
        };
        let above = Frame {
            start: 0.0,
            reach: gap_above,
            bend: bend_above,
            fields: fields(&content.columns),
            up: true,
        };
        // 上の集計表は、紙の上端から表の幅だけ下がった所から上へ延びる
        let above = Frame { start: above.width(), ..above };
        let top = above.start + gap_above;
        let size =
            [(right + beside.width()).max(left + columns.end), (top + height + bottom).max(top + rows.end)];
        Self {
            fit,
            paper,
            plane: Plane { k, origin: (x0, y1), corner: (left, top), plan: [width, height], dims_x, dims_y },
            columns,
            rows,
            above,
            beside,
            size,
        }
    }
}

fn draw(s: &mut String, b: &Building, w: &WallQuantity, content: &Content, layout: &Layout) -> Result {
    let storey = content.storey;
    let walls: Vec<&Wall> = b.storey_walls(storey).collect();
    let Layout { fit, paper, plane, columns, rows, above, beside, size } = layout;
    let Plane { k, origin: (x0, y1), corner: (left, top), plan: [width, height], .. } = *plane;
    let at = |p: Point| plane.at(p);

    writeln!(
        s,
        "scale({:.4}%, reflow: true, box(width: {:.3}mm, height: {:.3}mm, {{",
        fit * 100.0,
        size[0],
        size[1]
    )?;
    let mut c = Canvas { s, fit: *fit };

    // 引き出し線が壁の文字に重ならないように、文字の背景より先に描く
    table(&mut c, *beside, &content.rows, rows, |v| top + v, |l| top + (y1 - l.position.0) * k)?;
    table(&mut c, *above, &content.columns, columns, |v| left + v, |l| left + (l.position.0 - x0) * k)?;

    let label_side = |bearing: Bearing, at: At| label_side(bearing, at, plane.corner, plane.plan);
    let mut fixed: Vec<Rect> = Vec::new();
    for (position, shape) in b.columns_on_plan(storey) {
        fixed.push(Rect::around(at(position), shape.bounds().map(|v| paper.column(v.0))));
    }
    for wall in &walls {
        let ends = [at(wall.from), at(wall.to)];
        fixed.extend(wall_rects(b, paper, wall, ends, label_side(wall.bearing, anchor(wall.bearing, ends))));
    }
    let mut texts = Vec::new();
    let mut requests = Vec::new();
    for segment in &w.segments[storey] {
        let bearing = segment.bearing;
        let middle = (segment.span[0] + segment.span[1]) / 2.0;
        let (x, y) = at(bearing.point([middle, segment.position.0]));
        // 重なっている要素の記号は A+B と並べる。文字は壁に沿わせ、縦の壁では、寸法と同じく下から上へ読む向きにする
        let t = segment.symbols.join("+");
        let long = typeset::width(LABEL_TEXT, false, &t) + 0.8;
        let [ux, uy] = bearing.vector();
        let size = [long * ux + LABEL * uy.abs(), long * uy.abs() + LABEL * ux];
        let mut t = plain(LABEL_TEXT, &t);
        if !content.counts(bearing, segment.points) {
            t = format!("text(fill: rgb(\"{LEFT_OUT}\"), {t})");
        }
        if bearing.axis() != Some(Direction::X) {
            t = format!("rotate({}deg, reflow: true, {t})", -bearing.angle());
        }
        let away = label_side(bearing, (x, y));
        let toward = (away > 0.0) == is_plus(bearing);
        let distance = [(toward, true), (!toward, false)]
            .map(|(toward, usual)| symbol_offset(reach(b, paper, storey, segment, toward, usual)));
        let span = (segment.span[1] - segment.span[0]) * k;
        let (along, normal) = ((ux, -uy), paper_normal(bearing));
        requests.push(Request { size, long, middle: (x, y), along, normal, span, away, distance });
        texts.push(t);
    }
    let centers =
        labels::arrange(&requests, &fixed, Rect::between((left, top), (left + width, top + height)));
    let mut labels: Vec<Label> = Vec::new();
    for ((center, request), t) in centers.into_iter().zip(&requests).zip(texts) {
        let size = request.size;
        // 引き出し線だけを隠す背景。このあと床を塗るので、平面の中では見えない
        let [bw, bh] = size;
        let back = format!("box(fill: white, width: {bw:.3}mm, height: {bh:.3}mm)");
        c.cell(center, size, "center", false, &back)?;
        labels.push((center, size, t));
    }
    // 下から順に、床、柱、基準線と寸法線、壁、文字を重ねる。基準線は柱に隠れず、壁は基準線に隠れない
    let floor = if content.balances.is_empty() { FLOOR } else { balance::REST };
    for outline in b.storey_floors(storey).flat_map(|f| b.floor_parts(f)) {
        c.fill(&outline.iter().map(|p| at(*p)).collect::<Vec<_>>(), floor)?;
    }
    balance::floors(&mut c, content, plane)?;
    for (position, shape) in b.columns_on_plan(storey) {
        c.column(at(position), shape, shape.bounds().map(|v| paper.column(v.0)))?;
    }
    plane.guides(&mut c, b, &labels)?;
    balance::quarters(&mut c, content.balances, plane, &labels)?;
    // 筋かいなどは、面材の上に重ねる
    let (faces, inner): (Vec<&Wall>, Vec<&Wall>) = walls.into_iter().partition(|w| w.side.is_some());
    for wall in faces.into_iter().chain(inner) {
        let color = if content.counts(wall.bearing, [wall.from, wall.to]) { WALL } else { LEFT_OUT };
        let ends = [at(wall.from), at(wall.to)];
        let label = label_side(wall.bearing, anchor(wall.bearing, ends));
        wall_shape(&mut c, b, paper, wall, ends, label, color)?;
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }

    total(&mut c, &content.columns, columns, *above, left)?;
    total(&mut c, &content.rows, rows, *beside, top)?;
    writeln!(c.s, "}}))")
}

/// 壁の要素1つ。`label` は記号の文字を添える側
fn wall_shape(
    c: &mut Canvas,
    b: &Building,
    paper: &Paper,
    wall: &Wall,
    ends: [At; 2],
    label: f64,
    color: &'static str,
) -> Result {
    let Some(spec) = b.wall_spec(&wall.spec) else { return Ok(()) };
    draw_shapes(c, &spec.element.symbol(&placement(b, wall), paper), ends, across(wall, label), color)
}

/// 壁の形の正の側の向き(紙の上)
fn across(wall: &Wall, label: f64) -> At {
    let (x, y) = paper_normal(wall.bearing);
    let sign = match wall.side {
        Some(side) if (side == Side::Plus) == is_plus(wall.bearing) => 1.0,
        Some(_) => -1.0,
        None => -label,
    };
    (sign * x, sign * y)
}

/// 壁の形が占める四角。形ごとに1つ。斜めの壁では、小さい四角の並び
fn wall_rects(b: &Building, paper: &Paper, wall: &Wall, [from, to]: [At; 2], label: f64) -> Vec<Rect> {
    let Some(spec) = b.wall_spec(&wall.spec) else { return Vec::new() };
    let (dx, dy) = across(wall, label);
    let at = |along: f64, away: f64| {
        (from.0 + (to.0 - from.0) * along + dx * away, from.1 + (to.1 - from.1) * along + dy * away)
    };
    let shapes = spec.element.symbol(&placement(b, wall), paper);
    shapes
        .iter()
        .flat_map(|shape| {
            let ([low, high], [start, end]) = (shape.extent(), shape.along());
            if wall.bearing.axis().is_some() {
                return vec![Rect::between(at(start, low), at(end, high))];
            }
            let middle = (low + high) / 2.0;
            labels::strip([at(start, middle), at(end, middle)], high - low)
        })
        .collect()
}

/// 集計表。通りから平行に引き出した線を折り、行の下線につなぐ。`origin` は通りの位置を返す。
fn table(
    c: &mut Canvas,
    f: Frame,
    groups: &[Group],
    stack: &Stack,
    shift: impl Fn(f64) -> f64,
    origin: impl Fn(&WallLine) -> f64,
) -> Result {
    if stack.lines.is_empty() {
        return Ok(());
    }
    let [name, length, quantity] = HEADS.map(|t| format!("strong({})", plain(SMALL_TEXT, t)));
    let heads = [("left", name), ("left", length), ("right", quantity)];
    for v in &stack.heads {
        c.row(f, shift(*v), HEADER, heads.clone())?;
    }
    for (l, center) in groups.iter().flat_map(|g| &g.lines).zip(&stack.lines) {
        let (v, h) = (shift(*center), row_height(l));
        // 倍率ごとに1行使い、通り名は最初の行、小計は最後の行にそろえる
        let last = l.groups.len().saturating_sub(1);
        let mut top = v - (h - PADDING) / 2.0;
        for (i, g) in l.groups.iter().enumerate() {
            let label = if i == 0 { plain(TEXT, &l.label) } else { String::from("[]") };
            let sum = if i == last {
                format!("strong({})", plain(TEXT, &floor_text(l.quantity.0, 1)))
            } else {
                String::from("[]")
            };
            let step = step(l, g);
            let line = top + step / 2.0;
            top += step;
            c.row(f, line, step, [("left", label), ("left", formula(g, l.slant).0), ("right", sum)])?;
        }
        let (line, under) = (origin(l), v + h / 2.0);
        let points = [
            (OVERRUN + LEADER_GAP - f.reach, line),
            (-f.bend - STUB[1], line),
            (-STUB[1], under),
            (f.width(), under),
        ];
        c.path(&points.map(|(u, v)| f.at(u, v)), LEADER)?;
    }
    Ok(())
}

/// 組ごとの合計と判定。値を壁量の列にそろえる。`origin` は平面の端の位置
fn total(c: &mut Canvas, groups: &[Group], stack: &Stack, f: Frame, origin: f64) -> Result {
    // 文字の大きさは表の通り名と壁量に合わせ、太さだけで目立たせる
    let strong = |t: &str| format!("strong({})", plain(TEXT, t));
    // 組が分かれていても、見出しの始まりをそろえる
    let widest = heading_width(groups);
    for (g, center) in groups.iter().zip(&stack.totals).filter(|(g, _)| !g.totals.is_empty()) {
        // 見出しは左揃えにしてまとめ、壁量の欄のすぐ前に寄せる
        let heading = |t: &Total| {
            let verdict = match t.verdict {
                None => return strong(&t.heading),
                Some(true) => strong("OK"),
                Some(false) => format!("text(fill: ng, {})", strong("NG")),
            };
            format!("{} + h({VERDICT_GAP}mm) + {verdict}", strong(&t.heading))
        };
        let headings: Vec<String> = g.totals.iter().map(heading).collect();
        let values: Vec<String> = g.totals.iter().map(|t| strong(&t.value)).collect();
        let [name, length, quantity] = f.fields;
        for (start, width, column, align, texts) in [
            (0.0, name + length, format!("{widest:.3}mm"), "left", headings),
            (name + length, quantity, "auto".into(), "right", values),
        ] {
            let body = format!(
                "grid(columns: {column}, rows: {TOTAL_LINE}mm, align: {align} + horizon, {})",
                texts.join(", ")
            );
            let at = f.at(start + width / 2.0, origin + center);
            let height = TOTAL_LINE * g.totals.len() as f64;
            c.cell(at, [width - 2.0 * SIDE, height], "right", f.up, &body)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(label: &str, multiplier: f64, length_cm: f64) -> WallLine {
        WallLine {
            direction: Direction::X,
            position: Mm(0.0),
            label: label.into(),
            groups: vec![MultiplierGroup { multiplier, formula: None, length_cm }],
            slant: None,
            quantity: bd_model::units::WallCm(multiplier * length_cm),
        }
    }

    fn group(lines: Vec<&WallLine>, totals: usize) -> Group<'_> {
        Group {
            center: None, lines, totals: (0..totals).map(|_| Total::new("必要壁量", "1.0")).collect()
        }
    }

    fn assert_near(found: &[f64], expected: &[f64]) {
        assert_eq!(found.len(), expected.len());
        assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9), "{found:?}");
    }

    #[test]
    fn rows_are_stacked_around_the_middle() {
        // 行の高さは 4.4、行の間は 2.2。合計欄は中央を決めるのに数えない
        let l = line("Y1", 2.5, 91.0);
        let rows = [group(vec![&l; 3], 3)];
        // 平面が短くても空きは変えず、両側へ同じだけはみ出す
        for (length, centers) in [(40.0, [13.4, 20.0, 26.6]), (10.0, [-1.6, 5.0, 11.6])] {
            let s = stack(length, &rows, &|v| v);
            assert_near(&s.lines, &centers);
            let end = centers[2] + 2.2 + TOTAL_GAP + 3.0 * TOTAL_LINE;
            assert_near(&[s.start, s.end], &[centers[0] - 2.2 - HEADER, end]);
        }
        assert!(stack(20.0, &[group(vec![], 0)], &|v| v).lines.is_empty());
    }

    /// 分数を組む行は、ほかの行より高くする
    #[test]
    fn rows_with_fractions_are_taller() {
        let plain = line("Y1", 2.5, 91.0);
        let slant = Some(Slant { angle: 26.565, share: 0.8 });
        let slanted = WallLine { slant, ..line("Y1+227.5", 4.5, 91_f64.hypot(45.5)) };
        assert_near(&[row_height(&plain), row_height(&slanted)], &[4.4, 7.5]);
        let (body, width) = formula(&slanted.groups[0], slant);
        assert!(body.contains("\"91.0²\"") && body.contains("\"91.0² + 45.5²\""), "{body}");
        assert!(width > typeset::width(SMALL_TEXT, false, "4.50 × 91.0² + 45.5²"));
        // 倍率の式の分数も、同じように横線で組む。分数のない行は低いままにする
        let mut mixed = line("Y1", 2.5, 91.0);
        let placed = |f: &str| MultiplierGroup { formula: Some(f.into()), ..mixed.groups[0].clone() };
        let (single, sum) = (placed("0.3/0.91"), placed("(2.50 + 0.3/0.91)"));
        let (body, _) = formula(&single, None);
        assert!(["\"0.3\"", "\"0.91\"", "\"× 91.0\""].iter().all(|x| body.contains(x)), "{body}");
        let (body, _) = formula(&sum, slant);
        assert!(["\"(2.50 +\"", "\") ×\"", "²\""].iter().all(|x| body.contains(x)), "{body}");
        mixed.groups.push(single);
        assert_near(&[row_height(&mixed)], &[3.1 + 6.2 + 1.3]);
        assert_eq!([22.75, 91.0, 30.333].map(centimeters), ["22.75", "91.0", "30.33"]);
    }

    /// 側端部分ごとの集計は、見出しと合計欄も含めて、それぞれの側端部分の中央に置く
    #[test]
    fn groups_are_placed_beside_their_sides() {
        let l = line("Y1", 2.5, 91.0);
        let near = |at: f64, g: Group<'static>| Group { center: Some(at), ..g };
        let l: &'static WallLine = Box::leak(Box::new(l));
        let groups = |at: [f64; 3]| {
            [near(at[0], group(vec![l], 3)), near(at[1], group(vec![], 1)), near(at[2], group(vec![l; 2], 3))]
        };
        let heights = [4.4, 11.0].map(|h| HEADER + h + TOTAL_GAP + 3.0 * TOTAL_LINE);
        let s = stack(100.0, &groups([10.0, 50.0, 90.0]), &|v| v);
        assert_near(
            &[s.start + heights[0] / 2.0, s.totals[1], s.end - heights[1] / 2.0],
            &[10.0, 50.0, 90.0],
        );
        assert_near(&s.heads, &[s.start + HEADER / 2.0, s.end - heights[1] + HEADER / 2.0]);
        // 平面が小さければ、重ならないだけの空きを保って両側へ分ける
        let s = stack(20.0, &groups([5.0, 10.0, 15.0]), &|v| v);
        assert_near(
            &[s.end - s.start, s.totals[1] - s.start],
            &[
                heights[0] + heights[1] + TOTAL_LINE + 2.0 * GROUP_GAP,
                heights[0] + GROUP_GAP + TOTAL_LINE / 2.0,
            ],
        );
        assert_near(&spread(&[0.0, 1.0, 50.0], &[10.0, 10.0, 10.0], 4.0), &[-6.5, 7.5, 50.0]);
    }

    #[test]
    fn narrow_dimensions_move_to_free_levels() {
        // 文字の幅は 910 と 120 が約 4.1 mm、1820 が約 5.3 mm
        assert_eq!(levels(&[0.0, 910.0, 2730.0], 0.01, 6.0), [0, 0]);
        // 1.2 mm しかない間隔が続くと、空いている段へ順に送り、空けば戻る
        assert_eq!(levels(&[0.0, 120.0, 240.0, 360.0, 480.0, 600.0], 0.01, 6.0), [1, 2, 3, 4, 1]);
        assert!(levels(&[0.0], 0.01, 6.0).is_empty());
        assert_eq!((length_text(910.0), length_text(1212.34)), ("910".into(), "1212.3".into()));
    }

    #[test]
    fn guides_at_both_ends_reach_the_total() {
        let dims = |held: &[f64], below| Dimensions::new(held.to_vec(), &[], 0.01, 1.0, below, 3.5);
        for below in [true, false] {
            let d = dims(&[0.0, 910.0, 2730.0], below);
            assert!(d.total > d.line);
            assert_eq!([0.0, 910.0, 2730.0].map(|v| d.reach(v)), [d.total, d.line, d.total]);
            // 全体の寸法線がなければ、その先へ延ばさない
            let d = dims(&[0.0, 910.0], below);
            assert_eq!([0.0, 910.0].map(|v| d.reach(v)), [d.line; 2]);
        }
    }

    #[test]
    fn close_names_move_to_outer_levels() {
        assert_eq!(bubble_levels([0.0, 6.0, 12.0].into_iter(), BUBBLE), [0, 0, 0]);
        assert_eq!(bubble_levels([0.0, 4.55, 9.1, 13.65].into_iter(), BUBBLE), [0, 1, 0, 1]);
        assert_eq!(bubble_levels([0.0, 1.0, 2.0, 8.0].into_iter(), BUBBLE), [0, 1, 2, 0]);
    }

    #[test]
    fn guides_leave_room_for_labels() {
        assert_eq!(without(0.0, 10.0, &[]), [[0.0, 10.0]]);
        assert_eq!(without(0.0, 10.0, &[[2.0, 4.0], [3.0, 5.0]]), [[0.0, 2.0], [5.0, 10.0]]);
        // 端にかかる空きと、範囲の外の空き
        assert_eq!(without(0.0, 10.0, &[[-3.0, -1.0], [-1.0, 1.0], [9.0, 12.0]]), [[1.0, 9.0]]);
        assert_eq!(without(0.0, 10.0, &[[12.0, 14.0]]), [[0.0, 10.0]]);
    }

    #[test]
    fn fields_follow_the_longest_text() {
        let (short, long) = (line("X1", 2.5, 91.0), line("X4+455", 2.5, 91.0));
        let [name, length, quantity] = fields(&[group(vec![&short], 0)]);
        assert_eq!(fields(&[]), [name, length, quantity]);
        let wide = fields(&[group(vec![&short, &long], 0)]);
        assert!(wide[0] > name + 3.0 && wide[1..] == [length, quantity]);
        let wide = fields(&[group(vec![&short, &line("X1", 2.5, 1_234_567_890_123.4)], 0)]);
        assert!(wide[0] == name && wide[1] > length && wide[2] > quantity);

        // 合計欄の見出しは、壁量の欄にかからない
        let j = Judgement {
            storey: 1,
            direction: Direction::X,
            seismic: bd_model::units::WallCm(0.0),
            wind: bd_model::units::WallCm(0.0),
            required: bd_model::units::WallCm(880.0),
            slanted: bd_model::units::WallCm(0.0),
            existing: bd_model::units::WallCm(1_234_567.8),
            sufficiency: Some(1.24),
            sufficiency_text: "1.24".into(),
            ok: true,
        };
        let wide = fields(&[Group { center: None, lines: vec![&short], totals: totals(&j).into() }]);
        assert!(wide[0] + wide[1] >= typeset::width(TEXT, true, "X方向の存在壁量合計") + 2.0 * SIDE);
        assert!(wide[2] >= typeset::width(TEXT, true, "1234567.8") + 2.0 * SIDE);
    }

    #[test]
    fn leaders_bend_wider_for_far_rows() {
        assert_eq!(bend([(0.0, 1.0)].into_iter()), 3.5);
        assert_eq!(bend([(0.0, 1.0), (30.0, 18.0)].into_iter()), 6.0);
        assert_eq!(bend([(0.0, 50.0)].into_iter()), 7.5);
    }
}

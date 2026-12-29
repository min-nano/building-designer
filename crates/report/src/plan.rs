//! 耐力壁の図と、図のまわりの集計表。Typst の図形で描く。
//!
//! X方向の壁は Y通りの並びで図の右に、Y方向の壁は X通りの並びで図の上に、横向きで集計する。
//! 最後の行の先に方向ごとの合計を置き、壁量の列にそろえる。値は [`bd_wood::WallLine`] のもので、ここでは計算しない。

mod area;
mod projection;

pub use area::area_plan;
pub use projection::projection_plan;

use crate::direction;
use crate::labels::{self, Rect, Request};
use crate::typeset::{self, text};
use bd_model::shape::placement;
use bd_model::units::Mm;
use bd_model::wall::{Paper, Placement, Shape, WallElement};
use bd_model::{Building, Direction, EPS_MM, LineWidth, Point, SectionShape, Side, Wall};
use bd_wood::{Judgement, MultiplierGroup, Segment, WallLine, WallQuantity, ceil_text, floor_text};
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
/// 通りと通りの間の空き(約0.7行分)。平面の長さに収まらなくても狭めず、はみ出させる
const SPACING: f64 = 2.2;
/// 合計欄(合計、必要壁量、壁量充足率)の1行の高さと全体の高さ
const TOTAL_LINE: f64 = 3.9;
const TOTAL: f64 = TOTAL_LINE * 3.0;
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
/// 形と記号の文字の間 mm
const CLEARANCE: f64 = 0.2;

type At = (f64, f64);

/// 縮尺 1/`scale` で描いた図。平面は縮尺どおりに描き、集計表と文字だけを、用紙に収まるように縮める
pub fn plan(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> String {
    let fit = fit(b, w, storey, scale);
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut s, b, w, storey, &Layout::new(b, w, storey, scale, fit));
    s
}

/// 図の縮尺の分母。どの階も同じにする。入力で選んだ縮尺が用紙に収まらなければ、理由を返す
pub fn scale(b: &Building, w: &WallQuantity) -> std::result::Result<u32, String> {
    let smallest = |scale: u32| (0..b.storeys.len()).map(|i| fit(b, w, i, scale)).fold(1.0, f64::min);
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
fn fit(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> f64 {
    let [width, height] = b.report.paper.size;
    let room = [width - 2.0 * MARGIN[0], height - MARGIN[1] - MARGIN[2] - CAPTION];
    let fits = |fit: f64| {
        let size = Layout::new(b, w, storey, scale, fit).size;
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
    l.groups.len() as f64 * LINE + PADDING
}

/// 行を同じ間隔で並べ、全体の中央を平面の長さ `length` の中央に置く。行の中心を返す
fn stack(length: f64, sizes: &[f64]) -> Vec<f64> {
    let (rows, gaps) = (sizes.iter().sum::<f64>(), sizes.len().saturating_sub(1) as f64);
    let mut top = (length - rows - SPACING * gaps) / 2.0;
    let center = |h: &f64| {
        let center = top + h / 2.0;
        top += h + SPACING;
        center
    };
    sizes.iter().map(center).collect()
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
    let mut all: Vec<f64> = columns.chain(ends).collect();
    all.sort_by(f64::total_cmp);
    all.dedup_by(|a, b| (*a - *b).abs() < EPS_MM);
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

    /// 基準線か寸法補助線。縦か横に引き、壁の記号の文字の所は空ける
    fn guide(&mut self, a: At, b: At, labels: &[Label]) -> Result {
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
            self.line(split((start, across)), split((end, across)), GRID)?;
        }
        Ok(())
    }

    /// 縁のない塗り
    fn fill(&mut self, points: &[At], color: &str) -> Result {
        let points: Vec<String> = points.iter().map(|p| format!("({:.3}mm, {:.3}mm)", p.0, p.1)).collect();
        writeln!(self.s, "place(polygon(fill: rgb(\"{color}\"), {}))", points.join(", "))
    }

    /// 寸法線の端の点
    fn dot(&mut self, (x, y): At) -> Result {
        const R: f64 = 0.35;
        writeln!(self.s, "place(dx: {:.3}mm, dy: {:.3}mm, circle(radius: {R}mm, fill: black))", x - R, y - R)
    }

    /// 丸で囲んだ通り名
    fn bubble(&mut self, (x, y): At, diameter: f64, label: &str) -> Result {
        let (r, stroke) = (diameter / 2.0, self.stroke(DIMENSION_PEN));
        writeln!(
            self.s,
            "place(dx: {:.3}mm, dy: {:.3}mm, circle(radius: {r}mm, fill: white, stroke: {stroke}))",
            x - r,
            y - r
        )?;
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
                let stroke = self.stroke(pen);
                writeln!(
                    self.s,
                    "place(dx: {:.3}mm, dy: {:.3}mm, circle(radius: {dx:.3}mm, fill: white, stroke: {stroke}))",
                    x - dx,
                    y - dx
                )?;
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
fn draw_shapes(c: &mut Canvas, shapes: &[Shape], from: At, to: At, across: At) -> Result {
    let at = |[along, away]: [f64; 2]| {
        (
            from.0 + (to.0 - from.0) * along + across.0 * away,
            from.1 + (to.1 - from.1) * along + across.1 * away,
        )
    };
    let path = |points: &[[f64; 2]]| points.iter().map(|p| at(*p)).collect::<Vec<At>>();
    for shape in shapes {
        match shape {
            Shape::Polygon(width, p) => c.polygon(&path(p), "none", Pen(*width, WALL, Dash::Solid))?,
            Shape::Fill(p) => c.fill(&path(p), WALL)?,
            Shape::Line(width, p) => c.path(&path(p), Pen(*width, WALL, Dash::Solid))?,
            Shape::Circle(width, center, r) => {
                let stroke = c.stroke(Pen(*width, WALL, Dash::Solid));
                let (x, y) = at(*center);
                writeln!(
                    c.s,
                    "place(dx: {:.3}mm, dy: {:.3}mm, circle(radius: {r:.3}mm, fill: white, stroke: {stroke}))",
                    x - r,
                    y - r
                )?;
            }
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
    let _ = draw_shapes(&mut c, &shapes, from, to, (0.0, -1.0));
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

/// 倍率 × 長さの欄の文字
fn formula(g: &MultiplierGroup) -> String {
    format!("{} × {}", floor_text(g.multiplier, 2), floor_text(g.length_cm, 1))
}

/// 合計欄の見出しと値
fn total_texts(j: &Judgement) -> [(String, String); 3] {
    [
        (format!("{}方向の存在壁量合計", direction(j.direction)), floor_text(j.existing.0, 1)),
        ("必要壁量".into(), ceil_text(j.required.0, 1)),
        ("壁量充足率".into(), j.sufficiency_text.clone()),
    ]
}

fn judgement(w: &WallQuantity, storey: usize, d: Direction) -> Option<&Judgement> {
    w.judgements.iter().find(|j| j.storey == storey + 1 && j.direction == d)
}

/// 集計表の3つの欄の幅 mm。左右の余白を含む
fn fields(lines: &[&WallLine], total: Option<&Judgement>) -> [f64; 3] {
    let small = |t: &str| typeset::width(SMALL_TEXT, false, t);
    let strong = |t: &str| typeset::width(TEXT, true, t);
    let [mut name, mut length, mut quantity] = HEADS.map(|t| typeset::width(SMALL_TEXT, true, t));
    for l in lines {
        name = name.max(typeset::width(TEXT, false, &l.label));
        length = l.groups.iter().map(|g| small(&formula(g))).fold(length, f64::max);
        quantity = quantity.max(strong(&floor_text(l.quantity.0, 1)));
    }
    // 合計欄の値は壁量の欄、見出しは壁量の欄より前に収める。表のほうが狭ければ、真ん中の欄を広げる
    let mut heading: f64 = 0.0;
    if let Some(j) = total {
        let texts = total_texts(j);
        quantity = texts.iter().map(|t| strong(&t.1)).fold(quantity, f64::max);
        heading = texts.iter().map(|t| strong(&t.0)).fold(0.0, f64::max);
        heading = heading.max(strong(&texts[2].0) + VERDICT_GAP + strong("NG")) + SLACK + 2.0 * SIDE;
    }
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
            c.guide((center.0, top - OVERRUN), (center.0, center.1 - dims_x.bubble / 2.0), labels)?;
            bubbles.push((center, dims_x.bubble, &l.label));
        }
        for (l, level) in b.grid_y.iter().zip(&dims_y.names) {
            let center = (left - dims_y.name(*level), top + (y1 - l.position.0) * k);
            c.guide((center.0 + dims_y.bubble / 2.0, center.1), (left + width + OVERRUN, center.1), labels)?;
            bubbles.push((center, dims_y.bubble, &l.label));
        }
        for (center, diameter, label) in bubbles {
            c.bubble(center, diameter, label)?;
        }
        // 通り芯にない柱と壁の端にも、基準線と同じように反対側まで補助線を引く。こちらは寸法線で止める
        let off =
            |grid: &[bd_model::GridLine], v: f64| grid.iter().all(|g| (g.position.0 - v).abs() >= EPS_MM);
        for at in dims_x.held.iter().filter(|x| off(&b.grid_x, **x)) {
            let x = left + (at - x0) * k;
            c.guide((x, top - OVERRUN), (x, top + height + dims_x.reach(*at)), labels)?;
        }
        for at in dims_y.held.iter().filter(|y| off(&b.grid_y, **y)) {
            let y = top + (y1 - at) * k;
            c.guide((left + width + OVERRUN, y), (left - dims_y.reach(*at), y), labels)?;
        }
        dims_x.draw(c, |x, away| (left + (x - x0) * k, top + height + away))?;
        dims_y.draw(c, |y, away| (left - away, top + (y1 - y) * k))?;
        Ok(())
    }
}

/// 通り芯と床がすべて入る範囲。X方向とY方向の、小さい方と大きい方
fn plan_range(b: &Building, storey: usize) -> [(f64, f64); 2] {
    let corners = || b.storey_floors(storey).flat_map(|f| &f.outline);
    let range = |grid: &[bd_model::GridLine], of: fn(&Point) -> f64| {
        let all = grid.iter().map(|g| g.position.0).chain(corners().map(of));
        all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))
    };
    [range(&b.grid_x, |p| p.x.0), range(&b.grid_y, |p| p.y.0)]
}

/// 図の割り付け。長さは、集計表と文字を縮める前の紙の上の mm
struct Layout<'w> {
    fit: f64,
    paper: Paper,
    plane: Plane,
    /// 上と右の集計表の行と、その中心
    columns: (Vec<&'w WallLine>, Vec<f64>),
    rows: (Vec<&'w WallLine>, Vec<f64>),
    above: Frame,
    beside: Frame,
    /// 上の合計の横の位置と、右の合計の縦の位置
    totals: At,
    size: [f64; 2],
}

impl<'w> Layout<'w> {
    fn new(b: &Building, w: &'w WallQuantity, storey: usize, scale: u32, fit: f64) -> Self {
        let [(x0, x1), (y0, y1)] = plan_range(b, storey);
        let k = 1.0 / (f64::from(scale) * fit);
        let paper = Paper::new(k, fit);
        let (width, height) = ((x1 - x0) * k, (y1 - y0) * k);

        // 平面の左上を原点として行の位置を決め、あとで全体をずらす
        let of = |d| w.lines[storey].iter().filter(move |l| l.direction == d);
        let columns: Vec<&WallLine> = of(Direction::Y).collect();
        // 紙の上では Y の大きい通りが上に来る
        let rows: Vec<&WallLine> = of(Direction::X).rev().collect();
        let place = |lines: &[&WallLine], length: f64, to: &dyn Fn(f64) -> f64| {
            let sizes: Vec<f64> = lines.iter().map(|l| row_height(l)).collect();
            // 1つの表に見えるように、通りの位置によらず平面の中央にまとめる
            let centers = stack(length, &sizes);
            let ends = lines
                .iter()
                .zip(centers.iter().zip(&sizes))
                .map(|(l, (c, h))| (to(l.position.0), c + h / 2.0));
            let bend = bend(ends);
            let first = centers.first().map_or(0.0, |c| c - sizes[0] / 2.0);
            let last = centers.last().map_or(0.0, |c| c + sizes[sizes.len() - 1] / 2.0);
            (centers, first, last, bend)
        };
        let header = LINE + PADDING;
        let (xs, xs_first, xs_last, bend_above) = place(&columns, width, &|v| (v - x0) * k);
        let (ys, ys_first, ys_last, bend_beside) = place(&rows, height, &|v| (y1 - v) * k);

        // 寸法線と通り名は、壁に添える記号より外側に書く
        let margin = |d: Direction| {
            let of = w.segments[storey].iter().filter(move |s| s.direction == d);
            of.map(|s| symbol_offset(reach(b, &paper, storey, s, false, true)) + LABEL / 2.0 + 1.5)
                .fold(3.5, f64::max)
        };
        let dims_y =
            Dimensions::new(held(b, storey, |p| p.y.0), &b.grid_y, k, fit, false, margin(Direction::Y));
        let dims_x =
            Dimensions::new(held(b, storey, |p| p.x.0), &b.grid_x, k, fit, true, margin(Direction::X));
        let left = dims_y.end().max(header - xs_first);
        let bottom = dims_x.end();
        let right = left + width + STUB[0] + bend_beside + STUB[1];
        // 右の集計表の見出しは平面より上に出るので、上の集計表をその分だけ離す
        let gap_above = (STUB[0] + bend_above + STUB[1]).max(header - ys_first + CLEAR);
        let beside = Frame {
            start: right,
            reach: right - left - width,
            bend: bend_beside,
            fields: fields(&rows, judgement(w, storey, Direction::X)),
            up: false,
        };
        let above = Frame {
            start: 0.0,
            reach: gap_above,
            bend: bend_above,
            fields: fields(&columns, judgement(w, storey, Direction::Y)),
            up: true,
        };
        // 上の集計表は、紙の上端から表の幅だけ下がった所から上へ延びる
        let above = Frame { start: above.width(), ..above };
        let top = above.start + gap_above;
        // 合計は、最後の行のすぐ先に置く
        let (total_x, total_y) = (left + xs_last + TOTAL_GAP, top + ys_last + TOTAL_GAP);
        let size =
            [(right + beside.width()).max(total_x + TOTAL), (top + height + bottom).max(total_y + TOTAL)];
        Self {
            fit,
            paper,
            plane: Plane { k, origin: (x0, y1), corner: (left, top), plan: [width, height], dims_x, dims_y },
            columns: (columns, xs),
            rows: (rows, ys),
            above,
            beside,
            totals: (total_x, total_y),
            size,
        }
    }
}

fn draw(s: &mut String, b: &Building, w: &WallQuantity, storey: usize, layout: &Layout) -> Result {
    let walls: Vec<&Wall> = b.storey_walls(storey).collect();
    let Layout { fit, paper, plane, columns: (columns, xs), rows: (rows, ys), above, beside, .. } = layout;
    let Plane { k, origin: (x0, y1), corner: (left, top), plan: [width, height], .. } = *plane;
    let ((total_x, total_y), size) = (layout.totals, layout.size);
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
    table(&mut c, *beside, rows, ys, |v| top + v, |l| top + (y1 - l.position.0) * k)?;
    table(&mut c, *above, columns, xs, |v| left + v, |l| left + (l.position.0 - x0) * k)?;

    // 記号の文字を添える側。平面の端にある壁では外側、ほかでは平面の中央に近い側。紙の上の向きで返す
    let label_side = |direction: Direction, (x, y): At| {
        let (v, start, length) = if direction == Direction::Y { (x, left, width) } else { (y, top, height) };
        let (low, edge) = (v < start + length / 2.0, v < start + 0.1 || v > start + length - 0.1);
        if low == edge { -1.0 } else { 1.0 }
    };
    let mut fixed: Vec<Rect> = Vec::new();
    for (position, shape) in b.columns_on_plan(storey) {
        fixed.push(Rect::around(at(position), shape.bounds().map(|v| paper.column(v.0))));
    }
    for wall in &walls {
        let ends = [at(wall.from), at(wall.to)];
        fixed.extend(wall_rects(b, paper, wall, ends, label_side(wall.direction, ends[0])));
    }
    let mut texts = Vec::new();
    let mut requests = Vec::new();
    for segment in &w.segments[storey] {
        let up = segment.direction == Direction::Y;
        let middle = (segment.span[0] + segment.span[1]) / 2.0;
        let (x, y) = if up {
            at(Point { x: segment.position, y: Mm(middle) })
        } else {
            at(Point { x: Mm(middle), y: segment.position })
        };
        // 重なっている要素の記号は A+B と並べる。縦の壁では、寸法と同じく下から上へ読む向きにする
        let t = segment.symbols.join("+");
        let long = typeset::width(LABEL_TEXT, false, &t) + 0.8;
        let size = if up { [LABEL, long] } else { [long, LABEL] };
        let t = plain(LABEL_TEXT, &t);
        let t = if up { format!("rotate(-90deg, reflow: true, {t})") } else { t };
        let away = label_side(segment.direction, (x, y));
        // 紙の上では Y の正の側が上になる
        let toward = if up { away > 0.0 } else { away < 0.0 };
        let distance = [(toward, true), (!toward, false)]
            .map(|(toward, usual)| symbol_offset(reach(b, paper, storey, segment, toward, usual)));
        let span = (segment.span[1] - segment.span[0]) * k;
        requests.push(Request { size, middle: (x, y), up, span, away, distance });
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
    for outline in b.storey_floors(storey).flat_map(|f| b.floor_parts(f)) {
        c.fill(&outline.iter().map(|p| at(*p)).collect::<Vec<_>>(), FLOOR)?;
    }
    for (position, shape) in b.columns_on_plan(storey) {
        c.column(at(position), shape, shape.bounds().map(|v| paper.column(v.0)))?;
    }
    plane.guides(&mut c, b, &labels)?;
    // 筋かいなどは、面材の上に重ねる
    let (faces, inner): (Vec<&Wall>, Vec<&Wall>) = walls.into_iter().partition(|w| w.side.is_some());
    for wall in faces.into_iter().chain(inner) {
        wall_shape(
            &mut c,
            b,
            paper,
            wall,
            [at(wall.from), at(wall.to)],
            label_side(wall.direction, at(wall.from)),
        )?;
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }

    total(&mut c, w, storey, Direction::Y, *above, total_x)?;
    total(&mut c, w, storey, Direction::X, *beside, total_y)?;
    writeln!(c.s, "}}))")
}

/// 壁の要素1つ。`label` は記号の文字を添える側
fn wall_shape(
    c: &mut Canvas,
    b: &Building,
    paper: &Paper,
    wall: &Wall,
    [from, to]: [At; 2],
    label: f64,
) -> Result {
    let Some(spec) = b.wall_spec(&wall.spec) else { return Ok(()) };
    draw_shapes(c, &spec.element.symbol(&placement(b, wall), paper), from, to, across(wall, label))
}

/// 壁の形の正の側の向き(紙の上)
fn across(wall: &Wall, label: f64) -> At {
    let vertical = wall.direction == Direction::Y;
    let across = match wall.side {
        // 紙の上では Y の正の側が上になる
        Some(side) if (side == Side::Plus) == vertical => 1.0,
        Some(_) => -1.0,
        None => -label,
    };
    if vertical { (across, 0.0) } else { (0.0, across) }
}

/// 壁の形が占める四角。形ごとに1つ
fn wall_rects(b: &Building, paper: &Paper, wall: &Wall, [from, to]: [At; 2], label: f64) -> Vec<Rect> {
    let Some(spec) = b.wall_spec(&wall.spec) else { return Vec::new() };
    let (dx, dy) = across(wall, label);
    let at = |along: f64, away: f64| {
        (from.0 + (to.0 - from.0) * along + dx * away, from.1 + (to.1 - from.1) * along + dy * away)
    };
    let shapes = spec.element.symbol(&placement(b, wall), paper);
    shapes
        .iter()
        .map(|shape| {
            let ([low, high], [start, end]) = (shape.extent(), shape.along());
            Rect::between(at(start, low), at(end, high))
        })
        .collect()
}

/// 集計表。通りから平行に引き出した線を折り、行の下線につなぐ。`origin` は通りの位置を返す。
fn table(
    c: &mut Canvas,
    f: Frame,
    lines: &[&WallLine],
    centers: &[f64],
    shift: impl Fn(f64) -> f64,
    origin: impl Fn(&WallLine) -> f64,
) -> Result {
    let Some((first, line)) = centers.first().zip(lines.first()) else { return Ok(()) };
    let header = LINE + PADDING;
    let top = shift(*first) - row_height(line) / 2.0;
    let [name, length, quantity] = HEADS.map(|t| format!("strong({})", plain(SMALL_TEXT, t)));
    let heads = [("left", name), ("left", length), ("right", quantity)];
    c.row(f, top - header / 2.0, header, heads)?;
    for (l, center) in lines.iter().zip(centers) {
        let (v, h) = (shift(*center), row_height(l));
        // 倍率ごとに1行使い、通り名は最初の行、小計は最後の行にそろえる
        let last = l.groups.len().saturating_sub(1);
        for (i, g) in l.groups.iter().enumerate() {
            let label = if i == 0 { plain(TEXT, &l.label) } else { String::from("[]") };
            let sum = if i == last {
                format!("strong({})", plain(TEXT, &floor_text(l.quantity.0, 1)))
            } else {
                String::from("[]")
            };
            let line = v + (i as f64 - last as f64 / 2.0) * LINE;
            c.row(
                f,
                line,
                LINE,
                [("left", label), ("left", plain(SMALL_TEXT, &formula(g))), ("right", sum)],
            )?;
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

/// 方向ごとの合計と判定。値を壁量の列にそろえる。`top` は合計の行の始まり
fn total(c: &mut Canvas, w: &WallQuantity, storey: usize, d: Direction, f: Frame, top: f64) -> Result {
    let Some(j) = judgement(w, storey, d) else { return Ok(()) };
    // 文字の大きさは表の通り名と壁量に合わせ、太さだけで目立たせる
    let strong = |t: &str| format!("strong({})", plain(TEXT, t));
    let verdict = if j.ok { strong("OK") } else { format!("text(fill: ng, {})", strong("NG")) };
    // 見出しは左揃えにしてまとめ、壁量の欄のすぐ前に寄せる
    let texts = total_texts(j);
    let mut headings = texts.each_ref().map(|t| strong(&t.0));
    let _ = write!(headings[2], " + h({VERDICT_GAP}mm) + {verdict}");
    let values = texts.each_ref().map(|t| strong(&t.1));
    let [name, length, quantity] = f.fields;
    for (start, width, align, texts) in
        [(0.0, name + length, "left", headings), (name + length, quantity, "right", values)]
    {
        let body = format!("grid(rows: {TOTAL_LINE}mm, align: {align} + horizon, {})", texts.join(", "));
        let center = f.at(start + width / 2.0, top + TOTAL / 2.0);
        c.cell(center, [width - 2.0 * SIDE, TOTAL], "right", f.up, &body)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_stacked_around_the_middle() {
        let sizes = [4.0, 8.0, 4.0];
        // 高さ 16 と、空き 2.2 が2つ
        // 平面が短くても空きは変えず、両側へ同じだけはみ出す
        for (length, centers) in [(40.0, [11.8, 20.0, 28.2]), (10.0, [-3.2, 5.0, 13.2])] {
            let c = stack(length, &sizes);
            for (a, b) in c.iter().zip(centers) {
                assert!((a - b).abs() < 1e-9, "{c:?}");
            }
        }
        assert!(stack(20.0, &[]).is_empty());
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
        let line = |label: &str, multiplier, length_cm| WallLine {
            direction: Direction::X,
            position: Mm(0.0),
            label: label.into(),
            groups: vec![MultiplierGroup { multiplier, length_cm }],
            quantity: bd_model::units::WallCm(multiplier * length_cm),
        };
        let (short, long) = (line("X1", 2.5, 91.0), line("X4+455", 2.5, 91.0));
        let [name, length, quantity] = fields(&[&short], None);
        assert_eq!(fields(&[], None), [name, length, quantity]);
        let wide = fields(&[&short, &long], None);
        assert!(wide[0] > name + 3.0 && wide[1..] == [length, quantity]);
        let wide = fields(&[&short, &line("X1", 2.5, 1_234_567_890_123.4)], None);
        assert!(wide[0] == name && wide[1] > length && wide[2] > quantity);

        // 合計欄の見出しは、壁量の欄にかからない
        let total = Judgement {
            storey: 1,
            direction: Direction::X,
            seismic: bd_model::units::WallCm(0.0),
            wind: bd_model::units::WallCm(0.0),
            required: bd_model::units::WallCm(880.0),
            existing: bd_model::units::WallCm(1_234_567.8),
            sufficiency: Some(1.24),
            sufficiency_text: "1.24".into(),
            ok: true,
        };
        let wide = fields(&[&short], Some(&total));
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

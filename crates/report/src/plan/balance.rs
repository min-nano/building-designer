//! 壁の配置(四分割法)の図と、側端部分ごとの表。値は [`bd_wood::Balance`] のもので、ここでは計算しない。

use super::area::{DIVISION, ROW, TABLE_GAP, ends, label, mark, plane_of};
use super::*;
use bd_model::Rectangle;
use bd_wood::{Balance, BalanceSide, meters};

/// 側端部分の床の色
const SIDE_FLOOR: &str = "#e9d8b8";
/// 端から 1/4 の線
const QUARTER: Pen = Pen(LineWidth::Medium, "#000000", Dash::Chain);
/// 1/4 の線が、平面の端から寸法線の側へ出る長さ mm
const MARK_GAP: f64 = 3.0;
/// 側端部分の表どうしの間 mm
const GAP: f64 = 5.0;

/// 紙の上の並び。平面図で上から、左から
pub fn on_paper(x: &Balance) -> [&BalanceSide; 2] {
    let [low, high] = &x.sides;
    if x.direction == Direction::X { [high, low] } else { [low, high] }
}

fn count(x: &Balance) -> usize {
    x.sides.iter().map(|s| s.parts.len()).sum()
}

/// 縮尺 1/`scale` の図と表。表は、用紙に収まれば図の右に、収まらなければ図の下に置く。符号は図を通した番号にする。
/// 返すのは、改ページで分けない部分と、図の下に続く表(右に置いたときは空)
pub fn balance_plan(b: &Building, all: &[Balance], index: usize, scale: u32) -> [String; 2] {
    let x = &all[index];
    let held: Vec<[Vec<f64>; 2]> = all.iter().map(positions).collect();
    let (plane, size) = plane_of(b, &held, index, scale);
    let first = all[..index].iter().map(count).sum();
    let mut figure = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut figure, b, x, first, &plane, size, scale);
    let [one, other] = on_paper(x);
    let sides = [(one, first), (other, first + one.parts.len())].map(|(side, first)| Table::new(side, first));
    let widths = [0, 1, 2].map(|i| sides[0].widths[i].max(sides[1].widths[i]));
    let tables = sides.each_ref().map(|t| t.typst(widths));
    let [width, height] = b.report.paper.size;
    let rows: usize = sides.iter().map(|t| t.rows.len() + 4).sum();
    let beside = size[0] + TABLE_GAP + widths.iter().sum::<f64>() <= width - 2.0 * MARGIN[0]
        && rows as f64 * ROW + GAP <= height - MARGIN[1] - MARGIN[2] - 2.0 * CAPTION;
    if beside {
        let tables = format!("grid(row-gutter: {GAP}mm, {})", tables.join(", "));
        let both =
            format!("#grid(columns: 2, column-gutter: {TABLE_GAP}mm, align: horizon, {figure}, {tables})");
        [both, String::new()]
    } else {
        [format!("#{figure}"), format!("#{}\n\n#{}\n", tables[0], tables[1])]
    }
}

/// 寸法を押さえる位置。側端部分の長方形の端と、屋内の範囲の両端、1/4 の線
fn positions(x: &Balance) -> [Vec<f64>; 2] {
    let parts: Vec<Rectangle> = x.sides.iter().flat_map(|s| s.parts.iter().copied()).collect();
    let [low, high] = x.sides.each_ref().map(|s| s.half.at.0);
    let quarter = (high - low) / 2.0;
    let across = [low - quarter, low, high, high + quarter];
    let of = |k: usize| {
        let is_across = (k == 0) == (x.direction == Direction::Y);
        ends(&parts, if k == 0 { |p| p.x.0 } else { |p| p.y.0 }, if is_across { &across } else { &[] })
    };
    [of(0), of(1)]
}

fn draw(
    s: &mut String,
    b: &Building,
    x: &Balance,
    first: usize,
    plane: &Plane,
    size: [f64; 2],
    scale: u32,
) -> Result {
    let storey = x.storey - 1;
    let paper = Paper::new(1.0 / f64::from(scale), 1.0);
    let parts: Vec<&Rectangle> = on_paper(x).into_iter().flat_map(|s| &s.parts).collect();
    let labels: Vec<Label> =
        parts.iter().enumerate().map(|(i, r)| label(plane, r, &mark(first + i))).collect();
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    let floor = b.enclosure.iter().flat_map(|e| &e.storeys[storey].floor_parts);
    for (r, color) in floor.map(|r| (r, FLOOR)).chain(parts.iter().map(|r| (*r, SIDE_FLOOR))) {
        c.fill(&r.corners().map(|p| plane.at(p)), color)?;
    }
    for (position, size) in b.columns_on_plan(storey) {
        c.column(plane.at(position), size.map(|v| paper.column(v.0)))?;
    }
    plane.guides(&mut c, b, &labels)?;
    // 1つだけなら、色と 1/4 の線で範囲が分かる
    let divided = x.sides.iter().filter(|s| s.parts.len() > 1).flat_map(|s| &s.parts);
    for r in divided {
        c.polygon(&r.corners().map(|p| plane.at(p)), "none", DIVISION)?;
    }
    let ((left, top), [width, height]) = (plane.corner, plane.plan);
    for side in &x.sides {
        let at = plane.at(Point { x: side.half.at, y: side.half.at });
        let ends = if x.direction == Direction::X {
            [(left - MARK_GAP, at.1), (left + width + OVERRUN, at.1)]
        } else {
            [(at.0, top - OVERRUN), (at.0, top + height + MARK_GAP)]
        };
        c.line(ends[0], ends[1], QUARTER)?;
    }
    let walls = b.storey_walls(storey).filter(|w| w.direction == x.direction);
    let (faces, inner): (Vec<&Wall>, Vec<&Wall>) = walls.partition(|w| w.side.is_some());
    for wall in faces.into_iter().chain(inner) {
        let ends = [plane.at(wall.from), plane.at(wall.to)];
        wall_shape(&mut c, b, &paper, wall, ends, plane.label_side(wall.direction, ends[0]))?;
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

/// 側端部分1つの表
struct Table {
    heads: [String; 3],
    rows: Vec<[String; 3]>,
    area: String,
    /// 範囲にある耐力壁の、通りごとの壁量
    walls: String,
    /// 欄の幅 mm
    widths: [f64; 3],
}

impl Table {
    fn new(side: &BalanceSide, first: usize) -> Self {
        let part = |(i, r): (usize, &Rectangle)| {
            let [x, y] = r.size().map(meters);
            [mark(first + i), format!("{x} × {y}"), format!("{:.4}", r.area().0)]
        };
        let rows: Vec<[String; 3]> = side.parts.iter().enumerate().map(part).collect();
        let heads = [side.name, "幅 [m] × 奥行 [m]", "面積 [m²]"].map(String::from);
        let area = format!("{:.4}", side.area.0);
        let walls: Vec<String> =
            side.lines.iter().map(|(name, v)| format!("{name}: {}", floor_text(v.0, 1))).collect();
        let walls = if walls.is_empty() { "なし".into() } else { walls.join("、") };
        let mut widths = [0, 1, 2].map(|i| {
            let body = rows.iter().map(|r| typeset::width(TEXT, false, &r[i]));
            body.fold(typeset::width(SMALL_TEXT, true, &heads[i]), f64::max) + FIELD_GAP
        });
        widths[2] = widths[2].max(typeset::width(TEXT, true, &area) + FIELD_GAP);
        // 通りの多い壁の行は折り返す
        Self { heads, rows, area, walls, widths }
    }

    fn typst(&self, widths: [f64; 3]) -> String {
        let [a, b, c] = widths;
        let line = format!("{}mm + rgb(\"{}\")", LEADER.0.mm(), LEADER.1);
        let mut s = format!(
            "table(columns: ({a:.3}mm, {b:.3}mm, {c:.3}mm), inset: (x: {SIDE}mm, y: 1.2mm), align: (left + horizon, left + horizon, right + horizon),\nstroke: (x, y) => if 0 < y and y <= {} {{ (bottom: {line}) }},\n",
            self.rows.len()
        );
        // String への書き込みは失敗しない
        let _ =
            writeln!(s, "table.header({}),", self.heads.each_ref().map(|t| plain(SMALL_TEXT, t)).join(", "));
        for row in &self.rows {
            let _ = writeln!(s, "{},", row.each_ref().map(|t| plain(TEXT, t)).join(", "));
        }
        let strong = |t: &str| format!("strong({})", plain(TEXT, t));
        let _ = writeln!(
            s,
            "table.cell(colspan: 2, align: right + horizon, {}), {},",
            strong("床面積"),
            strong(&self.area)
        );
        let _ = write!(
            s,
            "table.cell(colspan: 3, align: left, {}))",
            plain(TEXT, &format!("耐力壁の壁量 [cm] {}", self.walls))
        );
        s
    }
}

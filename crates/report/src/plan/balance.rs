//! 壁の配置(四分割法)の図の中身と、側端部分の床面積の表。割り付けは存在壁量の図と同じ。
//! 値は [`bd_wood::Balance`] のもので、ここでは計算しない。

use super::area::{DIVISION, label, mark};
use super::*;
use bd_model::Rectangle;
use bd_wood::{BalanceSide, meters};

/// 側端部分の床の色。X方向を緑、Y方向を青とし、重なる隅は透かして両方の色を混ぜる
fn side_floor(direction: Direction) -> &'static str {
    match direction {
        Direction::X => "#8fcf7a5c",
        Direction::Y => "#7ab4ec5c",
    }
}

/// どの側端部分にも入らない床の色
pub(super) const REST: &str = "#f4f4f4";
/// 端から 1/4 の線
const QUARTER: Pen = Pen(LineWidth::Medium, "#000000", Dash::Chain);
/// 1/4 の線が、平面の端から寸法線の側へ出る長さ mm
const MARK_GAP: f64 = 3.0;
/// 床面積の表どうしの間 mm
const GAP: f64 = 8.0;

/// 紙の上の並び。平面図で上から、左から
pub fn on_paper(x: &Balance) -> [&BalanceSide; 2] {
    let [low, high] = &x.sides;
    if x.direction == Direction::X { [high, low] } else { [low, high] }
}

/// 縮尺 1/`scale` で描いた、四分割法の図。X方向とY方向を重ねて描く
pub fn balance_plan(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> String {
    figure(b, w, &content(w, storey), scale)
}

/// その階の X方向と Y方向の検討
fn of_storey(w: &WallQuantity, storey: usize) -> &[Balance] {
    w.balances.chunk_by(|a, b| a.storey == b.storey).nth(storey).unwrap_or_default()
}

/// 側端部分を分けた長方形と、図を通した番号の符号。紙の上の並びの順
fn parts(
    w: &WallQuantity,
    storey: usize,
) -> impl Iterator<Item = (&Balance, &BalanceSide, &Rectangle, String)> {
    let all = w.balances.iter().flat_map(|x| {
        on_paper(x).into_iter().flat_map(move |side| side.parts.iter().map(move |r| (x, side, r)))
    });
    let marked = all.enumerate().map(|(i, (x, side, r))| (x, side, r, mark(i)));
    marked.filter(move |(x, ..)| x.storey == storey + 1)
}

pub(super) fn content(w: &WallQuantity, storey: usize) -> Content<'_> {
    let balances = of_storey(w, storey);
    let groups = |d: Direction| {
        let here = balances.iter().filter(move |x| x.direction == d);
        here.flat_map(|x| groups(x, &lines_on_paper(w, storey, d))).collect()
    };
    let ends = |k: usize| {
        let of = |p: &Point| if k == 0 { p.x.0 } else { p.y.0 };
        let sides = balances.iter().flat_map(|x| &x.sides);
        let mut all: Vec<f64> =
            sides.flat_map(|s| &s.parts).flat_map(|r| [of(&r.low), of(&r.high)]).collect();
        for x in balances.iter().filter(|x| (x.direction == Direction::Y) == (k == 0)) {
            let [low, high] = x.sides.each_ref().map(|s| s.half.at.0);
            let quarter = (high - low) / 2.0;
            all.extend([low - quarter, low, high, high + quarter]);
        }
        in_order(all)
    };
    Content {
        storey,
        held: [ends(0), ends(1)],
        rows: groups(Direction::X),
        columns: groups(Direction::Y),
        marks: parts(w, storey).map(|(x, _, r, mark)| (x.direction, *r, mark)).collect(),
        balances,
    }
}

/// 側端部分ごとの集計と、最後に壁率比。倍率の上限をかけた値で書く
fn groups<'w>(x: &Balance, lines: &[&'w WallLine]) -> Vec<Group<'w>> {
    let Some(c) = x.checks.first() else { return Vec::new() };
    let side = |side: &BalanceSide| {
        let i = usize::from(side.half.upper);
        let totals = vec![
            Total::new(format!("側端部分({})の存在壁量", side.name), floor_text(c.existing[i].0, 1)),
            Total::new("必要壁量", ceil_text(side.required.0, 1)),
            Total::new("壁量充足率", &c.sufficiency_text[i]),
        ];
        Group { lines: lines.iter().filter(|l| side.holds(l.position)).copied().collect(), totals }
    };
    let ratio = Total::new(format!("{}方向の壁率比", direction(x.direction)), &c.ratio_text);
    let ratio = Group { lines: Vec::new(), totals: vec![Total { verdict: Some(c.ok), ..ratio }] };
    on_paper(x).map(side).into_iter().chain([ratio]).collect()
}

/// 側端部分の床の符号。長方形の中央に置き、壁や柱(`fixed`)か、別の側端部分の符号と重なれば、側端部分に沿ってずらす
pub(super) fn marks(content: &Content, plane: &Plane, fit: f64, fixed: &[Rect]) -> Vec<Label> {
    let mut out: Vec<Label> = Vec::new();
    let mut taken = fixed.to_vec();
    for (direction, r, t) in &content.marks {
        let (center, size, body) = label(plane, r, t, MIN_TEXT / fit);
        let [w, h] = r.size().map(|v| v.0 * plane.k);
        let at = |share: f64| match direction {
            Direction::X => (center.0 + w * share, center.1),
            Direction::Y => (center.0, center.1 + h * share),
        };
        let is_free = |at: &At| taken.iter().all(|other| Rect::around(*at, size).overlap(other) <= 0.0);
        // 1/4 の線に重なる、端から 1/4 の所は避ける
        let mut places = [0.0, -0.125, 0.125, -0.375, 0.375].map(at).into_iter();
        let center = places.find(is_free).unwrap_or(center);
        taken.push(Rect::around(center, size));
        out.push((center, size, body));
    }
    out
}

/// 側端部分の床
pub(super) fn floors(c: &mut Canvas, content: &Content, plane: &Plane) -> Result {
    let corners = |r: &Rectangle| r.corners().map(|p| plane.at(p));
    for (direction, r, _) in &content.marks {
        c.fill(&corners(r), side_floor(*direction))?;
    }
    // 1つだけなら、色と 1/4 の線で範囲が分かる
    for side in content.balances.iter().flat_map(|x| &x.sides).filter(|s| s.parts.len() > 1) {
        for r in &side.parts {
            c.polygon(&corners(r), "none", DIVISION)?;
        }
    }
    Ok(())
}

/// 端から 1/4 の線。`labels` の文字の所は空ける
pub(super) fn quarters(c: &mut Canvas, content: &Content, plane: &Plane, labels: &[Label]) -> Result {
    let ((left, top), [width, height]) = (plane.corner, plane.plan);
    for x in content.balances {
        for side in &x.sides {
            let at = plane.at(Point { x: side.half.at, y: side.half.at });
            let ends = if x.direction == Direction::X {
                [(left - MARK_GAP, at.1), (left + width + OVERRUN, at.1)]
            } else {
                [(at.0, top - OVERRUN), (at.0, top + height + MARK_GAP)]
            };
            c.guide(ends[0], ends[1], QUARTER, labels)?;
        }
    }
    Ok(())
}

/// 側端部分の床面積の表。X方向とY方向を左右に並べる
pub fn balance_areas(w: &WallQuantity, storey: usize) -> String {
    let tables = of_storey(w, storey).iter().map(|x| {
        let row = |side: &BalanceSide| {
            let mut rows: Vec<[String; 4]> = parts(w, storey)
                .filter(|(_, other, ..)| std::ptr::eq(*other, side))
                .map(|(_, _, r, mark)| {
                    let [x, y] = r.size().map(meters);
                    [String::new(), mark, format!("{x} × {y}"), format!("{:.4}", r.area().0)]
                })
                .collect();
            if rows.len() != 1 {
                let name = if rows.is_empty() { "床なし" } else { "合計" };
                rows.push([String::new(), String::new(), name.into(), format!("{:.4}", side.area.0)]);
            }
            rows[0][0] = side.name.into();
            rows
        };
        let rows: Vec<[String; 4]> = on_paper(x).into_iter().flat_map(row).collect();
        table(x.direction, &rows)
    });
    let tables: Vec<String> = tables.collect();
    format!("#grid(columns: {}, column-gutter: {GAP}mm, {})\n", tables.len(), tables.join(", "))
}

fn table(d: Direction, rows: &[[String; 4]]) -> String {
    let line = format!("{}mm + rgb(\"{}\")", LEADER.0.mm(), LEADER.1);
    let heads =
        [format!("{}方向", direction(d)), "符号".into(), "幅 [m] × 奥行 [m]".into(), "面積 [m²]".into()];
    let strong = heads.map(|t| format!("strong({})", plain(SMALL_TEXT, &t))).join(", ");
    let cells = rows.iter().flatten().map(|t| plain(TEXT, t)).collect::<Vec<_>>().join(", ");
    format!(
        "table(columns: 4, inset: (x: 2mm, y: 1.2mm), align: (left + horizon, left + horizon, left + horizon, right + horizon), stroke: (x, y) => if y > 0 {{ (bottom: {line}) }}, fill: (x, y) => if y == 0 and x == 0 {{ rgb(\"{}\") }},\ntable.header({strong}), {cells})",
        side_floor(d)
    )
}

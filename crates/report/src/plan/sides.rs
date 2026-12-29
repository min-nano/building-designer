//! 四分割法の側端部分の床面積の図と表、必要壁量の表。値は [`bd_wood::BalanceSide`] のもので、ここでは計算しない。

use super::area::{EDGE, beside, label, mark, plane, voids};
use super::balance::{of_storey, on_paper, quarters, side_floor};
use super::*;
use bd_model::Rectangle;
use bd_wood::{BalanceSide, FloorArea, meters};

/// 長方形の境
const DIVISION: Pen = Pen(LineWidth::Fine, "#000000", Dash::Solid);
/// 床面積の表の1行の高さ mm
const ROW: f64 = 5.2;
/// 床面積の表の見出し
const AREA_HEAD: [&str; 5] = ["方向", "側端部分", "符号", "幅 [m] × 奥行 [m]", "面積 [m²]"];
/// 側端部分を分けた長方形と、符号。番号は各階の床面積の図の続きで、図を通して振る。紙の上の並びの順
fn parts(
    w: &WallQuantity,
    storey: usize,
) -> impl Iterator<Item = (&Balance, &BalanceSide, &Rectangle, String)> {
    let all = w.balances.iter().flat_map(|x| {
        on_paper(x).into_iter().flat_map(move |side| side.parts.iter().map(move |r| (x, side, r)))
    });
    // 階全体の床を分けた長方形と、同じ番号にしない
    let first: usize = w.floor_areas.iter().map(|a| a.parts.len()).sum();
    let marked = all.enumerate().map(move |(i, (x, side, r))| (x, side, r, mark(first + i)));
    marked.filter(move |(x, ..)| x.storey == storey + 1)
}

/// 側端部分1つの長方形と符号
fn own_parts<'w>(w: &'w WallQuantity, storey: usize, side: &BalanceSide) -> Vec<(&'w Rectangle, String)> {
    let here = parts(w, storey).filter(|(_, other, ..)| std::ptr::eq(*other, side));
    here.map(|(_, _, r, mark)| (r, mark)).collect()
}

/// 縮尺 1/`scale` の側端部分の床面積の図と表。置き方と返すものは [`super::area_plan`] と同じ
pub fn side_area_plan(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> [String; 2] {
    // 寸法は、床を分けた長方形の端と、端から 1/4 の線を押さえる
    let ends = [0, 1].map(|i| {
        let mut ends = balance::held(of_storey(w, i));
        for (r, all) in w.floor_areas[i].parts.iter().flat_map(|r| [(r, 0), (r, 1)]) {
            ends[all].extend([r.low, r.high].map(|p| if all == 0 { p.x.0 } else { p.y.0 }));
        }
        ends.map(in_order)
    });
    let (plane, size) = plane(b, ends, storey, scale);
    let mut figure = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut figure, b, w, storey, &plane, size);
    let (table, table_size) = area_table(w, storey);
    beside(b, figure, size[0], table, table_size)
}

fn draw(
    s: &mut String,
    b: &Building,
    w: &WallQuantity,
    storey: usize,
    plane: &Plane,
    size: [f64; 2],
) -> Result {
    let area: &FloorArea = &w.floor_areas[storey];
    let corners = |r: &Rectangle| r.corners().map(|p| plane.at(p));
    let labels = marks(w, storey, plane);
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for r in &area.parts {
        c.fill(&corners(r), balance::REST)?;
    }
    for (x, _, r, _) in parts(w, storey) {
        c.fill(&corners(r), side_floor(x.direction))?;
    }
    plane.guides(&mut c, b, &labels)?;
    voids(&mut c, area, plane)?;
    // 1つだけなら、色と 1/4 の線で範囲が分かる
    for side in of_storey(w, storey).iter().flat_map(|x| &x.sides).filter(|s| s.parts.len() > 1) {
        for r in &side.parts {
            c.polygon(&corners(r), "none", DIVISION)?;
        }
    }
    for [p, q] in &area.boundary {
        c.line(plane.at(*p), plane.at(*q), EDGE)?;
    }
    quarters(&mut c, of_storey(w, storey), plane, &labels)?;
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

/// 側端部分の床の符号。長方形の中央に置き、別の側端部分の符号と重なれば、側端部分に沿ってずらす
fn marks(w: &WallQuantity, storey: usize, plane: &Plane) -> Vec<Label> {
    let mut out: Vec<Label> = Vec::new();
    for (x, _, r, t) in parts(w, storey) {
        let (center, size, body) = label(plane, r, &t, MIN_TEXT);
        let [w, h] = r.size().map(|v| v.0 * plane.k);
        let at = |share: f64| match x.direction {
            Direction::X => (center.0 + w * share, center.1),
            Direction::Y => (center.0, center.1 + h * share),
        };
        let is_free = |at: &At| {
            let here = Rect::around(*at, size);
            out.iter().all(|(other, size, _)| here.overlap(&Rect::around(*other, *size)) <= 0.0)
        };
        // 1/4 の線に重なる、端から 1/4 の所は避ける
        let mut places = [0.0, -0.125, 0.125, -0.375, 0.375].map(at).into_iter();
        let center = places.find(is_free).unwrap_or(center);
        out.push((center, size, body));
    }
    out
}

fn line() -> String {
    format!("{}mm + rgb(\"{}\")", LEADER.0.mm(), LEADER.1)
}

/// 行をまとめた「方向」の欄。図の床と同じ色にする
fn direction_cell(d: Direction, rows: usize) -> String {
    format!(
        "table.cell(rowspan: {rows}, fill: rgb(\"{}\"), {})",
        side_floor(d),
        plain(TEXT, &format!("{}方向", direction(d)))
    )
}

/// 側端部分の長方形ごとの面積の表と、その大きさ mm。長方形が2つ以上の側端部分には、合計の行を足す
fn area_table(w: &WallQuantity, storey: usize) -> (String, [f64; 2]) {
    // 欄の幅を決めるための、欄ごとの文字
    let mut widths = AREA_HEAD.map(|t| typeset::width(SMALL_TEXT, true, t));
    let mut fit = |i: usize, t: &str| widths[i] = widths[i].max(typeset::width(TEXT, false, t));
    let mut cells = Vec::new();
    let mut count = 0;
    for x in of_storey(w, storey) {
        fit(0, &format!("{}方向", direction(x.direction)));
        let mut rows = Vec::new();
        for side in on_paper(x) {
            let own = own_parts(w, storey, side);
            let mut lines: Vec<[String; 3]> = own
                .iter()
                .map(|(r, mark)| {
                    let [x, y] = r.size().map(meters);
                    [mark.clone(), format!("{x} × {y}"), format!("{:.4}", r.area().0)]
                })
                .collect();
            if own.len() != 1 {
                let name = if own.is_empty() { "床なし" } else { "合計" };
                lines.push([String::new(), name.into(), format!("{:.4}", side.area.0)]);
            }
            fit(1, &side.name);
            for (i, t) in lines.iter().flat_map(|l| l.iter().enumerate()) {
                fit(i + 2, t);
            }
            rows.push(format!("table.cell(rowspan: {}, {})", lines.len(), plain(TEXT, &side.name)));
            rows.extend(lines.iter().flatten().map(|t| plain(TEXT, t)));
            count += lines.len();
        }
        let lines = on_paper(x).map(|side| side.parts.len() + usize::from(side.parts.len() != 1));
        cells.push(direction_cell(x.direction, lines.iter().sum()));
        cells.extend(rows);
    }
    let widths = widths.map(|v| v + FIELD_GAP);
    let table = format!(
        "table(columns: ({}), rows: {ROW}mm, inset: (x: {SIDE}mm, y: 0mm), align: (x, y) => (if x == 4 {{ right }} else {{ center }}) + horizon, stroke: (x, y) => if y > 0 {{ (bottom: {}) }},\ntable.header({}),\n{})",
        widths.map(|v| format!("{v:.3}mm")).join(", "),
        line(),
        AREA_HEAD.map(|t| plain(SMALL_TEXT, t)).join(", "),
        cells.join(", ")
    );
    (table, [widths.iter().sum(), (count + 1) as f64 * ROW])
}

/// 側端部分の計算の段の id に付く文字。階、壁の向き、小さい側か大きい側か
fn side_key(x: &Balance, side: &BalanceSide) -> String {
    let axis = if x.direction == Direction::X { "x" } else { "y" };
    format!("{}{axis}{}", x.storey, if side.half.upper { 2 } else { 1 })
}

/// 同じ呼び方の側端部分を、階をまたいでまとめたもの。紙の上の並びの順で、階は上から
fn blocks(w: &WallQuantity, d: Direction) -> Vec<Vec<(&Balance, &BalanceSide)>> {
    let here = w.balances.iter().filter(|x| x.direction == d);
    let mut all: Vec<Vec<(&Balance, &BalanceSide)>> = Vec::new();
    for (x, side) in here.rev().flat_map(|x| on_paper(x).map(|side| (x, side))) {
        let same = |b: &&mut Vec<(&Balance, &BalanceSide)>| {
            b[0].1.name == side.name && b[0].1.half.upper == side.half.upper
        };
        match all.iter_mut().find(same) {
            Some(b) => b.push((x, side)),
            None => all.push(vec![(x, side)]),
        }
    }
    // 上の階が引っ込んでいると、同じ側に呼び方の違う側端部分ができる
    let at = |b: &[(&Balance, &BalanceSide)]| b.last().map_or(0.0, |(_, side)| side.half.at.0);
    all.sort_by(|a, b| at(a).total_cmp(&at(b)));
    if d == Direction::X {
        all.reverse();
    }
    all
}

/// 側端部分の必要壁量の値の表。側端部分ごとにまとめ、建物全体の値の表と同じに、上の階を上に書く。
/// 建物より階数の少ない側端部分があれば、その重さの欄を足す
pub fn side_required(w: &WallQuantity) -> String {
    // 側端部分だけの値がなければ、その階の値。重さは範囲が違って床面積と合わないので、書かない
    let value = |id: &str, x: &Balance, side: &BalanceSide| {
        let own = format!("side-{id}-{}", side_key(x, side));
        let whole = format!("{id}-{}", x.storey);
        let step = w.balance_steps.iter().find(|s| s.id == own);
        let step = step.or_else(|| w.steps.iter().find(|s| id != "weight" && s.id == whole));
        cell(step.map_or("—", |s| s.result.split(' ').next().unwrap_or_default()))
    };
    let mut heads = vec![
        ["方向", ""],
        ["側端部分", ""],
        ["階", ""],
        ["符号", ""],
        ["床面積 A", "[m²]"],
        ["地震時に負担する重さ Σwi", "[kN]"],
        ["重さの比 αi", ""],
        ["層せん断力分布係数 Ai", ""],
        ["単位面積あたりの必要壁量 Lwi", "[cm/m²]"],
        ["必要壁量", "[cm]"],
    ];
    let has_weights = w.balance_steps.iter().any(|s| s.id.starts_with("side-weight-"));
    if !has_weights {
        heads.remove(5);
    }
    let heads: Vec<String> = heads
        .iter()
        .map(|[name, unit]| match *unit {
            "" => format!("[#{}]", typeset::math(name)),
            // 単位の途中では折り返さない
            unit => format!("[#{} #box({})]", typeset::math(name), text(unit)),
        })
        .collect();
    let mut cells = Vec::new();
    for d in [Direction::X, Direction::Y] {
        let blocks = blocks(w, d);
        cells.push(format!(
            "table.cell(rowspan: {}, fill: rgb(\"{}\"))[{}方向]",
            blocks.iter().map(Vec::len).sum::<usize>(),
            side_floor(d),
            direction(d)
        ));
        for block in blocks {
            cells.push(format!("table.cell(rowspan: {})[#{}]", block.len(), text(&block[0].1.name)));
            for (x, side) in block {
                let marks: Vec<String> =
                    own_parts(w, x.storey - 1, side).into_iter().map(|(_, mark)| mark).collect();
                let marks = if marks.is_empty() { "床なし".to_string() } else { marks.join("+") };
                cells.push(format!("[{}階]", x.storey));
                cells.extend([marks, format!("{:.4}", side.area.0)].map(|t| cell(&t)));
                if has_weights {
                    cells.push(value("weight", x, side));
                }
                cells.extend(["alpha", "ai"].map(|id| value(id, x, side)));
                cells.push(cell(&per_area_text(side.per_area)));
                cells.push(format!("[*#{}*]", text(&ceil_text(side.required.0, 1))));
            }
        }
    }
    format!(
        "#table(columns: (auto, auto, auto, auto, ..(1fr,) * {}), align: (x, y) => if x < 4 or y == 0 {{ center + horizon }} else {{ right + horizon }},\ntable.header({}),\n{})\n",
        heads.len() - 4,
        heads.join(", "),
        cells.join(", ")
    )
}

fn cell(t: &str) -> String {
    format!("[#{}]", text(t))
}

/// 必要壁量の表に書く、単位面積あたりの必要壁量。表の数字で掛け算を確かめられるように、ほかの表より細かく、小数第4位まで書く。
/// 小数第2位までで言い切れる値(表計算ツールと同じ式では整数)は、ほかの表と同じに書く
pub fn per_area_text(v: f64) -> String {
    let long = ceil_text(v, 4);
    match long.strip_suffix("00") {
        Some(short) => short.to_string(),
        None => long,
    }
}

//! 床面積の算定範囲の図と、長方形ごとの面積の表。値は [`bd_wood::FloorArea`] のもので、ここでは計算しない。

use super::*;
use bd_model::Rectangle;
use bd_wood::{FloorArea, meters};

/// 算定範囲の縁と、長方形の境
const EDGE: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
pub(super) const DIVISION: Pen = Pen(LineWidth::Fine, "#000000", Dash::Solid);
/// 床のない所の縁と対角線。二点鎖線
const VOID: Pen = Pen(LineWidth::ExtraFine, "#555555", Dash::DoubleChain);
/// 長方形の符号の文字の大きさ pt。小さい長方形では下限まで縮める
const MARK: f64 = 10.0;
/// 図と表の間 mm
pub(super) const TABLE_GAP: f64 = 8.0;
/// 表の1行の高さ mm
pub(super) const ROW: f64 = 5.2;
/// 表の見出し
const HEAD: [&str; 3] = ["符号", "幅 [m] × 奥行 [m]", "面積 [m²]"];

/// 長方形の符号
pub(super) fn mark(index: usize) -> String {
    let n = index as u32 + 1;
    let circled = match n {
        1..=20 => char::from_u32(0x2460 + n - 1),
        21..=35 => char::from_u32(0x3251 + n - 21),
        36..=50 => char::from_u32(0x32B1 + n - 36),
        _ => None,
    };
    circled.map_or_else(|| format!("({n})"), String::from)
}

/// 縮尺 1/`scale` の算定範囲の図と表。表は、用紙に収まれば図の右に、収まらなければ図の下に置く。
/// 符号は1階から2階へ続く通し番号にする。`total` は床面積の名前と、単位を除いた値。返すのは、改ページで分けない部分と、図の下に続く表(右に置いたときは空)
pub fn area_plan(
    b: &Building,
    areas: &[FloorArea; 2],
    storey: usize,
    scale: u32,
    total: [&str; 2],
) -> [String; 2] {
    let area = &areas[storey];
    let (plane, size) = plane(b, areas, storey, scale);
    let mut figure = String::new();
    // String への書き込みは失敗しない
    let first = areas[..storey].iter().map(|a| a.parts.len()).sum();
    let _ = draw(&mut figure, b, area, first, &plane, size);
    let rows = rows(area, first);
    let widths = widths(&rows, total);
    let table = table(&rows, widths, total);
    let [width, height] = b.report.paper.size;
    let beside = size[0] + TABLE_GAP + widths.iter().sum::<f64>() <= width - 2.0 * MARGIN[0]
        && (rows.len() + 2) as f64 * ROW <= height - MARGIN[1] - MARGIN[2] - 2.0 * CAPTION;
    if beside {
        let both =
            format!("#grid(columns: 2, column-gutter: {TABLE_GAP}mm, align: horizon, {figure}, {table})");
        [both, String::new()]
    } else {
        [format!("#{figure}"), format!("#{table}\n")]
    }
}

/// 平面の置き方と、図の大きさ mm。階によって範囲や寸法の段が違っても、紙の上の位置はそろえる
fn plane(b: &Building, areas: &[FloorArea; 2], storey: usize, scale: u32) -> (Plane, [f64; 2]) {
    let held = areas.each_ref().map(|a| [ends(&a.parts, |p| p.x.0, &[]), ends(&a.parts, |p| p.y.0, &[])]);
    plane_of(b, &held, storey, scale)
}

/// 長方形の端の位置と `more` を、重なりを除いて小さい順に並べる
pub(super) fn ends(parts: &[Rectangle], of: fn(&Point) -> f64, more: &[f64]) -> Vec<f64> {
    let mut v: Vec<f64> =
        parts.iter().flat_map(|r| [of(&r.low), of(&r.high)]).chain(more.iter().copied()).collect();
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < EPS_MM);
    v
}

/// 並べる図のうち `index` 番目の、平面の置き方と大きさ。`held` は図ごとの、寸法を押さえる X と Y の位置
pub(super) fn plane_of(b: &Building, held: &[[Vec<f64>; 2]], index: usize, scale: u32) -> (Plane, [f64; 2]) {
    let ranges = [0, 1].map(|i| plan_range(b, i));
    let [(x0, x1), (y0, y1)] =
        [0, 1].map(|k| (ranges[0][k].0.min(ranges[1][k].0), ranges[0][k].1.max(ranges[1][k].1)));
    let k = 1.0 / f64::from(scale);
    let [width, height] = [(x1 - x0) * k, (y1 - y0) * k];
    let below = |i: usize| Dimensions::new(held[i][0].clone(), &b.grid_x, k, 1.0, true, 3.5);
    let beside = |i: usize| Dimensions::new(held[i][1].clone(), &b.grid_y, k, 1.0, false, 3.5);
    let all = 0..held.len();
    let bottom = all.clone().map(|i| below(i).end()).fold(0.0, f64::max);
    let left = all.map(|i| beside(i).end()).fold(0.0, f64::max);
    let size = [left + width + OVERRUN, OVERRUN + height + bottom];
    let (dims_x, dims_y) = (below(index), beside(index));
    let plane = Plane { k, origin: (x0, y1), corner: (left, OVERRUN), plan: [width, height], dims_x, dims_y };
    (plane, size)
}

/// `first` は、この階の最初の長方形の番号
fn draw(
    s: &mut String,
    b: &Building,
    area: &FloorArea,
    first: usize,
    plane: &Plane,
    size: [f64; 2],
) -> Result {
    let labels: Vec<Label> =
        (area.parts.iter().enumerate()).map(|(i, r)| label(plane, r, &mark(first + i))).collect();
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for r in &area.parts {
        c.fill(&r.corners().map(|p| plane.at(p)), FLOOR)?;
    }
    plane.guides(&mut c, b, &labels)?;
    for [p, q] in &area.void_boundary {
        c.line(plane.at(*p), plane.at(*q), VOID)?;
    }
    for r in &area.voids {
        let corners = r.corners().map(|p| plane.at(p));
        c.line(corners[0], corners[2], VOID)?;
        c.line(corners[1], corners[3], VOID)?;
    }
    for r in &area.parts {
        c.polygon(&r.corners().map(|p| plane.at(p)), "none", DIVISION)?;
    }
    for [p, q] in &area.boundary {
        c.line(plane.at(*p), plane.at(*q), EDGE)?;
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

/// 長方形の中央に置く符号。入らなければ下限の大きさまで縮め、それでも入らないときははみ出させる
pub(super) fn label(plane: &Plane, r: &Rectangle, t: &str) -> Label {
    let [w, h] = r.size().map(|v| v.0 * plane.k);
    let at_one = typeset::width(1.0, false, t);
    // 1 ポイントの文字の高さは、ゆとりを入れて 0.4 mm
    let size = MARK.min(w / (at_one + 0.1)).min(h / 0.4).max(MIN_TEXT);
    (plane.at(r.center()), [at_one * size + 0.8, size * 0.4], plain(size, t))
}

/// 表の行。符号、式、面積。`first` は最初の長方形の番号
fn rows(area: &FloorArea, first: usize) -> Vec<[String; 3]> {
    let part = |(i, r): (usize, &Rectangle)| {
        let [x, y] = r.size().map(meters);
        [mark(first + i), format!("{x} × {y}"), format!("{:.4}", r.area().0)]
    };
    let mut rows: Vec<[String; 3]> = area.parts.iter().enumerate().map(part).collect();
    if area.has_rest() {
        rows.push([String::new(), "面と面の細いすき間".into(), format!("{:.4}", area.rest.0)]);
    }
    rows
}

/// 表の欄の幅 mm
fn widths(rows: &[[String; 3]], total: [&str; 2]) -> [f64; 3] {
    let mut out: [f64; 3] = std::array::from_fn(|i| {
        let body = rows.iter().map(|r| typeset::width(TEXT, false, &r[i]));
        body.fold(typeset::width(SMALL_TEXT, true, HEAD[i]), f64::max) + FIELD_GAP
    });
    let [name, value] = total.map(|t| typeset::width(TEXT, true, t) + FIELD_GAP);
    out[1] = out[1].max(name - out[0]);
    out[2] = out[2].max(value);
    out
}

fn table(rows: &[[String; 3]], widths: [f64; 3], total: [&str; 2]) -> String {
    let [a, b, c] = widths;
    let line = format!("{}mm + rgb(\"{}\")", LEADER.0.mm(), LEADER.1);
    let mut s = format!(
        "table(columns: ({a:.3}mm, {b:.3}mm, {c:.3}mm), rows: {ROW}mm, inset: (x: {SIDE}mm, y: 0mm), align: (left + horizon, left + horizon, right + horizon),\nstroke: (x, y) => if 0 < y and y <= {} {{ (bottom: {line}) }},\n",
        rows.len()
    );
    // String への書き込みは失敗しない
    let _ = writeln!(s, "table.header({}),", HEAD.map(|t| plain(SMALL_TEXT, t)).join(", "));
    for row in rows {
        let _ = writeln!(s, "{},", row.each_ref().map(|t| plain(TEXT, t)).join(", "));
    }
    let [name, value] = total.map(|t| format!("strong(text(size: {TEXT}pt, {}))", typeset::math(t)));
    let _ = write!(s, "table.cell(colspan: 2, align: right + horizon, {name}), {value})");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::units::SquareMeter;

    fn rectangle(x: f64, y: f64) -> Rectangle {
        Rectangle { low: Point::new(0.0, 0.0), high: Point::new(x, y) }
    }

    fn sample() -> Building {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");
        let files = bd_model::load(|n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some)).unwrap();
        bd_model::parse(&files, bd_walls::TYPES).unwrap()
    }

    fn area(parts: Vec<Rectangle>, rest: f64) -> FloorArea {
        FloorArea {
            area: SquareMeter(parts.iter().map(|r| r.area().0).sum::<f64>() + rest),
            parts,
            rest: SquareMeter(rest),
            boundary: Vec::new(),
            voids: Vec::new(),
            void_boundary: Vec::new(),
        }
    }

    /// 寸法の文字の段の数が階で違っても、平面は紙の上の同じ位置に来る
    #[test]
    fn storeys_are_at_the_same_place_on_paper() {
        let slit = |x: f64| Rectangle { low: Point::new(x, x), high: Point::new(x + 60.0, x + 60.0) };
        let areas =
            [area(vec![rectangle(3640.0, 3640.0)], 0.0), area(vec![slit(0.0), slit(60.0), slit(120.0)], 0.0)];
        let b = sample();
        let [(first, a), (second, c)] = [0, 1].map(|i| plane(&b, &areas, i, 100));
        assert!(first.dims_x.end() < second.dims_x.end() && first.dims_y.end() < second.dims_y.end());
        assert_eq!((first.corner, first.origin, a), (second.corner, second.origin, c));
    }

    #[test]
    fn marks_shrink_in_small_rectangles() {
        let b = sample();
        let areas = [area(vec![rectangle(3640.0, 3640.0)], 0.0), area(vec![], 0.0)];
        let (plane, _) = plane(&b, &areas, 0, 100);
        let text = |x, y| label(&plane, &rectangle(x, y), "①").2;
        assert!(text(910.0, 910.0).contains("10pt"));
        assert!(text(910.0, 280.0).contains("7"));
        assert!(text(100.0, 910.0).contains("6pt"));
    }

    #[test]
    fn a_remainder_has_its_own_row() {
        let area = |rest| area(vec![rectangle(2000.0, 1000.0)], rest);
        assert_eq!(rows(&area(1e-9), 0), [["①", "2.000 × 1.000", "2.0000"]]);
        assert_eq!(rows(&area(0.0123), 0)[1], ["", "面と面の細いすき間", "0.0123"]);
    }

    #[test]
    fn marks_continue_to_the_next_storey() {
        let areas =
            [area(vec![rectangle(3640.0, 1820.0); 2], 0.0), area(vec![rectangle(3000.0, 3000.0)], 0.0)];
        let marks = [0, 1].map(|i| {
            let page = area_plan(&sample(), &areas, i, 100, ["床面積", "9.00"]).concat();
            ["①", "②", "③"].map(|m| page.matches(m).count())
        });
        // 図と表に1つずつ
        assert_eq!(marks, [[2, 2, 0], [0, 0, 2]]);
    }

    #[test]
    fn marks_are_circled_while_the_font_has_them() {
        assert_eq!([0, 19, 20, 34, 35, 49, 50].map(mark), ["①", "⑳", "㉑", "㉟", "㊱", "㊿", "(51)"]);
        // 書体にない文字の幅は、ちょうど全角1文字分になる。丸囲みの数字は書体にあることを、PDF の警告で確かめる
    }
}

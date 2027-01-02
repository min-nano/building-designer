//! 床面積の算定範囲の図と、分けた形(長方形・台形・三角形)ごとの面積の表。値は [`bd_wood::FloorArea`] のもので、ここでは計算しない。

use super::callout::{self, Callout, label};
use super::*;
use bd_model::Trapezoid;
use bd_wood::{FloorArea, LoftPart, part_formula};

/// 算定範囲の縁と、分けた形の境
pub(super) const EDGE: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
const DIVISION: Pen = Pen(LineWidth::Fine, "#000000", Dash::Solid);
/// 床のない所の縁と対角線。二点鎖線
const VOID: Pen = Pen(LineWidth::ExtraFine, "#555555", Dash::DoubleChain);
/// 掛ける床面積に加える小屋裏の縁。上にあるものなので、破線
const LOFT: Pen = Pen(LineWidth::Fine, "#000000", Dash::Dashed);
/// 図と表の間 mm
const TABLE_GAP: f64 = 8.0;
/// 表の1行の高さ mm
const ROW: f64 = 5.2;
/// 表の見出し
const HEAD: [&str; 3] = ["符号", "幅 [m] × 奥行 [m]", "面積 [m²]"];

/// 寸法の欄の見出し。長方形でない形があれば、式の読み方を書く
pub(super) fn size_head<'a>(mut parts: impl Iterator<Item = &'a Trapezoid>) -> &'static str {
    if parts.all(|r| r.rectangle().is_some()) {
        HEAD[1]
    } else {
        "幅 × 奥行、三角形、台形の式 [m]"
    }
}

/// 寸法の欄に書く式
pub(super) fn size_text(r: &Trapezoid) -> String {
    spaced(&part_formula(r))
}

/// 小屋裏の寸法の欄に書く式
pub(super) fn loft_text(l: &LoftPart) -> String {
    format!("{}({}階の小屋裏)", spaced(&l.formula()), l.storey)
}

/// 式の記号の前後を空ける
fn spaced(formula: &str) -> String {
    formula.chars().fold(String::new(), |t, c| match c {
        '×' | '÷' | '+' | '/' => format!("{t} {c} "),
        c => format!("{t}{c}"),
    })
}

/// 分けた形の符号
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
/// 符号は1階から上の階へ続く通し番号にする。`total` は合計の名前と、単位を除いた値。`subtotal` は、合計に吹抜けか小屋裏面積を含めるときの、除いた床面積で、その行の前に書く。返すのは、改ページで分けない部分と、図の下に続く表(右に置いたときは空)
pub fn area_plan(
    b: &Building,
    areas: &[FloorArea],
    storey: usize,
    scale: u32,
    subtotal: Option<[String; 2]>,
    total: [String; 2],
) -> [String; 2] {
    let area = &areas[storey];
    let held: Vec<_> = areas.iter().map(ends).collect();
    let first = |storey: usize| areas[..storey].iter().map(FloorArea::marks).sum::<usize>();
    let figure = |i: usize| {
        let (plane, size) = plane(b, &held, i, scale);
        let callouts = marks(&plane, &areas[i], first(i)).1;
        (plane, size, callouts)
    };
    let margins = callout::margins(&(0..areas.len()).map(figure).collect::<Vec<_>>());
    let (plane, size) = widened(plane(b, &held, storey, scale), margins);
    let first = first(storey);
    let mut figure = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut figure, b, area, first, &plane, size);
    let rows = rows(area, first, subtotal);
    let total = total.each_ref().map(String::as_str);
    let head = [HEAD[0], size_head(area.parts.iter()), HEAD[2]];
    let widths = widths(&rows, head, total);
    let table = table(&rows, widths, head, total);
    beside(b, figure, size[0], table, [widths.iter().sum(), (rows.len() + 2) as f64 * ROW])
}

/// 図の右に、収まらなければ図の下に、表を置く。`width` は図の幅、`table_size` は表の大きさ mm
pub(super) fn beside(
    b: &Building,
    figure: String,
    width: f64,
    table: String,
    table_size: [f64; 2],
) -> [String; 2] {
    let [paper_width, paper_height] = b.report.paper.size;
    if width + TABLE_GAP + table_size[0] <= paper_width - 2.0 * MARGIN[0]
        && table_size[1] <= paper_height - MARGIN[1] - MARGIN[2] - 2.0 * CAPTION
    {
        let both =
            format!("#grid(columns: 2, column-gutter: {TABLE_GAP}mm, align: horizon, {figure}, {table})");
        [both, String::new()]
    } else {
        [format!("#{figure}"), format!("#{table}\n")]
    }
}

/// 寸法を押さえる X と Y の位置
fn ends(area: &FloorArea) -> [Vec<f64>; 2] {
    let all = |of: fn(&Point) -> f64| {
        in_order(
            area.parts
                .iter()
                .chain(area.lofts.iter().map(|l| &l.part))
                .flat_map(|r| r.corners().map(|p| of(&p)))
                .collect(),
        )
    };
    [all(|p| p.x.0), all(|p| p.y.0)]
}

/// 平面の置き方と、図の大きさ mm。`held` は階ごとの、寸法を押さえる X と Y の位置。階によって範囲や寸法の段が違っても、紙の上の位置はそろえる
pub(super) fn plane(b: &Building, held: &[[Vec<f64>; 2]], storey: usize, scale: u32) -> (Plane, [f64; 2]) {
    let ranges: Vec<_> = (0..held.len()).map(|i| plan_range(b, i)).collect();
    let [(x0, x1), (y0, y1)] = [0, 1].map(|k| {
        let widen = |(low, high): (f64, f64), r: &[(f64, f64); 2]| (low.min(r[k].0), high.max(r[k].1));
        ranges.iter().fold((f64::INFINITY, f64::NEG_INFINITY), widen)
    });
    let k = 1.0 / f64::from(scale);
    let [width, height] = [(x1 - x0) * k, (y1 - y0) * k];
    let along = |axis: usize, grid: &[bd_model::GridLine], is_below: bool| -> Vec<Dimensions> {
        held.iter().map(|h| Dimensions::new(h[axis].clone(), grid, k, 1.0, is_below, 3.5)).collect()
    };
    let (mut below, mut beside) = (along(0, &b.grid_x, true), along(1, &b.grid_y, false));
    let [bottom, left] =
        [&below, &beside].map(|d| d.iter().map(Dimensions::end).fold(f64::NEG_INFINITY, f64::max));
    let size = [left + width + OVERRUN, OVERRUN + height + bottom];
    let (dims_x, dims_y) = (below.swap_remove(storey), beside.swap_remove(storey));
    let plane = Plane { k, origin: (x0, y1), corner: (left, OVERRUN), plan: [width, height], dims_x, dims_y };
    (plane, size)
}

/// 図の上と右と下に、引き出した符号のための幅を足す
pub(super) fn widened(
    (mut plane, size): (Plane, [f64; 2]),
    [above, right, below]: [f64; 3],
) -> (Plane, [f64; 2]) {
    plane.corner.1 += above;
    (plane, [size[0] + right, size[1] + above + below])
}

/// 形の中に置く符号と、引き出す符号。`first` は、この階の最初の形の番号
fn marks(plane: &Plane, area: &FloorArea, first: usize) -> (Vec<Label>, Vec<Callout>) {
    let (mut labels, mut rest) = (Vec::new(), Vec::new());
    for (i, r) in area.parts.iter().enumerate() {
        match label(plane, r, &mark(first + i)) {
            Some(x) => labels.push(x),
            None => rest.push((i, r, mark(first + i), Vec::new())),
        }
    }
    // 小屋裏は床と重なるので、床の符号と見分けられるように、いつも引き出す
    for (i, l) in (area.parts.len()..).zip(&area.lofts) {
        rest.push((i, &l.part, mark(first + i), rim(plane, l)));
    }
    let callouts = callout::arrange(plane, &rest, &labels);
    (labels, callouts)
}

/// `first` は、この階の最初の形の番号
fn draw(
    s: &mut String,
    b: &Building,
    area: &FloorArea,
    first: usize,
    plane: &Plane,
    size: [f64; 2],
) -> Result {
    let (labels, callouts) = marks(plane, area, first);
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for r in &area.parts {
        c.fill(&r.corners().map(|p| plane.at(p)), FLOOR)?;
    }
    plane.guides(&mut c, b, &labels)?;
    voids(&mut c, area, plane, &labels)?;
    for r in &area.parts {
        c.polygon(&r.corners().map(|p| plane.at(p)), "none", DIVISION)?;
    }
    for [p, q] in &area.boundary {
        c.line(plane.at(*p), plane.at(*q), EDGE)?;
    }
    lofts(&mut c, area, plane, &labels)?;
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    for x in &callouts {
        callout::draw(&mut c, plane, x, [LEADER.1, EDGE.1])?;
    }
    write!(c.s, "}})")
}

/// 小屋裏を分けた形の縁。線は、符号の所を空ける
pub(super) fn lofts(c: &mut Canvas, area: &FloorArea, plane: &Plane, labels: &[Label]) -> Result {
    for l in &area.lofts {
        let p = l.part.corners().map(|p| plane.at(p));
        for (a, b) in (0..4).flat_map(|i| around_labels(p[i], p[(i + 1) % 4], labels)) {
            c.line(a, b, LOFT)?;
        }
    }
    Ok(())
}

/// 小屋裏の符号を引き出す点を置かない、縁に沿う帯。点が縁の線に隠れないようにする
pub(super) fn rim(plane: &Plane, l: &LoftPart) -> Vec<Rect> {
    /// 帯の幅の半分 mm
    const WIDTH: f64 = 1.5;
    let p = l.part.corners().map(|p| plane.at(p));
    let side = |i: usize| {
        let (a, b) = (p[i], p[(i + 1) % 4]);
        let low = (a.0.min(b.0) - WIDTH, a.1.min(b.1) - WIDTH);
        Rect::between(low, (a.0.max(b.0) + WIDTH, a.1.max(b.1) + WIDTH))
    };
    // 斜めの辺は、囲む長方形が中まで覆ってしまうので、除く
    let is_level = |i: &usize| {
        let (a, b) = (p[*i], p[(i + 1) % 4]);
        (a.0 - b.0).abs() < 1e-9 || (a.1 - b.1).abs() < 1e-9
    };
    (0..4).filter(is_level).map(side).collect()
}

/// 床のない所の縁と対角線。長方形でなければ、角と図心を結ぶ線。線は、符号の所を空ける
pub(super) fn voids(c: &mut Canvas, area: &FloorArea, plane: &Plane, labels: &[Label]) -> Result {
    for [p, q] in &area.void_boundary {
        c.line(plane.at(*p), plane.at(*q), VOID)?;
    }
    for r in &area.voids {
        let corners = r.corners().map(|p| plane.at(p));
        let lines = match r.rectangle() {
            Some(_) => vec![(corners[0], corners[2]), (corners[1], corners[3])],
            None => corners.map(|corner| (corner, plane.at(r.center()))).to_vec(),
        };
        for (p, q) in lines.into_iter().flat_map(|(p, q)| around_labels(p, q, labels)) {
            c.line(p, q, VOID)?;
        }
    }
    Ok(())
}

/// 線分から、符号の四角の中を通る部分を除いた残り
fn around_labels(p: At, q: At, labels: &[Label]) -> Vec<(At, At)> {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let mut left = vec![(0.0, 1.0)];
    for (center, size, _) in labels {
        // 線分の長さを 1 として、四角に入る所と出る所。入らなければ、入る所の方が大きくなる
        let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
        for (from, step, middle, width) in [(p.0, dx, center.0, size[0]), (p.1, dy, center.1, size[1])] {
            let ends = [-0.5, 0.5].map(|side| (middle + side * width - from) / step);
            enter = enter.max(ends[0].min(ends[1]));
            leave = leave.min(ends[0].max(ends[1]));
        }
        if enter < leave {
            let cut = |(a, b): (f64, f64)| [(a, b.min(enter)), (a.max(leave), b)];
            left = left.into_iter().flat_map(cut).filter(|(a, b)| a < b).collect();
        }
    }
    let at = |t: f64| (p.0 + dx * t, p.1 + dy * t);
    left.into_iter().map(|(a, b)| (at(a), at(b))).collect()
}

/// 表の行。符号、式、面積。`first` は最初の形の番号
fn rows(area: &FloorArea, first: usize, subtotal: Option<[String; 2]>) -> Vec<[String; 3]> {
    let part = |(i, r): (usize, &Trapezoid)| {
        let of = if area.is_void(i) { "(吹抜け)" } else { "" };
        [mark(first + i), size_text(r) + of, format!("{:.4}", r.area().0)]
    };
    let (voids, floors): (Vec<_>, Vec<_>) =
        area.parts.iter().enumerate().partition(|(i, _)| area.is_void(*i));
    let mut rows: Vec<[String; 3]> = floors.into_iter().map(part).collect();
    if area.has_rest() {
        rows.push([String::new(), "面と面の細いすき間".into(), format!("{:.4}", area.rest.0)]);
    }
    rows.extend(subtotal.map(|[name, value]| [String::new(), name, value]));
    rows.extend(voids.into_iter().map(part));
    let loft = |(i, l): (usize, &LoftPart)| [mark(first + i), loft_text(l), format!("{:.4}", l.area.0)];
    rows.extend((area.parts.len()..).zip(&area.lofts).map(loft));
    rows
}

/// 表の欄の幅 mm
fn widths(rows: &[[String; 3]], head: [&str; 3], total: [&str; 2]) -> [f64; 3] {
    let mut out: [f64; 3] = std::array::from_fn(|i| {
        let body = rows.iter().map(|r| typeset::width(TEXT, false, &r[i]));
        body.fold(typeset::width(SMALL_TEXT, true, head[i]), f64::max) + FIELD_GAP
    });
    let [name, value] = total.map(|t| typeset::width(TEXT, true, t) + FIELD_GAP);
    out[1] = out[1].max(name - out[0]);
    out[2] = out[2].max(value);
    out
}

fn table(rows: &[[String; 3]], widths: [f64; 3], head: [&str; 3], total: [&str; 2]) -> String {
    let [a, b, c] = widths;
    let line = format!("{}mm + rgb(\"{}\")", LEADER.0.mm(), LEADER.1);
    let mut s = format!(
        "table(columns: ({a:.3}mm, {b:.3}mm, {c:.3}mm), rows: {ROW}mm, inset: (x: {SIDE}mm, y: 0mm), align: (left + horizon, left + horizon, right + horizon),\nstroke: (x, y) => if 0 < y and y <= {} {{ (bottom: {line}) }},\n",
        rows.len()
    );
    // String への書き込みは失敗しない
    let _ = writeln!(s, "table.header({}),", head.map(|t| plain(SMALL_TEXT, t)).join(", "));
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

    fn between(low: Point, high: Point) -> Trapezoid {
        bd_model::Rectangle { low, high }.into()
    }

    fn rectangle(x: f64, y: f64) -> Trapezoid {
        between(Point::new(0.0, 0.0), Point::new(x, y))
    }

    fn sample() -> Building {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");
        let files =
            bd_model::load(bd_model::ENTRY, |n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some))
                .unwrap();
        bd_model::parse(&files, bd_walls::TYPES).unwrap()
    }

    fn area(parts: Vec<Trapezoid>, rest: f64) -> FloorArea {
        FloorArea {
            area: SquareMeter(parts.iter().map(|r| r.area().0).sum::<f64>() + rest),
            counts_voids: false,
            parts,
            rest: SquareMeter(rest),
            boundary: Vec::new(),
            voids: Vec::new(),
            lofts: Vec::new(),
            void_boundary: Vec::new(),
        }
    }

    /// 寸法の文字の段の数が階で違っても、平面は紙の上の同じ位置に来る
    #[test]
    fn storeys_are_at_the_same_place_on_paper() {
        let slit = |x: f64| between(Point::new(x, x), Point::new(x + 60.0, x + 60.0));
        let areas =
            [area(vec![rectangle(3640.0, 3640.0)], 0.0), area(vec![slit(0.0), slit(60.0), slit(120.0)], 0.0)];
        let b = sample();
        let [(first, a), (second, c)] = [0, 1].map(|i| plane(&b, &areas.each_ref().map(ends), i, 100));
        assert!(first.dims_x.end() < second.dims_x.end() && first.dims_y.end() < second.dims_y.end());
        assert_eq!((first.corner, first.origin, a), (second.corner, second.origin, c));
    }

    #[test]
    fn diagonals_leave_room_for_marks() {
        let label = |x: f64| ((x, x), [2.0, 4.0], String::new());
        let (p, q) = ((0.0, 0.0), (10.0, 10.0));
        assert_eq!(around_labels(p, q, &[label(20.0)]), [(p, q)]);
        let found = around_labels(p, q, &[label(5.0)]);
        assert_eq!(found, [(p, (4.0, 4.0)), ((6.0, 6.0), q)]);
        assert_eq!(around_labels(p, q, &[label(5.0), label(8.0)]).len(), 3);
    }

    /// 床と通り芯の外の柱も図の範囲に入れ、集計の文字と重ねない
    #[test]
    fn the_plan_holds_columns_outside() {
        let mut b = sample();
        let before = plan_range(&b, 0);
        let mut post = b.storey_columns(0).next().unwrap().clone();
        (post.from.at, post.to.at) = (Point::new(4550.0, -910.0), Point::new(4550.0, -910.0));
        b.members.push(post);
        assert_eq!(before, [(0.0, 3640.0); 2]);
        assert_eq!(plan_range(&b, 0), [(0.0, 4550.0), (-910.0, 3640.0)]);
    }

    /// 符号は縮めない。入らない形では、平面の外へ引き出す
    #[test]
    fn marks_of_small_parts_are_led_out() {
        let b = sample();
        // 下の帯と中ほどの縦の帯は、1/100 で 2.8 mm しかない。縦の帯は上へ引き出す
        let parts = vec![
            between(Point::new(0.0, 0.0), Point::new(3640.0, 280.0)),
            between(Point::new(0.0, 280.0), Point::new(1820.0, 3640.0)),
            between(Point::new(1820.0, 280.0), Point::new(2100.0, 3640.0)),
            between(Point::new(2100.0, 280.0), Point::new(3640.0, 3640.0)),
        ];
        let areas = [area(parts, 0.0), area(vec![rectangle(3640.0, 3640.0)], 0.0)];
        let held = areas.each_ref().map(ends);
        let (plane, size) = plane(&b, &held, 0, 100);
        let (labels, callouts) = marks(&plane, &areas[0], 0);
        assert_eq!((labels.len(), callouts.iter().map(|c| c.index).collect::<Vec<_>>()), (2, vec![0, 2]));
        let margins = callout::margins(&[(plane, size, callouts)]);
        assert!(margins[0] > 5.0 && margins[1] > 5.0, "{margins:?}");
        for i in [0, 1] {
            let page = area_plan(&b, &areas, i, 100, None, ["床面積", "13.25"].map(String::from)).concat();
            assert!(page.contains("10pt") && !page.contains("text(size: 6pt, \"①"));
            assert_eq!(page.matches("circle(radius: 0.4mm").count(), [2, 0][i]);
        }
    }

    #[test]
    fn a_remainder_has_its_own_row() {
        let area = |rest| area(vec![rectangle(2000.0, 1000.0)], rest);
        assert_eq!(rows(&area(1e-9), 0, None), [["①", "2.000 × 1.000", "2.0000"]]);
        assert_eq!(rows(&area(0.0123), 0, None)[1], ["", "面と面の細いすき間", "0.0123"]);
    }

    #[test]
    fn marks_continue_to_the_next_storey() {
        let areas =
            [area(vec![rectangle(3640.0, 1820.0); 2], 0.0), area(vec![rectangle(3000.0, 3000.0)], 0.0)];
        let marks = [0, 1].map(|i| {
            let page =
                area_plan(&sample(), &areas, i, 100, None, ["床面積", "9.00"].map(String::from)).concat();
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

    /// 長方形でない床のない所には、角と図心を結ぶ線を引く
    #[test]
    fn a_slanted_void_is_crossed_at_its_center() {
        let p = [(0.0, 0.0), (910.0, 0.0), (910.0, 910.0)].map(|(x, y)| Point::new(x, y));
        let region: bd_model::Region = [p.as_slice()].into_iter().collect();
        let voids = bd_model::Area::of([&region], |[inside]| inside).pieces();
        assert_eq!(voids.len(), 1);
        let whole = || area(vec![rectangle(3640.0, 3640.0)], 0.0);
        let lines = |a: FloorArea| {
            area_plan(&sample(), &[a, whole()], 0, 100, None, ["床面積", "13.25"].map(String::from))
                .concat()
                .matches("line(")
                .count()
        };
        assert_eq!(lines(FloorArea { voids, ..whole() }) - lines(whole()), 4);
    }
}

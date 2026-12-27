//! 床面積の算定範囲の図と、長方形ごとの面積の表。値は [`bd_wood::FloorArea`] のもので、ここでは計算しない。

use super::*;
use bd_model::Rectangle;
use bd_wood::{Excluded, ExcludedKind, FloorArea, meters};

/// 算定範囲の縁と、長方形の境
const EDGE: Pen = Pen(LineWidth::Thick, "#000000", false);
const DIVISION: Pen = Pen(LineWidth::Fine, "#000000", false);
/// 入れない所の縁と、吹抜けの対角線
const EXCLUDED: Pen = Pen(LineWidth::ExtraFine, "#555555", false);
/// 長方形の符号の文字の大きさ pt。小さい長方形では下限まで縮める
const MARK: f64 = 10.0;
/// 図と表の間 mm
const TABLE_GAP: f64 = 8.0;
/// 表の1行の高さ mm
const ROW: f64 = 5.2;
/// 表の見出し
const HEAD: [&str; 3] = ["符号", "X方向 × Y方向 [m]", "面積 [m²]"];

/// 長方形の符号
fn mark(index: usize) -> String {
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
/// `total` は床面積の名前と値。返すのは、改ページで分けない部分と、図の下に続く表(右に置いたときは空)
pub fn area_plan(b: &Building, area: &FloorArea, storey: usize, scale: u32, total: [&str; 2]) -> [String; 2] {
    let mut figure = String::new();
    // String への書き込みは失敗しない
    let size = draw(&mut figure, b, area, storey, scale).unwrap_or_default();
    let rows = rows(area);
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

/// 図を描き、大きさ mm を返す
fn draw(
    s: &mut String,
    b: &Building,
    area: &FloorArea,
    storey: usize,
    scale: u32,
) -> std::result::Result<[f64; 2], std::fmt::Error> {
    let [(x0, x1), (y0, y1)] = plan_range(b, storey);
    let k = 1.0 / f64::from(scale);
    let [width, height] = [(x1 - x0) * k, (y1 - y0) * k];
    let ends = |of: fn(&Point) -> f64| {
        let mut v: Vec<f64> = area.parts.iter().flat_map(|r| [of(&r.low), of(&r.high)]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < EPS_MM);
        v
    };
    let dims_x = Dimensions::new(ends(|p| p.x.0), &b.grid_x, k, 1.0, true, 3.5);
    let dims_y = Dimensions::new(ends(|p| p.y.0), &b.grid_y, k, 1.0, false, 3.5);
    let (left, top) = (dims_y.end(), OVERRUN);
    let size = [left + width + OVERRUN, top + height + dims_x.end()];
    let plane = Plane { k, origin: (x0, y1), corner: (left, top), plan: [width, height], dims_x, dims_y };

    let marks = area.parts.iter().enumerate().filter_map(|(i, r)| label(&plane, r, &mark(i), MARK, true));
    let mut labels: Vec<Label> = marks.collect();
    let mut voids: Vec<At> = Vec::new();
    for x in &area.excluded {
        let names = names(&plane, x);
        if x.kind == ExcludedKind::Void {
            voids.extend(names.iter().map(|l| l.0));
        }
        labels.extend(names);
    }
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for r in &area.parts {
        c.fill(&r.corners().map(|p| plane.at(p)), FLOOR)?;
    }
    plane.guides(&mut c, b, &labels)?;
    for x in &area.excluded {
        for [p, q] in &x.boundary {
            c.line(plane.at(*p), plane.at(*q), EXCLUDED)?;
        }
        for r in x.parts.iter().filter(|_| x.kind == ExcludedKind::Void) {
            let [a, b, c1, d] = r.corners().map(|p| plane.at(p));
            c.line(a, c1, EXCLUDED)?;
            c.line(b, d, EXCLUDED)?;
        }
    }
    for r in &area.parts {
        c.polygon(&r.corners().map(|p| plane.at(p)), "none", DIVISION)?;
    }
    for [p, q] in &area.boundary {
        c.line(plane.at(*p), plane.at(*q), EDGE)?;
    }
    for (center, size, t) in labels {
        // 吹抜けの対角線を、文字の所だけ隠す
        if voids.contains(&center) {
            let [w, h] = size;
            c.cell(
                center,
                size,
                "center",
                false,
                &format!("box(fill: white, width: {w:.3}mm, height: {h:.3}mm)"),
            )?;
        }
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")?;
    Ok(size)
}

/// 長方形の中央に置く文字。入らなければ下限の大きさまで縮め、縦長の所では縦に書く。
/// それでも入らないときは、`always` なら下限の大きさではみ出させる
fn label(plane: &Plane, r: &Rectangle, t: &str, size: f64, always: bool) -> Option<Label> {
    let [w, h] = r.size().map(|v| v.0 * plane.k);
    let at_one = typeset::width(1.0, false, t);
    // 1 ポイントの文字の、長さと高さ mm
    let fits = |long: f64, wide: f64| (long / (at_one + 0.1)).min(wide / 0.4);
    let up = fits(w, h) < size && fits(h, w) > fits(w, h) && t.chars().count() > 1;
    let room = if up { fits(h, w) } else { fits(w, h) };
    if room < MIN_TEXT && !always {
        return None;
    }
    let size = size.min(room).max(MIN_TEXT);
    let (long, wide) = (at_one * size + 0.8, size * 0.4);
    let body = plain(size, t);
    let (frame, body) = if up {
        ([wide, long], format!("rotate(-90deg, reflow: true, {body})"))
    } else {
        ([long, wide], body)
    };
    Some((plane.at(r.center()), frame, body))
}

/// 入れない所の名前。入る長方形のすべてに書き、どこにも入らなければ一番大きい所に書く
fn names(plane: &Plane, x: &Excluded) -> Vec<Label> {
    let name = x.kind.label();
    let some: Vec<Label> = x.parts.iter().filter_map(|r| label(plane, r, name, LABEL_TEXT, false)).collect();
    if !some.is_empty() {
        return some;
    }
    let largest = x.parts.iter().max_by(|a, b| a.area().0.total_cmp(&b.area().0));
    largest.and_then(|r| label(plane, r, name, LABEL_TEXT, true)).into_iter().collect()
}

/// 表の行。符号、式、面積
fn rows(area: &FloorArea) -> Vec<[String; 3]> {
    let part = |(i, r): (usize, &Rectangle)| {
        let [x, y] = r.size().map(meters);
        [mark(i), format!("{x} × {y}"), format!("{:.4}", r.area().0)]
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
    let [name, value] = total.map(|t| format!("strong({})", plain(TEXT, t)));
    let _ = write!(s, "table.cell(colspan: 2, {name}), {value})");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::units::SquareMeter;

    /// 紙の上の 1 mm が実際の 100 mm になる平面
    fn plane() -> Plane {
        let dims = |below| Dimensions::new(Vec::new(), &[], 0.01, 1.0, below, 3.5);
        Plane {
            k: 0.01,
            origin: (0.0, 0.0),
            corner: (0.0, 0.0),
            plan: [100.0, 100.0],
            dims_x: dims(true),
            dims_y: dims(false),
        }
    }

    fn rectangle(x: f64, y: f64) -> Rectangle {
        Rectangle { low: Point::new(0.0, 0.0), high: Point::new(x, y) }
    }

    #[test]
    fn names_fit_in_their_places() {
        let excluded = |kind, parts| Excluded { kind, parts, boundary: Vec::new() };
        let turned = |l: &Label| l.2.contains("rotate");
        // 広い所では横に、縦長の所では縦に書く
        let wide = names(&plane(), &excluded(ExcludedKind::LeanTo, vec![rectangle(3000.0, 1000.0)]));
        assert!(wide.len() == 1 && !turned(&wide[0]) && wide[0].2.contains("下屋"));
        let tall = names(&plane(), &excluded(ExcludedKind::Courtyard, vec![rectangle(400.0, 3000.0)]));
        assert!(tall.len() == 1 && turned(&tall[0]) && tall[0].2.contains("中庭"));
        // 入る所にだけ書き、どこにも入らなければ、一番大きい所にはみ出させる
        let some = vec![rectangle(3000.0, 1000.0), rectangle(100.0, 100.0)];
        assert_eq!(names(&plane(), &excluded(ExcludedKind::Void, some)).len(), 1);
        let small = vec![rectangle(100.0, 100.0), rectangle(200.0, 100.0)];
        let small = names(&plane(), &excluded(ExcludedKind::Void, small));
        assert!(small.len() == 1 && small[0].0 == (1.0, -0.5) && small[0].2.contains("6pt"), "{small:?}");
    }

    #[test]
    fn a_remainder_has_its_own_row() {
        let area = |rest| FloorArea {
            area: SquareMeter(2.0 + rest),
            parts: vec![rectangle(2000.0, 1000.0)],
            rest: SquareMeter(rest),
            boundary: Vec::new(),
            excluded: Vec::new(),
        };
        assert_eq!(rows(&area(1e-9)), [["①", "2.000 × 1.000", "2.0000"]]);
        assert_eq!(rows(&area(0.0123))[1], ["", "面と面の細いすき間", "0.0123"]);
    }

    #[test]
    fn marks_are_circled_while_the_font_has_them() {
        assert_eq!([0, 19, 20, 34, 35, 49, 50].map(mark), ["①", "⑳", "㉑", "㉟", "㊱", "㊿", "(51)"]);
        // 書体にない文字の幅は、ちょうど全角1文字分になる。丸囲みの数字は書体にあることを、PDF の警告で確かめる
    }
}

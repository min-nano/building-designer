//! 四分割法の側端部分の床面積の図と表、地震力に対する必要壁量の表。値は [`bd_wood::BalanceSide`] のもので、ここでは計算しない。

use super::area::{EDGE, beside, loft_text, lofts, mark, plane, rim, size_head, size_text, voids, widened};
use super::balance::{of_storey, on_paper, quarters, side_floor, side_ink};
use super::callout::{self, Callout, label, room};
use super::*;
use bd_model::Trapezoid;
use bd_wood::{BalanceSide, FloorArea, LoftPart};

/// 床面積の表の1行の高さ mm
const ROW: f64 = 5.2;
/// 床面積の表の見出し
const AREA_HEAD: [&str; 5] = ["方向", "側端部分", "符号", "幅 [m] × 奥行 [m]", "面積 [m²]"];
/// 側端部分を分けた形と、符号。番号は各階の床面積の図の続きで、図を通して振る。紙の上の並びの順
fn parts(
    w: &WallQuantity,
    storey: usize,
) -> impl Iterator<Item = (&Balance, &BalanceSide, &Trapezoid, String)> {
    shapes(w, storey).filter_map(|(x, side, shape, mark)| match shape {
        Shape::Floor(r) => Some((x, side, r, mark)),
        Shape::Loft(_) => None,
    })
}

/// 側端部分で符号を付ける形
#[derive(Clone, Copy)]
enum Shape<'w> {
    Floor(&'w Trapezoid),
    Loft(&'w LoftPart),
}

impl Shape<'_> {
    /// 表の欄に書く式と面積
    fn cells(self) -> [String; 2] {
        let (text, area) = match self {
            Self::Floor(r) => (size_text(r), r.area()),
            Self::Loft(l) => (loft_text(l), l.area),
        };
        [text, format!("{:.4}", area.0)]
    }
}

/// 側端部分を分けた形と、そこに入る小屋裏。側端部分ごとに、床の後に小屋裏が続く
fn shapes(
    w: &WallQuantity,
    storey: usize,
) -> impl Iterator<Item = (&Balance, &BalanceSide, Shape<'_>, String)> {
    let all = w.balances.iter().flat_map(|x| {
        on_paper(x).into_iter().flat_map(move |side| {
            let floors = side.parts.iter().map(Shape::Floor);
            floors.chain(side.lofts.iter().map(Shape::Loft)).map(move |shape| (x, side, shape))
        })
    });
    // 階全体の床を分けた長方形と、同じ番号にしない
    let first: usize = w.floor_areas.iter().map(FloorArea::marks).sum();
    let marked = all.enumerate().map(move |(i, (x, side, shape))| (x, side, shape, mark(first + i)));
    marked.filter(move |(x, ..)| x.storey == storey + 1)
}

/// 側端部分1つの形と符号
fn own_shapes<'w>(w: &'w WallQuantity, storey: usize, side: &BalanceSide) -> Vec<(Shape<'w>, String)> {
    let here = shapes(w, storey).filter(|(_, other, ..)| std::ptr::eq(*other, side));
    here.map(|(_, _, shape, mark)| (shape, mark)).collect()
}

/// 縮尺 1/`scale` の側端部分の床面積の図と表。置き方と返すものは [`super::area_plan`] と同じ
pub fn side_area_plan(b: &Building, w: &WallQuantity, storey: usize, scale: u32) -> [String; 2] {
    // 寸法は、床を分けた長方形の端と、端から 1/4 の線を押さえる
    let ends = |i: usize| {
        let mut ends = balance::held(of_storey(w, i));
        let lofts = w.floor_areas[i].lofts.iter().map(|l| &l.part);
        for (r, all) in w.floor_areas[i].parts.iter().chain(lofts).flat_map(|r| [(r, 0), (r, 1)]) {
            ends[all].extend(r.corners().map(|p| if all == 0 { p.x.0 } else { p.y.0 }));
        }
        ends.map(in_order)
    };
    let ends: Vec<_> = (0..w.floor_areas.len()).map(ends).collect();
    let figure = |i: usize| {
        let (plane, size) = plane(b, &ends, i, scale);
        let callouts = marks(w, i, &plane).1;
        (plane, size, callouts)
    };
    let margins = callout::margins(&(0..ends.len()).map(figure).collect::<Vec<_>>());
    let (plane, size) = widened(plane(b, &ends, storey, scale), margins);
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
    let corners = |r: &Trapezoid| r.corners().map(|p| plane.at(p));
    let (labels, callouts) = marks(w, storey, plane);
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for r in &area.parts {
        c.fill(&corners(r), balance::REST)?;
    }
    for (x, _, r, _) in parts(w, storey) {
        c.fill(&corners(r), side_floor(x.direction))?;
    }
    plane.guides(&mut c, b, &labels)?;
    voids(&mut c, area, plane, &labels)?;
    for (d, [p, q]) in divisions(w, storey) {
        c.line(plane.at(p), plane.at(q), Pen(LineWidth::Medium, side_ink(d), Dash::Solid))?;
    }
    for [p, q] in &area.boundary {
        c.line(plane.at(*p), plane.at(*q), EDGE)?;
    }
    lofts(&mut c, area, plane, &labels)?;
    quarters(&mut c, of_storey(w, storey), plane, &labels)?;
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    let directions: Vec<Direction> = shapes(w, storey).map(|(x, ..)| x.direction).collect();
    for x in &callouts {
        callout::draw(&mut c, plane, x, [side_ink(directions[x.index]); 2])?;
    }
    write!(c.s, "}})")
}

/// 側端部分の中で、分けた形どうしが接する線。隅では2つの方向の側端部分が重なるので、方向を添える
fn divisions(w: &WallQuantity, storey: usize) -> Vec<(Direction, [Point; 2])> {
    // 分けた形は、軸に平行な辺だけで接する。下と上、左と右の辺
    let level = |[p, q]: [Point; 2]| (p.y == q.y).then_some([p, q]);
    let upright = |[p, q]: [Point; 2]| (p.x == q.x).then_some([p, q]);
    let mut out = Vec::new();
    for (x, side) in of_storey(w, storey).iter().flat_map(|x| x.sides.iter().map(move |s| (x, s))) {
        for (a, b) in side.parts.iter().flat_map(|a| side.parts.iter().map(move |b| (a, b))) {
            let ([_, a1, a2, a3], [b0, b1, _, b3]) = (a.corners(), b.corners());
            let shared = |[p, q]: [Point; 2], [s, t]: [Point; 2]| {
                let low = Point::new(p.x.0.max(s.x.0), p.y.0.max(s.y.0));
                let high = Point::new(q.x.0.min(t.x.0), q.y.0.min(t.y.0));
                (low, high)
            };
            if let Some((top, bottom)) = level([a3, a2]).zip(level([b0, b1])) {
                let (low, high) = shared(top, bottom);
                if top[0].y == bottom[0].y && low.x.0 < high.x.0 {
                    out.push((x.direction, [low, high]));
                }
            }
            if let Some((right, left)) = upright([a1, a2]).zip(upright([b0, b3])) {
                let (low, high) = shared(right, left);
                if right[0].x == left[0].x && low.y.0 < high.y.0 {
                    out.push((x.direction, [low, high]));
                }
            }
        }
    }
    out
}

/// 側端部分の床の符号。長方形の中で、ほかの符号と線に重ならず、もう一方の方向の側端部分にもなるべく入らない、
/// 中央に一番近い所に置く。入らない符号は引き出す
fn marks(w: &WallQuantity, storey: usize, plane: &Plane) -> (Vec<Label>, Vec<Callout>) {
    /// 中央から端までを分ける数
    const STEPS: i32 = 8;
    // 線は、太さと少しの空きを足した帯とみなす
    let band = |a: At, b: At| {
        Rect::between((a.0.min(b.0) - 0.2, a.1.min(b.1) - 0.2), (a.0.max(b.0) + 0.2, a.1.max(b.1) + 0.2))
    };
    let mut lines: Vec<Rect> =
        divisions(w, storey).into_iter().map(|(_, [p, q])| band(plane.at(p), plane.at(q))).collect();
    let ((left, top), [width, height]) = (plane.corner, plane.plan);
    for side in of_storey(w, storey).iter().flat_map(|x| &x.sides) {
        let at = plane.at(Point { x: side.half.at, y: side.half.at });
        lines.push(if side.half.by_x {
            band((at.0, top), (at.0, top + height))
        } else {
            band((left, at.1), (left + width, at.1))
        });
    }
    let mut out: Vec<Label> = Vec::new();
    let mut rest = Vec::new();
    for (index, (x, _, shape, t)) in shapes(w, storey).enumerate() {
        let others: Vec<Rect> = parts(w, storey)
            .filter(|(other, ..)| other.direction != x.direction)
            .map(|(_, _, r, _)| r.bounds())
            .map(|r| Rect::between(plane.at(r.low), plane.at(r.high)))
            .collect();
        // 小屋裏は床と重なるので、床の符号と見分けられるように、いつも引き出す
        let r = match shape {
            Shape::Floor(r) => r,
            Shape::Loft(l) => {
                rest.push((index, &l.part, t, [others, rim(plane, l)].concat()));
                continue;
            }
        };
        let Some((center, size, body)) = label(plane, r, &t) else {
            rest.push((index, r, t, others));
            continue;
        };
        // 形からはみ出さない範囲で動かす
        let room = [0, 1].map(|i| ((room(r)[i] * plane.k - size[i]) / 2.0).max(0.0));
        let steps = (-STEPS..=STEPS).flat_map(|i| (-STEPS..=STEPS).map(move |j| [i, j]));
        let places = steps.map(|[i, j]| {
            let shift =
                [room[0] * f64::from(i) / f64::from(STEPS), room[1] * f64::from(j) / f64::from(STEPS)];
            let at = (center.0 + shift[0], center.1 + shift[1]);
            let here = Rect::around(at, size);
            let hits = |all: &[Rect]| all.iter().filter(|o| here.overlap(o) > 0.0).count();
            let taken = out.iter().filter(|(c, s, _)| here.overlap(&Rect::around(*c, *s)) > 0.0).count();
            let shared: f64 = others.iter().map(|o| here.overlap(o)).sum();
            ([taken, hits(&lines), usize::from(shared > 0.0)], shift[0].hypot(shift[1]), at)
        });
        let best = places.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        out.push((best.map_or(center, |p| p.2), size, inked(x.direction, &body)));
    }
    let callouts = callout::arrange(plane, &rest, &out);
    (out, callouts)
}

/// 文字を、側端部分の方向の色にする
fn inked(d: Direction, body: &str) -> String {
    format!("{{ set text(fill: rgb(\"{}\")); {body} }}", side_ink(d))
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
    let [a, b, c, _, e] = AREA_HEAD;
    let heads = [a, b, c, size_head(parts(w, storey).map(|(_, _, r, _)| r)), e];
    let mut widths = heads.map(|t| typeset::width(SMALL_TEXT, true, t));
    let mut fit = |i: usize, t: &str| widths[i] = widths[i].max(typeset::width(TEXT, false, t));
    let mut cells = Vec::new();
    let mut count = 0;
    for x in of_storey(w, storey) {
        fit(0, &format!("{}方向", direction(x.direction)));
        let mut rows = Vec::new();
        for side in on_paper(x) {
            let own = own_shapes(w, storey, side);
            let line = |(shape, mark): &(Shape, String)| {
                let [text, area] = shape.cells();
                [mark.clone(), text, area]
            };
            let mut lines: Vec<[String; 3]> = own.iter().map(line).collect();
            if own.len() != 1 {
                let name = if own.is_empty() { "床なし" } else { "合計" };
                lines.push([String::new(), name.into(), format!("{:.4}", side.area.0)]);
            }
            fit(1, &side.name);
            for (i, t) in lines.iter().flat_map(|l| l.iter().enumerate()) {
                fit(i + 2, t);
            }
            rows.push(format!("table.cell(rowspan: {}, {})", lines.len(), plain(TEXT, &side.name)));
            for [mark, size, area] in &lines {
                rows.push(inked(x.direction, &plain(TEXT, mark)));
                rows.extend([size, area].map(|t| plain(TEXT, t)));
            }
            count += lines.len();
        }
        let lines = on_paper(x).map(|side| {
            let count = side.parts.len() + side.lofts.len();
            count + usize::from(count != 1)
        });
        cells.push(direction_cell(x.direction, lines.iter().sum()));
        cells.extend(rows);
    }
    let widths = widths.map(|v| v + FIELD_GAP);
    let table = format!(
        "table(columns: ({}), rows: {ROW}mm, inset: (x: {SIDE}mm, y: 0mm), align: (x, y) => (if x == 4 {{ right }} else {{ center }}) + horizon, stroke: (x, y) => if y > 0 {{ (bottom: {}) }},\ntable.header({}),\n{})",
        widths.map(|v| format!("{v:.3}mm")).join(", "),
        line(),
        heads.map(|t| plain(SMALL_TEXT, t)).join(", "),
        cells.join(", ")
    );
    (table, [widths.iter().sum(), (count + 1) as f64 * ROW])
}

/// 地震力に対する必要壁量の値の表。階ごとに、階全体の行と側端部分の行をまとめる。建物と同じに、上の階を上に書く
pub fn required(w: &WallQuantity) -> String {
    let heads = [
        ["階", ""],
        ["方向", ""],
        ["側端部分", ""],
        ["符号", ""],
        [
            if w.floor_areas.iter().any(FloorArea::has_added) {
                "掛ける床面積"
            } else {
                "床面積 Af"
            },
            "[m²]",
        ],
        ["単位面積あたりの必要壁量 Lwi", "[cm/m²]"],
        ["必要壁量", "[cm]"],
    ];
    let heads: Vec<String> = heads
        .iter()
        .map(|[name, unit]| match *unit {
            "" => format!("[#{}]", typeset::math(name)),
            // 単位の途中では折り返さない
            unit => format!("[#{} #box({})]", typeset::math(name), text(unit)),
        })
        .collect();
    let row = |marks: &[String], area: f64, per_area: f64, required: f64| {
        // 長方形が多ければ、番号の範囲で書く。番号は続いている
        let marks = match marks {
            [] => "床なし".to_string(),
            [first, _, .., last] if marks.len() > 3 => format!("{first}〜{last}"),
            _ => marks.join("+"),
        };
        [
            cell(&marks),
            cell(&format!("{area:.4}")),
            cell(&per_area_text(per_area)),
            format!("[*#{}*]", text(&ceil_text(required, 1))),
        ]
    };
    let mut cells = Vec::new();
    for (i, floor) in w.floor_areas.iter().enumerate().rev() {
        let value = |kind: &str| {
            let id = format!("{kind}-{}", i + 1);
            w.steps.iter().find(|x| x.id == id).map_or(0.0, |x| x.value)
        };
        let first: usize = w.floor_areas[..i].iter().map(FloorArea::marks).sum();
        let marks: Vec<String> = (first..first + floor.marks()).map(mark).collect();
        let here = of_storey(w, i);
        let count = 1 + here.iter().map(|x| x.sides.len()).sum::<usize>();
        cells.push(format!("table.cell(rowspan: {count})[{}階]", i + 1));
        cells.push("table.cell(colspan: 2)[階全体]".to_string());
        cells.extend(row(&marks, floor.area.0, value("lw"), value("seismic")));
        for x in here {
            cells.push(format!(
                "table.cell(rowspan: {}, fill: rgb(\"{}\"))[{}方向]",
                x.sides.len(),
                side_floor(x.direction),
                direction(x.direction)
            ));
            for side in on_paper(x) {
                let marks: Vec<String> = own_shapes(w, i, side).into_iter().map(|(_, mark)| mark).collect();
                cells.push(cell(&side.name));
                cells.extend(row(&marks, side.area.0, side.per_area, side.required.0));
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

/// 必要壁量の表に書く、単位面積あたりの必要壁量。表の数字で掛け算を確かめられるように、小数第4位まで書く。
/// 整数と、小数第2位までで言い切れる値は、そこまでで止める(表計算ツールと同じ式では整数になる)
pub fn per_area_text(v: f64) -> String {
    let long = ceil_text(v, 4);
    let short = long.strip_suffix(".0000").or_else(|| long.strip_suffix("00"));
    short.map_or(long.clone(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1階の図の (符号の四角, その長方形, 区切り線)。`is_split` なら、側端部分の長方形をどれも長い方の 1/2 で分ける
    fn drawn(is_split: bool) -> (Vec<Rect>, Vec<Rect>, Vec<Rect>) {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");
        let files =
            bd_model::load(bd_model::ENTRY, |n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some))
                .unwrap();
        let b = bd_model::parse(&files, bd_walls::TYPES).unwrap();
        let mut w = bd_wood::wall_quantity(&b).unwrap();
        for side in w.balances.iter_mut().flat_map(|x| &mut x.sides).filter(|_| is_split) {
            let whole = side.parts.remove(0);
            let bd_model::Rectangle { low, high } = whole.bounds();
            let middle = |a: f64, b: f64| (a + b) / 2.0;
            let (p, q) = if high.x.0 - low.x.0 > high.y.0 - low.y.0 {
                let x = middle(low.x.0, high.x.0);
                (Point::new(x, high.y.0), Point::new(x, low.y.0))
            } else {
                let y = middle(low.y.0, high.y.0);
                (Point::new(high.x.0, y), Point::new(low.x.0, y))
            };
            side.parts =
                [(low, p), (q, high)].map(|(low, high)| bd_model::Rectangle { low, high }.into()).to_vec();
        }
        let (plane, _) = plane(&b, &[Default::default(), Default::default()], 0, 50);
        let marks = marks(&w, 0, &plane).0.iter().map(|(c, s, _)| Rect::around(*c, *s)).collect();
        let on_page = |p: Point, q: Point| Rect::between(plane.at(p), plane.at(q));
        let floors = parts(&w, 0).map(|(_, _, r, _)| on_page(r.bounds().low, r.bounds().high)).collect();
        let lines = divisions(&w, 0).into_iter().map(|(_, [p, q])| on_page(p, q)).collect();
        (marks, floors, lines)
    }

    #[test]
    fn a_mark_of_an_undivided_side_stays_at_the_center() {
        let (marks, floors, lines) = drawn(false);
        assert!(lines.is_empty());
        assert_eq!(marks.len(), 4);
        for (m, f) in marks.iter().zip(&floors) {
            for i in 0..2 {
                assert!((m.0[i] + m.0[i + 2] - f.0[i] - f.0[i + 2]).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn marks_of_divided_sides_avoid_lines_and_each_other() {
        let (marks, floors, lines) = drawn(true);
        // 側端部分1つに区切りは1本で、外形は区切りにしない
        assert_eq!((marks.len(), lines.len()), (8, 4));
        for (i, m) in marks.iter().enumerate() {
            let own = (m.0[2] - m.0[0]) * (m.0[3] - m.0[1]);
            assert!((m.overlap(&floors[i]) - own).abs() < 1e-9, "長方形からはみ出した符号");
            assert!(marks[..i].iter().all(|o| m.overlap(o) == 0.0), "重なった符号");
            for l in &lines {
                let thick = Rect([l.0[0] - 0.1, l.0[1] - 0.1, l.0[2] + 0.1, l.0[3] + 0.1]);
                assert_eq!(m.overlap(&thick), 0.0, "区切り線に重なった符号");
            }
        }
    }
}

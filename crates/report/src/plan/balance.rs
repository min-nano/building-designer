//! 壁の配置(四分割法)の図の中身と、側端部分の必要壁量の表。割り付けは存在壁量の図と同じ。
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

/// 側端部分ごとの集計と、その間に壁率比。集計は側端部分の中央に合わせる。倍率の上限をかけた値で書く
fn groups<'w>(x: &Balance, lines: &[&'w WallLine]) -> Vec<Group<'w>> {
    let Some(c) = x.checks.first() else { return Vec::new() };
    let [low, high] = x.sides.each_ref().map(|s| s.half.at.0);
    // 端から 1/4 の幅の半分
    let half = (high - low) / 4.0;
    let side = |side: &BalanceSide| {
        let i = usize::from(side.half.upper);
        let totals = vec![
            Total::new(format!("{}の存在壁量", side.name), floor_text(c.existing[i].0, 1)),
            Total::new("必要壁量", ceil_text(side.required.0, 1)),
            Total::new("壁量充足率", &c.sufficiency_text[i]),
        ];
        let center = Some(side.half.at.0 + if side.half.upper { half } else { -half });
        Group { center, lines: lines.iter().filter(|l| side.holds(l.position)).copied().collect(), totals }
    };
    let ratio = Total::new(format!("{}方向の壁率比", direction(x.direction)), &c.ratio_text);
    let ratio = Group {
        center: Some((low + high) / 2.0),
        lines: Vec::new(),
        totals: vec![Total { verdict: Some(c.ok), ..ratio }],
    };
    let [first, second] = on_paper(x).map(side);
    vec![first, ratio, second]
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

/// 側端部分の必要壁量の表。行を左から、(幅 × 奥行 = 床面積) × Lw = 必要壁量 と読めるように並べる。
/// 長方形が2つ以上の側端部分は、合計の行で掛ける
pub fn balance_required(w: &WallQuantity, storey: usize) -> String {
    let line = format!("{}mm + rgb(\"{}\")", LEADER.0.mm(), LEADER.1);
    let heads = REQUIRED.map(|lines| {
        if lines.is_empty() {
            return "[]".to_string();
        }
        let lines: Vec<String> = lines.iter().map(|t| typeset::math(t)).collect();
        format!("strong(text(size: {SMALL_TEXT}pt, {}))", lines.join(" + linebreak() + "))
    });
    let mut cells = Vec::new();
    for x in of_storey(w, storey) {
        let sides = on_paper(x).map(|side| rows(w, storey, side));
        cells.push(format!(
            "table.cell(rowspan: {}, fill: rgb(\"{}\"), {})",
            sides.iter().map(Vec::len).sum::<usize>(),
            side_floor(x.direction),
            plain(TEXT, &format!("{}方向", direction(x.direction)))
        ));
        for (side, rows) in on_paper(x).into_iter().zip(sides) {
            cells.push(format!("table.cell(rowspan: {}, {})", rows.len(), plain(TEXT, &side.name)));
            cells.extend(rows.into_iter().flatten());
        }
    }
    format!(
        "#table(columns: {}, inset: (x, y) => (left: if x in (4, 5, 6, 7) {{ 0.6mm }} else {{ 2mm }}, right: if x in (3, 4, 5, 6) {{ 0.6mm }} else {{ 2mm }}, y: 1.2mm), align: (x, y) => (if x in (3, 5, 7, 11) {{ right }} else if x in (4, 6, 8, 9, 10) {{ center }} else {{ left }}) + horizon, stroke: (x, y) => if y > 0 {{ (bottom: {line}) }},\ntable.header({}),\n{})\n",
        REQUIRED.len(),
        heads.join(", "),
        cells.join(", ")
    )
}

/// 必要壁量の表の見出し。記号の欄は空ける。2つ並べたものは、2行に分けて書く
const REQUIRED: [&[&str]; 12] = [
    &["方向"],
    &["側端部分"],
    &["符号"],
    &["幅 [m]"],
    &[],
    &["奥行 [m]"],
    &[],
    &["床面積 [m²]"],
    &[],
    &["床面積あたりの必要壁量", "Lw [cm/m²]"],
    &[],
    &["必要壁量 [cm]"],
];
/// 平屋とみなして求めた値に添える文字と、値との間 mm
const ONE_STOREY: &str = "平屋";
const NOTE_GAP: f64 = 1.2;
/// 括弧と、中の数字との間 mm
const BRACKET_GAP: f64 = 0.8;

/// 必要壁量の表に書く、床面積あたりの必要壁量。表の数字で掛け算を確かめられるように、ほかの表より細かく、小数第4位まで書く。
/// 小数第2位までで言い切れる値(表計算ツールと同じ式では整数)は、ほかの表と同じに書く
pub fn per_area_text(v: f64) -> String {
    let long = ceil_text(v, 4);
    match long.strip_suffix("00") {
        Some(short) => short.to_string(),
        None => long,
    }
}

/// 側端部分1つの行。符号から右の欄を、行ごとに並べる
fn rows(w: &WallQuantity, storey: usize, side: &BalanceSide) -> Vec<Vec<String>> {
    let empty = || "[]".to_string();
    // 掛ける床面積だけを括弧で囲む。囲まない行にも見えない括弧を置き、数字をそろえる
    let bracket = |t: &str, shown: bool| {
        let t = plain(TEXT, t);
        if shown { t } else { format!("hide({t})") }
    };
    let area = |v: f64, shown: bool| {
        format!("{} + h({BRACKET_GAP}mm) + {}", plain(TEXT, &format!("{v:.4}")), bracket(")", shown))
    };
    let size =
        |t: &str, shown: bool| format!("{} + h({BRACKET_GAP}mm) + {}", bracket("(", shown), plain(TEXT, t));
    let required = format!("strong({})", plain(TEXT, &ceil_text(side.required.0, 1)));
    if side.parts.is_empty() {
        // 掛ける床がないので、式にしない
        let name = format!("table.cell(colspan: 4, align: right + horizon, {})", plain(TEXT, "床なし"));
        return vec![vec![name, empty(), area(side.area.0, false), empty(), empty(), empty(), required]];
    }
    let per_area = plain(TEXT, &per_area_text(side.per_area));
    let per_area = if side.is_one_storey {
        // 値を欄の中央から動かさないように、見えない同じ文字を反対側に置く
        let note = plain(SMALL_TEXT, ONE_STOREY);
        format!("{note} + h({NOTE_GAP}mm) + {per_area} + h({NOTE_GAP}mm) + hide({note})")
    } else {
        per_area
    };
    let product = [plain(TEXT, "×"), per_area, plain(TEXT, "="), required];
    let own = parts(w, storey).filter(|(_, other, ..)| std::ptr::eq(*other, side));
    let only = side.parts.len() == 1;
    let mut rows: Vec<Vec<String>> = own
        .map(|(_, _, r, mark)| {
            let [x, y] = r.size().map(meters);
            let [times, equals] = ["×", "="].map(|t| plain(TEXT, t));
            vec![plain(TEXT, &mark), size(&x, only), times, plain(TEXT, &y), equals, area(r.area().0, only)]
        })
        .collect();
    if let [row] = rows.as_mut_slice() {
        row.extend(product);
        return rows;
    }
    for row in &mut rows {
        row.extend(std::iter::repeat_with(empty).take(product.len()));
    }
    let total = format!("table.cell(colspan: 4, align: right + horizon, {})", size("合計", true));
    rows.push([total, plain(TEXT, "="), area(side.area.0, true)].into_iter().chain(product).collect());
    rows
}

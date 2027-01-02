//! 壁の配置の検討(四分割法)。階と方向ごとに、両端 1/4 の側端部分の壁量充足率と壁率比を求める。

use crate::lofts::{self, LoftPart, StoreyLofts};
use crate::seismic::as_lower;
use crate::{
    FloorArea, MAX_MULTIPLIER, Segment, Step, TOLERANCE, WallLine, floor_text, line_label, wall_lines,
};
use bd_model::units::{Mm, SquareMeter, WallCm};
use bd_model::{Area, Building, Direction, GridLine, Half, Point, Region, Source, Trapezoid};
use serde::Serialize;

/// 側端部分の取り方と、壁率比の判定の根拠。令和7年告示第976号までを反映した法令集の条文で、第四に改正がないことを確かめた
pub const BALANCE: Source =
    Source { title: "昭56建告1100号 第四", checked_on: "2026-12-27", unverified: "" };

/// 倍率の和が 7 を超えるときに、上限をかけない値でも確かめる根拠
pub const UNCAPPED: Source =
    Source {
        title: "令和7年3月17日 国住指第425号 別添", checked_on: "2026-12-27", unverified: ""
    };

/// 壁率比の下限
const LEAST_RATIO: f64 = 0.5;

/// 側端部分1つ
#[derive(Debug, Clone, Serialize)]
pub struct BalanceSide {
    /// 端に一番近い通りの名前を借りた呼び方。X1側、Y5側 など
    pub name: String,
    /// 端から 1/4 の線と、この部分のある側
    pub half: Half,
    /// 計算機の端数とみなす差 mm。[`Building::gap`]
    #[serde(skip)]
    gap: f64,
    /// 床のある範囲を分けた長方形・台形・三角形。平面図で上から、左から。掛ける床面積に吹抜けを含めるときは、吹抜けの範囲も入る
    pub parts: Vec<Trapezoid>,
    /// この部分に入る、この階と上の階の小屋裏。零にできるものは入れない
    pub lofts: Vec<LoftPart>,
    /// 掛ける床面積。`parts` の面積と、`lofts` の小屋裏面積の合計
    pub area: SquareMeter,
    /// 建物より低いので、何階建ての必要壁量を使うか。建物全体と同じ階数なら None
    pub as_storeys: Option<usize>,
    /// 単位面積あたりの必要壁量 cm/m²
    pub per_area: f64,
    pub required: WallCm,
    /// 範囲にある耐力壁の、通りごとの集計。位置の小さい順。斜めの壁は、範囲に入る長さの分
    pub lines: Vec<WallLine>,
}

impl BalanceSide {
    /// 線分の一部でも、この側端部分にあるか
    pub fn holds(&self, ends: [Point; 2]) -> bool {
        part_in(&self.half, ends, self.gap).is_some()
    }
}

/// 倍率の取り方1つについての、両側の壁量充足率と壁率比。値の組は [`Balance::sides`] の順
#[derive(Debug, Clone, Serialize)]
pub struct BalanceCheck {
    /// 重なった倍率の和に、上限 7 をかけない値で求めたか
    pub is_uncapped: bool,
    pub existing: [WallCm; 2],
    /// 存在壁量 ÷ 必要壁量。床がなく、必要壁量が 0 なら None
    pub sufficiency: [Option<f64>; 2],
    /// 切り捨てた壁量充足率。両側とも 1 を超えるときは、判定の式にする
    pub sufficiency_text: [String; 2],
    /// 壁量充足率の小さい方 ÷ 大きい方。求められなければ None
    pub ratio: Option<f64>,
    /// 判定の式。両側の壁量充足率が 1 を超えて検討しないときと、求められないときは「—」
    pub ratio_text: String,
    /// 両側の壁量充足率が 1 を超えるので、壁率比を問わないか
    pub is_sufficient: bool,
    pub ok: bool,
}

/// 1つの階の、1つの向きの壁の配置
#[derive(Debug, Clone, Serialize)]
pub struct Balance {
    /// 1 か 2
    pub storey: usize,
    /// 壁の向き。X方向の壁は Y方向の両端の、Y方向の壁は X方向の両端の側端部分を比べる
    pub direction: Direction,
    /// 座標の小さい側、大きい側の順
    pub sides: [BalanceSide; 2],
    /// 倍率の和が 7 を超える壁が側端部分にあれば、上限をかけた値とかけない値の2つ
    pub checks: Vec<BalanceCheck>,
    pub ok: bool,
}

/// 側端部分の範囲。両端は、階の床の高さでの屋内と、床面積に入れる屋外床の範囲の端
fn halves(b: &Building, storey: usize, direction: Direction) -> [Half; 2] {
    let by_x = direction == Direction::Y;
    let range = b.with_outdoor(storey);
    let (low, high) = range
        .corners()
        .map(|p| if by_x { p.x.0 } else { p.y.0 })
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let quarter = (high - low) / 4.0;
    [Half { by_x, at: Mm(low + quarter), upper: false }, Half { by_x, at: Mm(high - quarter), upper: true }]
}

/// 側端部分の呼び方。`ends` は屋内と、床面積に入れる屋外床の範囲の両端。その端に一番近い通りの名前を借りる。両側で同じ通りになるときだけ、通りからのずれも書いて見分ける
fn side_names(grid: &[GridLine], ends: [f64; 2], eps: f64) -> [String; 2] {
    let away = |v: f64| move |g: &&GridLine| (g.position.0 - v).abs();
    let nearest = ends.map(|v| {
        let line = grid.iter().min_by(|a, b| away(v)(a).total_cmp(&away(v)(b)));
        line.map_or("", |g| g.label.as_str())
    });
    if nearest[0] == nearest[1] {
        return ends.map(|v| format!("{}側", line_label(grid, Mm(v), eps)));
    }
    nearest.map(|t| format!("{t}側"))
}

/// 平面の片側を覆う多角形。`far` は、どの座標よりも小さくない長さ mm
fn cover(half: &Half, far: f64) -> Vec<Point> {
    let square = [(-far, -far), (far, -far), (far, far), (-far, far)].map(|(x, y)| Point::new(x, y));
    half.clip(&square)
}

/// 線分のうち、側端部分に入る所。始点を 0、終点を 1 とする範囲。1/4 の線の上の線分も入れる
fn part_in(half: &Half, ends: [Point; 2], gap: f64) -> Option<[f64; 2]> {
    let [a, b] = ends.map(|p| half.depth(p));
    match (a >= -gap, b >= -gap) {
        (true, true) => Some([0.0, 1.0]),
        (false, false) => None,
        // 端だけが線に触れる壁は入れない
        (true, false) => (a > gap).then(|| [0.0, a / (a - b)]),
        (false, true) => (b > gap).then(|| [a / (a - b), 1.0]),
    }
}

/// 区間のうち、側端部分に入る分。斜めの壁は 1/4 の線で切る
fn clipped(s: &Segment, half: &Half, gap: f64) -> Option<Segment> {
    let [from, to] = part_in(half, s.points, gap)?;
    if [from, to] == [0.0, 1.0] {
        return Some(s.clone());
    }
    let [a, b] = s.points;
    let at = |t: f64| Point::new(a.x.0 + (b.x.0 - a.x.0) * t, a.y.0 + (b.y.0 - a.y.0) * t);
    let length = s.span[1] - s.span[0];
    Some(Segment {
        points: [if from > 0.0 { at(from) } else { a }, if to < 1.0 { at(to) } else { b }],
        span: [s.span[0] + length * from, s.span[0] + length * to],
        quantity: WallCm(s.quantity.0 * (to - from)),
        counted: s.counted.map(|q| WallCm(q.0 * (to - from))),
        ..s.clone()
    })
}

/// 告示の判定。側端部分ごとの必要壁量と存在壁量の組は、同じ順
fn check(required: [WallCm; 2], existing: [WallCm; 2], is_uncapped: bool) -> BalanceCheck {
    let sufficiency = [0, 1].map(|i| (required[i].0 > 0.0).then(|| existing[i].0 / required[i].0));
    let both = sufficiency[0].zip(sufficiency[1]);
    let is_sufficient = both.is_some_and(|(a, b)| a.min(b) > 1.0 + TOLERANCE);
    // どちらの側にも壁がなければ、比を求められない
    let ratio = both.filter(|(a, b)| a.max(*b) > 0.0).map(|(a, b)| a.min(b) / a.max(b));
    let is_balanced = ratio.is_some_and(|r| r >= LEAST_RATIO - TOLERANCE);
    BalanceCheck {
        is_uncapped,
        existing,
        sufficiency,
        sufficiency_text: sufficiency.map(|v| {
            let text = v.map_or("—".into(), over_one);
            if is_sufficient { format!("{text} > 1.0") } else { text }
        }),
        ratio,
        ratio_text: ratio.filter(|_| !is_sufficient).map_or("—".into(), |r| {
            format!("{} {} {LEAST_RATIO}", floor_text(r, 2), if is_balanced { "≥" } else { "<" })
        }),
        is_sufficient,
        ok: is_sufficient || is_balanced,
    }
}

/// 小数第2位に切り捨てた壁量充足率。1 をわずかに超える値は、1 と見分けられるまで桁を増やす
fn over_one(v: f64) -> String {
    let short = floor_text(v, 2);
    if short != "1.00" || v <= 1.0 + TOLERANCE {
        return short;
    }
    (3..=9).map(|digits| floor_text(v, digits)).find(|t| t.trim_end_matches('0') != "1.").unwrap_or(short)
}

/// 上限 7 をかけない倍率。設計者が決めた組み合わせの上限は、和が 7 を超えないかぎりそのまま使う
fn uncapped(s: &Segment) -> f64 {
    if s.sum > MAX_MULTIPLIER + TOLERANCE { s.sum } else { s.multiplier }
}

/// 側端部分にある、その方向の壁量に数える区間
fn counted<'a>(
    segments: &'a [Segment],
    direction: Direction,
    half: &'a Half,
    gap: f64,
) -> impl Iterator<Item = Segment> + 'a {
    let here = segments.iter().filter(move |s| s.bearing.share(direction) > 0.0);
    here.filter_map(move |s| clipped(s, half, gap))
}

/// 階と方向ごとの検討と、建物より階数の少ない側端部分の必要壁量の段。`whole` は建物全体の必要壁量の段
pub(crate) fn balances(
    b: &Building,
    whole: &[Step],
    segments: &[Vec<Segment>],
    areas: &[FloorArea],
    lofts: &[StoreyLofts],
) -> (Vec<Balance>, Vec<Step>) {
    let mut out = Vec::new();
    let count = b.storeys.len();
    for (storey, segments) in segments.iter().enumerate() {
        let corners: Vec<[Point; 4]> = areas[storey].parts.iter().map(Trapezoid::corners).collect();
        let floor: Region = corners.iter().map(<[Point; 4]>::as_slice).collect();
        let per_area = |s: &&Step| s.id == format!("lw-{}", storey + 1);
        let per_area = whole.iter().find(per_area).map_or(0.0, |s| s.value);
        for direction in [Direction::X, Direction::Y] {
            let halves = halves(b, storey, direction);
            let [low, high] = halves.map(|h| h.at.0);
            let quarter = (high - low) / 2.0;
            let grid = if direction == Direction::Y { &b.grid_x } else { &b.grid_y };
            let names = side_names(grid, [low - quarter, high + quarter], b.gap());
            let sides = [0, 1].map(|i| {
                let (half, name) = (halves[i], names[i].clone());
                let cover = cover(&half, b.farthest());
                let within: Region = [cover.as_slice()].into_iter().collect();
                let parts = Area::of([&floor, &within], |[a, b]| a && b).pieces();
                // 床がないときに、負の 0 にしない
                let area = parts.iter().fold(0.0, |sum, r| sum + r.area().0);
                let lofts = lofts::added(lofts, storey, Some((&half, b.farthest())));
                let area = SquareMeter(area + lofts::total(&lofts));
                // 屋内の範囲の縁は、外皮の判定で出る端数の分だけずれる
                let gap = b.gap();
                // 一番上の階で決め、間の階がここにかかるかは問わない
                let is_over = |i: &usize| b.with_outdoor(*i).corners().any(|p| half.depth(p) > gap);
                let storeys = (storey + 1..count).rev().find(is_over).unwrap_or(storey) + 1;
                let as_storeys = Some(storeys).filter(|n| *n < count);
                let walls: Vec<Segment> = counted(segments, direction, &half, gap).collect();
                let lines = wall_lines(b, &walls).into_iter().filter(|l| l.direction == direction);
                let lines = lines.collect();
                BalanceSide {
                    name,
                    half,
                    gap,
                    parts,
                    lofts,
                    area,
                    as_storeys,
                    per_area,
                    required: WallCm(per_area * area.0),
                    lines,
                }
            });
            out.push(Balance { storey: storey + 1, direction, sides, checks: Vec::new(), ok: false });
        }
    }
    let mut steps = Vec::new();
    for storeys in (1..count).rev() {
        let sides = out.iter_mut().flat_map(|x| x.sides.iter_mut().map(|s| (x.storey, s)));
        let mut sides = sides.filter(|(_, s)| s.as_storeys == Some(storeys) && s.area.0 > 0.0).peekable();
        if sides.peek().is_some() {
            let (per_area, found) = as_lower(b, storeys, whole);
            steps.extend(found);
            for (storey, side) in sides {
                side.per_area = per_area[storey - 1];
                side.required = WallCm(side.per_area * side.area.0);
            }
        }
    }
    for x in &mut out {
        let (direction, all) = (x.direction, &segments[x.storey - 1]);
        let here = x.sides.each_ref().map(|s| counted(all, direction, &s.half, b.gap()).collect::<Vec<_>>());
        let required = x.sides.each_ref().map(|s| s.required);
        let is_over = here.iter().flatten().any(|s| uncapped(s) > s.multiplier + TOLERANCE);
        let sums = |of: fn(&Segment) -> WallCm| {
            let of = |s: &Segment| WallCm(of(s).0 * s.bearing.share(direction));
            here.each_ref().map(|side| side.iter().map(of).sum())
        };
        let mut checks = vec![check(required, sums(|s| s.quantity), false)];
        if is_over {
            let quantity = |s: &Segment| Mm(s.span[1] - s.span[0]).wall_quantity(uncapped(s));
            checks.push(check(required, sums(quantity), true));
        }
        x.ok = checks.iter().all(|c| c.ok);
        x.checks = checks;
    }
    (out, steps)
}

/// 検討の前提
pub(crate) fn assumptions(b: &Building, balances: &[Balance], areas: &[FloorArea]) -> Vec<String> {
    // 3階建てでは、2階までの側端部分と、1階だけの側端部分がある
    let is_three = b.storeys.len() > 2;
    let (upper, below) = if is_three { ("3階", "その階") } else { ("2階", "1階") };
    let lower = if is_three {
        "間の2階がかからなくても同じです(この扱いは明文が見つからない、独自の解釈です)。3階がかからない側端部分は、上にある階だけの建物とみなします。"
    } else {
        ""
    };
    let mut v = vec![format!(
        "壁の配置(四分割法)の側端部分は、各階の床の高さでの屋内の範囲(吹抜けと、床面積に入れた屋外床を含む)の両端から 1/4 の範囲です。必要壁量は地震力に対するもので、風圧力は見込みません。上に{upper}が少しでもかかる側端部分には、{upper}建ての{below}の値を使います。{lower}偏心率を計算して確かめる方法には対応していません。"
    )];
    let mut on_line = Vec::new();
    for x in balances {
        for side in &x.sides {
            let is_on = |w: &&bd_model::Wall| {
                w.bearing.is_parallel(x.direction.into()) && (w.span().1 - side.half.at.0).abs() <= b.gap()
            };
            on_line.extend(b.storey_walls(x.storey - 1).filter(is_on).map(|w| w.id.clone()));
        }
    }
    if !on_line.is_empty() {
        v.push(format!(
            "壁 {} は、端から 1/4 の線の上にあるので、側端部分の存在壁量に入れています。線の上の壁の扱いは、告示と国のマニュアルに記載が見つからず、独自の解釈です。",
            on_line.join("、")
        ));
    }
    let is_cut = |w: &&bd_model::Wall, x: &Balance| {
        let cut = |s: &BalanceSide| {
            part_in(&s.half, [w.from, w.to], b.gap()).is_some_and(|part| part != [0.0, 1.0])
        };
        w.bearing.axis().is_none() && x.sides.iter().any(cut)
    };
    let mut cut: Vec<&str> = Vec::new();
    for x in balances {
        for w in b.storey_walls(x.storey - 1).filter(|w| is_cut(w, x)) {
            if !cut.contains(&w.id.as_str()) {
                cut.push(&w.id);
            }
        }
    }
    if !cut.is_empty() {
        v.push(format!(
            "斜めの耐力壁 {} は、端から 1/4 の線をまたぐので、四分割法では、側端部分に入る長さの分だけを存在壁量に入れています。告示と国の資料に記載は見つからず、独自の解釈です。",
            cut.join("、")
        ));
    }
    let empty: Vec<String> = (balances.iter())
        .flat_map(|x| x.sides.iter().filter(|s| s.required.0 <= 0.0).map(move |s| (x, s)))
        .map(|(x, s)| format!("{}階 {}", x.storey, s.name))
        .collect();
    if !empty.is_empty() {
        v.push(format!(
            "{} の側端部分には床がなく、必要壁量が 0 なので、四分割法では判定できません(NG としています)。",
            empty.join("、")
        ));
    }
    v.extend(rest_note(areas));
    v
}

/// 床を分けた残りがあるときの前提
fn rest_note(areas: &[crate::FloorArea]) -> Option<String> {
    let has_rest = areas.iter().any(crate::FloorArea::has_rest);
    has_rest.then(|| "側端部分の床面積には、面と面の細いすき間の分を入れていません。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remainder_of_the_floor_area_is_told() {
        let area = |rest| crate::FloorArea { rest: SquareMeter(rest), ..Default::default() };
        assert_eq!(rest_note(&[area(0.0), area(1e-9)]), None);
        assert!(rest_note(&[area(0.0), area(0.0121)]).is_some_and(|t| t.contains("細いすき間")));
    }

    fn judge(required: [f64; 2], existing: [f64; 2]) -> BalanceCheck {
        check(required.map(WallCm), existing.map(WallCm), false)
    }

    /// 国の確認申請・審査マニュアル(2024年11月 第3版)98頁の表の、必要壁量と存在壁量
    #[test]
    fn agrees_with_the_published_example() {
        for (required, existing, sufficiency, ratio) in [
            ([357.75, 357.75], [728.0, 637.0], [2.03, 1.78], 0.87),
            ([357.75, 357.75], [910.0, 728.0], [2.54, 2.03], 0.79),
            ([775.32, 233.60], [1092.0, 455.0], [1.41, 1.95], 0.72),
            ([516.75, 775.32], [1456.0, 1820.0], [2.82, 2.35], 0.83),
        ] {
            let c = judge(required, existing);
            for (found, expected) in c.sufficiency.iter().zip(sufficiency) {
                assert!((found.unwrap_or_default() - expected).abs() <= 0.0051, "{c:?}");
            }
            assert!((c.ratio.unwrap_or_default() - ratio).abs() <= 0.0101, "{c:?}");
            assert!(c.ok && c.is_sufficient);
        }
    }

    /// 通りの少ない平面で両側が同じ通りに近くても、呼び方で見分けられる
    #[test]
    fn sides_borrow_the_nearest_grid_line() {
        let line = |label: &str, v| GridLine { label: label.into(), position: Mm(v) };
        let grid = [line("い", 0.0), line("ろ", 3640.0)];
        assert_eq!(side_names(&grid, [-100.0, 3000.0], 1e-9), ["い側", "ろ側"]);
        assert_eq!(side_names(&grid, [0.0, 1500.0], 1e-9), ["い側", "い+1500側"]);
    }

    #[test]
    fn sufficiency_must_exceed_one_on_both_sides() {
        // ちょうど 1 は「超える」に入らないので、壁率比で決まる
        let c = judge([100.0, 100.0], [100.0, 300.0]);
        assert!(!c.is_sufficient && !c.ok);
        assert_eq!((c.sufficiency_text[0].as_str(), c.ratio_text.as_str()), ("1.00", "0.33 < 0.5"));
        // わずかに超えるときは、1.00 と書いて紛らわしくしない
        let c = judge([100.0, 100.0], [100.04, 300.0]);
        assert!(c.is_sufficient && c.ok);
        assert_eq!(c.sufficiency_text, ["1.0004 > 1.0", "3.00 > 1.0"]);
        assert_eq!(c.ratio_text, "—");
        // どちらも足りなくても、釣り合っていればよい
        let c = judge([100.0, 100.0], [20.0, 40.0]);
        assert_eq!(
            (c.ok, c.sufficiency_text[0].as_str(), c.ratio_text.as_str()),
            (true, "0.20", "0.50 ≥ 0.5")
        );
        let c = judge([100.0, 100.0], [19.99, 40.0]);
        assert!(!c.ok);
        assert_eq!(c.ratio_text, "0.49 < 0.5");
    }

    #[test]
    fn a_side_without_walls_or_floor_is_not_balanced() {
        let c = judge([100.0, 100.0], [0.0, 90.0]);
        assert_eq!((c.ok, c.ratio), (false, Some(0.0)));
        let c = judge([100.0, 100.0], [0.0, 0.0]);
        assert_eq!((c.ok, c.ratio, c.ratio_text.as_str()), (false, None, "—"));
        let c = judge([0.0, 100.0], [0.0, 200.0]);
        assert_eq!((c.ok, c.sufficiency_text[0].as_str()), (false, "—"));
    }
}

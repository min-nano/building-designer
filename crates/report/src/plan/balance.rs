//! 壁の配置(四分割法)の図の中身。割り付けは存在壁量の図と同じ。
//! 値は [`bd_wood::Balance`] のもので、ここでは計算しない。

use super::*;
use bd_wood::BalanceSide;

/// 側端部分の床の色。X方向を緑、Y方向を青とし、重なる隅は透かして両方の色を混ぜる
pub(super) fn side_floor(direction: Direction) -> &'static str {
    match direction {
        Direction::X => "#8fcf7a5c",
        Direction::Y => "#7ab4ec5c",
    }
}

/// 側端部分を分ける線と符号の色。床の色に合わせた、濃い色
pub(super) fn side_ink(direction: Direction) -> &'static str {
    match direction {
        Direction::X => "#1b6e20",
        Direction::Y => "#0b4fa8",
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
pub(super) fn of_storey(w: &WallQuantity, storey: usize) -> &[Balance] {
    w.balances.chunk_by(|a, b| a.storey == b.storey).nth(storey).unwrap_or_default()
}

/// 寸法を押さえる X と Y の位置。側端部分の床の端と、端から 1/4 の線
pub(super) fn held(balances: &[Balance]) -> [Vec<f64>; 2] {
    [0, 1].map(|k| {
        let of = |p: &Point| if k == 0 { p.x.0 } else { p.y.0 };
        let sides = balances.iter().flat_map(|x| &x.sides);
        let mut all: Vec<f64> =
            sides.flat_map(|s| &s.parts).flat_map(|r| r.corners().map(|p| of(&p))).collect();
        for x in balances.iter().filter(|x| (x.direction == Direction::Y) == (k == 0)) {
            let [low, high] = x.sides.each_ref().map(|s| s.half.at.0);
            let quarter = (high - low) / 2.0;
            all.extend([low - quarter, low, high, high + quarter]);
        }
        in_order(all)
    })
}

pub(super) fn content(w: &WallQuantity, storey: usize) -> Content<'_> {
    let balances = of_storey(w, storey);
    let groups = |d: Direction| {
        let here = balances.iter().filter(move |x| x.direction == d);
        here.flat_map(groups).collect()
    };
    Content {
        storey,
        held: held(balances),
        rows: groups(Direction::X),
        columns: groups(Direction::Y),
        balances,
    }
}

/// 側端部分ごとの集計。壁率比を検討するときは、その間に置く。集計は側端部分の中央に合わせる。倍率の上限をかけた値で書く
fn groups(x: &Balance) -> Vec<Group<'_>> {
    let Some(c) = x.checks.first() else { return Vec::new() };
    let [low, high] = x.sides.each_ref().map(|s| s.half.at.0);
    // 端から 1/4 の幅の半分
    let half = (high - low) / 4.0;
    let side = |side| {
        let side: &BalanceSide = side;
        let i = usize::from(side.half.upper);
        let sufficiency = Total::new("壁量充足率", &c.sufficiency_text[i]);
        let totals = vec![
            Total::new(format!("{}の存在壁量", side.name), floor_text(c.existing[i].0, 1)),
            Total::new("必要壁量", ceil_text(side.required.0, 1)),
            Total { verdict: c.is_sufficient.then_some(c.ok), ..sufficiency },
        ];
        let center = Some(side.half.at.0 + if side.half.upper { half } else { -half });
        // Y の大きい通りが上に来る
        let mut lines: Vec<&WallLine> = side.lines.iter().collect();
        if x.direction == Direction::X {
            lines.reverse();
        }
        Group { center, lines, totals }
    };
    let [first, second] = on_paper(x).map(side);
    if c.is_sufficient {
        return vec![first, second];
    }
    let ratio = Total::new(format!("{}方向の壁率比", direction(x.direction)), &c.ratio_text);
    let ratio = Group {
        center: Some((low + high) / 2.0),
        lines: Vec::new(),
        totals: vec![Total { verdict: Some(c.ok), ..ratio }],
    };
    vec![first, ratio, second]
}

/// 側端部分の床
pub(super) fn floors(c: &mut Canvas, content: &Content, plane: &Plane) -> Result {
    for x in content.balances {
        for r in x.sides.iter().flat_map(|s| &s.parts) {
            c.fill(&r.corners().map(|p| plane.at(p)), side_floor(x.direction))?;
        }
    }
    Ok(())
}

/// 端から 1/4 の線。`labels` の文字の所は空ける
pub(super) fn quarters(c: &mut Canvas, balances: &[Balance], plane: &Plane, labels: &[Label]) -> Result {
    let ((left, top), [width, height]) = (plane.corner, plane.plan);
    for x in balances {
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

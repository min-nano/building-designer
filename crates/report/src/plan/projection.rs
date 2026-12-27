//! 見付面積の図。X方向とY方向から見た建物の投影を並べる。値は [`bd_wood::Projection`] のもので、ここでは計算しない。

use super::*;
use bd_wood::Projection;

/// 数えない所、1階だけで数える所、1階と2階の両方で数える所の色
const COLORS: [&str; 3] = ["#eeeeee", "#d3e5f5", "#a3c9e8"];
/// 投影の輪郭
const OUTLINE: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
/// 見付面積に入れる、いちばん低い高さ
const LIMIT: Pen = Pen(LineWidth::Medium, "#1f5f99", Dash::DoubleChain);
const GROUND: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
/// 図の高さの限度と、2つの図の間 mm
const TALLEST: f64 = 90.0;
const BETWEEN: f64 = 6.0;
/// 図の下端から通り名の丸の中心まで mm
const NAME: f64 = 5.0;

/// 投影の範囲。横の小さい方と大きい方、いちばん高い所。下端は設計GLか、それより低い面の端
struct Extent {
    low: f64,
    high: f64,
    bottom: f64,
    top: f64,
}

impl Extent {
    fn new(p: &Projection, grid: &[bd_model::GridLine]) -> Self {
        let points = || p.polygons.iter().flatten();
        let across = points().map(|p| p[0]).chain(grid.iter().map(|g| g.position.0));
        let (low, high) = across.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        let (bottom, top) = points().map(|p| p[1]).fold((0.0_f64, 0.0_f64), |(a, b), v| (a.min(v), b.max(v)));
        Self { low, high, bottom, top }
    }
}

/// 高さを示す文字
fn limit_text(storey: usize) -> String {
    format!("{}階の床 +{}", storey + 1, bd_wood::EXCLUDED_HEIGHT)
}

/// 2方向の図を横に並べたものと、縮尺の分母。用紙に収まる、いちばん大きい縮尺を選ぶ
pub fn projection_plan(b: &Building, projections: &[Projection; 2]) -> (String, u32) {
    let grids =
        projections.each_ref().map(|p| if p.direction == Direction::X { &b.grid_y } else { &b.grid_x });
    let extents = [0, 1].map(|i| Extent::new(&projections[i], grids[i]));
    let margin = (0..b.storeys.len())
        .map(|i| typeset::width(MIN_TEXT, false, &limit_text(i)) + 1.5)
        .fold(0.0, f64::max);
    let room = b.report.paper.size[0] - 2.0 * MARGIN[0] - BETWEEN - 2.0 * (margin + OVERRUN);
    let fits = |scale: &u32| {
        let k = 1.0 / f64::from(*scale);
        extents.iter().map(|e| (e.high - e.low) * k).sum::<f64>() <= room
            && extents.iter().all(|e| (e.top - e.bottom) * k <= TALLEST)
    };
    let scale = SCALES.into_iter().find(fits).unwrap_or(SCALES[SCALES.len() - 1]);
    let figures = [0, 1].map(|i| {
        let mut s = String::new();
        // String への書き込みは失敗しない
        let _ = draw(&mut s, &projections[i], grids[i], &extents[i], margin, 1.0 / f64::from(scale));
        let from = direction(projections[i].direction);
        format!("[#h({margin:.3}mm) {from}方向の風を受ける面 #v(1mm) #{s}]")
    });
    let both =
        format!("#grid(columns: 2, column-gutter: {BETWEEN}mm, align: bottom, {})", figures.join(", "));
    (both, scale)
}

fn draw(
    s: &mut String,
    p: &Projection,
    grid: &[bd_model::GridLine],
    extent: &Extent,
    margin: f64,
    k: f64,
) -> Result {
    let Extent { low, high, bottom, top } = *extent;
    let at = |[x, z]: [f64; 2]| (margin + (x - low) * k, OVERRUN + (top - z) * k);
    let right = margin + (high - low) * k + OVERRUN;
    let base = at([low, bottom]).1;
    // 狭い通りの名前は、外側の段へ送る
    let longest = grid.iter().map(|g| typeset::width(MIN_TEXT, false, &g.label)).fold(0.0, f64::max);
    let bubble = BUBBLE.max(longest + BUBBLE_PADDING);
    let levels = bubble_levels(grid.iter().map(|g| g.position.0 * k), bubble);
    let name = |level: usize| base + NAME + level as f64 * (bubble + BUBBLE_GAP);
    let end = name(levels.iter().copied().max().unwrap_or(0)) + bubble / 2.0;
    writeln!(s, "box(width: {right:.3}mm, height: {end:.3}mm, {{")?;
    let mut c = Canvas { s, fit: 1.0 };
    // 先に線を引き、上から塗って内側の線を隠す。線の外側の半分だけが、投影の輪郭として残る
    for polygon in &p.polygons {
        c.polygon(&polygon.iter().map(|q| at(*q)).collect::<Vec<_>>(), "none", OUTLINE)?;
    }
    let limits = std::iter::once(f64::NEG_INFINITY).chain(p.bottoms.iter().map(|z| z.0));
    for (limit, color) in limits.zip(COLORS) {
        for polygon in p.polygons.iter().map(|q| above(q, limit)).filter(|q| q.len() >= 3) {
            c.fill(&polygon.into_iter().map(at).collect::<Vec<_>>(), color)?;
        }
    }
    c.line((margin, at([low, 0.0]).1), (right, at([low, 0.0]).1), GROUND)?;
    for (i, z) in p.bottoms.iter().enumerate() {
        let y = at([low, z.0]).1;
        c.line((0.0, y), (right, y), LIMIT)?;
        let center = (margin / 2.0, y - DIMENSION_LINE / 2.0);
        c.cell(center, [margin, DIMENSION_LINE], "left", false, &plain(MIN_TEXT, &limit_text(i)))?;
    }
    for (g, level) in grid.iter().zip(&levels) {
        let x = at([g.position.0, 0.0]).0;
        c.line((x, base), (x, name(*level) - bubble / 2.0), GRID)?;
    }
    for (g, level) in grid.iter().zip(&levels) {
        c.bubble((at([g.position.0, 0.0]).0, name(*level)), bubble, &g.label)?;
    }
    write!(c.s, "}})")
}

/// 多角形の、高さ `limit` より上の部分
fn above(polygon: &[[f64; 2]], limit: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if a[1] >= limit {
            out.push(*a);
        }
        if (a[1] >= limit) != (b[1] >= limit) {
            let t = (limit - a[1]) / (b[1] - a[1]);
            out.push([a[0] + (b[0] - a[0]) * t, limit]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polygon_is_cut_at_the_height() {
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 4.0], [0.0, 4.0]];
        assert_eq!(above(&square, f64::NEG_INFINITY), square);
        assert_eq!(above(&square, 1.0), [[2.0, 1.0], [2.0, 4.0], [0.0, 4.0], [0.0, 1.0]]);
        assert!(above(&square, 5.0).is_empty());
    }
}

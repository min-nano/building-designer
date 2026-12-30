//! 見付面積の図。X方向とY方向から見た建物の投影を並べる。値は [`bd_wood::Projection`] のもので、ここでは計算しない。

use super::*;
use bd_model::Level;
use bd_wood::Projection;

mod reference;
use reference::{clear_spot, offsets, outline};

/// 数えない所と、1階、2階、3階から上でも数える所の色
const COLORS: [&str; 4] = ["#eeeeee", "#d3e5f5", "#a3c9e8", "#6ea6d4"];
/// 投影の輪郭
const OUTLINE: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
/// 見付面積に入れる、いちばん低い高さ
const LIMIT: Pen = Pen(LineWidth::Medium, "#1f5f99", Dash::Dashed);
/// 外形の基準線と各階の床の高さの色。塗りの上でも読める範囲で薄くする
const PALE: &str = "#888888";
/// 外形の基準線。通り芯や垂木の下端など、面の角を書いた線
const REFERENCE: Pen = Pen(LineWidth::Fine, PALE, Dash::Chain);
/// 各階の床の高さ
const FLOOR_LINE: Pen = Pen(LineWidth::ExtraFine, PALE, Dash::Chain);
const GROUND: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
/// 厚みの寸法線。塗りと輪郭の上に引くので、平面図より濃くする
const DIMENSION: Pen = Pen(LineWidth::ExtraFine, "#000000", Dash::Solid);
/// 仕上げ面から外へ延ばす寸法線の長さ mm
const LEAD: f64 = 1.2;
/// 図の高さの限度と、2つの図の間 mm
const TALLEST: f64 = 90.0;
const BETWEEN: f64 = 6.0;
/// 図の下端から通り名の丸の中心まで mm
const NAME: f64 = 5.0;
/// 高さの線を指す▼の幅と高さ mm
const MARK: [f64; 2] = [1.6, 1.4];
/// ▼と名前の間を合わせた幅 mm
const MARK_ROOM: f64 = 2.0;
/// レベルの名前の幅の限度 mm。長い名前で、図の入る所がなくなるのを防ぐ
const LONGEST_NAME: f64 = 18.0;
/// 図の上端の空き mm。屋根の厚みの文字が入る
const HEAD: f64 = 4.5;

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

/// 階の床になる層の高さ。小屋の高さは含めない
fn floors(b: &Building) -> Vec<Level> {
    let heights = || b.storeys.iter().map(|s| &b.layers[s.lower_layer]).filter_map(|l| l.floor_level);
    b.storey_levels().into_iter().filter(|l| heights().any(|h| h.same(l.z, b.eps))).collect()
}

/// 幅の限度を超える名前を、途中までにして「…」を付ける
fn shortened(name: &str) -> String {
    let fits = |t: &str| typeset::width(MIN_TEXT, false, t) <= LONGEST_NAME;
    if fits(name) {
        return name.to_string();
    }
    let mut ends = name.char_indices().rev().map(|(i, _)| format!("{}…", &name[..i]));
    ends.find(|t| fits(t)).unwrap_or_default()
}

/// 高さを示す線の名前。数える範囲の下端は、その階の床の高さの名前から「2FL +1350」のように書く
fn level_names(p: &Projection, floors: &[Level]) -> Vec<(f64, String)> {
    let excluded = bd_wood::EXCLUDED_HEIGHT;
    let limits = p.bottoms.iter().filter_map(|z| {
        let floor = floors.iter().find(|l| (l.z.0 + excluded - z.0).abs() < 0.01)?;
        Some((z.0, format!("{} +{excluded}", shortened(&floor.name))))
    });
    limits.chain(floors.iter().map(|l| (l.z.0, shortened(&l.name)))).collect()
}

/// 図の右の余白。厚みの文字が入る
fn side(p: &Projection) -> f64 {
    let offsets = p.faces.iter().filter_map(|f| f.offset).map(|[x, z]| length_text(x.hypot(z)));
    LEAD + offsets.map(|t| text_width(MIN_TEXT, &t)).fold(0.0, f64::max) + OVERRUN
}

/// 2方向の図を横に並べたものと、縮尺の分母。用紙に収まる、いちばん大きい縮尺を選ぶ
pub fn projection_plan(b: &Building, projections: &[Projection; 2]) -> (String, u32) {
    let grids =
        projections.each_ref().map(|p| if p.direction == Direction::X { &b.grid_y } else { &b.grid_x });
    let extents = [0, 1].map(|i| Extent::new(&projections[i], grids[i]));
    let floors = floors(b);
    let names = projections.iter().flat_map(|p| level_names(p, &floors));
    let margin =
        names.map(|(_, t)| MARK_ROOM + typeset::width(MIN_TEXT, false, &t) + 1.5).fold(0.0, f64::max);
    let sides = projections.each_ref().map(side);
    let room = b.report.paper.size[0] - 2.0 * MARGIN[0] - BETWEEN - 2.0 * margin - sides[0] - sides[1];
    let fits = |scale: &u32| {
        let k = 1.0 / f64::from(*scale);
        extents.iter().map(|e| (e.high - e.low) * k).sum::<f64>() <= room
            && extents.iter().all(|e| (e.top - e.bottom) * k <= TALLEST)
    };
    let scale = SCALES.into_iter().find(fits).unwrap_or(SCALES[SCALES.len() - 1]);
    let figures = [0, 1].map(|i| {
        let mut s = String::new();
        // String への書き込みは失敗しない
        let frame = Sheet { margin, side: sides[i], k: 1.0 / f64::from(scale) };
        let _ = draw(&mut s, &projections[i], grids[i], &floors, &extents[i], &frame);
        let from = direction(projections[i].direction);
        format!("[#h({margin:.3}mm) {from}方向の風を受ける面 #v(1mm) #{s}]")
    });
    let both =
        format!("#grid(columns: 2, column-gutter: {BETWEEN}mm, align: bottom, {})", figures.join(", "));
    (both, scale)
}

/// 紙の上の、左右の余白 mm と縮尺
struct Sheet {
    margin: f64,
    side: f64,
    k: f64,
}

fn draw(
    s: &mut String,
    p: &Projection,
    grid: &[bd_model::GridLine],
    floors: &[Level],
    extent: &Extent,
    &Sheet { margin, side, k }: &Sheet,
) -> Result {
    let Extent { low, high, bottom, top } = *extent;
    let at = |[x, z]: [f64; 2]| (margin + (x - low) * k, HEAD + (top - z) * k);
    let right = margin + (high - low) * k + side;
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
    c.line((0.0, at([low, 0.0]).1), (right, at([low, 0.0]).1), GROUND)?;
    for z in p.bottoms.iter().map(|z| at([low, z.0]).1) {
        c.line((0.0, z), (right, z), LIMIT)?;
    }
    for z in floors.iter().map(|l| at([low, l.z.0]).1) {
        c.line((0.0, z), (right, z), FLOOR_LINE)?;
    }
    for [a, b] in outline(p) {
        c.line(at(a), at(b), REFERENCE)?;
    }
    // 線の左端の上に、▼と名前を書く
    let mut taken: Vec<Label> = Vec::new();
    for (z, text) in level_names(p, floors) {
        let y = at([low, z]).1;
        let size = [text_width(MIN_TEXT, &text), DIMENSION_LINE];
        let [w, h] = MARK;
        c.fill(&[(0.0, y - h), (w, y - h), (w / 2.0, y)], "#000000")?;
        let center = (MARK_ROOM + size[0] / 2.0, y - DIMENSION_LINE / 2.0);
        c.cell(center, size, "left", false, &plain(MIN_TEXT, &text))?;
        // 厚みの文字は、線そのものも避ける
        taken.extend([(center, size, text), ((right / 2.0, y), [right, 0.0], String::new())]);
    }
    let shape: Vec<Vec<At>> = p.polygons.iter().map(|q| q.iter().map(|v| at(*v)).collect()).collect();
    for o in offsets(p) {
        let [x, z] = o.offset;
        let thickness = x.hypot(z);
        let text = length_text(thickness);
        let size = [text_width(MIN_TEXT, &text), DIMENSION_LINE];
        // 仕上げ面から文字の中心まで。寸法線は文字の手前まで延ばす
        let (u, v) = (x / thickness, -z / thickness);
        let reach = LEAD + (u.abs() * size[0] + v.abs() * size[1]) / 2.0;
        let out = |(px, py): At, d: f64| (px + u * d, py + v * d);
        // 軒先のように狭い所では、文字を片側へ寄せる。上下に引く寸法線なら左右、左右なら上下
        let shift = if v.abs() > u.abs() { (size[0] / 2.0, 0.0) } else { (0.0, size[1] / 2.0) };
        let center = |from: At, side: f64| {
            let (px, py) = out(from, thickness * k + reach);
            (px + shift.0 * side, py + shift.1 * side)
        };
        let spots = |side: f64| o.spots.iter().map(|q| at(*q)).map(move |from| (from, center(from, side)));
        let (from, center) = clear_spot([0.0, 1.0, -1.0].into_iter().flat_map(spots), size, &shape, &taken);
        c.line(from, out(from, thickness * k + LEAD), DIMENSION)?;
        c.dot(from)?;
        c.dot(out(from, thickness * k))?;
        c.cell(center, size, "center", false, &plain(MIN_TEXT, &text))?;
        taken.push((center, size, text));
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
    fn long_level_names_are_cut_short() {
        assert_eq!(shortened("2FL"), "2FL");
        let cut = shortened("２階の床の仕上げ面(フローリング15mm張り、下地合板24mmの上に直張り)");
        assert!(cut.starts_with("２階の床") && cut.ends_with('…'), "{cut}");
        assert!(typeset::width(MIN_TEXT, false, &cut) <= LONGEST_NAME);
    }

    #[test]
    fn a_polygon_is_cut_at_the_height() {
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 4.0], [0.0, 4.0]];
        assert_eq!(above(&square, f64::NEG_INFINITY), square);
        assert_eq!(above(&square, 1.0), [[2.0, 1.0], [2.0, 4.0], [0.0, 4.0], [0.0, 1.0]]);
        assert!(above(&square, 5.0).is_empty());
    }
}

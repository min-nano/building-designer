//! 柱が負担する床面積の図。値は [`bd_wood::LoadAreas`] のもので、ここでは計算しない。

use super::area::{EDGE, plane};
use super::*;
use bd_wood::LoadAreas;

/// 柱どうしの境
const BORDER: Pen = Pen(LineWidth::Fine, "#1f5fa8", Dash::Solid);
/// 内部の柱が負担する床
const INNER: &str = "#ead9c0";
/// 図と図の間 mm
const GAP: f64 = 8.0;
/// 面積の文字を動かす刻みと、限度 mm
const STEP: f64 = 0.5;
const FAR: i32 = 16;

/// 1階と2階の図。用紙に収まれば横に並べ、収まらなければ1つずつ分ける。`title` は階の番号から図の題名を作る
pub fn load_area_plans(
    b: &Building,
    areas: &[LoadAreas; 2],
    scale: u32,
    title: impl Fn(usize) -> String,
) -> String {
    let held = areas.each_ref().map(|a| {
        let all = |of: fn(&Point) -> f64| in_order(a.cells.iter().map(|c| of(&c.position)).collect());
        [all(|p| p.x.0), all(|p| p.y.0)]
    });
    let mut width = 0.0;
    let blocks = [0, 1].map(|i| {
        let (plane, size) = plane(b, held.clone(), i, scale);
        width = size[0];
        let mut figure = String::new();
        // String への書き込みは失敗しない
        let _ = draw(&mut figure, b, &areas[i], i, &plane, size);
        format!("block(breakable: false)[{}#v(1mm)\n#{figure}]", title(i))
    });
    if 2.0 * width + GAP <= b.report.paper.size[0] - 2.0 * MARGIN[0] {
        format!("#grid(columns: 2, column-gutter: {GAP}mm, {})\n\n", blocks.join(", "))
    } else {
        blocks.map(|t| format!("#{t}\n\n")).concat()
    }
}

fn draw(
    s: &mut String,
    b: &Building,
    areas: &LoadAreas,
    storey: usize,
    plane: &Plane,
    size: [f64; 2],
) -> Result {
    let paper = Paper::new(plane.k, 1.0);
    let columns: Vec<(At, SectionShape, [f64; 2])> = b
        .columns_on_plan(storey)
        .map(|(p, shape)| (plane.at(p), shape, shape.bounds().map(|v| paper.column(v.0))))
        .collect();
    let posts: Vec<Rect> = columns.iter().map(|(p, _, size)| Rect::around(*p, *size)).collect();
    let lines: Vec<[At; 2]> = areas.lines.iter().map(|l| l.map(|p| plane.at(p))).collect();
    let labels: Vec<Label> = areas
        .cells
        .iter()
        .map(|c| {
            let t = ceil_text(c.area.0, 2);
            let size = [typeset::width(LABEL_TEXT, false, &t) + SLACK, LABEL];
            (place(plane.at(c.center), size, &posts, &lines), size, plain(LABEL_TEXT, &t))
        })
        .collect();
    writeln!(s, "box(width: {:.3}mm, height: {:.3}mm, {{", size[0], size[1])?;
    let mut c = Canvas { s, fit: 1.0 };
    for r in &areas.parts {
        c.fill(&r.corners().map(|p| plane.at(p)), FLOOR)?;
    }
    for outline in areas.cells.iter().filter(|c| !c.is_outer).flat_map(|c| &c.outlines) {
        c.fill(&outline.iter().map(|p| plane.at(*p)).collect::<Vec<_>>(), INNER)?;
    }
    for (at, shape, size) in columns {
        c.column(at, shape, size)?;
    }
    plane.guides(&mut c, b, &labels)?;
    for [p, q] in lines {
        c.line(p, q, BORDER)?;
    }
    for [p, q] in &areas.boundary {
        c.line(plane.at(*p), plane.at(*q), EDGE)?;
    }
    for (center, size, t) in labels {
        c.cell(center, size, "center", false, &t)?;
    }
    write!(c.s, "}})")
}

/// 面積の文字の中心。範囲の図心に近く、柱にも境の線にも重ならない所にする
fn place(center: At, size: [f64; 2], posts: &[Rect], lines: &[[At; 2]]) -> At {
    let steps = (-FAR..=FAR).flat_map(|i| (-FAR..=FAR).map(move |j| [i, j].map(|v| f64::from(v) * STEP)));
    let places = steps.map(|[dx, dy]| {
        let at = (center.0 + dx, center.1 + dy);
        let here = Rect::around(at, size);
        let hits = posts.iter().filter(|o| here.overlap(o) > 0.0).count()
            + lines.iter().filter(|l| crosses(&here, l)).count();
        (hits, dx.hypot(dy), at)
    });
    places.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))).map_or(center, |p| p.2)
}

/// 線分が四角の中を通るか
fn crosses(rect: &Rect, [a, b]: &[At; 2]) -> bool {
    let [x0, y0, x1, y1] = rect.0;
    // 線分の上で、四角の中に入る範囲を、辺ごとに狭める
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for (from, to, near, far) in [(a.0, b.0, x0, x1), (a.1, b.1, y0, y1)] {
        let d = to - from;
        if d.abs() < 1e-9 {
            if from <= near || far <= from {
                return false;
            }
            continue;
        }
        let (u, v) = ((near - from) / d, (far - from) / d);
        (low, high) = (low.max(u.min(v)), high.min(u.max(v)));
    }
    low < high
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_are_written_clear_of_columns_and_lines() {
        let post = Rect::around((0.0, 0.0), [2.0, 2.0]);
        let lines = [[(5.0, -20.0), (5.0, 20.0)], [(-20.0, -6.0), (20.0, -6.0)], [(-9.0, 0.0), (0.0, 9.0)]];
        assert!(crosses(&Rect::around((-4.5, 4.5), [1.0, 1.0]), &lines[2]));
        assert!(!crosses(&Rect::around((-8.0, 8.0), [1.0, 1.0]), &lines[2]));
        let size = [5.0, 2.5];
        let here = Rect::around(place((0.0, 0.0), size, &[post], &lines), size);
        assert!(here.overlap(&post) == 0.0 && !lines.iter().any(|l| crosses(&here, l)));
        // 妨げるものがなければ動かさない
        assert_eq!(place((1.0, 2.0), size, &[], &[]), (1.0, 2.0));
    }
}

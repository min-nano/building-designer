//! 耐力壁の位置を示す略図。Typst の図形で描く。

use crate::typeset::text;
use bd_model::{Building, Point};
use std::fmt::Write;

/// 図の幅 mm(紙の上)
const WIDTH: f64 = 82.0;
/// 通り名を書く余白 mm(紙の上)
const MARGIN: f64 = 9.0;

pub fn plan(b: &Building, storey: usize) -> String {
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut s, b, storey);
    s
}

fn draw(s: &mut String, b: &Building, storey: usize) -> std::fmt::Result {
    let end = |g: &[bd_model::GridLine]| {
        (g.first().map_or(0.0, |l| l.position.0), g.last().map_or(1.0, |l| l.position.0))
    };
    let ((x0, x1), (y0, y1)) = (end(&b.grid_x), end(&b.grid_y));
    let k = (WIDTH - 2.0 * MARGIN) / (x1 - x0).max(y1 - y0);
    let height = (y1 - y0) * k + 2.0 * MARGIN;
    // 紙の上の位置 mm。図の上が Y の大きい側
    let at = |p: Point| (MARGIN + (p.x.0 - x0) * k, height - MARGIN - (p.y.0 - y0) * k);
    let line = |s: &mut String, a: (f64, f64), b: (f64, f64), stroke: &str| {
        writeln!(
            s,
            "place(line(start: ({:.3}mm, {:.3}mm), end: ({:.3}mm, {:.3}mm), stroke: {stroke}))",
            a.0, a.1, b.0, b.1
        )
    };
    let label = |s: &mut String, (x, y): (f64, f64), size: f64, fill: &str, t: &str| {
        // 幅10mmの枠の中央に置く
        writeln!(
            s,
            "place(dx: {:.3}mm, dy: {:.3}mm, box(width: 10mm, height: 4mm, align(center + horizon, box(fill: {fill}, inset: 0.6pt, text(size: {size}pt, {})))))",
            x - 5.0,
            y - 2.0,
            text(t)
        )
    };

    writeln!(s, "box(width: {WIDTH}mm, height: {height:.3}mm, {{")?;
    let thin = "0.3pt + rgb(\"#aaaaaa\")";
    for l in &b.grid_x {
        let x = at(Point { x: l.position, y: bd_model::units::Mm(y0) }).0;
        line(s, (x, MARGIN - 4.0), (x, height - MARGIN + 4.0), thin)?;
        label(s, (x, height - 2.5), 6.5, "white", &l.label)?;
    }
    for l in &b.grid_y {
        let y = at(Point { x: bd_model::units::Mm(x0), y: l.position }).1;
        line(s, (MARGIN - 4.0, y), (WIDTH - MARGIN + 4.0, y), thin)?;
        label(s, (2.5, y), 6.5, "white", &l.label)?;
    }
    let floor = &b.floors[storey];
    for (i, p) in floor.outline.iter().enumerate() {
        line(s, at(*p), at(floor.outline[(i + 1) % floor.outline.len()]), "0.8pt + black")?;
    }
    for w in &floor.walls {
        line(s, at(w.from), at(w.to), "2.6pt + rgb(\"#2563a8\")")?;
    }
    for c in b.columns_on(storey) {
        let (x, y) = at(c.at);
        let (w, h) = ((c.size[0].0 * k).max(1.6), (c.size[1].0 * k).max(1.6));
        writeln!(
            s,
            "place(dx: {:.3}mm, dy: {:.3}mm, rect(width: {w:.3}mm, height: {h:.3}mm, fill: black, stroke: none))",
            x - w / 2.0,
            y - h / 2.0
        )?;
    }
    for w in &floor.walls {
        let (a, c) = (at(w.from), at(w.to));
        label(s, ((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0), 6.0, "white", &w.id)?;
    }
    writeln!(s, "}})")
}

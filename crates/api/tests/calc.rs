//! 計算の結果。期待値は、Rust とは別に書いた検算(docs/verification.md)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{WallQuantity, analyze};
use common::{edited, sample};

fn ok(files: &bd_api::Files) -> WallQuantity {
    let a = analyze(files);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    a.wall_quantity.unwrap()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} と {b}");
}

fn value(w: &WallQuantity, id: &str) -> f64 {
    w.steps.iter().find(|s| s.id == id).unwrap().value
}

#[test]
fn sample_matches_hand_calculation() {
    let w = ok(&sample());
    near(value(&w, "weight-1"), 59.358208);
    near(value(&w, "weight-2"), 23.319296);
    near(value(&w, "ai-1"), 1.0);
    near(value(&w, "ai-2"), 1.3152422819864107);
    near(value(&w, "seismic-1"), 605.696);
    near(value(&w, "seismic-2"), 312.9645314832304);
    let existing: Vec<f64> = w.judgements.iter().map(|j| j.existing.0).collect();
    // 1階X: 91×2.5×3 + 91×(2.5+2)、1階Y: 182×2.5×2 + 91×2.5 + 91×4
    for (a, b) in existing.iter().zip([1092.0, 1501.5, 910.0, 910.0]) {
        near(*a, b);
    }
    assert!(w.ok);
    // 風圧力 17.6×50 が地震力を上回る
    near(w.judgements[0].required.0, 880.0);
}

#[test]
fn sums_walls_on_each_grid_line() {
    use bd_api::Direction::{X, Y};
    let w = ok(&sample());
    let lines: Vec<_> = w.lines[0].iter().map(|l| (l.direction, l.label.as_str(), l.quantity.0)).collect();
    // 手計算: Y1 = 2×91×2.5、Y5 = 91×4.5 + 91×2.5、X1 = 2×182×2.5、X5 = 91×2.5 + 91×4
    for (d, label, expected) in [(X, "Y1", 455.0), (X, "Y5", 637.0), (Y, "X1", 910.0), (Y, "X5", 591.5)] {
        let l = lines.iter().find(|l| (l.0, l.1) == (d, label)).unwrap();
        near(l.2, expected);
    }
    assert_eq!(lines.len(), 4);
    for j in &w.judgements {
        let of = w.lines[j.storey - 1].iter().filter(|l| l.direction == j.direction);
        near(of.map(|l| l.quantity.0).sum(), j.existing.0);
    }
}

#[test]
fn walls_of_the_same_spec_share_a_symbol() {
    let w = ok(&sample());
    let specs: Vec<_> = w.specs.iter().map(|s| (s.symbol.as_str(), s.multiplier)).collect();
    assert_eq!(specs, [("A", 2.5), ("B", 4.5), ("C", 4.0)]);
    for row in w.walls.iter().flatten() {
        let s = w.specs.iter().find(|s| s.symbol == row.symbol).unwrap();
        assert_eq!((&s.spec, s.multiplier), (&row.spec, row.multiplier));
    }
    // 2階の壁はすべて、1階と同じ合板だけの壁
    assert!(w.walls[1].iter().all(|r| r.symbol == "A"));
}

#[test]
fn smaller_second_floor() {
    let mut f = sample();
    for (name, text) in f.iter_mut() {
        if name == "frame.toml" {
            *text = text
                .replace("X5 = 3640", "X5 = 3640, X6 = 6000, X7 = 10000")
                .replace("Y5 = 3640", "Y5 = 3640, Y6 = 8000");
        }
    }
    let set = |f: &mut bd_api::Files, name: &str, outline: &str| {
        let t = f.get_mut(name).unwrap();
        *t = t.replace(r#"["X1 Y1", "X5 Y1", "X5 Y5", "X1 Y5"]"#, outline);
        // 外周が変わるので、面材を屋内側に付け替える
        *t = t.replace("outer", "inner");
    };
    set(&mut f, "floor-1.toml", r#"["X1 Y1", "X7 Y1", "X7 Y6", "X1 Y6"]"#);
    set(&mut f, "floor-2.toml", r#"["X1 Y1", "X6 Y1", "X6 Y6", "X1 Y6"]"#);
    let w = ok(&f);
    near(value(&w, "weight-1"), 271.36);
    near(value(&w, "weight-2"), 84.48);
    near(value(&w, "seismic-1"), 2768.979591836735);
    near(value(&w, "seismic-2"), 1196.6867098478183);
    assert!(!w.ok);
}

#[test]
fn multiplier_is_capped_at_seven() {
    let f = edited(
        "floor-1.toml",
        r#"W3 = { from = "X1 Y5", to = "X2 Y5", outer = "plywood-9-n50", brace"#,
        r#"W3 = { from = "X1 Y5", to = "X2 Y5", outer = "plywood-9-cn50", inner = "plywood-9-n50", brace"#,
    );
    let w = ok(&f);
    let row = w.walls[0].iter().find(|r| r.id == "W3").unwrap();
    near(row.multiplier, 7.0);
    assert!(row.spec.contains("上限"));
}

#[test]
fn tall_storey_reduces_braces() {
    // 1階の階高 3400 mm、柱間 910 mm → αh = 3.5×910/3400
    let mut f = edited("frame.toml", "floor_2 = 3350", "floor_2 = 3950");
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("eaves = 6022", "eaves = 6622");
    let w = ok(&f);
    let row = w.walls[0].iter().find(|r| r.id == "W8").unwrap();
    near(row.multiplier, 4.0 * 3.5 * 910.0 / 3400.0);
    assert!(row.spec.contains("αh"));
}

#[test]
fn no_walls_in_a_direction_is_ng() {
    let mut f = sample();
    let t = f.get_mut("floor-2.toml").unwrap();
    *t = t
        .lines()
        .filter(|l| {
            !(l.starts_with('W')
                && !l.contains("W1 ")
                && !l.contains("W2 ")
                && !l.contains("W3 ")
                && !l.contains("W4 "))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let w = ok(&f);
    let y = w.judgements.iter().find(|j| j.storey == 2 && j.direction == bd_api::Direction::Y).unwrap();
    assert!(!y.ok && !w.ok);
    assert_eq!(y.sufficiency_text, "0.00");
}

#[test]
fn stops_outside_the_supported_range() {
    let overhang = edited("floor-2.toml", r#""X5 Y5", "X1 Y5"]"#, r#""X5 Y5+910", "X1 Y5+910"]"#);
    let a = analyze(&edited_panels(overhang));
    assert!(a.wall_quantity.is_none());
    assert_eq!(a.stops[0].item, "floors.2.outline");

    let unknown = edited("floor-1.toml", r#""45x90", foot = "both""#, r#""30x90", foot = "both""#);
    let a = analyze(&unknown);
    assert_eq!(a.stops.len(), 1);
    assert_eq!((a.stops[0].file.as_str(), a.stops[0].item.as_str()), ("floor-1.toml", "floors.1.walls.W8"));
    assert!(bd_api::ifc(&unknown, bd_api::Timestamp { unix_seconds: 0 }).is_err());
}

fn edited_panels(mut f: bd_api::Files) -> bd_api::Files {
    let t = f.get_mut("floor-2.toml").unwrap();
    *t = t.replace("outer", "inner");
    f
}

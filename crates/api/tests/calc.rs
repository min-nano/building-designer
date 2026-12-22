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
fn uses_the_symbols_and_multipliers_of_the_input() {
    let f =
        edited("project.toml", "A = { multiplier = 2.5,", "K1 = { name = \"認定の壁\", multiplier = 2.0,");
    let f: bd_api::Files =
        f.into_iter().map(|(n, t)| (n, t.replace("spec = \"A\"", "spec = \"K1\""))).collect();
    let w = ok(&f);
    let specs: Vec<_> = w.specs.iter().map(|s| (s.symbol.as_str(), s.multiplier)).collect();
    assert_eq!(specs, [("K1", 2.0), ("B", 4.5), ("C", 4.0)]);
    assert!(w.walls[1].iter().all(|r| r.symbol == "K1" && r.multiplier == 2.0));
    // 2階X: 91×2.0×4
    near(w.judgements[2].existing.0, 728.0);
}

#[test]
fn unused_specs_are_not_listed() {
    let f = edited("project.toml", "C = {", "D = { multiplier = 3.7, outer = \"plywood-9-cn50\" }\nC = {");
    assert_eq!(ok(&f).specs.len(), 3);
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
    };
    set(&mut f, "floor-1.toml", r#"["X1 Y1", "X7 Y1", "X7 Y6", "X1 Y6"]"#);
    set(&mut f, "floor-2.toml", r#"["X1 Y1", "X6 Y1", "X6 Y6", "X1 Y6"]"#);
    let w = ok(&indoor(f));
    near(value(&w, "weight-1"), 271.36);
    near(value(&w, "weight-2"), 84.48);
    near(value(&w, "seismic-1"), 2768.979591836735);
    near(value(&w, "seismic-2"), 1196.6867098478183);
    assert!(!w.ok);
}

const B: &str = r#"B = { multiplier = 4.5, outer = "plywood-9-n50", brace = "45x90" }"#;

fn b_spec(to: &str) -> bd_api::Files {
    edited("project.toml", B, &format!("B = {{ {to} }}"))
}

#[test]
fn multiplier_different_from_the_notification_stops() {
    let three = r#"outer = "plywood-9-cn50", inner = "plywood-9-n50", brace = "45x90""#;
    for (to, message) in [
        (r#"multiplier = 4.6, outer = "plywood-9-n50", brace = "45x90""#, "告示の値 4.5"),
        (r#"multiplier = 4.4, outer = "plywood-9-n50", brace = "45x90""#, "告示の値 4.5"),
        (r#"multiplier = 2.0, brace = "30x90""#, "登録されていません"),
        (r#"multiplier = 2.5, inner = "plywood", brace = "45x90""#, "登録されていません"),
    ] {
        let a = analyze(&b_spec(to));
        assert!(a.wall_quantity.is_none());
        assert_eq!(a.stops.len(), 1);
        let s = &a.stops[0];
        assert_eq!((s.file.as_str(), s.item.as_str()), ("project.toml", "wall_specs.B"));
        assert!(s.message.contains(message), "{}", s.message);
    }
    // 3.7 + 2.5 + 2.0 = 8.2 は、併用の上限 7 まで
    let w = ok(&b_spec(&format!("multiplier = 7.0, {three}")));
    let row = w.walls[0].iter().find(|r| r.id == "W3").unwrap();
    near(row.multiplier, 7.0);
    assert!(w.specs[1].spec.contains("上限 7"));
}

#[test]
fn a_named_spec_uses_the_designers_multiplier() {
    let w = ok(&b_spec(r#"multiplier = 4.9, name = "認定の壁", brace = "45x90""#));
    assert_eq!((w.specs[1].spec.as_str(), w.specs[1].multiplier), ("認定の壁 + 筋かい 45×90", 4.9));
    assert!(w.assumptions.iter().any(|a| a.contains("壁の仕様 B は登録のない仕様")));
    assert!(!ok(&sample()).assumptions.iter().any(|a| a.contains("登録のない仕様")));
}

/// 1階の階高を 3400 mm にする
fn tall(mut f: bd_api::Files) -> bd_api::Files {
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("floor_2 = 3350", "floor_2 = 3950").replace("eaves = 6022", "eaves = 6622");
    f
}

#[test]
fn tall_storey_reduces_braces() {
    // 柱間 910 mm → αh = 3.5×910/3400
    let alpha = 3.5 * 910.0 / 3400.0;
    let multiplier = |f, id| {
        let w = ok(&tall(f));
        let row = w.walls[0].iter().find(|r| r.id == id).unwrap();
        near(row.alpha.unwrap(), alpha);
        assert!(w.walls[0].iter().filter(|r| r.symbol == "A").all(|r| r.alpha.is_none()));
        assert!(w.walls[1].iter().all(|r| r.alpha.is_none()));
        row.multiplier
    };
    near(multiplier(sample(), "W8"), 4.0 * alpha);
    near(multiplier(sample(), "W3"), 2.5 + 2.0 * alpha);
    // 合計が上限を超える壁は、低減してから足して上限をかける: 3.7 + 2.5 + 2.0×αh = 8.07 → 7
    let three = r#"multiplier = 7.0, outer = "plywood-9-cn50", inner = "plywood-9-n50", brace = "45x90""#;
    near(multiplier(b_spec(three), "W3"), 7.0);
    // 登録のない仕様の倍率は変えず、そのことを前提に書く
    let w = ok(&tall(b_spec(r#"multiplier = 4.9, name = "N", brace = "45x90""#)));
    let row = w.walls[0].iter().find(|r| r.id == "W3").unwrap();
    assert_eq!((row.multiplier, row.alpha), (4.9, None));
    assert!(w.assumptions.iter().any(|a| a.contains("低減を行わず")));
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
    let a = analyze(&indoor(overhang));
    assert!(a.wall_quantity.is_none());
    assert_eq!(a.stops[0].item, "floors.2.outline");
    let ifc =
        bd_api::ifc(&b_spec(r#"multiplier = 2.0, brace = "30x90""#), bd_api::Timestamp { unix_seconds: 0 });
    assert!(ifc.is_err());
}

/// 外周が変わる建物のために、面材を屋内側に付け替える
fn indoor(mut f: bd_api::Files) -> bd_api::Files {
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("outer = ", "inner = ");
    f
}

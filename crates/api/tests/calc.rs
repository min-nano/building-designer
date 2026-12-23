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
fn uses_the_symbols_of_the_input() {
    let f = edited("project.toml", "A = {", "K1 = {");
    let f = f.into_iter().map(|(n, t)| (n, t.replace("spec = \"A\"", "spec = \"K1\""))).collect();
    let w = ok(&f);
    let specs: Vec<_> = w.specs.iter().map(|s| (s.symbol.as_str(), s.multiplier)).collect();
    assert_eq!(specs, [("K1", 2.5), ("B", 2.0), ("C", 4.0)]);
    assert!(w.walls[1].iter().all(|r| r.symbol == "K1"));
    near(w.judgements[0].existing.0, 1092.0);
}

#[test]
fn unused_specs_are_not_listed() {
    let f = edited(
        "project.toml",
        "C = {",
        "D = { type = \"panel\", name = \"例\", multiplier = 3.7, thickness = 9 }\nC = {",
    );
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
    let w = ok(&f);
    near(value(&w, "weight-1"), 271.36);
    near(value(&w, "weight-2"), 84.48);
    near(value(&w, "seismic-1"), 2768.979591836735);
    near(value(&w, "seismic-2"), 1196.6867098478183);
    assert!(!w.ok);
}

/// 1階の Y3 通りに間仕切壁を足した見本。柱は X1、X2、X3 の位置にある
fn partition(specs: &str, walls: &str) -> bd_api::Files {
    let mut f = edited("project.toml", "C = {", &format!("{specs}\nC = {{"));
    let t = f.get_mut("floor-1.toml").unwrap();
    let columns = r#"[columns]
C12 = { at = "X2 Y3", size = [120, 120] }
C13 = { at = "X3 Y3", size = [120, 120] }"#;
    *t = t.replace("[columns]", columns).replace("[walls]", &format!("[walls]\n{walls}"));
    f
}

/// 1階の Y3 通りの区間: 両端、記号、倍率の和、使う倍率
fn y3(w: &WallQuantity) -> Vec<(String, String, f64, f64)> {
    let of = w.segments[0].iter().filter(|s| s.line == "Y3");
    of.map(|s| (s.ends.join("-"), s.symbols.join("+"), s.sum, s.multiplier)).collect()
}

const BOTH: &str = r#"
P1 = { spec = "A", from = "X1 Y3", to = "X3 Y3", side = "+Y" }
P2 = { spec = "A", from = "X1 Y3", to = "X3 Y3", side = "-Y" }
"#;

#[test]
fn overlapping_elements_are_added_by_segment() {
    // 両面の面材は2スパン、筋かいは X1〜X2 だけ
    let brace = r#"P3 = { spec = "B", from = "X2 Y3", to = "X1 Y3", foot = "to" }"#;
    let w = ok(&partition("", &format!("{BOTH}{brace}")));
    let expected = [("X1-X2", "A+A+B", 7.0, 7.0), ("X2-X3", "A+A", 5.0, 5.0)];
    assert_eq!(y3(&w), expected.map(|(a, b, c, d)| (a.into(), b.into(), c, d)));
    // 91×7 + 91×5 = 1092
    let line = w.lines[0].iter().find(|l| l.label == "Y3").unwrap();
    near(line.quantity.0, 1092.0);
    assert_eq!(line.groups.len(), 2);
    near(w.judgements[0].existing.0, 1092.0 * 2.0);
    assert!(w.sources.iter().any(|s| s.title.contains("第一第十三号")));
}

#[test]
fn the_sum_is_capped_only_where_elements_overlap() {
    // 2.5 + 2.5 + 4.0 = 9.0 → 7.0
    let cross = r#"P3 = { spec = "C", from = "X1 Y3", to = "X2 Y3", foot = "both" }"#;
    let w = ok(&partition("", &format!("{BOTH}{cross}")));
    let expected = [("X1-X2", "A+A+C", 9.0, 7.0), ("X2-X3", "A+A", 5.0, 5.0)];
    assert_eq!(y3(&w), expected.map(|(a, b, c, d)| (a.into(), b.into(), c, d)));
}

const DAMPER: &str = r#"K = { type = "other", name = "架空のダンパー", multiplier = 3.5 }"#;
const DAMPER_WALL: &str = r#"P3 = { spec = "K", from = "X1 Y3", to = "X2 Y3" }"#;

#[test]
fn a_named_spec_needs_a_permitted_combination() {
    // 単独なら、入力した倍率のまま使える
    let w = ok(&partition(DAMPER, DAMPER_WALL));
    assert_eq!(y3(&w), [("X1-X2".into(), "K".into(), 3.5, 3.5)]);

    let stacked = |list: &str| {
        let mut f = partition(DAMPER, &format!("{BOTH}{DAMPER_WALL}"));
        *f.get_mut("project.toml").unwrap() += &format!("\n[wall_combinations]\n{list}\n");
        f
    };
    // 書いていない重なりは止める。一部だけ、または余分のある組み合わせも認めない
    for list in [
        "",
        r#"K1 = { specs = ["K", "A"], max = 7 }"#,
        r#"K1 = { specs = ["K", "A", "A", "B"], max = 7 }"#,
        r#"K1 = { specs = ["K", "A", "B"], max = 7 }"#,
    ] {
        let a = analyze(&stacked(list));
        assert_eq!(a.stops.len(), 1, "{list} {:?}", a.diagnostics);
        assert_eq!(a.stops[0].item, "floors.1.walls.P3");
        assert!(a.stops[0].message.contains("X1〜X2 の A + A + K"), "{}", a.stops[0].message);
    }
    // 3.5 + 2.5 + 2.5 = 8.5 を、書いた上限までとする
    let w = ok(&stacked(r#"K1 = { specs = ["K", ["B", "A"], "A"], max = 6.0 }"#));
    assert_eq!(y3(&w)[0], ("X1-X2".into(), "A+A+K".into(), 8.5, 6.0));
    let used: Vec<_> = w.segments[0].iter().filter_map(|s| s.combination.as_deref()).collect();
    assert_eq!(used, ["K1"]);
    assert!(w.assumptions.iter().any(|a| a.contains("K1(K + BかA + A、倍率の和の上限 6)")));
    // 上限の違う2つに当てはまるときは、どちらかを選ばずに止める
    let two = r#"K1 = { specs = ["K", "A", "A"], max = 6 }
K2 = { specs = ["A", "K", "A"], max = 5 }"#;
    assert!(analyze(&stacked(two)).stops[0].message.contains("K1 と K2"));
}

#[test]
fn approved_specs_follow_their_certificate() {
    // 認定番号のある筋かいは、入力した倍率のまま使い、重ねるには許可がいる
    let b = r#"B = { type = "brace", name = "筋かい 45×90", multiplier = 2.0, size = [45, 90], symbol = "triangle" }"#;
    let approved = b.replace(" }", r#", approval = "FRM-0000" }"#).replace("2.0", "1.9");
    let mut f = edited("project.toml", b, &approved);
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("floor_2 = 3350", "floor_2 = 3950").replace("eaves = 6022", "eaves = 6622");
    let a = analyze(&f);
    assert_eq!(a.stops.len(), 1, "{:?}", a.diagnostics);
    assert_eq!(a.stops[0].item, "floors.1.walls.W9");
    assert!(bd_api::ifc(&f, bd_api::Timestamp { unix_seconds: 0 }).is_err());

    *f.get_mut("project.toml").unwrap() +=
        "\n[wall_combinations]\nK1 = { specs = [\"A\", \"B\"], max = 7 }\n";
    let w = ok(&f);
    let row = w.walls[0].iter().find(|r| r.id == "W9").unwrap();
    assert_eq!((row.multiplier, row.alpha), (1.9, None));
    assert_eq!(w.specs[1].spec, "筋かい 45×90(大臣認定 FRM-0000)");
    assert!(w.assumptions.iter().any(|a| a.contains("壁の仕様 B では")));
}

#[test]
fn tall_storey_reduces_braces_only() {
    // 1階の階高 3400 mm、柱間 910 mm → αh = 3.5×910/3400
    let alpha = 3.5 * 910.0 / 3400.0;
    let mut f = partition(DAMPER, DAMPER_WALL);
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("floor_2 = 3350", "floor_2 = 3950").replace("eaves = 6022", "eaves = 6622");
    let w = ok(&f);
    let row = |id: &str| w.walls[0].iter().find(|r| r.id == id).unwrap();
    near(row("W8").multiplier, 4.0 * alpha);
    near(row("W9").multiplier, 2.0 * alpha);
    assert_eq!((row("W3").multiplier, row("W3").alpha), (2.5, None));
    assert_eq!((row("P3").multiplier, row("P3").alpha), (3.5, None));
    assert!(w.walls[1].iter().all(|r| r.alpha.is_none()));
    // 面材 2.5 と、低減した筋かいを足す
    let s = w.segments[0].iter().find(|s| s.walls == ["W3", "W9"]).unwrap();
    near(s.multiplier, 2.5 + 2.0 * alpha);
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
    let a = analyze(&overhang);
    assert!(a.wall_quantity.is_none());
    assert_eq!(a.stops[0].item, "floors.2.outline");
}

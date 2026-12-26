//! 層と階。段差のある床と、建物の部分で階の範囲が違う場合を確かめる。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, Timestamp, WallQuantity, analyze, ifc};
use common::{edited, sample};

fn replace(f: &mut Files, file: &str, from: &str, to: &str) {
    let text = f.get_mut(file).unwrap();
    assert!(text.contains(from), "{file}: {from}");
    *text = text.replace(from, to);
}

const F2: &str =
    r#"F2 = { level = "2F梁", outline = [["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]] }"#;

/// 2階の床の X3〜X5 を、別の高さのレベルにする。`layer` は2階の床の層に並べるレベル
fn split_second_floor(level: &str, layer: &str) -> Files {
    let parts = r#"F2 = { level = "2F梁", outline = [["X1", "Y1"], ["X3", "Y1"], ["X3", "Y5"], ["X1", "Y5"]] }
F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
    let mut f = edited("floor-2.toml", F2, parts);
    replace(&mut f, "frame.toml", "[layers]\n", &format!("\"2F段差\" = {level}\n[layers]\n"));
    replace(&mut f, "frame.toml", r#"["2F梁"]"#, layer);
    f
}

const LOWERED: &str = r#"{ base = "2F梁", offset = -300 }"#;

/// 1階と2階の X3〜X5 を 1400 mm 上げる。小屋は1つの高さ
fn split_level() -> Files {
    let mut f = split_second_floor(r#"{ base = "2F梁", offset = 1400 }"#, r#"["2F梁", "2F段差"]"#);
    let f1 = F2.replace("F2", "F1").replace("2F梁", "1F土台");
    let half = |id: &str, level: &str, a: &str, b: &str| {
        format!(
            r#"{id} = {{ level = "{level}", outline = [["{a}", "Y1"], ["{b}", "Y1"], ["{b}", "Y5"], ["{a}", "Y5"]] }}"#
        )
    };
    let parts = half("F1", "1F土台", "X1", "X3") + "\n" + &half("F4", "1F段差", "X3", "X5");
    replace(&mut f, "floor-1.toml", &f1, &parts);
    replace(
        &mut f,
        "frame.toml",
        "[layers]\n",
        "\"1F段差\" = { base = \"1F土台\", offset = 1400 }\n[layers]\n",
    );
    replace(&mut f, "frame.toml", r#"["1F土台"]"#, r#"["1F土台", "1F段差"]"#);
    replace(&mut f, "frame.toml", "RFL = { height = 6022 }", "RFL = { height = 7400 }");
    replace(&mut f, "project.toml", "height = 7.2 ", "height = 8.6 ");
    // X4〜X5 の壁は、上げた側の床の間に立てる
    for (file, from, to) in [
        ("floor-1.toml", r#"bottom = "1F土台", top = "2F梁""#, r#"bottom = "1F段差", top = "2F段差""#),
        ("floor-2.toml", r#"bottom = "2F梁""#, r#"bottom = "2F段差""#),
    ] {
        let text = f.get_mut(file).unwrap();
        let raised = |l: &str| l.starts_with('W') && !l.contains("\"X1\"");
        *text = text.lines().map(|l| if raised(l) { l.replace(from, to) } else { l.into() } + "\n").collect();
    }
    f
}

fn ok(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

fn near(w: &WallQuantity, id: &str, expected: f64) {
    let v = w.steps.iter().find(|s| s.id == id).unwrap().value;
    assert!((v - expected).abs() < 1e-6 * expected, "{id}: {v} と {expected}");
}

fn rectangle(mut f: Files) -> Files {
    replace(&mut f, "project.toml", r#"aggregation = "outline""#, r#"aggregation = "rectangle""#);
    f
}

fn existing(w: &WallQuantity) -> Vec<f64> {
    w.judgements.iter().map(|j| j.existing.0).collect()
}

fn stop(f: &Files) -> (String, String) {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
    assert_eq!(a.stops.len(), 1, "{:?}", a.stops);
    (a.stops[0].item.clone(), a.stops[0].message.clone())
}

#[test]
fn a_stepped_floor_belongs_to_its_storey() {
    let f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
    let w = ok(&f);
    near(&w, "area-2", 3.64 * 3.64);
    for (id, expected) in [
        ("weight-1", 73.305122800),
        ("weight-2", 28.816678800),
        ("seismic-1", 748.011457143),
        ("seismic-2", 386.685925640),
    ] {
        near(&w, id, expected);
    }
    assert_eq!(existing(&w), existing(&ok(&sample())));
    assert!(w.assumptions.iter().any(|a| a.contains("床に段差があります")));
    let b = analyze(&f).building.unwrap();
    assert_eq!(
        [0, 1].map(|i| b.storey_heights(i).unwrap().map(|h| h.0)),
        [[2500.0, 2800.0], [2700.0, 3000.0]]
    );
}

#[test]
fn storeys_may_overlap_in_height() {
    let f = split_level();
    let w = ok(&f);
    for (id, expected) in [
        ("weight-1", 79.544841376),
        ("weight-2", 31.548495888),
        ("seismic-1", 811.682054857),
        ("seismic-2", 433.470082671),
    ] {
        near(&w, id, expected);
    }
    assert!(w.uncounted.is_empty());
    assert_eq!(existing(&w), existing(&ok(&sample())));
    // 高さの範囲が重なっていても、2階だけの柱を1階の図に描かない。通し柱4本は両方の階に描く
    let b = analyze(&f).building.unwrap();
    assert_eq!([0, 1].map(|i| b.columns_on_plan(i).count()), [11, 11]);
    assert!(ifc(&f, Timestamp { unix_seconds: 0 }).is_ok());
}

/// 長方形と仮定する集計は、階高を1つしか使わないので、いちばん高い所の値にする
#[test]
fn the_rectangle_uses_the_highest_place() {
    let w = ok(&rectangle(split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#)));
    near(&w, "wall-area-1", 45.0 * 2.8 / 99.0);
    near(&w, "wall-area-2", 45.0 * 3.0 / 99.0);
    near(&w, "period", 0.03 * (0.5 + 2.8 + 3.0 + 0.9));
    assert!(w.assumptions.iter().any(|a| a.contains("いちばん高い所の階高")));
}

/// 2階の床のない部分があり、2階の床の層に高さの違うレベルがある。1階の壁がどこまであるか分からない
#[test]
fn stops_where_the_storey_height_is_unknown() {
    let mut f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
    let lower =
        r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
    replace(&mut f, "floor-2.toml", lower, "");
    let (item, message) = stop(&f);
    assert_eq!(item, "layers.2F床");
    assert!(message.contains("1F の階高が決まらない"), "{message}");
    // 低い側のレベルなら、いちばん高い所の階高は変わらない
    near(&ok(&rectangle(f.clone())), "wall-area-1", 45.0 * 2.8 / 99.0);
    // 高い側のレベルなら、長方形と仮定しても決まらない
    replace(&mut f, "frame.toml", "offset = -300", "offset = 300");
    assert!(stop(&rectangle(f.clone())).1.contains("1F の階高が決まらない"));
    // 小屋に高さの違うレベルがあれば、2階のどこでも決まらない
    let mut f = sample();
    replace(&mut f, "frame.toml", "[layers]\n", "\"RFL低\" = { base = \"RFL\", offset = -300 }\n[layers]\n");
    replace(&mut f, "frame.toml", r#"["RFL"]"#, r#"["RFL", "RFL低"]"#);
    assert_eq!(stop(&f).0, "layers.小屋");
    assert_eq!(stop(&rectangle(f)).0, "layers.小屋");
}

/// 桁の低い下屋などの、上端の高さが違う壁も、層に入れたレベルの間なら数える
#[test]
fn counts_a_wall_that_reaches_a_lower_level() {
    let w2 = r#"W2 = { spec = "A", from = ["X4", "Y1"], to = ["X5", "Y1"], bottom = "1F土台", top = "2F梁""#;
    let lowered = |layer: &str| {
        let mut f = split_second_floor(LOWERED, layer);
        replace(&mut f, "floor-2.toml", r#""2F段差""#, r#""2F梁""#);
        replace(&mut f, "floor-1.toml", w2, &w2.replace("2F梁", "2F段差"));
        f
    };
    let w = ok(&lowered(r#"["2F梁", "2F段差"]"#));
    assert!(w.uncounted.is_empty());
    assert_eq!(existing(&w)[0], 1092.0);
    // 層に入れなければ、階の途中の高さとして扱う
    let w = ok(&lowered(r#"["2F梁"]"#));
    assert_eq!(w.uncounted, ["W2"]);
    assert_eq!(existing(&w)[0], 1092.0 - 91.0 * 2.5);
}

#[test]
fn stops_at_walls_of_different_heights_on_one_line() {
    let mut f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
    let w = r#"W2 = { spec = "A", from = ["X4", "Y1"], to = ["X5", "Y1"], bottom = "1F土台", top = "2F梁", side = "-Y" }"#;
    let other = w.replace("W2", "W12").replace("2F梁", "2F段差").replace("-Y", "+Y");
    replace(&mut f, "floor-1.toml", w, &format!("{w}\n{other}"));
    let (item, message) = stop(&f);
    assert_eq!(item, "walls.W12");
    assert!(message.contains("W2 と、上下端の高さが違うまま重なって"), "{message}");
}

#[test]
fn floors_of_one_layer_must_not_overlap() {
    let mut f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
    replace(
        &mut f,
        "floor-2.toml",
        r#"level = "2F段差", outline = [["X3", "Y1"]"#,
        r#"level = "2F段差", outline = [["X2", "Y1"]"#,
    );
    replace(&mut f, "floor-2.toml", r#"["X3", "Y5"]] }"#, r#"["X2", "Y5"]] }"#);
    let a = analyze(&f);
    let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(m.len() == 1 && m[0].contains("同じ層 2F床 の F2 と、平面で重なって"), "{m:?}");
}

/// レベルごとには階高になる相手があっても、重なる床や壁の高さが階高にならなければ、数えない
#[test]
fn heights_between_overlapping_floors_are_checked() {
    // 上げた1階の床の上に、上げていない2階の床が重なる。階高は 2800 − 1400 mm
    let low = |f: &mut Files| {
        replace(f, "floor-2.toml", r#"level = "2F段差", outline"#, r#"level = "2F梁", outline"#);
    };
    let mut f = split_level();
    low(&mut f);
    let expect = |f: &Files, height: &str| {
        let a = analyze(f);
        let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(m.len() == 1 && m[0].starts_with("floors.F3: 真下の F4 の床からの高さが"), "{m:?}");
        assert!(m[0].contains(height), "{m:?}");
    };
    expect(&f, "が 1400 mm で、1F の階高");
    // 1階の床を2階の床より高くする。階高は負になる
    let mut f = split_level();
    low(&mut f);
    replace(
        &mut f,
        "frame.toml",
        r#"{ base = "1F土台", offset = 1400 }"#,
        r#"{ base = "1F土台", offset = 3000 }"#,
    );
    replace(
        &mut f,
        "frame.toml",
        r#"{ base = "2F梁", offset = 1400 }"#,
        r#"{ base = "2F梁", offset = 2500 }"#,
    );
    replace(&mut f, "frame.toml", "RFL = { height = 7400 }", "RFL = { height = 8000 }");
    expect(&f, "が -200 mm で、1F の階高");
    // 段差の境界の、上げた1階の床から、上げていない2階の床までの壁
    let mut f = split_level();
    let w = r#"W9 = { spec = "B", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台""#;
    replace(&mut f, "floor-1.toml", w, &w.replace("1F土台", "1F段差"));
    let (item, message) = stop(&f);
    assert_eq!(item, "walls.W9");
    assert!(message.contains("壁の高さが 1400 mm"), "{message}");
}

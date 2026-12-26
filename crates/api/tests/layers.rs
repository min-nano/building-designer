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

/// 2階の床の X3〜X5 と、その範囲の壁を、別の高さのレベルにする。`layer` は2階の床の層に並べるレベル
fn split_second_floor(level: &str, layer: &str) -> Files {
    let parts = r#"F2 = { level = "2F梁", outline = [["X1", "Y1"], ["X3", "Y1"], ["X3", "Y5"], ["X1", "Y5"]] }
F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
    let mut f = edited("floor-2.toml", F2, parts);
    replace(&mut f, "frame.toml", "[layers]\n", &format!("\"2F段差\" = {level}\n[layers]\n"));
    replace(&mut f, "frame.toml", r#"["2F梁"]"#, layer);
    move_walls(&mut f, "floor-1.toml", r#"top = "2F梁""#, r#"top = "2F段差""#);
    move_walls(&mut f, "floor-2.toml", r#"bottom = "2F梁""#, r#"bottom = "2F段差""#);
    f
}

/// 段差のある側(X4〜X5)の壁の上下端を、その場所の床に合わせる
fn move_walls(f: &mut Files, file: &str, from: &str, to: &str) {
    let text = f.get_mut(file).unwrap();
    let moved = |l: &str| l.starts_with('W') && !l.contains("\"X1\"");
    *text = text.lines().map(|l| if moved(l) { l.replace(from, to) } else { l.into() } + "\n").collect();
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
    move_walls(&mut f, "floor-1.toml", r#"bottom = "1F土台""#, r#"bottom = "1F段差""#);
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
    // 固有周期は、集計の仕方によらず、建築物の高さから求める
    near(&w, "period", 0.03 * 7.2);
    assert!(w.assumptions.iter().any(|a| a.contains("いちばん高い所の階高")));
}

/// 上の層に高さの違うレベルがあり、真上に床がない所は、いちばん高いレベルまで壁があるとみなす
#[test]
fn walls_without_a_floor_above_reach_the_highest_level() {
    let assumed = |w: &WallQuantity, layer: &str| {
        w.assumptions.iter().any(|a| a.contains(&format!("真上に床がなく、層 {layer} のどのレベルまで")))
    };
    let mut f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
    let lower =
        r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
    replace(&mut f, "floor-2.toml", lower, "");
    let w = ok(&f);
    // 高い方の 2F梁 までなので、階高は1階のどこでも 2.8 m
    near(&w, "wall-area-1", 4.0 * 3.64 * 2.8 / (3.64 * 3.64));
    assert!(assumed(&w, "2F床") && !assumed(&w, "小屋"));
    near(&ok(&rectangle(f.clone())), "wall-area-1", 45.0 * 2.8 / 99.0);
    // 300 mm 高い方のレベルがあれば、床のない側だけ 3.1 m
    replace(&mut f, "frame.toml", "offset = -300", "offset = 300");
    near(&ok(&f), "wall-area-1", (1.82 * 2.0 + 3.64) * (2.8 + 3.1) / (3.64 * 3.64));
    near(&ok(&rectangle(f.clone())), "wall-area-1", 45.0 * 3.1 / 99.0);
    // 階高の範囲を超えるレベルまでは、壁があるとみなさない。土台から 2F段差 までは 6300 mm
    let mut f = split_level();
    let raised =
        r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
    replace(&mut f, "floor-2.toml", raised, "");
    replace(
        &mut f,
        "floor-2.toml",
        r#"["X3", "Y1"], ["X3", "Y5"], ["X1", "Y5"]] }"#,
        r#"["X2", "Y1"], ["X2", "Y5"], ["X1", "Y5"]] }"#,
    );
    replace(
        &mut f,
        "frame.toml",
        r#"{ base = "1F土台", offset = 1400 }"#,
        r#"{ base = "1F土台", offset = 3500 }"#,
    );
    replace(
        &mut f,
        "frame.toml",
        r#"{ base = "2F梁", offset = 1400 }"#,
        r#"{ base = "2F梁", offset = 3500 }"#,
    );
    replace(&mut f, "frame.toml", "RFL = { height = 7400 }", "RFL = { height = 9000 }");
    replace(&mut f, "project.toml", "height = 8.6 ", "height = 10.2 ");
    let a = analyze(&f);
    let heights = a.building.unwrap().storey_heights(0).unwrap();
    assert_eq!(heights.map(|h| h.0), [2800.0; 2], "{:?}", a.diagnostics);
    // 小屋に低いレベルがあっても、高い方の RFL までなので、見本と同じ必要壁量になる
    let mut f = sample();
    replace(&mut f, "frame.toml", "[layers]\n", "\"RFL低\" = { base = \"RFL\", offset = -300 }\n[layers]\n");
    replace(&mut f, "frame.toml", r#"["RFL"]"#, r#"["RFL", "RFL低"]"#);
    let w = ok(&f);
    assert!(assumed(&w, "小屋"));
    near(&w, "seismic-2", ok(&sample()).judgements[2].seismic.0);
}

/// 桁の低い下屋などの、真上に床がなく上端の低い壁も、層に入れたレベルの間なら数える
#[test]
fn counts_a_wall_that_reaches_a_lower_level() {
    let lowered = |layer: &str| {
        let mut f = split_second_floor(LOWERED, layer);
        let lower = r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
        replace(&mut f, "floor-2.toml", lower, "");
        ok(&rectangle(f))
    };
    let w = lowered(r#"["2F梁", "2F段差"]"#);
    assert!(w.uncounted.is_empty());
    assert_eq!(existing(&w), existing(&ok(&sample())));
    let note = "壁 W2、W4、W7、W8、W22、W24、W27、W28 は、段差のある層の、床のない所にあります";
    assert!(w.assumptions.iter().any(|a| a.contains(note)), "{:?}", w.assumptions);
    // 層に入れなければ、階の途中の高さとして扱う
    let w = lowered(r#"["2F梁"]"#);
    assert_eq!(w.uncounted, ["W2", "W4", "W7", "W8", "W22", "W24", "W27", "W28"]);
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
    // 上げた1階の床から、下屋の低い横架材までの壁
    let mut f = boundary(r#"Z1 = { spec = "B", bottom = "1F段差", top = "2F梁", foot = "to""#);
    let raised =
        r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
    replace(&mut f, "floor-2.toml", raised, "");
    let (item, message) = stop(&rectangle(f));
    assert_eq!(item, "walls.Z1");
    assert!(message.contains("壁の高さが 1400 mm"), "{message}");
}

/// スキップフロアの段差の境界 X3 に、小屋まで届く柱と、Y1〜Y3 の壁を足す
fn boundary(walls: &str) -> Files {
    let mut f = split_level();
    let column = |id: &str, y: &str| {
        format!(
            r#"{id} = {{ role = "柱", from = ["X3", "{y}", "1F土台"], to = ["X3", "{y}", "RFL"], size = [120, 120] }}"#
        )
    };
    let columns = format!("[members]\n{}\n{}\n", column("P1", "Y1"), column("P2", "Y3"));
    replace(&mut f, "floor-1.toml", "[members]\n", &columns);
    let walls: String =
        walls.lines().map(|w| format!("{w}, from = [\"X3\", \"Y1\"], to = [\"X3\", \"Y3\"] }}\n")).collect();
    replace(&mut f, "floor-1.toml", "[walls]\n", &format!("[walls]\n{walls}"));
    f
}

/// 境界の壁は、どちら側の床にそろっていても数える。1階の壁と2階の壁が重なれば止める
#[test]
fn walls_on_the_boundary_of_a_step() {
    let low = r#"Z1 = { spec = "A", side = "-X", bottom = "1F土台", top = "2F梁""#;
    let high = r#"Z2 = { spec = "A", side = "+X", bottom = "1F段差", top = "2F段差""#;
    let above = r#"Z3 = { spec = "A", side = "-X", bottom = "2F梁", top = "RFL""#;
    let before = existing(&ok(&split_level()));
    for wall in [low, high] {
        let w = ok(&boundary(wall));
        assert!(w.uncounted.is_empty());
        // Y方向の 1820 mm、倍率 2.5
        assert_eq!(existing(&w)[1] - before[1], 182.0 * 2.5);
    }
    // 片側の床から反対側の上の床までの壁は、1つの階の壁ではない
    for [bottom, top] in [["1F土台", "2F段差"], ["1F段差", "2F梁"]] {
        let crossed = format!(r#"Z1 = {{ spec = "A", side = "-X", bottom = "{bottom}", top = "{top}""#);
        assert_eq!(ok(&boundary(&crossed)).uncounted, ["Z1"]);
    }
    // 同じ階の壁が、違う高さで重なる
    let (item, message) = stop(&boundary(&format!("{low}\n{high}")));
    assert_eq!(item, "walls.Z2");
    assert!(message.contains("Z1 と、上下端の高さが違うまま重なって"), "{message}");
    assert!(ok(&boundary(&format!("{low}\n{above}"))).uncounted.is_empty());
    let (item, message) = stop(&boundary(&format!("{high}\n{above}")));
    assert_eq!(item, "walls.Z3");
    assert!(message.contains("1階の壁 Z2 と、同じ位置で高さも重なって"), "{message}");
}

/// 上げた床の所に、上げていない高さのまま書いた壁は、床から外れるので数えない
#[test]
fn walls_away_from_their_floor_are_not_counted() {
    let mut f = split_level();
    let w = r#"to = ["X5", "Y1"], bottom = "1F段差", top = "2F段差""#;
    replace(
        &mut f,
        "floor-1.toml",
        w,
        &w.replace("段差", "").replace("\"1F\"", "\"1F土台\"").replace("\"2F\"", "\"2F梁\""),
    );
    let w = ok(&f);
    assert_eq!(w.uncounted, ["W2"]);
    assert_eq!(existing(&w)[0], 1092.0 - 91.0 * 2.5);
    // 段差をまたぐ壁も、片側で外れる
    let mut f = split_level();
    let w = r#"from = ["X4", "Y1"], to = ["X5", "Y1"], bottom = "1F段差""#;
    replace(&mut f, "floor-1.toml", w, &w.replace("X4", "X2"));
    assert_eq!(ok(&f).uncounted, ["W2"]);
}

/// 層に入れていないレベルは、層のレベルと同じ高さでも階の途中の高さ
#[test]
fn a_level_outside_the_layers_stays_outside() {
    let mut f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
    replace(&mut f, "frame.toml", "[layers]\n", "\"ロフト\" = { base = \"2F段差\", offset = 0 }\n[layers]\n");
    let w = r#"to = ["X5", "Y1"], bottom = "1F土台", top = "2F段差""#;
    replace(&mut f, "floor-1.toml", w, &w.replace("2F段差", "ロフト"));
    assert_eq!(ok(&f).uncounted, ["W2"]);
}

#[test]
fn storeys_need_different_floor_levels() {
    let mut f = split_level();
    // 1階の上げた床と2階の下の床の、どちらからも 600 mm 以内の高さ
    replace(
        &mut f,
        "frame.toml",
        r#"{ base = "1F土台", offset = 1400 }"#,
        r#"{ base = "1F土台", offset = 2600 }"#,
    );
    replace(
        &mut f,
        "frame.toml",
        r#"{ base = "2F梁", offset = 1400 }"#,
        r#"{ base = "2F梁", offset = 2600 }"#,
    );
    replace(&mut f, "frame.toml", "RFL = { height = 7400 }", "RFL = { height = 8000 }");
    for name in ["1FL", "2FL"] {
        replace(&mut f, "frame.toml", &format!("floor_level = \"{name}\""), "floor_level = \"1F段差\"");
    }
    let a = analyze(&f);
    let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(m.len() == 1 && m[0].starts_with("storeys.2F.floor_level: 1つ下の階"), "{m:?}");
}

/// 階の表の import が読めず、層と数が合わなくても、読めないことだけを知らせる
#[test]
fn a_broken_import_in_storeys_is_reported() {
    let mut f = edited("frame.toml", "[storeys]\n", "[storeys]\nimport = \"missing.toml\"\n");
    replace(&mut f, "frame.toml", "\"小屋\" = [\"RFL\"]\n", "");
    let a = analyze(&f);
    assert!(
        a.diagnostics.len() == 1 && a.diagnostics[0].message.contains("missing.toml"),
        "{:?}",
        a.diagnostics
    );
}

/// 下屋との境界の、下屋の側の低い横架材までの壁は、確かめられないので数えて id を書く
#[test]
fn walls_between_a_floor_and_a_lean_to_are_counted() {
    let build = |top: &str| {
        let mut f =
            boundary(&format!(r#"Z1 = {{ spec = "A", side = "+X", bottom = "1F段差", top = "{top}""#));
        // 上げた側(X3〜X5)の2階の床をなくす
        let raised = r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
        replace(&mut f, "floor-2.toml", raised, "");
        ok(&rectangle(f))
    };
    let w = build("2F段差");
    assert!(w.uncounted.is_empty());
    assert!(w.assumptions.iter().any(|a| a.starts_with("壁 Z1、") && a.contains("床のない所")));
}

/// 2階の壁は床の上に立つので、下屋との境界でも、床の高さから外れていれば数えない
#[test]
fn upper_walls_stand_on_their_floor_beside_a_lean_to() {
    let build = |bottom: &str| {
        let mut f = split_second_floor(LOWERED, r#"["2F梁", "2F段差"]"#);
        let floor = r#"F3 = { level = "2F段差", outline = [["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]] }"#;
        replace(&mut f, "floor-2.toml", floor, &floor.replace("X5", "X4"));
        let wall = format!(
            "[walls]\nZ1 = {{ spec = \"A\", side = \"+X\", bottom = \"{bottom}\", top = \"RFL\", from = [\"X4\", \"Y1\"], to = [\"X4\", \"Y5\"] }}\n"
        );
        replace(&mut f, "floor-2.toml", "[walls]\n", &wall);
        ok(&rectangle(f)).uncounted
    };
    assert!(!build("2F段差").contains(&"Z1".to_string()));
    assert!(build("2F梁").contains(&"Z1".to_string()));
}

/// 段差のある階の柱は、その位置の床の高さで、どの階の図のどこに描くかを決める
#[test]
fn columns_are_drawn_from_the_floor_at_their_place() {
    let on_plan = |columns: &str| {
        let mut f = split_level();
        replace(&mut f, "floor-2.toml", "[members]\n", &format!("[members]\n{columns}\n"));
        let a = analyze(&f);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        let b = a.building.unwrap();
        [0, 1].map(|i| {
            let found = b.columns_on_plan(i).map(|(at, _)| [at.x.0, at.y.0]);
            found.filter(|[_, y]| *y == 1820.0).filter(|[x, _]| *x > 0.0).collect::<Vec<_>>()
        })
    };
    // 低い側の2階の床から 105 mm 上げた柱は、2階だけに描く
    let short = r#"P1 = { role = "柱", from = { at = ["X2", "Y3", "2F梁"], offset = [0, 0, 105] }, to = ["X2", "Y3", "RFL"], size = [120, 120] }"#;
    assert_eq!(on_plan(short), [vec![], vec![[910.0, 1820.0]]]);
    // 高い側の2階の床の少し下で止まる柱は、1階だけに描く
    let low = r#"P1 = { role = "柱", from = ["X4", "Y3", "1F段差"], to = { at = ["X4", "Y3", "2F段差"], offset = [0, 0, -105] }, size = [120, 120] }"#;
    assert_eq!(on_plan(low), [vec![[2730.0, 1820.0]], vec![]]);
    // 傾いた通し柱は、2階の図では高い側の床(4722)の位置。1922 から 7400 までに 547.8 mm 傾く
    let leaning = r#"P1 = { role = "柱", from = ["X4", "Y3", "1F段差"], to = { at = ["X4", "Y3", "RFL"], offset = [547.8, 0, 0] }, alignment = "center", size = [120, 120] }"#;
    let [first, second] = on_plan(leaning);
    assert_eq!(first, [[2730.0, 1820.0]]);
    assert!((second[0][0] - 3010.0).abs() < 1e-6, "{second:?}");
    // 低い側へ傾いて段差をまたげば、低い側の床(3322)の位置。高さ 5478 mm で 5478 mm 傾くので、X4 から 1400 mm 戻る
    let crossing = leaning
        .replace(r#"["X4", "Y3", "RFL"], offset = [547.8"#, r#"["X1", "Y3", "RFL"], offset = [-2748.0"#);
    let [_, second] = on_plan(&crossing);
    assert!((second[0][0] - 1330.0).abs() < 1e-6, "{second:?}");
    // 2つの床の間の高さで段差をまたげば、境界 X3 の位置で2階に入る
    let between =
        leaning.replace(r#"["X4", "Y3", "RFL"], offset = [547.8"#, r#"["X1", "Y3", "RFL"], offset = [0"#);
    let [_, second] = on_plan(&between);
    assert!((second[0][0] - 1820.0).abs() < 1e-6, "{second:?}");
    // 低い側の2階の床を通り抜け、高い側の2階の床の下で止まる
    let through = r#"P1 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = { at = ["X3", "Y3", "1F土台"], offset = [110, 0, 3478] }, alignment = "center", size = [120, 120] }"#;
    let [_, second] = on_plan(through);
    assert!((second[0][0] - 1930.0 * 2800.0 / 3478.0).abs() < 1e-6, "{second:?}");
}

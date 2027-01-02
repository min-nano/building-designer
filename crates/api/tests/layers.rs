//! 層と階。段差のある床と、建物の部分で階の範囲が違う場合を確かめる。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, Timestamp, WallQuantity, analyze, ifc};
use common::{at_level, edited, enclosed, sample};

fn replace(f: &mut Files, file: &str, from: &str, to: &str) {
    let text = f.get_mut(file).unwrap();
    assert!(text.contains(from), "{file}: {from}");
    *text = text.replace(from, to);
}

/// 床1枚のレベルを書き換える
fn move_floor(f: &mut Files, file: &str, id: &str, [from, to]: [&str; 2]) {
    let start = format!("{id} = ");
    let row = f[file].lines().find(|l| l.starts_with(&start)).unwrap().to_string();
    let moved = row.replace(&format!("\"{from}\"]"), &format!("\"{to}\"]"));
    replace(f, file, &row, &moved);
}

/// 2階の床の仕様と積載。1階の床と小屋梁面には書かない
const LOADS: &str = r#"dead_load = "合板24", live_load = "居室", "#;
const F2: &str = r#"F2 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]] }"#;

/// 2階の床の X3〜X5 と、その範囲の壁を、別の高さのレベルにする。`layer` は2階の床の層に並べるレベル
fn split_second_floor(level: &str, layer: &str) -> Files {
    let parts = r#"F2 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X3", "Y1", "2F梁"], ["X3", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]] }
F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
    let mut f = edited("floor-2.toml", F2, parts);
    replace(&mut f, "frame.toml", "[layers]\n", &format!("\"2F段差\" = {level}\n[layers]\n"));
    replace(&mut f, "frame.toml", r#"beam_level = "2F梁""#, layer);
    move_walls(&mut f, "floor-1.toml", r#"top = "2F梁""#, r#"top = "2F段差""#);
    move_walls(&mut f, "floor-2.toml", r#"bottom = "2F梁""#, r#"bottom = "2F段差""#);
    enclosed(f)
}

/// 段差のある側(X4〜X5)の壁の上下端を、その場所の床に合わせる
fn move_walls(f: &mut Files, file: &str, from: &str, to: &str) {
    let text = f.get_mut(file).unwrap();
    let moved = |l: &str| l.starts_with('W') && !l.contains("\"X1\"");
    *text = text.lines().map(|l| if moved(l) { l.replace(from, to) } else { l.into() } + "\n").collect();
}

/// 床の行を、同じ範囲の吹抜けの行にする
fn voided(floor: &str) -> String {
    floor.replace(LOADS, "").replace("床", "吹抜け")
}

const LOWERED: &str = r#"{ base = "2F梁", offset = -300 }"#;

/// 1階と2階の X3〜X5 を 1400 mm 上げる。小屋は1つの高さ
fn split_level() -> Files {
    let mut f = split_second_floor(
        r#"{ base = "2F梁", offset = 1400 }"#,
        r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#,
    );
    let f1 = F2.replace(r#"live_load = "居室", "#, "").replace("F2", "F1").replace("2F梁", "1F土台");
    let half = |id: &str, level: &str, a: &str, b: &str| {
        format!(
            r#"{id} = {{ role = "床", dead_load = "合板24", outline = [["{a}", "Y1", "{level}"], ["{b}", "Y1", "{level}"], ["{b}", "Y5", "{level}"], ["{a}", "Y5", "{level}"]] }}"#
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
    replace(
        &mut f,
        "frame.toml",
        r#"beam_level = "1F土台""#,
        r#"beam_level = "1F土台", other_beam_levels = ["1F段差"]"#,
    );
    replace(&mut f, "frame.toml", "RFL = { height = 6022 }", "RFL = { height = 7400 }");
    replace(&mut f, "project.toml", "height = 7.2 ", "height = 8.6 ");
    move_walls(&mut f, "floor-1.toml", r#"bottom = "1F土台""#, r#"bottom = "1F段差""#);
    enclosed(f)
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
    replace(&mut f, "project.toml", r#"aggregation = "actual""#, r#"aggregation = "rectangle""#);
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
    let f = split_second_floor(LOWERED, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
    let w = ok(&f);
    near(&w, "area-2", 3.64 * 3.64);
    for (id, expected) in [("seismic-1", 692.751428571), ("seismic-2", 340.996304105)] {
        near(&w, id, expected);
    }
    assert_eq!(existing(&w), existing(&ok(&sample())));
    assert!(w.assumptions.iter().any(|a| a.contains("床に段差があります")));
    let b = analyze(&f).building.unwrap();
    // 階高は代表の高さの間なので、床を下げる前と変わらない
    assert_eq!([0, 1].map(|i| b.storey_height(i).0), [2800.0, 2700.0]);
}

#[test]
fn storeys_may_overlap_in_height() {
    let f = split_level();
    let w = ok(&f);
    for (id, expected) in [
        ("weight-1", 75.479185600),
        ("weight-2", 27.606196800),
        ("seismic-1", 770.195771429),
        ("seismic-2", 387.211664259),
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

/// 階高は、どの集計でも、設計者が選んだ代表の高さの間とする。どこに床があるかでは変わらない
#[test]
fn the_representative_levels_set_the_storey_height() {
    let raised = r#"beam_level = "2F段差", other_beam_levels = ["2F梁"]"#;
    let lower = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
    let steps = r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#;
    for (layer, [first, second]) in [(steps, [2.8, 2.7]), (raised, [2.5, 3.0])] {
        for floor in [lower, &voided(lower)] {
            let mut f = split_second_floor(LOWERED, layer);
            replace(&mut f, "floor-2.toml", lower, floor);
            let w = ok(&f);
            // 外壁の面積は、代表の高さによらず、書いた面による。東の半分は2階の床の層が 0.3 m 低い
            near(&w, "walls-1", (4.0 * 3.64 * 2.8 - 7.28 * 0.3) * 0.67);
            assert!(w.assumptions.iter().any(|a| a.contains("層の代表の高さ")));
            let w = ok(&rectangle(f));
            near(&w, "wall-area-1", 45.0 * first / 99.0);
            near(&w, "wall-area-2", 45.0 * second / 99.0);
            // 固有周期は、代表の高さで測った全体の高さによる。途中の層の高さによらない
            near(&w, "period", 0.03 * (0.5 + 5.5 + (7.2 - 6.022) / 2.0));
        }
    }
    assert!(!ok(&sample()).assumptions.iter().any(|a| a.contains("層の代表の高さ")));
    // 小屋の代表の高さを下げれば、固有周期に使う高さも下がる。実荷重では、建築物の高さだけによる
    let mut f = sample();
    replace(
        &mut f,
        "frame.toml",
        r#"beam_level = "RFL""#,
        r#"beam_level = { level = "RFL", offset = -200 }"#,
    );
    near(&ok(&f), "period", 0.03 * 7.2);
    // 最高の高さは変わらないので、下げた分だけ屋根部分が高くなる
    near(&ok(&rectangle(f)), "period", 0.03 * (0.5 + 5.3 + (7.2 - 5.822) / 2.0));
}

/// 桁の低い下屋などの、真上に床がなく上端の低い壁も、層に入れたレベルの間なら数える
#[test]
fn counts_a_wall_that_reaches_a_lower_level() {
    let lowered = |layer: &str| {
        let mut f = split_second_floor(LOWERED, layer);
        let lower = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
        // 吹抜けは、層に入れたレベルで書く
        replace(&mut f, "floor-2.toml", lower, &voided(lower).replace("2F段差", "2F梁"));
        ok(&rectangle(f))
    };
    let w = lowered(r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
    assert!(w.uncounted.is_empty());
    assert_eq!(existing(&w), existing(&ok(&sample())));
    let note = "壁 W2、W4、W7、W8、W22、W24、W27、W28 は、段差のある層の、床のない所にあります";
    assert!(w.assumptions.iter().any(|a| a.contains(note)), "{:?}", w.assumptions);
    // 層に入れなければ、階の途中の高さとして扱う
    let w = lowered(r#"beam_level = "2F梁""#);
    assert_eq!(w.uncounted, ["W2", "W4", "W7", "W8", "W22", "W24", "W27", "W28"]);
}

#[test]
fn floors_of_one_layer_must_not_overlap() {
    let mut f = split_second_floor(LOWERED, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
    for y in ["Y1", "Y5"] {
        let corner = |x: &str| format!(r#"["{x}", "{y}", "2F段差"]"#);
        replace(&mut f, "floor-2.toml", &corner("X3"), &corner("X2"));
    }
    let a = analyze(&f);
    let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(m.len() == 1 && m[0].contains("同じ層 2F床 の F2 と、平面で重なって"), "{m:?}");
}

/// レベルごとには階高になる相手があっても、重なる床や壁の高さが階高にならなければ、数えない
#[test]
fn heights_between_overlapping_floors_are_checked() {
    // 上げた1階の床の上に、上げていない2階の床が重なる。階高は 2800 − 1400 mm
    let low = |f: &mut Files| {
        move_floor(f, "floor-2.toml", "F3", ["2F段差", "2F梁"]);
    };
    let mut f = split_level();
    low(&mut f);
    let expect = |f: &Files, height: &str| {
        let a = analyze(f);
        let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(m.len() == 1 && m[0].starts_with("surfaces.F3: 真下の F4 の床からの高さが"), "{m:?}");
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
    let raised = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
    replace(&mut f, "floor-2.toml", raised, &voided(raised));
    let (item, message) = stop(&rectangle(f));
    assert_eq!(item, "walls.Z1");
    assert!(message.contains("壁の高さが 1400 mm"), "{message}");
}

/// スキップフロアの段差の境界 X3 に、小屋まで届く柱と、Y1〜Y3 の壁を足す
fn boundary(walls: &str) -> Files {
    let mut f = split_level();
    let column = |id: &str, y: &str| {
        format!(
            r#"{id} = {{ role = "柱", from = ["X3", "{y}", "1F土台"], to = ["X3", "{y}", "RFL"], section = "120x120" }}"#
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
    // 上下に横架材があっても、階高にならない高さの壁は、1つの階の壁ではない
    let mut f = boundary(r#"Z1 = { spec = "A", side = "-X", bottom = "1F段差", top = "2F梁""#);
    let sill = r#"DX = { role = "土台", from = ["X3", "Y1", "1F段差"], to = ["X3", "Y5", "1F段差"], alignment = "top", section = "120x120" }"#;
    replace(&mut f, "floor-1.toml", "[members]\n", &format!("[members]\n{sill}\n"));
    assert_eq!(ok(&f).uncounted, ["Z1"]);
    // 同じ階の壁が、違う高さで重なる
    let (item, message) = stop(&boundary(&format!("{low}\n{high}")));
    assert_eq!(item, "walls.Z2");
    assert!(message.contains("Z1 と、上下端の高さが違うまま重なって"), "{message}");
    assert!(ok(&boundary(&format!("{low}\n{above}"))).uncounted.is_empty());
    let (item, message) = stop(&boundary(&format!("{high}\n{above}")));
    assert_eq!(item, "walls.Z3");
    assert!(message.contains("1階の壁 Z2 と、同じ位置で高さも重なって"), "{message}");
}

/// 土間や寝台のように床が土台の天端と違う高さでも、柱と横架材に囲まれた壁は数える
#[test]
fn framed_walls_are_counted_beside_a_floor_at_another_height() {
    for offset in [-200, 300] {
        let mut f = sample();
        let level = format!("\"1F段差\" = {{ base = \"1F土台\", offset = {offset} }}\n[layers]\n");
        replace(&mut f, "frame.toml", "[layers]\n", &level);
        let layer = r#"beam_level = "1F土台", other_beam_levels = ["1F段差"]"#;
        replace(&mut f, "frame.toml", r#"beam_level = "1F土台""#, layer);
        let row = f["floor-1.toml"].lines().find(|l| l.starts_with("F1 = ")).unwrap().to_string();
        replace(&mut f, "floor-1.toml", &row, &row.replace("1F土台", "1F段差"));
        let mut f = enclosed(f);
        let (w, before) = (ok(&f), ok(&sample()));
        assert!(w.uncounted.is_empty(), "{:?}", w.uncounted);
        assert_eq!(existing(&w), existing(&before));
        let n = |w: &WallQuantity| w.joints.columns[0].iter().map(|c| c.n).collect::<Vec<_>>();
        assert_eq!(n(&w), n(&before));
        // 土台がなければ、床の高さと比べるしかない
        let sill = f["floor-1.toml"].lines().find(|l| l.starts_with("D1 = ")).unwrap().to_string();
        replace(&mut f, "floor-1.toml", &sill, "");
        assert_eq!(ok(&f).uncounted, ["W1", "W2"]);
    }
}

/// 上げた床の所に、上げていない高さのまま書いた壁は、その高さに横架材がなければ、床から外れるので数えない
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
    // 上げていない高さに土台と胴差があれば、囲まれているので数える
    let w = ok(&f);
    assert!(w.uncounted.is_empty());
    assert_eq!(existing(&w)[0], 1092.0);
    let girder = f["floor-2.toml"].lines().find(|l| l.starts_with("G1 = ")).unwrap().to_string();
    replace(&mut f, "floor-2.toml", &girder, "");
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
    let mut f = split_second_floor(LOWERED, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
    replace(&mut f, "frame.toml", "[layers]\n", "\"ロフト\" = { base = \"2F段差\", offset = 0 }\n[layers]\n");
    let w = r#"to = ["X5", "Y1"], bottom = "1F土台", top = "2F段差""#;
    replace(&mut f, "floor-1.toml", w, &w.replace("2F段差", "ロフト"));
    assert_eq!(ok(&f).uncounted, ["W2"]);
}

/// 階か層の表の import が読めなければ、読めないことだけを知らせる
#[test]
fn a_broken_import_in_storeys_is_reported() {
    let broken = |table: &str, from: &str, to: &str| {
        let mut f = edited("frame.toml", table, &format!("{table}import = \"missing.toml\"\n"));
        replace(&mut f, "frame.toml", from, to);
        let a = analyze(&f);
        assert!(
            a.diagnostics.len() == 1 && a.diagnostics[0].message.contains("missing.toml"),
            "{:?}",
            a.diagnostics
        );
    };
    // 残りの階が、読めないファイルにあるかもしれない
    broken("[storeys]\n", "\n[layers]\n", "\n[layers]\n\"塔屋\" = { beam_level = \"2FL\" }\n");
    // 残りの層が、読めないファイルにあるかもしれない
    broken("[layers]\n", "\"小屋\" = { beam_level = \"RFL\" }\n", "");
}

/// 下屋との境界の、下屋の側の低い横架材までの壁は、確かめられないので数えて id を書く
#[test]
fn walls_between_a_floor_and_a_lean_to_are_counted() {
    let build = |top: &str| {
        let mut f =
            boundary(&format!(r#"Z1 = {{ spec = "A", side = "+X", bottom = "1F段差", top = "{top}""#));
        // 上げた側(X3〜X5)の2階の床をなくす
        let raised = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
        replace(&mut f, "floor-2.toml", raised, &voided(raised));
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
        let mut f = split_second_floor(LOWERED, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
        let floor = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
        let east = voided(floor).replace("F3", "VF").replace("X3", "X4");
        replace(&mut f, "floor-2.toml", floor, &format!("{}\n{east}", floor.replace("X5", "X4")));
        let wall = format!(
            "[walls]\nZ1 = {{ spec = \"A\", side = \"+X\", bottom = \"{bottom}\", top = \"RFL\", from = [\"X4\", \"Y1\"], to = [\"X4\", \"Y5\"] }}\n"
        );
        replace(&mut f, "floor-2.toml", "[walls]\n", &wall);
        ok(&rectangle(f)).uncounted
    };
    assert!(!build("2F段差").contains(&"Z1".to_string()));
    assert!(build("2F梁").contains(&"Z1".to_string()));
}

/// 下屋の小屋梁面は同じ層にあっても床ではないので、2階の壁の下端をその高さにそろえても数えない
#[test]
fn upper_walls_do_not_stand_on_the_roof_beams_of_a_lean_to() {
    let build = |bottom: &str| {
        let f3 = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
        let mut f = split_second_floor(LOWERED, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
        // X4〜X5 を、床より高い桁の下屋にする
        let lean_to = f3
            .replace(LOADS, r#"dead_load = "天井断熱", "#)
            .replace("F3", "F4")
            .replace("2F段差", "2F梁")
            .replace("X3", "X4");
        replace(&mut f, "floor-2.toml", f3, &format!("{}\n{lean_to}", f3.replace("X5", "X4")));
        let roof =
            F2.replace(LOADS, r#"dead_load = "天井断熱", "#).replace("F2", "RF").replace("2F梁", "RFL");
        replace(&mut f, "roof.toml", &roof, &roof.replace("X5", "X4"));
        let outside = ["W22 ", "W24 ", "W27 ", "W28 "];
        let text = f.get_mut("floor-2.toml").unwrap();
        *text =
            text.lines().filter(|l| !outside.iter().any(|w| l.starts_with(w))).collect::<Vec<_>>().join("\n");
        let wall = format!(
            "[walls]\nZ1 = {{ spec = \"A\", side = \"+X\", bottom = \"{bottom}\", top = \"RFL\", from = [\"X4\", \"Y1\"], to = [\"X4\", \"Y5\"] }}"
        );
        replace(&mut f, "floor-2.toml", "[walls]", &wall);
        ok(&enclosed(f)).uncounted.contains(&"Z1".to_string())
    };
    assert!(!build("2F段差"));
    assert!(build("2F梁"));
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
    let short = r#"P1 = { role = "柱", from = { at = ["X2", "Y3", "2F梁"], offset = [0, 0, 105] }, to = ["X2", "Y3", "RFL"], section = "120x120" }"#;
    assert_eq!(on_plan(short), [vec![], vec![[910.0, 1820.0]]]);
    // 高い側の2階の床の少し下で止まる柱は、1階だけに描く
    let low = r#"P1 = { role = "柱", from = ["X4", "Y3", "1F段差"], to = { at = ["X4", "Y3", "2F段差"], offset = [0, 0, -105] }, section = "120x120" }"#;
    assert_eq!(on_plan(low), [vec![[2730.0, 1820.0]], vec![]]);
    // 傾いた通し柱は、2階の図では高い側の床(4722)の位置。1922 から 7400 までに 547.8 mm 傾く
    let leaning = r#"P1 = { role = "柱", from = ["X4", "Y3", "1F段差"], to = { at = ["X4", "Y3", "RFL"], offset = [547.8, 0, 0] }, alignment = "center", section = "120x120" }"#;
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
    let through = r#"P1 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = { at = ["X3", "Y3", "1F土台"], offset = [110, 0, 3478] }, alignment = "center", section = "120x120" }"#;
    let [_, second] = on_plan(through);
    assert!((second[0][0] - 1930.0 * 2800.0 / 3478.0).abs() < 1e-6, "{second:?}");
}

/// 1階がつながり、2階が X1〜X2 と X4〜X5 の2棟に分かれる見本。小屋の高さは同じか、`offset` だけずれる
fn towers(offset: i32) -> Files {
    let mut f = sample();
    let levels = format!("\"B軒\" = {{ base = \"RFL\", offset = {offset} }}\n[layers]\n");
    replace(&mut f, "frame.toml", "[layers]\n", &levels);
    replace(
        &mut f,
        "frame.toml",
        r#""小屋" = { beam_level = "RFL" }"#,
        "\"A小屋\" = { beam_level = \"RFL\" }\n\"B小屋\" = { beam_level = \"B軒\" }",
    );
    let storey = r#"2F = { lower_layer = "2F床", upper_layer = "小屋", wind_area = "auto" }"#;
    let of = |tower: &str| {
        storey.replace("2F = ", &format!("{tower}2F = ")).replace("小屋", &format!("{tower}小屋"))
    };
    replace(&mut f, "frame.toml", storey, &format!("{}\n{}", of("A"), of("B")));
    // B棟の壁と柱の上端
    for file in ["floor-1.toml", "floor-2.toml"] {
        let text = f.get_mut(file).unwrap();
        let of_b = |l: &str| l.contains("\"X4\"") || l.contains("\"X5\"");
        *text =
            text.lines().map(|l| if of_b(l) { l.replace("RFL", "B軒") } else { l.into() } + "\n").collect();
    }
    f.remove("roof.toml");
    replace(&mut f, "project.toml", ", \"roof.toml\"", "");
    replace(&mut f, "project.toml", "height = 7.2 ", "height = 8.0 ");
    f
}

/// 棟ごとに層と階を分ければ、高さが重なっても同じでも、壁と柱の階が棟ごとに決まる
#[test]
fn towers_have_their_own_storeys() {
    for offset in [0, 300] {
        let f = towers(offset);
        let a = analyze(&f);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        assert!(a.wall_quantity.is_none());
        assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, "storeys"));
        assert!(a.stops[0].message.contains("棟に分かれた"), "{:?}", a.stops);
        let b = a.building.unwrap();
        assert_eq!(b.storeys.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["1F", "A2F", "B2F"]);
        let walls = |i| b.storey_walls(i).map(|w| w.id.as_str()).collect::<Vec<_>>();
        assert_eq!(walls(0).len(), 9);
        assert_eq!(walls(1), ["W21", "W23", "W25"]);
        assert_eq!(walls(2), ["W22", "W24", "W27", "W28"]);
        // 通し柱は1階と自分の棟だけに描く
        let columns = |i| b.columns_on_plan(i).map(|(at, _)| at.x.0).collect::<Vec<_>>();
        assert_eq!(columns(0).len(), 11);
        assert!(columns(1).len() == 5 && columns(1).iter().all(|x| *x < 1000.0), "{:?}", columns(1));
        assert!(columns(2).len() == 6 && columns(2).iter().all(|x| *x > 2000.0), "{:?}", columns(2));
        // 同じ床の基準を使う2つの階は、IFC では1つの階にまとめる
        let levels: Vec<_> = b.storey_levels().into_iter().map(|l| l.name).collect();
        assert_eq!(levels, ["1FL", "2FL", "RFL", "B軒"]);
        let top = b.levels.iter().find(|l| l.name == "B軒").unwrap();
        assert_eq!(top.storey, 3);
    }
}

/// 高さだけでは棟が決まらないずれは、基準にしたレベルの棟とみなす
#[test]
fn an_offset_stays_in_the_tower_of_its_level() {
    let mut f = towers(0);
    for level in ["RFL", "B軒"] {
        let low = format!("\"{level}低\"");
        replace(
            &mut f,
            "frame.toml",
            "[layers]\n",
            &format!("{low} = {{ base = \"{level}\", offset = -300 }}\n[layers]\n"),
        );
        replace(
            &mut f,
            "frame.toml",
            &format!("beam_level = \"{level}\""),
            &format!("beam_level = \"{level}\", other_beam_levels = [{low}]"),
        );
    }
    let w = r#"to = ["X5", "Y1"], bottom = "2F梁", top = "B軒""#;
    replace(&mut f, "floor-2.toml", w, &w.replace(r#""B軒""#, r#"{ level = "B軒", offset = -300 }"#));
    let a = analyze(&f);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let b = a.building.unwrap();
    assert!(b.storey_walls(2).any(|w| w.id == "W22"));
    assert!(!b.storey_walls(1).any(|w| w.id == "W22"));
}

#[test]
fn storeys_of_towers_are_checked() {
    let expect = |from: &str, to: &str, message: &str| {
        let mut f = towers(0);
        replace(&mut f, "frame.toml", from, to);
        let a = analyze(&f);
        let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(m.len() == 1 && m[0].contains(message), "{m:?}");
    };
    expect(
        r#"upper_layer = "B小屋""#,
        r#"upper_layer = "A小屋""#,
        "storeys.B2F: 上下の層が、階 A2F と同じです",
    );
    expect(
        r#"upper_layer = "B小屋""#,
        r#"upper_layer = "C小屋""#,
        "\"C小屋\" がありません(1F床、2F床、A小屋、B小屋 のどれか)",
    );
}

/// 2棟が載る一体の床に段差があれば、床の各レベルは、どれかの棟で階高になればよい
#[test]
fn towers_may_stand_on_a_stepped_floor() {
    let messages = |offset: i32| {
        let mut f = towers(offset);
        let level = "\"2F段差\" = { base = \"2F梁\", offset = 1400 }\n[layers]\n";
        replace(&mut f, "frame.toml", "[layers]\n", level);
        replace(
            &mut f,
            "frame.toml",
            r#"beam_level = "2F梁""#,
            r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#,
        );
        analyze(&f).diagnostics.into_iter().map(|d| d.message).collect::<Vec<_>>()
    };
    // 2F段差 から A軒 までは 1300 mm、B軒 までは 2700 mm
    assert!(messages(1400).is_empty(), "{:?}", messages(1400));
    // B軒 までも 1600 mm なら、どの棟でも階高にならない
    let m = messages(300);
    assert!(!m.is_empty() && m.iter().all(|m| m.contains("レベル \"2F段差\" にはありません")), "{m:?}");
}

/// 壁の屋外側は、床のない階では同じ棟の下の階の床から決める。別の棟の床は見ない
#[test]
fn the_outside_of_a_wall_is_found_in_its_own_tower() {
    let outline = r#"outline = [["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]] }"#;
    let half = r#"outline = [["X1", "Y1"], ["X2", "Y1"], ["X2", "Y5"], ["X1", "Y5"]] }"#;
    let outward = |split: Option<&str>| {
        let mut f = towers(0);
        if let Some(floor_level) = split {
            // B棟の床を2階から別の層にし、床はA棟だけに書く
            replace(
                &mut f,
                "frame.toml",
                "[layers]\n",
                &format!(
                    "B2FL = {{ base = \"2FL\", offset = 0 }}\n\"B2F梁\" = {{ base = \"2F梁\", offset = 0 }}\n[layers]\n\"B2F床\" = {{ beam_level = \"B2F梁\", floor_level = \"{floor_level}\" }}\n"
                ),
            );
            replace(
                &mut f,
                "frame.toml",
                r#"B2F = { lower_layer = "2F床""#,
                r#"B1F = { lower_layer = "1F床", upper_layer = "B2F床", wind_area = { x = 1, y = 1 } }
B2F = { lower_layer = "B2F床""#,
            );
            let floor = f.get_mut("floor-2.toml").unwrap();
            let of_b = |l: &str| l.starts_with('W') && l.contains("\"X5\"");
            *floor = floor
                .lines()
                .map(|l| if of_b(l) { l.replace("2F梁", "B2F梁") } else { l.into() } + "\n")
                .collect();
            replace(&mut f, "floor-2.toml", &at_level(outline, "2F梁"), &at_level(half, "2F梁"));
        }
        let b = analyze(&f).building.unwrap();
        let w = b.walls.iter().find(|w| w.id == "W24").unwrap();
        bd_model::shape::wall_frame(&b, w).outward
    };
    // 2棟が同じ床の基準のレベルを使っていても、棟は混ざらない
    assert_eq!([None, Some("B2FL"), Some("2FL")].map(outward), [[0.0, 1.0, 0.0]; 3]);
}

/// 下の階とつながらない階は、層の書き間違いかもしれないので、その階を示す
#[test]
fn a_storey_apart_from_the_one_below_is_named() {
    let mut f = sample();
    replace(
        &mut f,
        "frame.toml",
        "[layers]\n",
        "[layers]\n\"2F床X\" = { beam_level = \"2FL\", floor_level = \"2FL\" }\n",
    );
    replace(&mut f, "frame.toml", r#"lower_layer = "2F床""#, r#"lower_layer = "2F床X""#);
    let (item, message) = stop(&f);
    assert_eq!(item, "storeys.2F");
    assert!(message.contains("層 2F床X を、上の層とする階がありません"), "{message}");
}

/// 2階の床のない所(下屋)で2階の層まで届いて止まる傾いた柱は、2階の図に描かない
#[test]
fn a_leaning_column_under_a_lean_to_stays_in_its_storey() {
    let mut f = split_second_floor(LOWERED, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
    let floor = r#"F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F段差"], ["X5", "Y1", "2F段差"], ["X5", "Y5", "2F段差"], ["X3", "Y5", "2F段差"]] }"#;
    replace(&mut f, "floor-2.toml", floor, "");
    let count = |f: &Files| {
        let b = analyze(f).building.unwrap();
        [0, 1].map(|i| b.columns_on_plan(i).count())
    };
    let [first, second] = count(&f);
    // 梁の天端まで届く柱と、その 105 mm 下で止まる柱
    for (level, z) in [("2F梁", 0), ("2F梁", -105), ("2FL", -133)] {
        let leaning = format!(
            r#"P1 = {{ role = "柱", from = ["X4", "Y3", "1F土台"], to = {{ at = ["X4", "Y3", "{level}"], offset = [200, 0, {z}] }}, alignment = "center", section = "120x120" }}"#
        );
        let vertical = leaning.replace("[200, 0,", "[0, 0,").replace(r#"alignment = "center", "#, "");
        for column in [leaning, vertical] {
            let mut f = f.clone();
            replace(&mut f, "floor-2.toml", "[members]\n", &format!("[members]\n{column}\n"));
            assert_eq!(count(&f), [first + 1, second], "{column}");
        }
    }
}

/// 床の基準のレベルからずらして書いた壁は、ほかの層に同じ高さのレベルがあっても、そのレベルの層とみなす
#[test]
fn an_offset_from_a_floor_level_stays_in_its_layer() {
    let mut f = split_level();
    // 1階の上げた床を、2階の低い床と同じ高さ 3322 にする
    for (from, to) in [
        (r#"{ base = "1F土台", offset = 1400 }"#, r#"{ base = "1F土台", offset = 2800 }"#),
        (r#"{ base = "2F梁", offset = 1400 }"#, r#"{ base = "2F梁", offset = 2800 }"#),
        ("RFL = { height = 7400 }", "RFL = { height = 8800 }"),
    ] {
        replace(&mut f, "frame.toml", from, to);
    }
    replace(&mut f, "project.toml", "height = 8.6 ", "height = 10.0 ");
    let mut f = enclosed(f);
    let before = ok(&f);
    let w = r#"to = ["X2", "Y1"], bottom = "2F梁""#;
    replace(&mut f, "floor-2.toml", w, &w.replace(r#""2F梁""#, r#"{ level = "2FL", offset = -28 }"#));
    let after = ok(&f);
    assert!(before.uncounted.is_empty() && after.uncounted.is_empty(), "{:?}", after.uncounted);
    assert_eq!(existing(&after), existing(&before));
}

/// 床を仕上げ面のレベルで書いて計算が止まる建物でも、壁の屋外側は床から決まる
#[test]
fn the_outside_of_a_wall_is_found_with_floors_at_the_finish() {
    let outward = |f: &Files| {
        let b = analyze(f).building.unwrap();
        b.walls.iter().map(|w| bd_model::shape::wall_frame(&b, w).outward).collect::<Vec<_>>()
    };
    let before = sample();
    let mut f = before.clone();
    // 1階は、どの層にも書いていないレベル
    replace(&mut f, "frame.toml", "[layers]\n", "\"1F仕上\" = { base = \"1FL\", offset = 15 }\n[layers]\n");
    for (file, id, from, to) in
        [("floor-1.toml", "F1", "1F土台", "1F仕上"), ("floor-2.toml", "F2", "2F梁", "2FL")]
    {
        move_floor(&mut f, file, id, [from, to]);
    }
    assert!(analyze(&f).wall_quantity.is_none());
    assert_eq!(outward(&f), outward(&before));
}

/// 床の基準のレベルが横架材の天端と同じ高さなら、そのレベルで書いた壁と床も層に入る
#[test]
fn a_floor_level_flush_with_the_beams_is_in_the_layer() {
    let mut f = sample();
    replace(&mut f, "frame.toml", r#"{ base = "2FL", offset = -28 }"#, r#"{ base = "2FL", offset = 0 }"#);
    let before = ok(&f);
    move_floor(&mut f, "floor-2.toml", "F2", ["2F梁", "2FL"]);
    replace(&mut f, "floor-2.toml", r#"bottom = "2F梁""#, r#"bottom = "2FL""#);
    let after = ok(&f);
    assert!(after.uncounted.is_empty(), "{:?}", after.uncounted);
    assert_eq!(existing(&after), existing(&before));
}

/// 代表の高さはレベルからずらして書ける。下げた床と下げていない床の平均を階高にする例
#[test]
fn the_representative_height_may_be_away_from_the_levels() {
    let layer = r#"beam_level = { level = "2F梁", offset = -150 }, other_beam_levels = ["2F段差"]"#;
    let mut f = split_second_floor(LOWERED, layer);
    let w = ok(&f);
    let b = analyze(&f).building.unwrap();
    assert_eq!([0, 1].map(|i| b.storey_height(i).0), [2650.0, 2850.0]);
    // 実荷重では、壁の重さを書いた面から求めるので、代表の高さで変わらない
    near(&w, "seismic-1", 692.751428571);
    near(&w, "seismic-2", 340.996304105);
    assert!(w.assumptions.iter().any(|a| a.contains("層の代表の高さ")));
    // 壁と床の階は、実際の横架材のレベルから決まる
    assert!(w.uncounted.is_empty());
    assert_eq!(existing(&w), existing(&ok(&sample())));
    // 床の代表の高さもずらせる。IFC の階は、番号が変わらないように、レベルの名前のままその高さに作る
    let floor = r#"floor_level = { level = "2FL", offset = -150 }"#;
    replace(&mut f, "frame.toml", r#"floor_level = "2FL""#, floor);
    let levels = storey_names(&f);
    assert_eq!(levels, [("1FL".into(), 550.0), ("2FL".into(), 3200.0), ("RFL".into(), 6022.0)]);
    assert_eq!(existing(&ok(&f)), existing(&w));
    assert!(ifc(&f, Timestamp { unix_seconds: 0 }).is_ok());
    // 建築物の高さは、代表の高さとも比べる
    replace(
        &mut f,
        "frame.toml",
        r#"beam_level = "RFL""#,
        r#"beam_level = { level = "RFL", offset = 1500 }"#,
    );
    let a = analyze(&f);
    assert!(a.diagnostics.len() == 1 && a.diagnostics[0].message.contains("いちばん高い層 小屋"));
}

fn storey_names(f: &Files) -> Vec<(String, f64)> {
    let b = analyze(f).building.unwrap();
    b.storey_levels().into_iter().map(|l| (l.name, l.z.0)).collect()
}

/// 1つのレベルから違う高さをとる層があれば、階の名前を分ける。レベルそのものは、いちばん近い高さの階に入る
#[test]
fn storeys_sharing_a_base_level_have_different_names() {
    let mut f = towers(0);
    let roof = |tower: &str, offset: &str| {
        format!("floor_level = {{ level = \"2FL\", offset = {offset} }} }}{tower}")
    };
    replace(
        &mut f,
        "frame.toml",
        r#""A小屋" = { beam_level = "RFL" }"#,
        &format!("\"A小屋\" = {{ beam_level = \"RFL\", {}", roof("", "2700.1")),
    );
    replace(
        &mut f,
        "frame.toml",
        r#""B小屋" = { beam_level = "B軒" }"#,
        &format!("\"B小屋\" = {{ beam_level = \"B軒\", {}", roof("", "2700")),
    );
    replace(&mut f, "frame.toml", "[layers]\n", "\"2FL+2700\" = { height = 100 }\n[layers]\n");
    let names: Vec<String> = storey_names(&f).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["1FL", "2FL", "2FL+2700.1", "2FL+2700'"]);
    let b = analyze(&f).building.unwrap();
    assert_eq!(b.levels.iter().find(|l| l.name == "2FL").unwrap().storey, 1);
}

/// 床の高さを下の階のレベルから書いても、そのレベルは下の階のもの
#[test]
fn a_floor_level_may_be_written_from_the_storey_below() {
    let mut f = sample();
    replace(&mut f, "frame.toml", r#"{ base = "1FL", offset = -28 }"#, r#"{ base = "1FL", offset = 0 }"#);
    replace(
        &mut f,
        "frame.toml",
        r#"floor_level = "2FL""#,
        r#"floor_level = { level = "1FL", offset = 2800 }"#,
    );
    move_floor(&mut f, "floor-1.toml", "F1", ["1F土台", "1FL"]);
    let w = ok(&f);
    assert_eq!(existing(&w), existing(&ok(&sample())));
    assert_eq!(analyze(&f).building.unwrap().storey_floors(1).count(), 1);
}

/// 代表の高さをずらしても、床の代表の高さは下の階の床より高くする
#[test]
fn floors_must_rise_from_storey_to_storey() {
    let mut f = sample();
    for (from, to) in [
        (
            r#"beam_level = "1F土台", floor_level = "1FL""#,
            r#"beam_level = { level = "1F土台", offset = -2000 }, floor_level = { level = "1FL", offset = 500 }"#,
        ),
        (
            r#"beam_level = "2F梁", floor_level = "2FL""#,
            r#"beam_level = { level = "2F梁", offset = -2400 }, floor_level = { level = "2FL", offset = -2400 }"#,
        ),
        (r#"beam_level = "RFL""#, r#"beam_level = { level = "RFL", offset = -200 }"#),
    ] {
        replace(&mut f, "frame.toml", from, to);
    }
    let a = analyze(&f);
    let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(m.len() == 1 && m[0].starts_with("storeys.1F.upper_layer: 層 2F床 の高さ"), "{m:?}");
}

/// 2棟の層が同じ床のレベルを使えば、そこからずらした高さは、どちらの棟とも決めない
#[test]
fn an_offset_from_a_shared_floor_level_is_not_guessed() {
    let mut f = towers(0);
    let shared = r#"{ beam_level = "RFL", floor_level = "屋上" }"#;
    replace(&mut f, "frame.toml", r#"{ beam_level = "RFL" }"#, shared);
    replace(&mut f, "frame.toml", r#"{ beam_level = "B軒" }"#, &shared.replace("RFL", "B軒"));
    replace(&mut f, "frame.toml", "[layers]\n", "\"屋上\" = { base = \"RFL\", offset = 28 }\n[layers]\n");
    let w = r#"to = ["X5", "Y1"], bottom = "2F梁", top = "B軒""#;
    replace(&mut f, "floor-2.toml", w, &w.replace(r#""B軒""#, r#"{ level = "屋上", offset = -28 }"#));
    let a = analyze(&f);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let b = a.building.unwrap();
    assert!((1..3).all(|i| !b.storey_walls(i).any(|w| w.id == "W22")));
}

/// 床の高さを離れたレベルから書いた層は、そのレベルを自分のものにしない
#[test]
fn a_distant_base_level_stays_in_its_own_storey() {
    let mut f = sample();
    replace(&mut f, "frame.toml", r#"floor_level = "1FL""#, r#"floor_level = "1F土台""#);
    replace(
        &mut f,
        "frame.toml",
        r#"floor_level = "2FL""#,
        r#"floor_level = { level = "1FL", offset = 2800 }"#,
    );
    let names: Vec<_> = storey_names(&f).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["1F土台", "1FL+2800", "RFL"]);
    let b = analyze(&f).building.unwrap();
    assert_eq!(b.levels.iter().find(|l| l.name == "1FL").unwrap().storey, 0);
}

/// 実際の横架材を代表の高さのずれで書くと壁を数えられないので、書き方を知らせる
#[test]
fn a_wall_at_a_shifted_representative_height_is_an_error() {
    let mut f = sample();
    let height = r#"{ level = "2FL", offset = -28 }"#;
    replace(&mut f, "frame.toml", r#"beam_level = "2F梁""#, &format!("beam_level = {height}"));
    let w = r#"to = ["X2", "Y1"], bottom = "1F土台", top = "2F梁""#;
    replace(&mut f, "floor-1.toml", w, &w.replace(r#""2F梁""#, height));
    let a = analyze(&f);
    let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(m.len() == 1 && m[0].starts_with("walls.W1: 層 2F床 の代表の高さに"), "{m:?}");
}

/// 段差の低い天端から高い天端まで立つ短い柱も、どれか1つの階の図に描く
#[test]
fn a_post_within_a_step_is_drawn_once() {
    let count = |f: &Files| {
        let a = analyze(f);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        let b = a.building.unwrap();
        [0, 1].map(|i| b.columns_on_plan(i).count())
    };
    let f = split_level();
    let [first, second] = count(&f);
    for (low, high) in [("1F土台", "1F段差"), ("2F梁", "2F段差")] {
        let post = format!(
            r#"P1 = {{ role = "柱", from = ["X3", "Y3", "{low}"], to = ["X3", "Y3", "{high}"], section = "120x120" }}"#
        );
        let mut f = f.clone();
        replace(&mut f, "floor-2.toml", "[members]\n", &format!("[members]\n{post}\n"));
        assert_eq!(count(&f), [first + 1, second], "{low}");
    }
}

/// 壁の両端をどちらから書いても、床の高さに合うかの判定は同じ
#[test]
fn the_order_of_the_ends_does_not_change_the_floor_check() {
    let b = analyze(&split_level()).building.unwrap();
    for storey in [0, 1] {
        for w in b.storey_walls(storey) {
            let turned = bd_model::Wall { from: w.to, to: w.from, ..w.clone() };
            assert_eq!(b.fits(&turned, storey), b.fits(w, storey), "{}", w.id);
        }
    }
}

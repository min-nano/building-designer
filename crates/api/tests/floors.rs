//! 床ごとに選ぶ仕様と積載。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze, set_value};
use common::{edited, sample};

const LOADS: &str = r#"spec = "合板24", live_load = "居室", "#;

/// 種類の違う床と室を足し、2階の床を X3 通りで東西に分けた見本
fn halves(west: &str, east: &str) -> Files {
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    *t = t
        .replace("[floor_specs]\n", "[floor_specs]\n\"モルタル\" = { weight = 1.10 }\n")
        .replace("[live_loads]\n", "[live_loads]\n\"書庫\" = { seismic = 2.10 }\n");
    let t = f.get_mut("floor-2.toml").unwrap();
    let row = |id: &str, loads: &str, a: &str, b: &str| {
        format!(
            r#"{id} = {{ level = "2F梁", {loads}outline = [["{a}", "Y1"], ["{b}", "Y1"], ["{b}", "Y5"], ["{a}", "Y5"]] }}"#
        )
    };
    let whole = row("F2", LOADS, "X1", "X5");
    assert!(t.contains(&whole));
    *t = t.replace(&whole, &format!("{}\n{}", row("F2", west, "X1", "X3"), row("F3", east, "X3", "X5")));
    f
}

fn ok(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

fn value(w: &WallQuantity, id: &str) -> f64 {
    w.steps.iter().find(|s| s.id == id).unwrap().value
}

#[test]
fn each_floor_has_its_own_weight() {
    let w = ok(&halves(LOADS, r#"spec = "モルタル", live_load = "書庫", "#));
    for (id, expected) in [
        ("weight-1", 85.7123904),
        ("weight-2", 28.0405944),
        ("seismic-1", 874.616228571),
        ("seismic-2", 392.725130197),
    ] {
        let v = value(&w, id);
        assert!((v - expected).abs() < 1e-6 * expected, "{id}: {v} と {expected}");
    }
    let rows: Vec<_> = w.floor_loads.iter().map(|l| (l.spec.as_str(), l.live_load.as_str())).collect();
    assert_eq!(rows, [("合板24", "居室"), ("モルタル", "書庫")]);
}

#[test]
fn floors_with_the_same_choice_are_put_together() {
    let (one, two) = (ok(&sample()), ok(&halves(LOADS, LOADS)));
    assert_eq!(two.floor_loads.len(), 1);
    assert_eq!(two.floor_loads[0].floors.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["F2", "F3"]);
    for id in ["floor-2", "seismic-1", "seismic-2"] {
        assert!((value(&one, id) - value(&two, id)).abs() < 1e-9);
    }
}

const HEAVY: &str = r#"spec = "モルタル", live_load = "書庫", "#;

fn near(w: &WallQuantity, expected: &[(&str, f64)]) {
    for (id, expected) in expected {
        let v = value(w, id);
        assert!((v - expected).abs() < 1e-6 * expected, "{id}: {v} と {expected}");
    }
}

fn noted(w: &WallQuantity, text: &str) -> bool {
    w.assumptions.iter().any(|a| a.contains(text))
}

/// 小屋裏の床や屋上は、小屋の層の面に選んだ重さを、屋根の重さに加える
#[test]
fn a_loaded_face_in_the_roof_layer_adds_to_the_roof() {
    let mut f = halves(LOADS, LOADS);
    let t = f.get_mut("roof.toml").unwrap();
    let row = t.lines().find(|l| l.starts_with("RF =")).unwrap().to_string();
    let east = row.replace("RF =", "RS =").replace("X1", "X3").replace("outline", &format!("{HEAVY}outline"));
    *t = t.replace(&row, &format!("{}\n{east}", row.replace("X5", "X3")));
    let w = ok(&f);
    near(
        &w,
        &[
            ("floor-roof", 3.2 * 6.6248),
            ("weight-1", 93.7283984),
            ("weight-2", 49.2399544),
            ("seismic-1", 956.412228571),
            ("seismic-2", 614.971850652),
        ],
    );
    assert!(noted(&w, "面 RS には、屋根と天井断熱材の重さに加えて"));
    assert!(noted(&w, "面 RF には、仕様と積載が選ばれていない"));
    // 長方形と仮定する集計でも、同じ重さを加える
    let rectangle = |f: &Files| {
        let mut f = f.clone();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace(r#"aggregation = "outline""#, r#"aggregation = "rectangle""#);
        ok(&f)
    };
    let (with, without) = (rectangle(&f), rectangle(&halves(LOADS, LOADS)));
    for id in ["weight-1", "weight-2"] {
        assert!((value(&with, id) - value(&without, id) - 3.2 * 6.6248).abs() < 1e-9);
    }
}

/// 1階の上の屋上やルーフバルコニー。2階の床面積には入れない
#[test]
fn a_loaded_face_without_a_roof_is_a_terrace() {
    let build = |east: &str| {
        let mut f = halves(LOADS, east);
        let t = f.get_mut("roof.toml").unwrap();
        *t = t.replace(r#"["X5", "Y1"], ["X5", "Y5"]"#, r#"["X3", "Y1"], ["X3", "Y5"]"#);
        // 屋上の側に立つ2階の壁を除く
        let outside = ["W22 ", "W24 ", "W27 ", "W28 "];
        let t = f.get_mut("floor-2.toml").unwrap();
        *t = t.lines().filter(|l| !outside.iter().any(|w| l.starts_with(w))).collect::<Vec<_>>().join("\n");
        ok(&f)
    };
    let w = build(HEAVY);
    near(
        &w,
        &[
            ("area-2", 6.6248),
            ("weight-1", 78.0888108),
            ("weight-2", 17.193267),
            ("seismic-1", 796.8246),
            ("seismic-2", 263.326551553),
        ],
    );
    assert!(noted(&w, "面 F3 のうち、真上に小屋梁面のない 6.62 m² は、屋上かバルコニーとみなして"));
    let plain = build("");
    assert!((value(&w, "weight-1") - value(&plain, "weight-1") - 3.2 * 6.6248).abs() < 1e-9);
    assert!(noted(&plain, "面 F3 のうち、真上に小屋梁面のない 6.62 m² は、下屋の小屋梁面とみなして"));
}

/// 真下に1階の床がないバルコニー。重さを選べば、2階の床の層の重さとして加える
#[test]
fn an_overhanging_balcony_can_be_weighed() {
    let build = |loads: &str| {
        let mut f = halves(LOADS, LOADS);
        let t = f.get_mut("floor-2.toml").unwrap();
        let balcony = format!(
            r#"B1 = {{ level = "2F梁", {loads}outline = [["X5", "Y1"], {{ at = ["X5", "Y1"], offset = [910, 0] }}, {{ at = ["X5", "Y5"], offset = [910, 0] }}, ["X5", "Y5"]] }}"#
        );
        *t = t.replace("[floors]\n", &format!("[floors]\n{balcony}\n"));
        f
    };
    let w = ok(&build(HEAVY));
    near(
        &w,
        &[
            ("area-2", 13.2496),
            ("weight-1", 83.1287184),
            ("weight-2", 28.0405944),
            ("seismic-1", 848.252228571),
            ("seismic-2", 389.970948966),
        ],
    );
    let a = analyze(&build(""));
    assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, "floors.B1"));
    assert!(a.stops[0].message.contains("バルコニーなら、2階の床と分けて書き、spec と live_load"));
}

#[test]
fn stops_when_a_choice_is_missing_or_cannot_be_used() {
    let stop = |f: &Files, item: &str, message: &str| {
        let a = analyze(f);
        assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
        assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, item), "{:?}", a.stops);
        assert!(a.stops[0].message.contains(message), "{}", a.stops[0].message);
    };
    stop(&halves(LOADS, ""), "floors.F3", "spec と live_load がありません");
    stop(&halves(r#"spec = "合板24", "#, LOADS), "floors.F2", "決める live_load がありません");
    // 小屋梁面では、片方だけを書くと止める
    let rf = r#"RF = { level = "RFL", "#;
    stop(
        &edited("roof.toml", rf, &format!("{rf}spec = \"合板24\", ")),
        "floors.RF",
        "live_load がありません。屋上",
    );
    // 1階の床では、書いても結果は変わらない
    let f1 = r#"F1 = { level = "1F土台", "#;
    let w = ok(&edited("floor-1.toml", f1, &format!("{f1}{LOADS}")));
    assert_eq!(value(&w, "seismic-1"), value(&ok(&sample()), "seismic-1"));
}

#[test]
fn wrong_choices_are_pointed_out_once() {
    let one = |f: &Files, file: &str, message: &str| {
        let d = analyze(f).diagnostics;
        assert!(d.len() == 1 && d[0].file == file && d[0].message.contains(message), "{d:?}");
    };
    one(
        &edited("floor-2.toml", r#""合板24""#, r#""合板""#),
        "floor-2.toml",
        "floors.F2.spec: \"合板\" が floor_specs に",
    );
    one(&edited("floor-2.toml", r#""居室""#, r#""寝室""#), "floor-2.toml", "live_loads にありません");
    one(&edited("floor-2.toml", r#""居室""#, "0.6"), "floor-2.toml", "文字列");
    // 仕様の側の誤りを、使った床では重ねて知らせない
    one(&edited("project.toml", "weight = 0.61", "weight = 610"), "project.toml", "範囲外");
    one(&edited("project.toml", "{ seismic = 0.60 }", "{ }"), "project.toml", "seismic がありません");
    let imported = "[floor_specs]\nimport = \"none.toml\"";
    let mut f = edited("project.toml", "[floor_specs]", imported);
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("\"合板24\" = {", "\"別\" = {");
    one(&f, "project.toml", "\"none.toml\" がありません");
}

/// 仕様と積載だけを別のファイルに書いた床でも、画面から書き換える場所が分かる
#[test]
fn a_choice_knows_where_it_is_written() {
    let mut f = edited("floor-2.toml", LOADS, "import = \"loads.toml\", ");
    f.insert("loads.toml".into(), "spec = \"合板24\"\nlive_load = \"居室\"\n".into());
    assert!((value(&ok(&f), "floor-2") - 1.21 * 13.2496).abs() < 1e-9);
    let places = &analyze(&f).floor_places["F2"];
    for (place, key) in [(&places.spec, "spec"), (&places.live_load, "live_load")] {
        let place = place.as_ref().unwrap();
        assert_eq!((place.file.as_str(), place.path.join(".").as_str()), ("loads.toml", key));
        let path: Vec<&str> = place.path.iter().map(String::as_str).collect();
        assert!(set_value(&f[&place.file], &path, "\"別\"").unwrap().contains(&format!("{key} = \"別\"")));
    }
    assert!(analyze(&f).floor_places["RF"].spec.is_none());
}

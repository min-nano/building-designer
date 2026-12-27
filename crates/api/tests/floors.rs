//! 床ごとに選ぶ仕様と積載。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze, set_value};
use common::{at_level, edited, enclosed, sample};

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
        let outline = format!(r#"[["{a}", "Y1"], ["{b}", "Y1"], ["{b}", "Y5"], ["{a}", "Y5"]]"#);
        format!(r#"{id} = {{ role = "床", {loads}outline = {} }}"#, at_level(&outline, "2F梁"))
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

/// 重さの違う床を合計したことを、独自の解釈として根拠に書いているか
fn mixed(w: &WallQuantity) -> bool {
    w.steps.iter().any(|s| s.id == "floor-2" && s.source.unverified.contains("独自の解釈"))
}

#[test]
fn each_floor_has_its_own_weight() {
    let w = ok(&halves(LOADS, r#"spec = "モルタル", live_load = "書庫", "#));
    assert!(mixed(&w));
    for (id, expected) in [
        ("weight-1", 91.77427195811592),
        ("weight-2", 33.702075958115906),
        ("seismic-1", 936.4721628379176),
        ("seismic-2", 459.5548529808492),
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
    assert!(!mixed(&one) && !mixed(&two));
    assert_eq!(two.floor_loads.len(), 1);
    assert_eq!(two.floor_loads[0].floors.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["F2", "F3"]);
    for id in ["floor-2", "seismic-1", "seismic-2"] {
        assert!((value(&one, id) - value(&two, id)).abs() < 1e-9);
    }
}

/// 下屋とまたがる面では、床になる部分の面積だけに重さを掛ける
#[test]
fn only_the_floor_part_of_a_face_is_weighed() {
    let mut f = sample();
    let t = f.get_mut("roof.toml").unwrap();
    *t = t.replace(
        r#"["X5", "Y1", "RFL"], ["X5", "Y5", "RFL"]"#,
        r#"["X4", "Y1", "RFL"], ["X4", "Y5", "RFL"]"#,
    );
    let t = f.get_mut("floor-2.toml").unwrap();
    // 下屋の上になる2階の壁を除く
    let outside = ["W22 ", "W24 ", "W27 ", "W28 "];
    *t = t.lines().filter(|l| !outside.iter().any(|w| l.starts_with(w))).collect::<Vec<_>>().join("\n");
    let w = ok(&enclosed(f));
    assert!((value(&w, "floor-2") - (0.61 + 0.60) * 2.73 * 3.64).abs() < 1e-9);
}

#[test]
fn stops_when_a_choice_is_missing_or_cannot_be_used() {
    let stop = |f: &Files, item: &str, message: &str| {
        let a = analyze(f);
        assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
        assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, item), "{:?}", a.stops);
        assert!(a.stops[0].message.contains(message), "{}", a.stops[0].message);
    };
    stop(
        &halves(LOADS, ""),
        "surfaces.F3",
        "spec と live_load がありません。2階の部屋の床になる所が 6.63 m²",
    );
    stop(&halves(r#"spec = "合板24", "#, LOADS), "surfaces.F2", "決める live_load がありません");
    // 屋上のつもりで小屋梁面に書いても、重さを加えずに計算を進めない
    let rf = r#"RF = { role = "床", "#;
    stop(&edited("roof.toml", rf, &format!("{rf}{LOADS}")), "surfaces.RF", "spec と live_load は書けません");
    // 1階の床では、書いても結果は変わらない
    let f1 = r#"F1 = { role = "床", "#;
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
        "surfaces.F2.spec: \"合板\" が floor_specs に",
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

/// 床ごとに実際の重さを書いた入力でも、集計の仕方を切り替えるだけで、表計算ツールの値だけを使った結果になる
#[test]
fn one_input_serves_both_aggregations() {
    let rectangle = |mut f: Files| {
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        f
    };
    let plain = ok(&rectangle(sample()));
    let heavy = r#"spec = "モルタル", live_load = "書庫", "#;
    for f in [halves(LOADS, heavy), halves("", "")] {
        let w = ok(&rectangle(f));
        assert!(w.floor_loads.is_empty() && w.assumptions.iter().any(|a| a.contains("床ごとに選んだ")));
        for id in ["weight-1", "weight-2", "seismic-1", "seismic-2"] {
            assert!((value(&w, id) - value(&plain, id)).abs() < 1e-9, "{id}");
        }
    }
    // 長方形と仮定するときの床と積載は、実荷重の結果に影響しない
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("\nfloor = 0.61", "\nfloor = 1.61").replace("\nlive = 0.60", "\nlive = 1.60");
    assert_eq!(value(&ok(&f), "seismic-1"), value(&ok(&sample()), "seismic-1"));
    let more = value(&ok(&rectangle(f)), "weight-1") - value(&plain, "weight-1");
    assert!((more - 2.0 * 13.2496).abs() < 1e-9, "{more}");
}

#[test]
fn a_table_is_needed_only_for_the_chosen_aggregation() {
    let without = |table: &str, chosen: &str| {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let start = t.find(&format!("[loads.{table}]\n")).unwrap();
        let end = start + t[start..].find("\n\n").unwrap();
        t.replace_range(start..end, "");
        *t = t.replace("aggregation = \"actual\"", &format!("aggregation = \"{chosen}\""));
        analyze(&f)
    };
    for (table, other) in [("actual", "rectangle"), ("rectangle", "actual")] {
        let a = without(table, other);
        assert!(a.diagnostics.is_empty() && a.wall_quantity.is_some(), "{:?}", a.diagnostics);
        let d = without(table, table).diagnostics;
        assert!(d.len() == 1 && d[0].message.contains(&format!("[loads.{table}] に書いて")), "{d:?}");
    }
    // 使わない方の表も、書き間違いは知らせる
    let d = analyze(&edited("project.toml", "\nfloor = 0.61", "\nflooor = 0.61")).diagnostics;
    assert!(d.iter().all(|d| d.message.contains("loads.rectangle.floo")) && d.len() == 2, "{d:?}");
}

/// 積載はどの役割の面にも書ける。集計しない面の積載を、黙って無視しない
#[test]
fn a_live_load_may_be_written_on_any_surface() {
    for (id, role) in [("A1", "外壁"), ("R1", "屋根"), ("P1", "間仕切壁")] {
        let from = format!("{id} = {{ role = \"{role}\", ");
        let mut f = edited("surfaces.toml", &from, &format!("{from}live_load = \"居室\", "));
        let a = analyze(&f);
        assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
        let faces = a.building.unwrap().surfaces;
        assert_eq!(faces.iter().find(|s| s.id == id).unwrap().live_load.as_ref().unwrap().id, "居室");
        assert_eq!((a.stops.len(), a.stops[0].item.clone()), (1, format!("surfaces.{id}")), "{:?}", a.stops);
        assert!(a.stops[0].message.contains(&format!("{role}の面に live_load")), "{}", a.stops[0].message);
        // 長方形と仮定する集計では、床の積載と同じく使わない
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace(r#"aggregation = "actual""#, r#"aggregation = "rectangle""#);
        ok(&f);
        // 名前は、床と同じように確かめる。床の仕様は床だけに書く
        for (row, message) in [
            ("live_load = \"寝室\", ", "live_loads にありません"),
            ("spec = \"合板24\", ", "役割が床の面だけに"),
        ] {
            let d = analyze(&edited("surfaces.toml", &from, &format!("{from}{row}"))).diagnostics;
            assert!(d.len() == 1 && d[0].message.contains(message), "{d:?}");
        }
    }
}

/// どの層の床かはレベルの名前で決まるので、角ごとに違うレベルや高さでは書けない
#[test]
fn the_corners_of_a_floor_have_one_level() {
    let corner = r#"["X1", "Y5", "2F梁"]"#;
    for (to, message) in [
        // 2FL − 28 mm は 2F梁 と同じ高さだが、違うレベル
        (r#"{ at = ["X1", "Y5", "2FL"], offset = [0, 0, -28] }"#, "2F梁(3322 mm) と 2FL(3322 mm)"),
        (r#"{ at = ["X1", "Y5", "2F梁"], offset = [0, 0, 10] }"#, "2F梁(3322 mm) と 2F梁(3332 mm)"),
    ] {
        let mut f = sample();
        let t = f.get_mut("floor-2.toml").unwrap();
        let row = t.lines().find(|l| l.starts_with("F2 = ")).unwrap().to_string();
        *t = t.replace(&row, &row.replace(corner, to));
        let d = analyze(&f).diagnostics;
        assert!(d.len() == 1 && d[0].message.starts_with("surfaces.F2.outline"), "{d:?}");
        assert!(d[0].message.contains(message), "{}", d[0].message);
    }
}

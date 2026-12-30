//! 面ごとに選ぶ固定荷重と積載。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze, set_value};
use common::{at_level, edited, sample};

const LOADS: &str = r#"dead_load = "合板24", live_load = "居室", "#;
const HEAVY: &str = r#"dead_load = "モルタル", live_load = "書庫", "#;

/// 種類の違う床と室を足し、2階の床を X3 通りで東西に分けた見本
fn halves(west: &str, east: &str) -> Files {
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    *t = t
        .replace("[loads.actual.live] ", "\"モルタル\" = 1.10\n[loads.actual.live] ")
        .replace("\"居室\" = {", "\"書庫\" = { seismic = 2.10 }\n\"居室\" = {");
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

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} と {b}");
}

fn value(w: &WallQuantity, id: &str) -> f64 {
    w.steps.iter().find(|s| s.id == id).unwrap().value
}

#[test]
fn each_floor_has_its_own_weight() {
    let w = ok(&halves(LOADS, HEAVY));
    for (id, expected) in [
        ("weight-1", 93.2892778141),
        ("weight-2", 34.2441098141),
        ("seismic-1", 951.9314062664889),
        ("seismic-2", 466.9915765327076),
    ] {
        near(value(&w, id), expected);
    }
    let rows: Vec<_> = w.surface_loads.iter().filter(|l| l.tops[0].0 > 0.0).collect();
    let names = rows.iter().map(|l| (l.dead[0].as_str(), l.live.as_deref().unwrap(), l.weight.0));
    assert!(names.eq([("合板24", "居室", 1.21), ("モルタル", "書庫", 3.20)]), "{rows:?}");
}

#[test]
fn faces_with_the_same_choice_are_put_together() {
    let (one, two) = (ok(&sample()), ok(&halves(LOADS, LOADS)));
    assert_eq!(two.surface_loads.len(), one.surface_loads.len());
    let floor = two.surface_loads.iter().find(|l| l.tops[0].0 > 0.0).unwrap();
    assert_eq!(floor.ids, ["F2", "F3"]);
    for id in ["top-1", "seismic-1", "seismic-2"] {
        near(value(&one, id), value(&two, id));
    }
    // 1階の床の重さは地震力に入れないので、集計の表に出さない
    assert!(one.surface_loads.iter().all(|l| l.ids != ["F1"]));
}

/// 荷重はどの役割の面にも書けて、重さは勾配なりの面積に掛ける
#[test]
fn a_load_may_be_written_on_any_surface() {
    let plain = ok(&sample());
    let added = |id: &str, role: &str, dead: &str, row: &str| {
        let from = format!("{id} = {{ role = \"{role}\", dead_load = \"{dead}\", ");
        let mut f = edited("surfaces.toml", &from, &format!("{id} = {{ role = \"{role}\", {row}, "));
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("\"瓦屋根\" =", "\"太陽光\" = 0.15\n\"なし\" = 0\n\"瓦屋根\" =");
        ok(&f)
    };
    let roof = 4.55 * 2.275 * 1.16f64.sqrt();
    let live = |dead: &str| format!("dead_load = \"{dead}\", live_load = \"居室\"");
    // 1階の上の層と、2階の上の層に入る重さの増え方。壁は上下の層に半分ずつ入る
    for (id, role, dead, first, second) in [
        ("R1", "屋根", "瓦屋根", 0.0, roof),
        ("G1", "外壁", "外壁", 0.0, 3.64 * 0.728 / 2.0),
        ("A1", "外壁", "外壁", 3.64 * 2.8 / 2.0, 0.0),
        ("B1", "外壁", "外壁", 3.64 * 2.7 / 2.0, 3.64 * 2.7 / 2.0),
        ("P2", "間仕切壁", "間仕切壁", 3.64 * 2.7 / 2.0, 3.64 * 2.7 / 2.0),
    ] {
        let w = added(id, role, dead, &live(dead));
        near(value(&w, "weight-2") - value(&plain, "weight-2"), second * 0.60);
        near(value(&w, "weight-1") - value(&plain, "weight-1"), (first + second) * 0.60);
    }
    // 固定荷重は、並べて重ねられる。0 の荷重も選べる
    let w = added("R1", "屋根", "瓦屋根", "dead_load = [\"瓦屋根\", \"太陽光\"]");
    near(value(&w, "weight-1"), 81.7782214304);
    near(value(&w, "weight-2"), 35.9164054304);
    let row = w.surface_loads.iter().find(|l| l.ids == ["R1"]).unwrap();
    assert_eq!((row.dead.join("+"), row.role), ("瓦屋根+太陽光".into(), "屋根"));
    let w = added("R1", "屋根", "瓦屋根", "dead_load = \"なし\"");
    near(value(&plain, "weight-1") - value(&w, "weight-1"), roof * 0.74);
    let w = added("R1", "屋根", "瓦屋根", &live("瓦屋根"));
    near(value(&w, "weight-1"), 86.7951082793);
}

#[test]
fn stops_when_a_choice_is_missing_or_cannot_be_used() {
    let stop = |f: &Files, item: &str, message: &str| {
        let a = analyze(f);
        assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
        assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, item), "{:?}", a.stops);
        assert!(a.stops[0].message.contains(message), "{}", a.stops[0].message);
    };
    stop(&halves(LOADS, r#"live_load = "居室", "#), "surfaces.F3", "固定荷重 dead_load がありません");
    let missing = "2階の床の積載 live_load がありません。2階の部屋の床になる所が 6.63 m²";
    stop(&halves(r#"dead_load = "合板24", "#, LOADS), "surfaces.F2", missing);
    // 小屋裏収納のつもりで小屋梁面に積載を書いても、面積の扱いが決まっていないので進めない
    let rf = r#"RF = { role = "床", dead_load = "天井断熱", "#;
    let stored = format!("{rf}live_load = \"居室\", ");
    stop(&edited("roof.toml", rf, &stored), "surfaces.RF", "live_load は書けません");
    // 固定荷重は、1階の床も、どの役割の面も省けない
    for (file, id, role, dead) in [
        ("floor-1.toml", "F1", "床", "合板24"),
        ("roof.toml", "RF", "床", "天井断熱"),
        ("surfaces.toml", "A1", "外壁", "外壁"),
        ("surfaces.toml", "R1", "屋根", "瓦屋根"),
        ("surfaces.toml", "P1", "間仕切壁", "間仕切壁"),
    ] {
        let row = format!("{id} = {{ role = \"{role}\", ");
        let mut f = edited(file, &format!("{row}dead_load = \"{dead}\", "), &row);
        stop(&f, &format!("surfaces.{id}"), "固定荷重 dead_load がありません");
        // 長方形と仮定する集計では使わないので、なくてよい
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace(r#"aggregation = "actual""#, r#"aggregation = "rectangle""#);
        ok(&f);
    }
    // 1階の床の荷重は、地震力に影響しない
    let f1 = r#"F1 = { role = "床", dead_load = "合板24", "#;
    let w =
        ok(&edited("floor-1.toml", f1, r#"F1 = { role = "床", dead_load = "瓦屋根", live_load = "居室", "#));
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
        "surfaces.F2.dead_load: \"合板\" が loads.actual.dead に",
    );
    one(&edited("floor-2.toml", r#""居室""#, r#""寝室""#), "floor-2.toml", "loads.actual.live にありません");
    one(&edited("floor-2.toml", r#""居室""#, "0.6"), "floor-2.toml", "文字列");
    let dead = r#"dead_load = "合板24""#;
    one(&edited("floor-2.toml", dead, "dead_load = 0.61"), "floor-2.toml", "文字列");
    one(&edited("floor-2.toml", dead, "dead_load = []"), "floor-2.toml", "dead_load");
    let list = r#"dead_load = ["合板24", "合板"]"#;
    one(&edited("floor-2.toml", dead, list), "floor-2.toml", "\"合板\" が loads.actual.dead に");
    // 荷重の側の誤りを、使った面では重ねて知らせない
    one(&edited("project.toml", "\"合板24\" = 0.61", "\"合板24\" = 610"), "project.toml", "範囲外");
    one(
        &edited("project.toml", "{ seismic = 0.60, frame = 1.30 }", "{ }"),
        "project.toml",
        "seismic がありません",
    );
    let mut f =
        edited("project.toml", "[loads.actual.dead] ", "[loads.actual.dead]\nimport = \"none.toml\" ");
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("\"合板24\" =", "\"別\" =");
    one(&f, "project.toml", "\"none.toml\" がありません");
    // 以前の書き方は、使われずに残らない
    one(&edited("floor-2.toml", "dead_load", "spec = \"合板24\", dead_load"), "floor-2.toml", "知らない項目");
    let old = "[floor_specs]\n\"合板24\" = { weight = 0.61 }\n\n[wall_specs]\n";
    one(&edited("project.toml", "[wall_specs]\n", old), "project.toml", "floor_specs");
}

/// 荷重だけを別のファイルに書いた面でも、画面から書き換える場所が分かる
#[test]
fn a_choice_knows_where_it_is_written() {
    let mut f = edited("floor-2.toml", LOADS, "import = \"loads.toml\", ");
    f.insert("loads.toml".into(), "dead_load = [\"合板24\"]\nlive_load = \"居室\"\n".into());
    near(value(&ok(&f), "seismic-1"), value(&ok(&sample()), "seismic-1"));
    let places = &analyze(&f).load_places["F2"];
    for (place, path, row) in [
        (&places.dead[0], "dead_load.0", "dead_load = [\"別\"]"),
        (places.live.as_ref().unwrap(), "live_load", "live_load = \"別\""),
    ] {
        assert_eq!((place.file.as_str(), place.path.join(".").as_str()), ("loads.toml", path));
        let path: Vec<&str> = place.path.iter().map(String::as_str).collect();
        assert!(set_value(&f[&place.file], &path, "\"別\"").unwrap().contains(row));
    }
    let places = analyze(&f).load_places;
    assert!(places["RF"].live.is_none() && places["RF"].dead.len() == 1);
    assert_eq!(places["A1"].dead[0].file, "surfaces.toml");
}

/// 面ごとに実際の重さを選んだ入力でも、集計の仕方を切り替えるだけで、表計算ツールの値だけを使った結果になる
#[test]
fn one_input_serves_both_aggregations() {
    let rectangle = |mut f: Files| {
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        f
    };
    let plain = ok(&rectangle(sample()));
    for f in [halves(LOADS, HEAVY), halves("", "")] {
        let w = ok(&rectangle(f));
        assert!(w.surface_loads.is_empty() && w.assumptions.iter().any(|a| a.contains("面ごとに選んだ")));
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
        let start = t.find(&format!("[loads.{table}")).unwrap();
        let next = if table == "actual" { "# 長方形と仮定するとき" } else { "# 柱の小径" };
        let end = start + t[start..].find(next).unwrap();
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

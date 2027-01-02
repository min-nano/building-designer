//! 3階建ての壁量計算と四分割法。期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Direction, Files, WallQuantity, analyze};
use common::read;

fn three() -> Files {
    read("sample-three-storeys")
}

fn ok(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

fn near(found: f64, expected: f64) {
    assert!((found - expected).abs() < 1e-5, "{found} と {expected}");
}

/// 見本の入力の1か所を書き換える
fn edited(from: &str, to: &str) -> Files {
    let mut f = three();
    let t = f.get_mut("project.toml").unwrap();
    assert_eq!(t.matches(from).count(), 1, "{from}");
    *t = t.replace(from, to);
    f
}

/// 建物全体の値と、2階建ての部分、平屋建ての部分の値
#[test]
fn sample_matches_hand_calculation() {
    let w = ok(&three());
    assert!(w.ok);
    let value = |id: &str| w.steps.iter().chain(&w.balance_steps).find(|s| s.id == id).unwrap().value;
    for (suffix, whole, weight, ai, lw) in [
        ("3", true, 16.179072, 1.666799, 41.537271),
        ("2", true, 50.688456, 1.244539, 64.777999),
        ("1", true, 93.777684, 1.0, 72.222191),
        ("2-2", false, 21.443968, 1.418415, 31.233333),
        ("2-1", false, 64.533196, 1.0, 49.699765),
        ("1-1", false, 26.315744, 1.0, 20.266876),
    ] {
        let id = |kind: &str| format!("{}{kind}-{suffix}", if whole { "" } else { "side-" });
        near(value(&id("weight")), weight);
        near(value(&id("ai")), ai);
        near(value(&id("lw")), lw);
    }
    let required = |storey| w.judgements.iter().find(|j| j.storey == storey).unwrap().seismic.0;
    near(required(1), 956.915143);
    near(required(2), 643.711933);
    near(required(3), 275.176113);
}

/// 高さが 13 m を超えると、壁量充足率比も確かめなければならない(昭56建告1100号 第五)
#[test]
fn taller_than_13_m_stops() {
    let at = |height: &str| analyze(&edited("height = 9.0", &format!("height = {height}")));
    assert!(at("13.0").wall_quantity.is_some());
    let a = at("13.1");
    assert!(a.wall_quantity.is_none());
    assert!(a.stops[0].message.contains("壁量充足率比"), "{:?}", a.stops);
}

/// 東の端は、3階、2階まで、1階だけと、階ごとに上にかかる階が違う
#[test]
fn each_side_uses_the_storeys_above_it() {
    let w = ok(&three());
    for (storey, as_storeys, required, sufficiency) in [
        (1, [None, Some(1)], [239.228786, 67.132], [3.80389, 17.621998]),
        (2, [None, Some(2)], [160.927983, 77.59297], [5.654703, 5.863933]),
        (3, [None, None], [68.794028, 68.794028], [13.227892, 6.613946]),
    ] {
        let of = |d| w.balances.iter().find(|x| x.storey == storey && x.direction == d).unwrap();
        let x = of(Direction::Y);
        assert_eq!(x.sides.each_ref().map(|s| s.as_storeys), as_storeys);
        for i in [0, 1] {
            near(x.sides[i].required.0, required[i]);
            near(x.checks[0].sufficiency[i].unwrap(), sufficiency[i]);
        }
        // Y1側とY5側は、どの階でも西の半分に3階がかかる
        assert_eq!(of(Direction::X).sides.each_ref().map(|s| s.as_storeys), [None, None]);
    }
}

/// 確かめていないことを、結果と一緒に示す
#[test]
fn what_is_not_checked_is_told() {
    let w = ok(&three());
    assert!(w.assumptions[0].contains("構造計算が必要です"));
    assert!(w.assumptions.iter().any(|a| a.starts_with("確かめたのは壁量、壁の配置(四分割法)だけです")));
    assert!(w.assumptions.iter().any(|a| a.contains("3階がかからない側端部分は")));
    // 接合部は計算せず、理由を示す。選べたとも書かない
    assert!(w.joints.unsupported.is_some_and(|t| t.contains("2階建てだけ")) && !w.joints.ok);
    assert!(w.joints.columns.iter().all(Vec::is_empty));
}

/// 3階の床の一部をなくすと、3階の吹抜けになる。3階の壁を床の外に書けば、上に梁がなければ止まり、あれば数える
#[test]
fn the_third_storey_is_checked_like_the_second() {
    let mut f = three();
    let t = f.get_mut("project.toml").unwrap();
    let line = t.lines().find(|l| l.starts_with("F3 = ")).unwrap().to_string();
    *t = t.replace(&line, &line.replace("\"Y5\"", "\"Y4\""));
    let open = r#"[["X1", "Y4", "3F梁"], ["X3", "Y4", "3F梁"], ["X3", "Y5", "3F梁"], ["X1", "Y5", "3F梁"]]"#;
    let w = ok(&common::with_void(f.clone(), "project.toml", open));
    assert!(w.assumptions.iter().any(|a| a.contains("3階に 1.66 m²")));

    let wall = r#"to = ["X2", "Y1"], bottom = "3F梁""#;
    let mut f = edited(wall, r#"to = ["X4", "Y1"], bottom = "3F梁""#);
    let column =
        r#"MX = { role = "柱", from = ["X4", "Y1", "3F梁"], to = ["X4", "Y1", "RFL"], section = "120x120" }"#;
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("[members]\n", &format!("[members]\n{column}\n"));
    let a = analyze(&f);
    let outside = |s: &bd_api::Stop| s.message.starts_with("3階の屋内の範囲に接していない部分があり、上端に");
    assert!(a.stops.iter().any(outside), "{:?} {:?}", a.diagnostics, a.stops);
    let beam = r#"BX = { role = "軒桁", from = ["X3", "Y1", "RFL"], to = ["X4", "Y1", "RFL"], alignment = "top", section = "120x120" }"#;
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("[members]\n", &format!("[members]\n{beam}\n"));
    ok(&f);
}

/// 2階と3階の同じ所に床も吹抜けも書いていなくても、1階の上にあるので、張り出しの書き忘れとはしない
#[test]
fn an_unwritten_place_over_the_first_storey_is_not_an_overhang() {
    let mut f = three();
    let t = f.get_mut("project.toml").unwrap();
    for id in ["F2 = ", "F3 = "] {
        let line = t.lines().find(|l| l.starts_with(id)).unwrap().to_string();
        *t = t.replace(&line, &line.replace("\"Y5\"", "\"Y4\""));
    }
    let a = analyze(&f);
    let blanks = |i: usize| a.building.as_ref().unwrap().enclosure.as_ref().unwrap().storeys[i].blanks.len();
    assert_eq!([blanks(1), blanks(2)], [1, 1]);
    assert!(!a.stops.iter().any(|s| s.message.contains("張り出した")), "{:?}", a.stops);
}

/// 2階に床も吹抜けも書いていない所の上に3階があれば、下の階だけの部分ではないので止める
#[test]
fn an_unwritten_place_under_the_third_storey_stops() {
    let mut f = three();
    let t = f.get_mut("project.toml").unwrap();
    let line = t.lines().find(|l| l.starts_with("F2 = ")).unwrap().to_string();
    *t = t.replace(&line, &line.replace("\"Y5\"", "\"Y4\""));
    let a = analyze(&f);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let told =
        |s: &bd_api::Stop| s.item == "storeys.2F" && s.message.contains("3F の下にある所のうち 1.66 m²");
    assert!(a.stops.iter().any(told), "{:?}", a.stops);
}

/// 3階が下屋の上へ張り出していても、間が屋外なら下屋の天井にはならない。小屋梁面の書き忘れを知らせる
#[test]
fn a_third_storey_over_a_lean_to_does_not_hide_a_missing_ceiling() {
    let mut f = three();
    let t = f.get_mut("project.toml").unwrap();
    let lines = t.lines().filter(|l| !["C1 ", "C2 ", "R2 "].iter().any(|id| l.starts_with(id)));
    let widened = |l: &str| {
        let is_third = ["F3 ", "C3 ", "R3 ", "A31", "A32", "A33", "P3 "].iter().any(|id| l.starts_with(id));
        if is_third { l.replace("\"X3\"", "\"X5\"") } else { l.to_string() }
    };
    let mut text = lines.map(widened).collect::<Vec<_>>().join("\n");
    // 張り出しの裏の軒天
    text += "\nS1 = { role = \"外壁\", dead_load = \"外壁\", thickness = 12, outline = [[\"X4\", \"Y1\", \"3F梁\"], [\"X4\", \"Y5\", \"3F梁\"], [\"X5\", \"Y5\", \"3F梁\"], [\"X5\", \"Y1\", \"3F梁\"]] }\n";
    *t = text;
    let w = ok(&f);
    // 2階がかからなくても、3階がかかる側端部分には3階建ての値を使う
    let x = w.balances.iter().find(|x| x.storey == 1 && x.direction == Direction::Y).unwrap();
    assert_eq!(x.sides.each_ref().map(|s| s.as_storeys), [None, None]);
    let missing = |a: &&String| a.contains("上に小屋梁面が書かれていない");
    let found: Vec<&String> = w.assumptions.iter().filter(missing).collect();
    assert!(found.len() == 1 && found[0].starts_with("1F の屋内のうち 3.31 m²"), "{found:?}");
}

#[test]
fn unsupported_buildings_are_stopped() {
    // 長方形と仮定する集計は、2階建て用の表計算ツールの式なので使わない
    let rectangle = r#"aggregation = "rectangle"
[loads.rectangle]
roof_area_ratio = 1.3
opening_ratio = 0.09
roof = 0.74
solar = 0.0
ceiling_insulation = 0.1
outer_wall = 0.6
wall_insulation = 0.07
window = 0.4
inner_wall = 0.2
floor = 0.61
live = 0.6
"#;
    let a = analyze(&edited("aggregation = \"actual\"", rectangle));
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    assert!(a.wall_quantity.is_none());
    assert_eq!(a.stops.iter().map(|s| s.item.as_str()).collect::<Vec<_>>(), ["loads"]);

    // 4階建て。小屋の上に、もう1つ階を書く
    let mut f = edited("height = 9.0 ", "height = 12.0 ");
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("RFL = {", "4FL = { height = 11600 }\nRFL = {");
    *t = t.replace(
        "\"小屋\" = { beam_level = \"RFL\" }",
        "\"小屋\" = { beam_level = \"RFL\", floor_level = \"RFL\" }\n\"塔屋\" = { beam_level = \"4FL\" }",
    );
    let third = "3F = { lower_layer = \"3F床\", upper_layer = \"小屋\", wind_area = \"auto\" }";
    *t = t.replace(
        third,
        &format!("{third}\n4F = {{ lower_layer = \"小屋\", upper_layer = \"塔屋\", wind_area = \"auto\" }}"),
    );
    let a = analyze(&f);
    assert!(
        a.stops.iter().any(|s| s.message.starts_with("4階建てです")),
        "{:?} {:?}",
        a.diagnostics,
        a.stops
    );
}

/// 側端部分ごとの、使う階数と床面積
fn sides(w: &WallQuantity) -> Vec<(Option<usize>, f64)> {
    w.balances.iter().flat_map(|x| x.sides.iter().map(|s| (s.as_storeys, s.area.0))).collect()
}

/// 1階の床の継ぎ目が、2階の外壁(1/4 の線の上)からわずかにずれていても、2階がかかる範囲は動かない
#[test]
fn a_seam_of_the_lower_floor_does_not_move_the_upper_storey() {
    let row = |id: &str, corners: [&str; 4]| {
        format!("{id} = {{ role = \"床\", dead_load = \"合板24\", outline = [{}] }}", corners.join(", "))
    };
    let at = |x: &str, y: &str| format!("[\"{x}\", \"{y}\", \"1F土台\"]");
    let [a, b, c, d] = [at("X1", "Y1"), at("X5", "Y1"), at("X5", "Y5"), at("X1", "Y5")];
    let whole = row("F1", [&a, &b, &c, &d]);
    let before = sides(&ok(&three()));
    for off in ["5", "-5", "0.001", "-0.001", "0.000001"] {
        let seam = |y: &str| format!("{{ at = {}, offset = [{off}, 0, 0] }}", at("X4", y));
        let (low, high) = (seam("Y1"), seam("Y5"));
        let split = [row("F1", [&a, &low, &high, &d]), row("F1E", [&low, &b, &c, &high])].join("\n");
        let after = sides(&ok(&edited(&whole, &split)));
        for (a, b) in before.iter().zip(&after) {
            assert_eq!(a.0, b.0, "{off}");
            near(b.1, a.1);
        }
    }
}

/// 通り芯を原点から離した小数の座標に置いても、1/4 の線の上で終わる2階と3階は、その側端部分にかからない
#[test]
fn decimal_coordinates_far_from_the_origin_do_not_change_the_storeys() {
    let before: Vec<_> = sides(&ok(&three())).into_iter().map(|s| s.0).collect();
    // 0.001 mm を単位にした、端の通りの座標と間隔
    for (first, pitch) in [(12_345_678, 910_100), (-98_765_432, 909_091), (876_543_211, 910_333)] {
        let mut f = three();
        let t = f.get_mut("project.toml").unwrap();
        for axis in ["X", "Y"] {
            let old = (0..5).map(|i| format!("{axis}{} = {}", i + 1, i * 910)).collect::<Vec<_>>().join(", ");
            assert_eq!(t.matches(&old).count(), 1, "{old}");
            let at = |i: i64| f64::from(i32::try_from(first + i * pitch).unwrap()) / 1000.0;
            let new = (0..5).map(|i| format!("{axis}{} = {}", i + 1, at(i))).collect::<Vec<_>>().join(", ");
            *t = t.replace(&old, &new);
        }
        let after: Vec<_> = sides(&ok(&f)).into_iter().map(|s| s.0).collect();
        assert_eq!(before, after, "{first}");
    }
}

/// 柱の小径は2階建てだけに対応している。3階建てでは計算せず、理由を示す
#[test]
fn column_sizes_are_not_checked() {
    let mut f = three();
    *f.get_mut("project.toml").unwrap() += "\n[column_size]\nmethod = \"formula\"\n";
    let w = ok(&f);
    let columns = w.columns.unwrap();
    assert!(!columns.ok && columns.storeys.iter().all(Vec::is_empty));
    assert!(columns.undecided[0].message.contains("2階建てだけ"));
}

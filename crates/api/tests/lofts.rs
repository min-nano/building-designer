//! 物置などに使う小屋裏(ロフト)の入力と、告示の小屋裏面積。
//! 期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze};
use common::{edited, sample};

const LOADS: &str = r#"dead_load = "合板24", live_load = "居室", "#;
const HIGH: &str = "average_ceiling_height = 600, ";

/// 小屋裏の面の行。範囲は通りの番号、`z` は小屋梁の天端からの高さ mm
fn row(id: &str, items: &str, [x0, y0, x1, y1]: [&str; 4], z: f64) -> String {
    let corner = |(x, y): (&str, &str)| format!(r#"["{x}", "{y}", "RFL"]"#);
    let outline = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(corner).join(", ");
    format!("{id} = {{ role = \"小屋裏\", {items}offset = [0, 0, {z}], outline = [{outline}] }}\n")
}

fn with(mut f: Files, rows: &str) -> Files {
    let text = f.get_mut("roof.toml").unwrap();
    assert_eq!(text.matches("[surfaces]\n").count(), 1);
    *text = text.replace("[surfaces]\n", &format!("[surfaces]\n{rows}"));
    f
}

/// 東の 1.82 m 四方
const EAST: [&str; 4] = ["X3", "Y2", "X5", "Y4"];
/// 床面積のちょうど 1/8
const SMALL: [&str; 4] = ["X2", "Y2", "X3", "Y4"];

fn east() -> String {
    row("LO", &format!("{LOADS}{HIGH}"), EAST, 0.0)
}

fn rectangle(mut f: Files) -> Files {
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace(r#"aggregation = "actual""#, r#"aggregation = "rectangle""#);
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
    w.steps.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id}")).value
}

/// Y方向の壁を確かめる、東の側端部分の必要壁量。1階、2階
fn east_sides(w: &WallQuantity) -> [f64; 2] {
    [1, 2].map(|n| {
        let of = |x: &&bd_wood::Balance| x.storey == n && x.direction == bd_model::Direction::Y;
        w.balances.iter().find(of).unwrap().sides[1].required.0
    })
}

/// 小屋裏面積は、2階だけでなく1階にも加える
#[test]
fn a_loft_is_added_to_its_storey_and_those_below() {
    let w = ok(&with(sample(), &east()));
    for (id, expected) in [
        ("weight-1", 84.1139298141159),
        ("weight-2", 38.25211381411591),
        ("loft-1", 0.9464),
        ("loft-2", 0.9464),
        ("multiplied-2", 13.2496 + 0.9464),
        ("seismic-1", 858.305406266489),
        ("seismic-2", 495.52332785513136),
    ] {
        near(value(&w, id), expected);
    }
    for (found, expected) in east_sides(&w).iter().zip([228.8814416710637, 132.1395540947017]) {
        near(*found, expected);
    }
    near(w.floor_areas[0].area.0, 13.2496 + 0.9464);
    let load = w.surface_loads.iter().find(|l| l.role == "小屋裏").unwrap();
    assert_eq!(load.tops.iter().map(|a| a.0 > 0.0).collect::<Vec<_>>(), [false, true]);

    // 長方形と仮定すると、単位面積あたりの必要壁量は変わらず、掛ける面積だけが増える
    let (plain, w) = (ok(&rectangle(sample())), ok(&rectangle(with(sample(), &east()))));
    for (id, expected) in [("seismic-1", 553.644), ("seismic-2", 298.116)] {
        near(value(&w, id), expected);
        let lw = id.replace("seismic", "lw");
        assert_eq!(value(&w, &lw), value(&plain, &lw));
    }
    for (found, expected) in east_sides(&w).iter().zip([147.6384, 79.4976]) {
        near(*found, expected);
    }
}

/// 吹抜けと小屋裏が両方あれば、掛ける床面積に両方を加える。単位面積あたりの必要壁量は、どちらも除いて求める
#[test]
fn a_loft_and_a_void_are_both_added() {
    let mut f = with(sample(), &row("LO", HIGH, EAST, 0.0));
    let t = f.get_mut("floor-2.toml").unwrap();
    let (x5, x3) =
        (r#"["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"]"#, r#"["X3", "Y1", "2F梁"], ["X3", "Y5", "2F梁"]"#);
    assert_eq!(t.matches(x5).count(), 1);
    let void = format!(
        r#"VF = {{ role = "吹抜け", outline = [["X3", "Y1", "2F梁"], {x5}, ["X3", "Y5", "2F梁"]] }}"#
    );
    *t = t.replace(x5, x3).replace("[surfaces]\n", &format!("[surfaces]\n{void}\n"));
    let w = ok(&rectangle(f));
    for (id, expected) in [("multiplied-2", 13.2496 + 0.9464), ("seismic-1", 397.488), ("seismic-2", 326.508)]
    {
        near(value(&w, id), expected);
    }
    let step = w.steps.iter().find(|s| s.id == "multiplied-2").unwrap();
    assert_eq!(step.formula, "床面積 Afi + 吹抜けの面積 + 小屋裏面積 a");
}

/// 階の床面積の 1/8 までは面積に加えないが、重さは入れる
#[test]
fn a_small_loft_adds_only_its_weight() {
    let small = row("LO", &format!("{LOADS}{HIGH}"), SMALL, 0.0);
    let w = ok(&with(sample(), &small));
    for (id, expected) in
        [("loft-2", 0.0), ("seismic-1", 837.8564062664889), ("seismic-2", 473.0043517488304)]
    {
        near(value(&w, id), expected);
    }
    assert!(!w.lofts[0].is_counted && !w.steps.iter().any(|s| s.id.starts_with("multiplied-")));
    assert!(w.assumptions.iter().any(|t| t.contains("1/8 以下なので")));
    // 長方形と仮定する集計では、荷重を書かなくてよい
    let f = rectangle(with(sample(), &row("LO", HIGH, SMALL, 0.0)));
    assert_eq!(value(&ok(&f), "seismic-1"), value(&ok(&rectangle(sample())), "seismic-1"));
    // 1/8 は、同じ階の小屋裏の合計で確かめ、高さはいちばん高い値をそろって使う
    let two = east() + &row("LP", &format!("{LOADS}average_ceiling_height = 900, "), SMALL, 0.0);
    let w = ok(&rectangle(with(sample(), &two)));
    near(value(&w, "loft-1"), 2.1294);
    near(value(&w, "seismic-2"), 322.959);
    assert_eq!((w.lofts.len(), w.lofts[0].ids.join("+")), (1, "LO+LP".into()));
}

/// 階の途中の高さのロフトは、その階と下の階に加える。1階のロフトは2階に影響しない
#[test]
fn a_loft_in_a_room_belongs_to_that_storey() {
    let storey = |z: f64| {
        let w = ok(&rectangle(with(sample(), &row("LO", HIGH, EAST, z))));
        assert_eq!(w.lofts.len(), 1);
        (w.lofts[0].storey, [1, 2].map(|n| value(&w, &format!("loft-{n}")) > 0.0))
    };
    assert_eq!(storey(-700.0), (2, [true, true]));
    assert_eq!(storey(-2700.0 - 700.0), (1, [true, false]));
    assert_eq!(storey(200.0), (2, [true, true]));
}

#[test]
fn a_loft_in_a_wrong_place_is_stopped() {
    let stop = |f: Files, message: &str| {
        let a = analyze(&f);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        assert!(
            a.stops.iter().any(|s| s.item == "surfaces.LO" && s.message.contains(message)),
            "{:?}",
            a.stops
        );
    };
    let at = |z: f64| with(sample(), &row("LO", &format!("{LOADS}{HIGH}"), EAST, z));
    // 屋根の棟は小屋梁から 728 mm 上がる
    stop(at(600.0), "屋内でない所が");
    stop(at(-2700.0), "階の床と同じ高さの所が 3.32 m²");
    let lacking = |loads: &str| with(sample(), &row("LO", &format!("{loads}{HIGH}"), EAST, 0.0));
    stop(lacking(r#"dead_load = "合板24", "#), "小屋裏の積載 live_load がありません");
    stop(lacking(r#"live_load = "居室", "#), "固定荷重 dead_load がありません");
}

#[test]
fn mistakes_in_a_loft_are_pointed_out() {
    let one = |rows: &str, message: &str| {
        let d = analyze(&with(sample(), rows)).diagnostics;
        assert!(d.len() == 1 && d[0].message.contains(message), "{d:?}");
    };
    one(&row("LO", LOADS, EAST, 0.0), "average_ceiling_height");
    one(&row("LO", &format!("{LOADS}{HIGH}thickness = 12, "), EAST, 0.0), "知らない項目");
    one(&(east() + &row("LP", &format!("{LOADS}{HIGH}"), EAST, 0.0)), "LO と同じ高さで重なっています");
    // ほかの役割には書けない
    let rf = r#"RF = { role = "床", "#;
    let d = analyze(&edited("roof.toml", rf, &format!("{rf}{HIGH}"))).diagnostics;
    assert!(d.len() == 1 && d[0].message.contains("average_ceiling_height"), "{d:?}");
}

/// 階とみなされうる大きさなら、計算は続けて警告する
#[test]
fn a_loft_like_a_storey_is_warned() {
    let warnings = |items: &str, place| {
        let a = analyze(&with(sample(), &row("LO", &format!("{LOADS}{items}"), place, 0.0)));
        assert!(a.wall_quantity.is_some(), "{:?} {:?}", a.diagnostics, a.stops);
        a.warnings.into_iter().filter(|s| s.item == "surfaces.LO").map(|s| s.message).collect::<Vec<_>>()
    };
    assert!(warnings(HIGH, EAST).is_empty());
    assert!(warnings("average_ceiling_height = 1400, ", EAST).is_empty());
    assert!(warnings("average_ceiling_height = 1401, ", EAST)[0].contains("平均が 1401 mm"));
    assert!(warnings(HIGH, ["X1", "Y1", "X3", "Y5"])[0].contains("1/2 以上"));
}

/// 小屋裏は、屋内外の判定、床面積、柱の負担面積、見付面積、作図用データの床に影響しない
#[test]
fn a_loft_does_not_change_the_shape() {
    let [before, after] = [sample(), with(sample(), &east())].map(|f| analyze(&f));
    let of = |a: &bd_api::Analysis| {
        let e = a.building.as_ref().unwrap().enclosure.clone().unwrap();
        e.storeys.iter().map(|s| [s.floor, s.void, s.wall, s.gable, s.roof].map(|v| v.0)).collect::<Vec<_>>()
    };
    for (a, b) in of(&before).iter().flatten().zip(of(&after).iter().flatten()) {
        near(*a, *b);
    }
    let [w, x] = [&before, &after].map(|a| a.wall_quantity.as_ref().unwrap());
    for (a, b) in w.judgements.iter().zip(&x.judgements) {
        near(a.wind.0, b.wind.0);
        near(a.existing.0, b.existing.0);
    }
    assert_eq!(after.panels.iter().filter(|p| p.role == "小屋裏").count(), 1);
    assert_eq!(after.load_places["LO"].dead.len(), 1);
}

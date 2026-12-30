//! 計算の結果。期待値は、Rust とは別に書いた検算(docs/verification.md)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{WallQuantity, analyze};
use common::{at_level, edited, enclosed, sample};

const SQUARE: &str = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]]"#;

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
    near(value(&w, "weight-1"), 80.1059258141159);
    near(value(&w, "weight-2"), 34.2441098141);
    near(value(&w, "ai-1"), 1.0);
    near(value(&w, "ai-2"), 1.2888683024828818);
    near(value(&w, "seismic-1"), 817.4074062664889);
    near(value(&w, "seismic-2"), 450.3688539403772);
    let existing: Vec<f64> = w.judgements.iter().map(|j| j.existing.0).collect();
    // 1階X: 91×2.5×3 + 91×(2.5+2)、1階Y: 182×2.5×2 + 91×2.5 + 91×4
    for (a, b) in existing.iter().zip([1092.0, 1501.5, 910.0, 910.0]) {
        near(*a, b);
    }
    assert!(w.ok);
    // 下屋がなければ 0 で、「-0.00」とは書かない
    assert!(w.steps.iter().all(|s| !s.result.starts_with('-')));
    // 風圧力が地震力を上回る。見付面積は scripts/hand_calc.py による
    for (id, area) in [
        ("wind-area-1x", 17.8267945711),
        ("wind-area-1y", 19.9386487678),
        ("wind-area-2x", 7.0579945711),
        ("wind-area-2y", 9.1698487678),
    ] {
        near(value(&w, id), area);
    }
    near(w.judgements[0].required.0, 17.8267945711 * 50.0);
}

const ACTUAL: &str = "aggregation = \"actual\"";
const RECTANGLE: &str = "aggregation = \"rectangle\"";

/// 期待値は、実物の表計算ツールに見本の値(屋根はツールの割増済みの 1000 N/m²)を入れた結果と床面積の積
#[test]
fn sample_matches_the_published_tool() {
    let mut f = edited("project.toml", ACTUAL, RECTANGLE);
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("roof_area_ratio = 1.3", "roof_area_ratio = 1.0").replace("roof = 0.74", "roof = 1.00");
    let w = ok(&f);
    near(value(&w, "weight-1"), 3.832857142857143 * 13.2496);
    near(value(&w, "seismic-1"), 40.0 * 13.2496);
    near(value(&w, "seismic-2"), 22.0 * 13.2496);
    // 風圧力に対する必要壁量と存在壁量は、重さの集計によらない
    let outline = ok(&sample());
    for (a, b) in w.judgements.iter().zip(&outline.judgements) {
        assert_eq!((a.wind.0, a.existing.0), (b.wind.0, b.existing.0));
    }
    assert!(w.assumptions.iter().any(|a| a.contains("6 m × 16.5 m")));
    assert!(!outline.assumptions.iter().any(|a| a.contains("16.5")));
}

#[test]
fn an_overhang_is_added_to_the_first_storey() {
    let mut f = sample();
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("X5 = 3640", "X5 = 3640, X6 = 4550");
    for (file, level) in [("floor-2.toml", "2F梁"), ("roof.toml", "RFL")] {
        let wide = r#"[["X1", "Y1"], ["X6", "Y1"], ["X6", "Y5"], ["X1", "Y5"]]"#;
        let t = f.get_mut(file).unwrap();
        *t = t.replace(&at_level(SQUARE, level), &at_level(wide, level));
    }
    let mut f = enclosed(f);
    // 張り出しの裏の、下向きの外壁の重さも入る
    let w = ok(&f);
    near(value(&w, "weight-1"), 79.460108);
    near(value(&w, "weight-2"), 28.7277900);
    near(value(&w, "seismic-1"), 810.8174285714285);
    near(value(&w, "seismic-2"), 393.15782586732934);
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace(ACTUAL, RECTANGLE);
    let w = ok(&f);
    near(value(&w, "area-2"), 4.55 * 3.64);
    assert!(w.assumptions.iter().any(|a| a.contains("張り出しとみなして")));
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
        "D = { type = \"timber-brace\", arrangement = \"single\", size = [30, 90] }\nC = {",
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
    let set = |f: &mut bd_api::Files, name: &str, level: &str, outline: &str| {
        let t = f.get_mut(name).unwrap();
        *t = t.replace(&at_level(SQUARE, level), &at_level(outline, level));
    };
    set(&mut f, "floor-1.toml", "1F土台", r#"[["X1", "Y1"], ["X7", "Y1"], ["X7", "Y6"], ["X1", "Y6"]]"#);
    set(&mut f, "roof.toml", "RFL", r#"[["X1", "Y1"], ["X6", "Y1"], ["X6", "Y6"], ["X1", "Y6"]]"#);
    let expect = |f: &bd_api::Files| {
        let w = ok(&enclosed(f.clone()));
        near(value(&w, "area-2"), 48.0);
        near(value(&w, "weight-1"), 209.7);
        near(value(&w, "weight-2"), 65.64600);
        near(value(&w, "seismic-1"), 2139.79591836735);
        near(value(&w, "seismic-2"), 928.7248111662642);
        assert!(!w.ok);
        // 下屋とみなした面と面積を書く
        assert!(w.assumptions.iter().any(|a| a.contains("2階の部屋とつながっていない 32.00 m² は、下屋")));
    };
    // 2階の床と下屋の小屋梁面を1枚で書いても、使われ方で区切り、下屋の部分には積載を加えない
    let mut one = f.clone();
    set(&mut one, "floor-2.toml", "2F梁", r#"[["X1", "Y1"], ["X7", "Y1"], ["X7", "Y6"], ["X1", "Y6"]]"#);
    let w = ok(&enclosed(one));
    near(value(&w, "area-2"), 48.0);
    // 下屋の 32 m² の固定荷重だけが、天井断熱 0.10 でなく合板24 の 0.61 になる
    near(value(&w, "weight-1"), 209.7000599999999 + 32.0 * 0.51);
    let rows: Vec<_> = w.surface_loads.iter().filter(|l| l.ids == ["F2"]).collect();
    let rows: Vec<_> = rows.iter().map(|l| (l.live.as_deref(), l.tops[0].0.round())).collect();
    assert_eq!(rows, [(Some("居室"), 48.0), (None, 32.0)]);
    let floor = r#"[["X1", "Y1"], ["X6", "Y1"], ["X6", "Y6"], ["X1", "Y6"]] }
F3 = { role = "床", dead_load = "天井断熱", outline = [["X6", "Y1"], ["X7", "Y1"], ["X7", "Y6"], ["X6", "Y6"]]"#;
    set(&mut f, "floor-2.toml", "2F梁", floor);
    expect(&f);
}

/// 1階の Y3 通りに間仕切壁を足した見本。柱は X1、X2、X3 の位置にある
fn partition(specs: &str, walls: &str) -> bd_api::Files {
    let mut f = edited("project.toml", "C = {", &format!("{specs}\nC = {{"));
    let t = f.get_mut("floor-1.toml").unwrap();
    let columns = r#"[members]
C12 = { role = "柱", from = ["X2", "Y3", "1F土台"], to = ["X2", "Y3", "2F梁"], section = "120x120" }
C13 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"], section = "120x120" }"#;
    *t = t.replace("[members]", columns).replace("[walls]", &format!("[walls]\n{walls}"));
    f
}

/// 1階の Y3 通りの区間: 両端、記号、倍率の和、使う倍率
fn y3(w: &WallQuantity) -> Vec<(String, String, f64, f64)> {
    let of = w.segments[0].iter().filter(|s| s.line == "Y3");
    of.map(|s| (s.ends.join("-"), s.symbols.join("+"), s.sum, s.multiplier)).collect()
}

const BOTH: &str = r#"
P1 = { spec = "A", from = ["X1", "Y3"], to = ["X3", "Y3"], bottom = "1F土台", top = "2F梁", side = "+Y" }
P2 = { spec = "A", from = ["X1", "Y3"], to = ["X3", "Y3"], bottom = "1F土台", top = "2F梁", side = "-Y" }
"#;

#[test]
fn overlapping_elements_are_added_by_segment() {
    // 両面の面材は2スパン、筋かいは X1〜X2 だけ
    let brace = r#"P3 = { spec = "B", from = ["X2", "Y3"], to = ["X1", "Y3"], bottom = "1F土台", top = "2F梁", foot = "to" }"#;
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
    let cross =
        r#"P3 = { spec = "C", from = ["X1", "Y3"], to = ["X2", "Y3"], bottom = "1F土台", top = "2F梁" }"#;
    let w = ok(&partition("", &format!("{BOTH}{cross}")));
    let expected = [("X1-X2", "A+A+C", 9.0, 7.0), ("X2-X3", "A+A", 5.0, 5.0)];
    assert_eq!(y3(&w), expected.map(|(a, b, c, d)| (a.into(), b.into(), c, d)));
}

const DAMPER: &str = r#"K = { type = "example-damper" }"#;
const DAMPER_WALL: &str =
    r#"P3 = { spec = "K", from = ["X1", "Y3"], to = ["X2", "Y3"], bottom = "1F土台", top = "2F梁" }"#;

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
        assert_eq!(a.stops[0].item, "walls.P3");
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
fn the_type_decides_the_multiplier() {
    let a =
        r#"A = { type = "plywood", mount = "outset", thickness = 9, nail = "N50", spacing = [150, 150] }"#;
    let w = ok(&edited("project.toml", a, &a.replace("N50", "CN50").replace("[150, 150]", "[75, 150]")));
    assert_eq!(w.specs[0].multiplier, 3.7);
    assert_eq!(w.specs[0].spec, "構造用合板 9mm(大壁、CN50@外周75・他150)");
    // 91 × 3.7 × 4 + 91 × 2.0
    near(w.judgements[0].existing.0, 1528.8);
    for s in &w.specs {
        assert!(w.sources.contains(&s.source));
    }
}

/// 梁天端の高さを、2階と屋根で変える。横架材の天端は 522、3310、6052 mm
#[test]
fn beam_tops_can_differ_by_floor() {
    let mut f = edited("frame.toml", r#"base = "2FL", offset = -28"#, r#"base = "2FL", offset = -40"#);
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("height = 6022", "height = 6052");
    let a = analyze(&f);
    let b = a.building.unwrap();
    assert_eq!([0, 1].map(|i| b.storey_height(i).0), [2788.0, 2742.0]);
    let bottom = |item: &str| a.bars.iter().find(|b| b.item == item).unwrap().start[2];
    assert_eq!((bottom("members.C5"), bottom("members.C25")), (522.0, 3310.0));
}

#[test]
fn tall_storey_reduces_braces_only() {
    // 1階の階高 3400 mm、柱間 910 mm → αh = 3.5×910/3400
    let alpha = 3.5 * 910.0 / 3400.0;
    let mut f = partition(DAMPER, DAMPER_WALL);
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("height = 3350", "height = 3950").replace("height = 6022", "height = 6622");
    let w = ok(&f);
    let row = |id: &str| w.walls[0].iter().find(|r| r.id == id).unwrap();
    near(row("W8").multiplier, 4.0 * alpha);
    near(row("W9").multiplier, 2.0 * alpha);
    assert_eq!((row("W3").multiplier, &row("W3").reduction), (2.5, &None));
    assert_eq!((row("P3").multiplier, &row("P3").reduction), (3.5, &None));
    assert!(w.walls[1].iter().all(|r| r.reduction.is_none()));
    // 面材 2.5 と、低減した筋かいを足す
    let s = w.segments[0].iter().find(|s| s.walls == ["W3", "W9"]).unwrap();
    near(s.multiplier, 2.5 + 2.0 * alpha);
    assert!(w.assumptions.iter().any(|a| a.contains("壁の仕様 K には")));
}

#[test]
fn no_walls_in_a_direction_is_ng() {
    let mut f = sample();
    let t = f.get_mut("floor-2.toml").unwrap();
    *t = t
        .lines()
        .filter(|l| {
            !(l.starts_with('W')
                && !l.contains("W21 ")
                && !l.contains("W22 ")
                && !l.contains("W23 ")
                && !l.contains("W24 "))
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
    let overhang = edited(
        "floor-2.toml",
        r#"["X5", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]]"#,
        r#"{ at = ["X5", "Y5", "2F梁"], offset = [0, 910, 0] }, { at = ["X1", "Y5", "2F梁"], offset = [0, 910, 0] }]"#,
    );
    // 部屋の床の外は、バルコニーか、外壁の位置の間違いか分からない
    let a = analyze(&overhang);
    assert!(a.wall_quantity.is_none());
    assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, "surfaces.F2"));
    assert!(
        a.stops[0].message.contains("その範囲を別の面に分けて、role を屋外床にして"),
        "{}",
        a.stops[0].message
    );
    let overhang = overhang.into_iter().map(|(n, t)| (n, t.replace(ACTUAL, RECTANGLE))).collect();
    let a = analyze(&overhang);
    assert!(a.wall_quantity.is_none());
    assert_eq!(a.stops[0].item, "surfaces.F2");
}

/// 2階の床を2つに分けた見本
fn split_floor(parts: &str) -> bd_api::Files {
    edited(
        "floor-2.toml",
        r#"F2 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]] }"#,
        &format!("{parts}\n"),
    )
}

#[test]
fn floors_of_a_storey_are_added() {
    // 分けて書いても、面積、外周、必要壁量は1枚のときと同じ
    let one = ok(&sample());
    let two = split_floor(
        r#"F2 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X3", "Y1", "2F梁"], ["X3", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]] }
F3 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X3", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X3", "Y5", "2F梁"]] }"#,
    );
    let w = ok(&two);
    for id in ["area-2", "walls-2", "seismic-1", "seismic-2"] {
        near(value(&w, id), value(&one, id));
    }
    // 1枚を減らすと、その範囲は吹抜けになる
    let half = split_floor(
        r#"F2 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X3", "Y1", "2F梁"], ["X3", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]] }"#,
    );
    let w = ok(&half);
    near(value(&w, "area-2"), 3.64 * 1.82);
    near(value(&w, "top-2"), value(&one, "top-2"));
}

#[test]
fn stops_where_a_floor_cannot_be_counted() {
    for (parts, item, message) in [
        ("", "storeys.2F", "2F の床がありません。層 2F床 のレベルで"),
        (
            r#"F2 = { role = "床", dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]] }
F3 = { role = "床", offset = [0, 0, 1200], dead_load = "合板24", live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X3", "Y1", "2F梁"], ["X3", "Y3", "2F梁"], ["X1", "Y3", "2F梁"]] }"#,
            "surfaces.F3",
            "段差のある床や下屋",
        ),
    ] {
        let a = analyze(&split_floor(parts));
        assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
        assert_eq!((a.stops.len(), a.stops[0].item.as_str()), (1, item), "{:?}", a.stops);
        assert!(a.stops[0].message.contains(message), "{}", a.stops[0].message);
    }
}

/// 見付面積は、入力した値があればそれを使い、形から求めた値を前提に並べる
#[test]
fn a_given_wind_area_is_used_and_compared() {
    let from = "upper_layer = \"小屋\", wind_area = \"auto\"";
    let f = edited("frame.toml", from, "upper_layer = \"小屋\", wind_area = { x = 7.6, y = 10 }");
    let w = ok(&f);
    let wind = |storey: usize| {
        w.judgements.iter().filter(|j| j.storey == storey).map(|j| j.wind.0).collect::<Vec<_>>()
    };
    assert_eq!(wind(2), [380.0, 500.0]);
    near(wind(1)[0], 17.8267945711 * 50.0);
    assert!(w.steps.iter().all(|s| s.id != "wind-area-2x"));
    let note = w.assumptions.iter().find(|a| a.contains("入力値を使っています")).unwrap();
    assert!(
        note.contains("2F は X方向 7.6、Y方向 10(形から求めると 7.06、9.17)") && !note.contains("1F"),
        "{note}"
    );
    assert!(ok(&sample()).assumptions.iter().all(|a| !a.contains("入力値を使っています")));
}

/// 厚みを 0 とすれば、角を書いた面の投影になる。期待値は scripts/hand_calc.py による
#[test]
fn the_wind_area_grows_with_the_thickness() {
    let mut f = sample();
    let t = f.get_mut("surfaces.toml").unwrap();
    *t = t
        .replace("thickness = 103", "thickness = 0")
        .replace("thickness = 130", "thickness = 0")
        .replace("thickness = 12,", "thickness = 0,");
    let w = ok(&f);
    let areas = w.projections.iter().flat_map(|p| p.areas.iter().map(|a| a.0));
    for (a, b) in areas.zip([16.32904, 6.13704, 18.4821, 8.2901]) {
        near(a, b);
    }
}

/// Y3 の通りの壁と、Y2 から 910.2 + `apart` mm 離して同じ所に置いた壁のある建物。どちらも X方向
fn two_walls(apart: f64) -> bd_api::Analysis {
    let mut f = edited("frame.toml", "Y2 = 910, Y3 = 1820", "Y2 = 910.1, Y3 = 1820.3");
    let t = f.get_mut("floor-1.toml").unwrap();
    let offset = 910.2 + apart;
    let row = |id: &str, x: &str, y: &str, offset: f64| {
        format!(
            "{id} = {{ role = \"柱\", from = [\"{x}\", \"{y}\", \"1F土台\"], to = [\"{x}\", \"{y}\", \"2F梁\"], offset = [0, {offset}, 0], section = \"120x120\" }}\n"
        )
    };
    let columns = [
        row("P1", "X2", "Y3", 0.0),
        row("P2", "X3", "Y3", 0.0),
        row("P3", "X4", "Y2", offset),
        row("P4", "X5", "Y2", offset),
    ];
    *t = t.replace("[members]\n", &format!("[members]\n{}", columns.concat()));
    *t += "Q1 = { spec = \"A\", from = [\"X2\", \"Y3\"], to = [\"X3\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\", side = \"+Y\" }\n";
    *t += &format!(
        "Q2 = {{ spec = \"A\", from = [\"X4\", \"Y2\"], to = [\"X5\", \"Y2\"], offset = [0, {offset}, 0], bottom = \"1F土台\", top = \"2F梁\", side = \"+Y\" }}\n"
    );
    analyze(&f)
}

/// 同じ通りとみなすのは、計算機の端数だけ違う壁に限る。寸法の差は、小さくても設計上の差として扱う
#[test]
fn walls_are_on_one_line_only_within_round_off() {
    // 和が 1820.3 にならない寸法で試す
    assert_ne!(910.1 + 910.2, 1820.3);
    let labels = |apart: f64| -> Vec<String> {
        let a = two_walls(apart);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
        let inner = w.lines[0].iter().filter(|l| (l.position.0 - 1820.3).abs() < 1.0);
        inner.map(|l| l.label.clone()).collect()
    };
    assert_eq!(labels(0.0), ["Y3"]);
    assert_eq!(labels(0.001), ["Y3", "Y3+0.001"]);
    assert_eq!(labels(0.000001), ["Y3", "Y3+0.000001"]);
}

/// 許容は、入力にあるいちばん大きい座標から決める
#[test]
fn tolerance_follows_the_largest_coordinate() {
    let eps = |f: &bd_api::Files| analyze(f).building.unwrap().eps;
    // 見本でいちばん大きいのは、屋根の高さか平面の座標
    let small = eps(&sample());
    assert!(small > 16.0 * f64::EPSILON * 3640.0 && small < 16.0 * f64::EPSILON * 10_000.0, "{small}");
    let far = edited("frame.toml", "X5 = 3640", "X5 = 3640, X9 = 500000");
    near(eps(&far) / (16.0 * f64::EPSILON), 500_000.0);
}

/// 床の縁を外壁からわずかにずらして書いても、外壁の線にある耐力壁は屋内の範囲に接している
#[test]
fn walls_stay_beside_the_indoor_range_when_a_floor_edge_is_off() {
    let corner = |y: &str| format!("[\"X5\", \"{y}\", \"1F土台\"]");
    let moved = |y: &str| format!("{{ at = {}, offset = [-0.005, 0, 0] }}", corner(y));
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    let floor = t.lines().find(|l| l.starts_with("F1 = ")).unwrap().to_string();
    let off = ["Y1", "Y5"].iter().fold(floor.clone(), |l, y| l.replace(&corner(y), &moved(y)));
    assert_ne!(floor, off);
    *t = t.replace(&floor, &off);
    let (before, after) = (ok(&sample()), ok(&f));
    for (a, b) in before.judgements.iter().zip(&after.judgements) {
        assert_eq!(a.existing.0, b.existing.0);
    }
}

//! 建築物の高さ、軒の出、屋根の勾配を、面の形から求める。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, analyze};
use bd_model::Building;
use bd_wood::WallQuantity;
use common::read;

const RECTANGLE: [&str; 2] = ["aggregation = \"actual\"", "aggregation = \"rectangle\""];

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

fn replace(f: &mut Files, file: &str, from: &str, to: &str) {
    let text = f.get_mut(file).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from}");
    *text = text.replace(from, to);
}

/// 高さと屋根の形を面の形から求める見本
fn sample() -> Files {
    let mut f = read("sample-2x2-modules");
    replace(&mut f, "project.toml", RECTANGLE[0], RECTANGLE[1]);
    f
}

fn both(f: &Files) -> (Building, WallQuantity) {
    (bd_model::parse(f, bd_walls::TYPES).unwrap(), ok(f))
}

fn shape(b: &Building) -> [(f64, &str); 3] {
    let s = &b.roof_shape;
    [&s.height, &s.eaves, &s.slope].map(|f| f.as_ref().map(|f| (f.value, f.face.as_str())).unwrap())
}

/// 期待値は scripts/hand_calc.py による
#[test]
fn the_sample_uses_the_shape_of_its_roof() {
    let (b, w) = both(&sample());
    let steep = 1.16_f64.sqrt();
    let [height, eaves, slope] = shape(&b);
    near(height.0, 6.022 + 0.728 + 0.13 * steep);
    near(eaves.0, 455.0);
    near(slope.0, 0.4);
    assert_eq!([height.1, eaves.1, slope.1], ["R1"; 3]);
    near(b.height.0, height.0);
    near(value(&w, "roof-ratio"), 1.3087919602205718);
    near(value(&w, "seismic-1"), 516.7344);
    near(value(&w, "seismic-2"), 278.2416);
    near(value(&w, "period"), 0.03 * (6.0 + (height.0 - 6.022) / 2.0));
    for text in ["建築物の高さ 6.891 [m] は、面 R1", "軒の出 455 [mm] は、面 R1", "屋根の勾配 4/10 は、面 R1"]
    {
        assert!(w.assumptions.iter().any(|a| a.starts_with(text)), "{text}\n{:?}", w.assumptions);
    }
    // 実荷重でも、高さは同じように求める
    let (b, w) = both(&read("sample-2x2-modules"));
    near(value(&w, "period"), 0.03 * b.height.0);
    near(value(&w, "seismic-2"), 447.68643434841636);
    assert!(!w.assumptions.iter().any(|a| a.starts_with("軒の出")));
}

/// 省いても "auto" と同じ。項目ごとに上書きでき、違う値なら形から求めた値も示す
#[test]
fn each_value_can_be_given() {
    let auto = both(&sample());
    let mut f = sample();
    replace(&mut f, "project.toml", "height = \"auto\"", "");
    replace(&mut f, "project.toml", "eaves = \"auto\"", "");
    replace(&mut f, "project.toml", "roof_slope = \"auto\"", "");
    let omitted = both(&f);
    assert_eq!(omitted.1.assumptions, auto.1.assumptions);
    near(value(&omitted.1, "seismic-1"), value(&auto.1, "seismic-1"));
    replace(&mut f, "project.toml", "[loads.rectangle]", "[loads.rectangle]\neaves = 300");
    let (_, w) = both(&f);
    near(value(&w, "roof-ratio"), 6.6 * 17.1 / 99.0 * 1.16_f64.sqrt());
    let said = |w: &WallQuantity, start: &str| w.assumptions.iter().find(|a| a.starts_with(start)).cloned();
    let text = said(&w, "軒の出は入力値の 300 [mm]").unwrap();
    assert!(text.contains("455 [mm](面 R1)") && text.contains("入力値の方が小さい"), "{text}");
    // 大きい値なら、小さいとは書かない。同じ値なら何も書かない
    replace(&mut f, "project.toml", "eaves = 300", "eaves = 455\nroof_slope = \"5/10\"");
    let (_, w) = both(&f);
    assert!(said(&w, "軒の出").is_none());
    assert!(!said(&w, "屋根の勾配は入力値の 5/10").unwrap().contains("小さい"));
}

/// 高さ、軒の出、勾配のどれを大きくしても、ほかの値によらず、どの階の必要壁量も減らない
#[test]
fn larger_values_never_need_less_wall() {
    let quantity = |h: f64, e: f64, s: f64| {
        let mut f = sample();
        replace(&mut f, "project.toml", "height = \"auto\"", &format!("height = {h}"));
        replace(&mut f, "project.toml", "eaves = \"auto\"", &format!("eaves = {e}"));
        replace(&mut f, "project.toml", "roof_slope = \"auto\"", &format!("roof_slope = {s}"));
        let w = ok(&f);
        ["weight-1", "seismic-1", "seismic-2"].map(|id| value(&w, id))
    };
    let (heights, eaves, slopes) = ([6.1, 7.0, 10.0], [0.0, 455.0, 1500.0], [0.0, 0.3, 0.9]);
    let at = |i: [usize; 3]| quantity(heights[i[0]], eaves[i[1]], slopes[i[2]]);
    for n in 0..27 {
        let i = [n / 9, n / 3 % 3, n % 3];
        let here = at(i);
        for k in (0..3).filter(|&k| i[k] < 2) {
            let mut next = i;
            next[k] += 1;
            for (a, b) in here.iter().zip(at(next)) {
                assert!(b >= a - 1e-9, "{i:?} {next:?}: {a} {b}");
            }
        }
    }
}

/// 1枚だけ急で軒の出が大きい屋根なら、その面の値になる
#[test]
fn the_most_unfavourable_roof_is_used() {
    let mut f = sample();
    // ポーチの屋根。1階の南の外壁から 1.5 m 出て、0.9 m 上がる
    let roof = [(0, -1500, 2000), (1820, -1500, 2000), (1820, 0, 2900), (0, 0, 2900)];
    add_porch(&mut f, &roof);
    let (b, w) = both(&f);
    let [height, eaves, slope] = shape(&b);
    assert_eq!([height.1, eaves.1, slope.1], ["R1", "PORCH", "PORCH"]);
    near(eaves.0, 1500.0);
    near(slope.0, 0.6);
    near(value(&w, "roof-ratio"), 9.0 * 19.5 / 99.0 * 1.36_f64.sqrt());
}

/// 屋根と、その裏の軒天を足す。位置は X1、Y1 からのずれと、1階の床からの高さ mm
fn add_porch(f: &mut Files, corners: &[(i32, i32, i32)]) {
    let row = |c: &[(i32, i32, i32)]| {
        let at = |(x, y, z): &(i32, i32, i32)| {
            format!("{{ at = [\"X1\", \"Y1\", \"1FL\"], offset = [{x}, {y}, {z}] }}")
        };
        c.iter().map(at).collect::<Vec<_>>().join(", ")
    };
    let under: Vec<_> = corners.iter().rev().copied().collect();
    let rows = format!(
        "[surfaces]\nPORCH = {{ role = \"屋根\", dead_load = \"瓦屋根\", thickness = 50, outline = [{}] }}\nSOFFIT = {{ role = \"外壁\", dead_load = \"軒天\", thickness = 12, outline = [{}] }}\n",
        row(corners),
        row(&under)
    );
    replace(f, "surfaces.toml", "[surfaces]\n", &rows);
}

/// 1階の柱を、南の外壁から 1 m 外に立てる
fn add_posts(f: &mut Files) {
    let posts = ["X1", "X3"].map(|x| {
        let end = |level: &str| format!("{{ at = [\"{x}\", \"Y1\", \"{level}\"], offset = [0, -1000, 0] }}");
        let (from, to) = (end("1F土台"), end("2F梁"));
        format!("POST{x} = {{ role = \"柱\", from = {from}, to = {to}, section = \"120x120\", material = \"すぎ無等級\" }}\n")
    });
    replace(f, "floor-1.toml", "[members]\n", &format!("[members]\n{}", posts.concat()));
}

/// 屋内にかからない屋根は、軒先の高さで決めた階の外壁か柱の芯から測る。高さは1階の床から
#[test]
fn a_roof_beside_the_rooms_is_measured_from_its_storey() {
    for (low, high, has_posts, expected) in [
        (2200, 2500, false, 1500.0),
        (2200, 2500, true, 500.0),
        // 2階の床より少し高くても、1階のポーチの屋根
        (3000, 3270, true, 500.0),
        // 2階の庇。1階の柱は支えない
        (4800, 5000, true, 1500.0),
    ] {
        let mut f = sample();
        add_porch(&mut f, &[(0, -1500, low), (1820, -1500, low), (1820, 0, high), (0, 0, high)]);
        if has_posts {
            add_posts(&mut f);
        }
        let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
        let eaves = b.roof_shape.eaves.unwrap();
        near(eaves.value, expected);
        assert_eq!(eaves.face, "PORCH", "{low}");
    }
}

/// 斜めの外壁に付く屋根は、斜めの外壁から直角に測る。落とした角だけを覆う屋根は、屋内にかかるとみなさない
#[test]
fn a_roof_beside_a_slanted_wall_is_measured_squarely() {
    // 位置は X4、Y1 からのずれ mm。斜めの外壁は (0, 0) から (1820, 910) まで
    let length = 1820_f64.hypot(910.0);
    for (corners, expected) in [
        (
            vec![(400, -800, 2000), (2220, 110, 2000), (1820, 910, 2500), (0, 0, 2500)],
            800.0 * 1.25_f64.sqrt(),
        ),
        (vec![(0, 0, 2000), (1820, 0, 2000), (1820, 910, 2000)], 1820.0 * 910.0 / length),
    ] {
        let mut f = read("sample-slanted");
        let at = |(x, y, z): &(i32, i32, i32)| {
            format!("{{ at = [\"X4\", \"Y1\", \"1FL\"], offset = [{x}, {y}, {z}] }}")
        };
        let outline = corners.iter().map(at).collect::<Vec<_>>().join(", ");
        let row = format!(
            "[surfaces]\nPORCH = {{ role = \"屋根\", dead_load = \"屋根\", thickness = 50, outline = [{outline}] }}\n"
        );
        replace(&mut f, "project.toml", "[surfaces]\n", &row);
        let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
        let eaves = b.roof_shape.eaves.unwrap();
        near(eaves.value, expected);
        assert_eq!(eaves.face, "PORCH");
    }
}

/// 面の形から決められないときは、仮の値で計算せず、項目を示して止める。建物の形は返す
#[test]
fn values_that_cannot_be_found_stop_the_calculation() {
    let stopped = |f: &Files, item: &str, text: &str| {
        let a = analyze(f);
        assert!(a.diagnostics.is_empty() && a.building.is_some() && a.wall_quantity.is_none());
        let found = a.stops.iter().find(|s| s.item == item && s.message.contains(text));
        assert!(found.is_some_and(|s| s.file == "project.toml" && s.line > 1), "{:?}", a.stops);
    };
    let mut far = sample();
    add_porch(&mut far, &[(0, -3100, 2000), (1820, -3100, 2000), (1820, 0, 2500), (0, 0, 2500)]);
    stopped(&far, "loads.rectangle.eaves", "3100 mm");
    let with = |row: &str| {
        let mut f = sample();
        replace(&mut f, "surfaces.toml", "[surfaces]\n", &format!("[surfaces]\nZ = {{ {row} }}\n"));
        f
    };
    let upright = r#"role = "屋根", dead_load = "瓦屋根", thickness = 10, outline = [["X1", "Y1", "1FL"], ["X2", "Y1", "1FL"], ["X2", "Y1", "2FL"], ["X1", "Y1", "2FL"]]"#;
    stopped(&with(upright), "loads.rectangle.roof_slope", "鉛直");
    let at = |x: &str, z: i32| format!(r#"{{ at = ["{x}", "Y1", "RFL"], offset = [0, 0, {z}] }}"#);
    let corners = [at("X1", 9000), at("X2", 9000), at("X2", 11000), at("X1", 11000)].join(", ");
    let tall = format!(r#"role = "外壁", dead_load = "外壁", thickness = 10, outline = [{corners}]"#);
    stopped(&with(&tall), "height", "17.022 は範囲外");
    // 面を書く前
    let mut none = sample();
    let t = none.get_mut("surfaces.toml").unwrap();
    let is_envelope = |l: &&str| l.contains("role = \"屋根\"") || l.contains("role = \"外壁\"");
    *t = t.lines().filter(|l| !is_envelope(l)).collect::<Vec<_>>().join("\n");
    for item in ["height", "loads.rectangle.eaves", "loads.rectangle.roof_slope"] {
        stopped(&none, item, "面がない");
    }
    // 屋根だけを先に書いたとき
    let mut roofs = sample();
    let t = roofs.get_mut("surfaces.toml").unwrap();
    *t = t.lines().filter(|l| !l.contains("role = \"外壁\"")).collect::<Vec<_>>().join("\n");
    stopped(&roofs, "loads.rectangle.eaves", "外皮が閉じていなくて");
}

/// m と mm の換算の端数で、層と同じ高さの陸屋根を、層より低いとしない
#[test]
fn a_flat_roof_at_the_layer_is_not_too_low() {
    let mut f = read("sample-three-storeys");
    replace(&mut f, "project.toml", "\nheight = 9.0", "\n");
    replace(&mut f, "project.toml", "RFL = { height = 8822 }", "RFL = { height = 8149 }");
    let roof = "R3 = { role = \"屋根\", dead_load = \"瓦屋根\", thickness = ";
    replace(&mut f, "project.toml", &format!("{roof}100"), &format!("{roof}0"));
    let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
    assert!(b.height.0 * 1000.0 < 8149.0 && (b.height.0 - 8.149).abs() < 1e-9);
    ok(&f);
}

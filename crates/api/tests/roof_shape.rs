//! 建築物の高さ、軒の出、屋根の勾配を、面の形から求める。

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

/// 柱が支える屋根では、柱の芯から先だけが軒の出になる
#[test]
fn posts_shorten_the_eaves() {
    let mut f = sample();
    add_porch(&mut f, &[(0, -1500, 2200), (1820, -1500, 2200), (1820, 0, 2500), (0, 0, 2500)]);
    let posts = ["X1", "X3"].map(|x| {
        let end = |level: &str| format!("{{ at = [\"{x}\", \"Y1\", \"{level}\"], offset = [0, -1000, 0] }}");
        format!(
            "POST{x} = {{ role = \"柱\", from = {}, to = {}, section = \"120x120\", material = \"すぎ無等級\" }}\n",
            end("1F土台"),
            end("2F梁")
        )
    });
    replace(&mut f, "floor-1.toml", "[members]\n", &format!("[members]\n{}", posts.concat()));
    let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
    let eaves = b.roof_shape.eaves.unwrap();
    near(eaves.value, 500.0);
    assert_eq!(eaves.face, "PORCH");
}

/// 面の形から決められないときは、仮の値で計算せず、入力を求める
#[test]
fn values_that_cannot_be_found_are_asked_for() {
    let message = |f: &Files| analyze(f).diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>();
    let mut far = sample();
    add_porch(&mut far, &[(0, -3100, 2000), (1820, -3100, 2000), (1820, 0, 2500), (0, 0, 2500)]);
    let m = message(&far);
    assert!(m.len() == 1 && m[0].contains("eaves") && m[0].contains("3100 mm"), "{m:?}");
    // 鉛直な屋根の面
    let mut upright = sample();
    replace(
        &mut upright,
        "surfaces.toml",
        "[surfaces]\n",
        "[surfaces]\nV = { role = \"屋根\", dead_load = \"瓦屋根\", thickness = 10, outline = [[\"X1\", \"Y1\", \"1FL\"], [\"X2\", \"Y1\", \"1FL\"], [\"X2\", \"Y1\", \"2FL\"], [\"X1\", \"Y1\", \"2FL\"]] }\n",
    );
    let m = message(&upright);
    assert!(m.len() == 1 && m[0].contains("roof_slope") && m[0].contains("鉛直"), "{m:?}");
    // 面がない
    let mut none = sample();
    let t = none.get_mut("surfaces.toml").unwrap();
    let rows: Vec<&str> =
        t.lines().filter(|l| !l.contains("role = \"屋根\"") && !l.contains("role = \"外壁\"")).collect();
    *t = rows.join("\n");
    let m = message(&none);
    assert!(m.len() == 3 && m[0].contains("height"), "{m:?}");
    // 求めた高さが、計算できる範囲を超える
    let mut tall = sample();
    replace(
        &mut tall,
        "surfaces.toml",
        "[surfaces]\n",
        "[surfaces]\nT = { role = \"外壁\", dead_load = \"外壁\", thickness = 10, outline = [{ at = [\"X1\", \"Y1\", \"RFL\"], offset = [0, 0, 9000] }, { at = [\"X2\", \"Y1\", \"RFL\"], offset = [0, 0, 9000] }, { at = [\"X2\", \"Y1\", \"RFL\"], offset = [0, 0, 11000] }, { at = [\"X1\", \"Y1\", \"RFL\"], offset = [0, 0, 11000] }] }\n",
    );
    let m = message(&tall);
    assert!(m.len() == 1 && m[0].contains("17.022") && m[0].contains("範囲外"), "{m:?}");
}

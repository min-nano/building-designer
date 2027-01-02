//! 柱の小径。期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, analyze};
use bd_wood::{ColumnCheck, Columns};
use common::{edited, sample};

const BUCKLING: &str = "method = \"buckling\"";
const NEAREST: &str = "load_area = \"nearest\"";
const FORMULA: &str = "method = \"formula\"";

/// どれか1つのファイルに1か所だけある文字を書き換える
fn change(mut f: Files, from: &str, to: &str) -> Files {
    let count: usize = f.values().map(|t| t.matches(from).count()).sum();
    assert_eq!(count, 1, "{from}");
    f.values_mut().for_each(|t| *t = t.replace(from, to));
    f
}

fn columns(f: &Files) -> Columns {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap().columns.unwrap()
}

fn find<'a>(c: &'a Columns, storey: usize, id: &str) -> &'a ColumnCheck {
    c.storeys[storey - 1].iter().find(|x| x.column == id).unwrap()
}

fn load(c: &Columns, storey: usize) -> f64 {
    c.steps.iter().find(|s| s.id == format!("load-{storey}")).unwrap().value
}

/// X方向とY方向の、横架材の間の距離 mm
fn lengths(c: &Columns, storey: usize, id: &str, expected: [f64; 2]) {
    let got = find(c, storey, id).checks.each_ref().map(|k| k.length.0);
    assert!(got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6), "{id}: {got:?} と {expected:?}");
}

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() < tolerance * b.abs(), "{a} と {b}");
}

#[test]
fn sample_matches_hand_calculation() {
    let actual = [6745.912768243261, 2584.539141869634];
    let rectangle = [4494.857142857143, 1563.4285714285718];
    // 1階の管柱はせい 240 の胴差の下まで。角の通し柱は、X方向がせい 240、Y方向がせい 180 の胴差の下まで。
    // 2階はせい 180 の下まで
    let places = [(1, "C5", 0, 2560.0), (1, "C1", 1, 2620.0), (2, "C1", 0, 2520.0)];
    for (method, aggregation, loads, expected) in [
        (FORMULA, "actual", actual, [128.41024893963802, 128.6724569791883, 91.11624233812172]),
        (BUCKLING, "actual", actual, [7.771822428145544, 7.531868924693539, 20.702790767946126]),
        (FORMULA, "rectangle", rectangle, [108.62558035714287, 109.34087241003273, 81.99918367346937]),
        (BUCKLING, "rectangle", rectangle, [11.664004991540317, 11.303881109673705, 34.22425179092273]),
    ] {
        let f = edited("project.toml", BUCKLING, method);
        let c =
            columns(&change(f, "aggregation = \"actual\"  ", &format!("aggregation = \"{aggregation}\"  ")));
        for (i, wd) in loads.into_iter().enumerate() {
            near(load(&c, i + 1), wd, 1e-9);
        }
        lengths(&c, 1, "C1", [2560.0, 2620.0]);
        lengths(&c, 1, "C5", [2560.0; 2]);
        for ((storey, id, d, l), value) in places.into_iter().zip(expected) {
            let x = find(&c, storey, id);
            let k = &x.checks[d];
            near(k.length.0, l, 1e-12);
            // 算定式では必要な小径、理論式では負担できる床面積
            assert_eq!(
                (k.required.is_some(), x.load_area.is_some()),
                (method == FORMULA, method == BUCKLING)
            );
            near(k.required.map(|v| v.0).or(k.allowable.map(|v| v.0)).unwrap(), value, 1e-9);
            near(k.slenderness, 12f64.sqrt() * l / 120.0, 1e-12);
        }
        assert_eq!(c.storeys.each_ref().map(Vec::len), [11, 11]);
        // 小さい建物は床面積あたりの外壁が重く、実荷重と告示の算定式では 120 角で足りない
        assert_eq!(c.ok, (method, aggregation) != (FORMULA, "actual"));
        assert_eq!(c.load_areas.is_some(), method == BUCKLING);
    }
}

/// 床は、いちばん近い柱に割り振る。期待値は、帯に分けて足した検算
#[test]
fn floors_are_shared_by_the_nearest_columns() {
    let c = columns(&sample());
    let area = |c: &Columns, storey, id: &str| find(c, storey, id).load_area.unwrap().0;
    let expected = [
        ("C1", 0.41405),
        ("C2", 0.207025),
        ("C5", 1.707956),
        ("C6", 1.542336333333),
        ("C9", 2.411841583333),
        ("C10", 1.547511875),
    ];
    for (id, value) in expected {
        near(area(&c, 1, id), value, 1e-6);
    }
    for areas in c.load_areas.as_ref().unwrap() {
        near(areas.area.0, 13.2496, 1e-12);
        near(areas.cells.iter().map(|x| x.area.0).sum::<f64>(), 13.2496, 1e-12);
        assert!(areas.cells.iter().all(|x| x.is_outer));
    }
    // 外周の柱だけなので、内部の柱の荷重は求めない
    assert!(!c.steps.iter().any(|s| s.id.starts_with("load-inner")));
    assert!(!c.assumptions.iter().any(|a| a.contains("実際に支える外壁より軽い")));

    // 中央に柱を足す。外壁の重さを除いた荷重で確かめる
    let posts = [("1F土台", "2F梁"), ("2F梁", "RFL")].map(|(from, to)| {
        format!("C9{to} = {{ role = \"柱\", from = [\"X3\", \"Y3\", \"{from}\"], to = [\"X3\", \"Y3\", \"{to}\"], section = \"120x120\", material = \"すぎ無等級\" }}")
    });
    let rows = posts.join("\n").replace("C92F梁", "C91").replace("C9RFL", "C92");
    let c = columns(&change(sample(), "\nC29 = ", &format!("\n{rows}\nC29 = ")));
    assert!(c.undecided.is_empty(), "{:?}", c.undecided);
    for (storey, id, wd) in [(1, "C91", 3593.231449561942), (2, "C92", 1456.5830979135906)] {
        let x = find(&c, storey, id);
        near(x.load_area.unwrap().0, 3.381408, 1e-6);
        assert_eq!(x.is_outer, Some(false));
        let step = c.steps.iter().find(|s| s.id == format!("load-inner-{storey}")).unwrap();
        near(step.value, wd, 1e-9);
        // 外周の柱の荷重でなく、内部の柱の荷重で割る
        let k = &x.checks[0];
        let most = 1.1 / 3.0 * (1.3 - 0.01 * k.slenderness) * 17.7 * 14_400.0 / wd;
        near(k.allowable.unwrap().0, most, 1e-9);
    }
    assert!(c.assumptions.iter().any(|a| a.contains("実際に支える外壁より軽い")));

    // どの柱も同じ面積と仮定すれば、割り振らない
    let c = columns(&edited("project.toml", NEAREST, "load_area = 5.0"));
    assert!(c.ok && c.load_areas.is_none() && c.load_area.unwrap().0 == 5.0);
    let formula = columns(&edited("project.toml", NEAREST, "load_area = \"10/2\""));
    assert_eq!(formula.load_area.unwrap().0, 5.0);
    assert!(area(&c, 1, "C1") == 5.0 && find(&c, 1, "C1").is_outer.is_none());
    assert!(!columns(&edited("project.toml", NEAREST, "load_area = 7.6")).ok);
}

/// 屋内の範囲の外にある柱には、割り振らずに知らせる
#[test]
fn a_column_outside_the_floor_is_told() {
    let f = change(sample(), "X5 = 3640", "X5 = 3640, X6 = 4550");
    let row = "C99 = { role = \"柱\", from = [\"X6\", \"Y2\", \"1F土台\"], to = [\"X6\", \"Y2\", \"2F梁\"], section = \"120x120\", material = \"すぎ無等級\" }\nD99 = { role = \"胴差\", from = [\"X5\", \"Y2\", \"2F梁\"], to = [\"X6\", \"Y2\", \"2F梁\"], alignment = \"top\", section = \"120x180\" }";
    let c = columns(&change(f, "\nC29 = ", &format!("\n{row}\nC29 = ")));
    assert!(!c.ok && c.undecided.len() == 1, "{:?}", c.undecided);
    assert!(c.undecided[0].item == "members.C99" && c.undecided[0].message.contains("屋外床の範囲の外"));
    near(find(&c, 1, "C10").load_area.unwrap().0, 1.547511875, 1e-6);
}

#[test]
fn a_board_on_the_wall_frees_only_its_direction() {
    let c = columns(&edited("project.toml", BUCKLING, FORMULA));
    let braced = |id| find(&c, 1, id).checks.each_ref().map(|k| k.is_enough);
    assert_eq!(braced("C1"), [None; 2]);
    // X方向だけに面材が付く柱は、Y方向で足りない
    assert_eq!(braced("C5"), [None, Some(false)]);
    // 筋かいだけの柱と、筋かいだけの向きは、省かない
    assert_eq!(braced("C11"), [Some(false); 2]);
    assert_eq!(braced("C3"), [None, Some(false)]);
    // 面材の途中にある柱にも付く
    let f =
        edited("floor-1.toml", "from = [\"X1\", \"Y3\", \"1F土台\"]", "from = [\"X1\", \"Y2\", \"1F土台\"]");
    let f = change(f, "to = [\"X1\", \"Y3\", \"2F梁\"]", "to = [\"X1\", \"Y2\", \"2F梁\"]");
    let f = change(
        f,
        "W5 = { spec = \"A\", from = [\"X1\", \"Y1\"], to = [\"X1\", \"Y3\"]",
        "W5 = { spec = \"A\", from = [\"X1\", \"Y1\"], to = [\"X1\", \"Y5\"]",
    );
    let f = edited_out(f, "W6 = ");
    assert!(find(&columns(&f), 1, "C9").checks[1].is_enough.is_none());
}

/// `start` で始まる行を除く
fn edited_out(mut f: Files, start: &str) -> Files {
    for t in f.values_mut() {
        *t = t.lines().filter(|l| !l.starts_with(start)).collect::<Vec<_>>().join("\n");
    }
    f
}

/// `end` で終わる柱1本の断面を替える
fn resized(f: Files, end: &str, shape: &str) -> Files {
    let f = change(f, "[sections]\n", &format!("[sections]\n\"別\" = {shape}\n"));
    change(f, &format!("{end}, section = \"120x120\""), &format!("{end}, section = \"別\""))
}

fn rectangle(x: u32, y: u32) -> String {
    format!(r#"{{ shape = "rectangle", width = {x}, depth = {y} }}"#)
}

/// 円は、断面積と断面二次半径から直接求める。算定式の小径は直径
#[test]
fn a_round_column_is_weaker_than_its_square() {
    let round = |f, diameter: u32| {
        let shape = format!(r#"{{ shape = "circle", diameter = {diameter} }}"#);
        columns(&resized(f, r#"to = ["X1", "Y1", "RFL"]"#, &shape))
    };
    // 面材をやめて、筋かいだけにする
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    for (id, side) in [("W1", "-Y"), ("W5", "-X")] {
        let row = t.lines().find(|l| l.starts_with(&format!("{id} = "))).unwrap().to_string();
        let brace = row.replace("spec = \"A\"", "spec = \"B\", foot = \"to\"");
        *t = t.replace(&row, &brace.replace(&format!(", side = \"{side}\""), ""));
    }
    let given = change(f.clone(), NEAREST, "load_area = 2.4");
    for (diameter, area, ok) in [
        (102, [2.3400001521566525, 2.234051773960409], [false, false]),
        (103, [2.451554969977021, 2.3229584693682517], [true, false]),
        (104, [2.57751404333044, 2.4144927394348397], [true, true]),
    ] {
        let c = columns_of_c1(&round(given.clone(), diameter));
        for ((k, l), (area, ok)) in c.checks.iter().zip([2560.0, 2620.0]).zip(area.into_iter().zip(ok)) {
            near(k.size.0, f64::from(diameter), 1e-12);
            near(k.allowable.unwrap().0, area, 1e-9);
            near(k.slenderness, 4.0 * l / f64::from(diameter), 1e-12);
            assert!(k.is_enough == Some(ok) && k.is_stocky && k.ok == ok, "{diameter}");
        }
    }
    // 直径 69 は 151.9 で、面材があっても細長い
    assert!(!columns_of_c1(&round(sample(), 69)).ok && columns_of_c1(&round(sample(), 70)).ok);

    // 告示の算定式では、直径を必要な小径 128.7 と比べる
    let f = change(f, BUCKLING, FORMULA);
    for (diameter, ok) in [(128, false), (129, true)] {
        let c = columns_of_c1(&round(f.clone(), diameter));
        for (k, required) in c.checks.iter().zip([128.41024893963802, 128.6724569791883]) {
            near(k.required.unwrap().0, required, 1e-9);
        }
        assert!(c.checks.iter().all(|k| k.ok == ok), "{diameter}");
    }
}

fn columns_of_c1(c: &Columns) -> ColumnCheck {
    find(c, 1, "C1").clone()
}

#[test]
fn slenderness_is_checked_even_behind_a_board() {
    // Y方向の寸法 60 は √12×2620/60 = 151.3 で、両方向に面材があっても足りない
    let c = columns(&resized(sample(), r#"to = ["X1", "Y1", "RFL"]"#, &rectangle(120, 60)));
    let x = find(&c, 1, "C1");
    assert!(
        x.checks.iter().all(|k| k.is_enough.is_none()) && x.checks[0].ok && !x.checks[1].ok && !x.ok && !c.ok
    );
    assert_eq!(x.checks.each_ref().map(|k| k.is_stocky), [true, false]);
    // 2階は √12×2520/60 = 145.5
    assert!(find(&c, 2, "C1").ok);
}

/// 長方形は、向きごとに実際の断面二次半径で求める。正方形に置き換えない
#[test]
fn a_flat_column_is_checked_in_each_direction() {
    let c = columns(&resized(sample(), r#"to = ["X2", "Y1", "2F梁"]"#, &rectangle(90, 130)));
    let x = &find(&c, 1, "C5").checks;
    near(x[0].allowable.unwrap().0, 3.5418096829784425, 1e-9);
    near(x[1].allowable.unwrap().0, 6.954481732073596, 1e-9);
}

#[test]
fn nothing_is_said_without_a_method() {
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    let (head, rest) = t.split_once("[column_size]").unwrap();
    *t = format!("{head}{}", &rest[rest.find("# 木材").unwrap()..]);
    let a = analyze(&f);
    let w = a.wall_quantity.unwrap();
    assert!(w.columns.is_none() && a.column_method_place.is_none() && w.ok);
    assert!(w.assumptions[0].contains("柱の小径は、入力に column_size がないので計算していません"));
}

#[test]
fn missing_values_are_named_without_stopping_the_walls() {
    let message = |f: &Files| {
        let c = columns(f);
        assert!(!c.ok && c.undecided.len() == 1, "{:?}", c.undecided);
        (c.undecided[0].item.clone(), c.undecided[0].message.clone(), c.storeys)
    };
    let (item, text, rows) = message(&change(sample(), ", frame = 1.30", ""));
    assert!(item == "column_size" && text.contains("\"居室\" に、架構用の積載 frame"), "{text}");
    assert!(rows.iter().all(Vec::is_empty));

    let rectangle = change(sample(), "aggregation = \"actual\"  ", "aggregation = \"rectangle\"");
    let (_, text, _) = message(&change(rectangle.clone(), "frame_live = 1.30 ", "#"));
    assert!(text.contains("frame_live がありません"), "{text}");

    // 通し柱でも1度だけ。ほかの柱は確かめる
    let bare = change(
        sample(),
        "to = [\"X1\", \"Y1\", \"RFL\"], section = \"120x120\", material = \"すぎ無等級\"",
        "to = [\"X1\", \"Y1\", \"RFL\"], section = \"120x120\"",
    );
    let (item, text, rows) = message(&bare);
    assert!(item == "members.C1" && text.contains("material がありません"), "{text}");
    assert_eq!(rows.each_ref().map(Vec::len), [10, 10]);
    // 算定式なら、木材はいらない
    assert!(columns(&change(bare, BUCKLING, FORMULA)).undecided.is_empty());
}

#[test]
fn columns_without_a_beam_are_not_guessed() {
    // 2階の床の高さで、通し柱 C1 に掛かる胴差を離す
    let f = change(
        sample(),
        "from = [\"X1\", \"Y1\", \"2F梁\"], to = [\"X5\", \"Y1\", \"2F梁\"], alignment",
        "from = [\"X2\", \"Y1\", \"2F梁\"], to = [\"X5\", \"Y1\", \"2F梁\"], alignment",
    );
    // 直交する胴差が残っていれば、どちらの向きもそれで支える
    assert!(columns(&f).undecided.is_empty());
    lengths(&columns(&f), 1, "C1", [2620.0; 2]);
    let f = change(
        f,
        "from = [\"X1\", \"Y1\", \"2F梁\"], to = [\"X1\", \"Y5\", \"2F梁\"], alignment",
        "from = [\"X1\", \"Y3\", \"2F梁\"], to = [\"X1\", \"Y5\", \"2F梁\"], alignment",
    );
    let c = columns(&f);
    let of: Vec<_> = c.undecided.iter().map(|u| (u.item.as_str(), u.message.as_str())).collect();
    assert_eq!(of.len(), 2, "{of:?}");
    assert!(of.iter().all(|(item, m)| *item == "members.C1" && m.contains("層 2F床 の高さで")));
    assert!(of[0].1.starts_with("1階") && of[1].1.starts_with("2階"));

    // 土台のない1階の柱は、柱の下端から測る
    let c = columns(&edited_out(sample(), "D"));
    assert!(c.undecided.is_empty());
    lengths(&c, 1, "C1", [2560.0, 2620.0]);
}

#[test]
fn the_rectangle_is_refused_when_the_upper_storey_is_larger() {
    let f = change(sample(), "aggregation = \"actual\"  ", "aggregation = \"rectangle\"");
    // 1階に、外まで抜ける所を作るかわりに、2階を東へ張り出す
    let mut f = change(f, "X5 = 3640", "X5 = 3640, X6 = 4550");
    for (file, level) in [("floor-2.toml", "2F梁"), ("roof.toml", "RFL")] {
        let t = f.get_mut(file).unwrap();
        let outline = |x| {
            common::at_level(&format!(r#"[["X1", "Y1"], ["{x}", "Y1"], ["{x}", "Y5"], ["X1", "Y5"]]"#), level)
        };
        assert!(t.contains(&outline("X5")));
        *t = t.replace(&outline("X5"), &outline("X6"));
    }
    let mut f = common::enclosed(f);
    let c = columns(&f);
    let is_larger = "2階の床面積が1階より大きい";
    assert!(c.undecided[0].message.contains(is_larger), "{:?}", c.undecided);
    // 張り出しの反対の側に、それより広いポーチがあっても同じ
    let at = |x: i32, y: &str, z| format!("{{ at = [\"X1\", \"{y}\", \"{z}\"], offset = [{x}, 0, 0] }}");
    let post = |id: &str, y: &str| {
        let [from, to] = ["1F土台", "2F梁"].map(|z| at(-1000, y, z));
        format!(
            "{id} = {{ role = \"柱\", from = {from}, to = {to}, section = \"120x120\", material = \"すぎ無等級\" }}"
        )
    };
    let corners =
        [(-1000, "Y1"), (0, "Y1"), (0, "Y5"), (-1000, "Y5")].map(|(x, y)| at(x, y, "1F土台")).join(", ");
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("[members]\n", &format!("[members]\n{}\n{}\n", post("Q1", "Y1"), post("Q2", "Y5")));
    *t = t.replacen(
        "\nF1 = ",
        &format!("\nPF = {{ role = \"屋外床\", thickness = 0, dead_load = \"合板24\", outline = [{corners}] }}\nF1 = "),
        1,
    );
    let c = columns(&f);
    assert!(c.undecided[0].message.contains(is_larger), "{:?}", c.undecided);
}

#[test]
fn a_void_is_told_with_the_rectangle() {
    let f = change(sample(), "aggregation = \"actual\"  ", "aggregation = \"rectangle\"");
    let level = |o: &str| common::at_level(o, "2F梁");
    let whole = level(r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]]"#);
    let part = level(r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y3"], ["X1", "Y3"]]"#);
    let mut f = f;
    let t = f.get_mut("floor-2.toml").unwrap();
    assert!(t.contains(&whole));
    *t = t.replace(&whole, &part);
    let open = level(r#"[["X1", "Y3"], ["X5", "Y3"], ["X5", "Y5"], ["X1", "Y5"]]"#);
    let f = common::with_void(f, "floor-2.toml", &open);
    assert!(columns(&f).assumptions.iter().any(|a| a.contains("吹抜けがあります")));
}

#[test]
fn wrong_inputs_are_named() {
    for (from, to, message) in [
        (BUCKLING, "method = \"tool\"", "\"formula\"(告示の算定式)か"),
        (NEAREST, "", "load_area がありません"),
        (NEAREST, "load_area = \"tool\"", "\"nearest\"(いちばん近い柱に割り振る)か"),
        (NEAREST, "load_area = 0", "範囲外です"),
        ("compressive_strength = 17.7", "compressive_strength = 17700", "範囲外です"),
        ("\"すぎ無等級\" = {", "\"ひのき\" = {", "\"すぎ無等級\" が materials にありません"),
        ("frame = 1.30", "frame = 1300", "範囲外です"),
        (NEAREST, "load_area = 5.0\nspecies = \"すぎ\"", "species"),
    ] {
        let a = analyze(&edited("project.toml", from, to));
        assert!(a.diagnostics.iter().any(|d| d.message.contains(message)), "{to}: {:?}", a.diagnostics);
    }
    // 使わない負担面積は、算定式なら省ける
    let f = edited("project.toml", NEAREST, "");
    assert!(analyze(&change(f, BUCKLING, FORMULA)).diagnostics.is_empty());
}

#[test]
fn a_lean_to_lowers_the_mean_load() {
    let has = |c: &Columns| c.assumptions.iter().any(|a| a.contains("6.62 m² は、上に2階がありません"));
    assert!(!has(&columns(&sample())));
    // 2階の床と小屋を西の半分だけにし、東の半分は下屋にする
    let mut f = sample();
    let square = |east| format!(r#"[["X1", "Y1"], ["{east}", "Y1"], ["{east}", "Y5"], ["X1", "Y5"]]"#);
    let east = common::at_level(r#"[["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]]"#, "2F梁");
    for (file, level) in [("floor-2.toml", "2F梁"), ("roof.toml", "RFL")] {
        let t = f.get_mut(file).unwrap();
        *t = t.replace(&common::at_level(&square("X5"), level), &common::at_level(&square("X3"), level));
        *t = t
            .lines()
            .filter(|l| !["W22", "W24", "W27", "W28"].iter().any(|w| l.starts_with(w)))
            .collect::<Vec<_>>()
            .join("\n");
        if level == "2F梁" {
            *t = t.replace(
                "[surfaces]",
                &format!("[surfaces]\nLF = {{ role = \"床\", dead_load = \"天井断熱\", outline = {east} }}"),
            );
        }
    }
    let c = columns(&common::enclosed(f));
    assert!(has(&c), "{:?}", c.assumptions);
}

/// レベルからずらして書いた横架材も、基準のレベルの層の横架材として測る
#[test]
fn beams_moved_off_the_level_are_measured() {
    let lower = |f, from: &str, to: &str| {
        let ends = format!("from = {from}, to = {to}, alignment");
        change(f, &ends, &ends.replace("alignment", "offset = [0, 0, -300], alignment"))
    };
    let one = lower(sample(), r#"["X1", "Y1", "2F梁"]"#, r#"["X5", "Y1", "2F梁"]"#);
    let both = lower(one.clone(), r#"["X1", "Y1", "2F梁"]"#, r#"["X1", "Y5", "2F梁"]"#);
    for (f, [first, second]) in
        [(one, [[2260.0, 2620.0], [2820.0, 2520.0]]), (both, [[2260.0, 2320.0], [2820.0; 2]])]
    {
        let c = columns(&f);
        assert!(!c.undecided.iter().any(|u| u.item == "members.C1"), "{:?}", c.undecided);
        lengths(&c, 1, "C1", first);
        lengths(&c, 2, "C1", second);
    }
}

/// 土台のレベルから持ち上げた横架材(窓台など)を、柱の足元とみなして短く測らない
#[test]
fn a_rail_above_the_foot_does_not_shorten_the_column() {
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    let raised = |l: &str| match l.starts_with("D1 = ") || l.starts_with("D4 = ") {
        true => l.replace("alignment", "offset = [0, 0, 900], alignment"),
        false => l.into(),
    };
    *t = t.lines().map(raised).collect::<Vec<_>>().join("\n");
    assert_eq!(t.matches("[0, 0, 900]").count(), 2);
    let c = columns(&f);
    assert!(c.undecided.is_empty(), "{:?}", c.undecided);
    for (id, length) in [("C1", [2560.0, 2620.0]), ("C5", [2560.0; 2])] {
        lengths(&c, 1, id, length);
    }
}

/// 勝ち負けの決まらない柱は、長さを推し量らない。壁量計算は続ける
#[test]
fn an_open_joint_leaves_the_length_unknown() {
    // 床大梁 G5 の真ん中の柱を、梁の天端より上へ延ばすと、どちらも相手を越える
    let row = r#"C99 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = { at = ["X3", "Y3", "2F梁"], offset = [0, 0, 100] }, section = "120x120", material = "すぎ無等級" }"#;
    let c = columns(&change(sample(), "\nC29 = ", &format!("\n{row}\nC29 = ")));
    // 上へ延びた分だけ2階にもかかるので、階ごとに知らせる
    assert!(!c.ok && c.undecided.len() == 2, "{:?}", c.undecided);
    let is_named = |m: &str| m.contains("横架材 G5 との勝ち負けが決まらない");
    assert!(c.undecided.iter().all(|u| u.item == "members.C99" && is_named(&u.message)));
    assert_eq!(c.storeys.each_ref().map(Vec::len), [11, 11]);
}

/// 柱頭で梁に勝つ管柱は、通し柱と同じに、向きごとの梁で測る
#[test]
fn a_column_that_wins_its_head_is_measured_in_each_direction() {
    // 胴差 G1 を X2 で切り、どちらも柱 C5 の芯まで書く
    let g1 = r#"G1 = { role = "胴差", from = ["X1", "Y1", "2F梁"], to = ["X5", "Y1", "2F梁"], alignment = "top", section = "120x240" }"#;
    let parts = [("G1", "X1", "X2"), ("G9", "X2", "X5")].map(|(id, a, b)| {
        let row = g1.replace("G1", id).replace("X1", "XA").replace("X5", "XB");
        row.replace("XA", a).replace("XB", b)
    });
    // 直交する、せい 180 の梁も芯まで書く
    let across = r#"G8 = { role = "床小梁", from = ["X2", "Y1", "2F梁"], to = ["X2", "Y5", "2F梁"], alignment = "top", section = "120x180" }"#;
    let c = columns(&change(sample(), g1, &format!("{}\n{across}", parts.join("\n"))));
    lengths(&c, 1, "C5", [2560.0, 2620.0]);
}

#[test]
fn unchecked_columns_are_never_called_enough() {
    let row = "C99 = { role = \"柱\", from = [\"X2\", \"Y2\", \"2F梁\"], to = [\"X3\", \"Y2\", \"RFL\"], alignment = \"center\", section = \"120x120\" }";
    let c = columns(&change(sample(), "\nC29 = ", &format!("\n{row}\nC29 = ")));
    assert!(!c.ok && c.undecided.len() == 1, "{:?}", c.undecided);
    assert!(c.undecided[0].item == "members.C99" && c.undecided[0].message.contains("傾いた柱"));

    // 小屋の上に立ち、どの階にもかからない柱
    let row = "C99 = { role = \"柱\", from = [\"X3\", \"Y3\", \"RFL\"], to = { at = [\"X3\", \"Y3\", \"RFL\"], offset = [0, 0, 600] }, section = \"120x120\" }";
    let c = columns(&change(sample(), "\nC29 = ", &format!("\n{row}\nC29 = ")));
    assert!(!c.ok && c.undecided.len() == 1, "{:?}", c.undecided);
    assert!(c.undecided[0].item == "members.C99" && c.undecided[0].message.contains("かからない柱"));

    // 柱も壁もない建物
    let mut f = sample();
    for t in f.values_mut() {
        let is_kept = |l: &&str| {
            let id = l.split(" = ").next().unwrap();
            !(id.len() > 1 && id.starts_with(['C', 'W']) && id[1..].bytes().all(|b| b.is_ascii_digit()))
        };
        *t = t.lines().filter(is_kept).collect::<Vec<_>>().join("\n");
    }
    let c = columns(&f);
    let messages: Vec<_> = c.undecided.iter().map(|u| u.message.as_str()).collect();
    assert!(!c.ok);
    assert_eq!(messages, ["1階に、鉛直な柱がありません", "2階に、鉛直な柱がありません"]);
}

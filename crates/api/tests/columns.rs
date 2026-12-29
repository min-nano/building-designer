//! 柱の小径。期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, analyze};
use bd_wood::{ColumnCheck, Columns};
use common::{edited, sample};

const BUCKLING: &str = "method = \"buckling\"";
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

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() < tolerance * b.abs(), "{a} と {b}");
}

#[test]
fn sample_matches_hand_calculation() {
    let actual = [6745.912768243261, 2584.539141869634];
    let rectangle = [4494.857142857143, 1563.4285714285718];
    // 1階の柱はせい 240 の胴差の下まで、角の通し柱はせい 180 の胴差の下まで。2階はせい 180 の下まで
    let places = [(1, "C5", 2560.0), (1, "C1", 2620.0), (2, "C1", 2520.0)];
    // 理論式の係数はツールに合わせて丸めてあるので、低減の表から求めた検算とは 0.01% まで違う
    for (method, aggregation, loads, required, tolerance) in [
        (FORMULA, "actual", actual, [128.41024893963802, 128.6724569791883, 91.11624233812172], 1e-9),
        (BUCKLING, "actual", actual, [105.9494011417771, 107.13177081722921, 84.33199484750635], 1e-4),
        (FORMULA, "rectangle", rectangle, [108.62558035714287, 109.34087241003273, 81.99918367346937], 1e-9),
        (BUCKLING, "rectangle", rectangle, [95.97194288646573, 97.21566671434618, 74.37313804909854], 1e-4),
    ] {
        let f = edited("project.toml", BUCKLING, method);
        let c =
            columns(&change(f, "aggregation = \"actual\"  ", &format!("aggregation = \"{aggregation}\"  ")));
        for (i, wd) in loads.into_iter().enumerate() {
            near(load(&c, i + 1), wd, 1e-9);
        }
        for ((storey, id, l), size) in places.into_iter().zip(required) {
            let x = find(&c, storey, id);
            near(x.length.0, l, 1e-12);
            near(x.required.0, size, tolerance);
            near(x.checks[0].slenderness, 12f64.sqrt() * l / 120.0, 1e-12);
        }
        assert_eq!(c.storeys.each_ref().map(Vec::len), [11, 11]);
        // 小さい建物は床面積あたりの外壁が重く、実荷重と告示の算定式では 120 角で足りない
        assert_eq!(c.ok, (method, aggregation) != (FORMULA, "actual"));
        assert_eq!(c.load_area.is_some(), method == BUCKLING);
    }
}

#[test]
fn a_board_on_the_wall_frees_only_its_direction() {
    let c = columns(&edited("project.toml", BUCKLING, FORMULA));
    let braced = |id| find(&c, 1, id).checks.each_ref().map(|k| (k.is_braced, k.ok));
    assert_eq!(braced("C1"), [(true, true); 2]);
    // X方向だけに面材が付く柱は、Y方向で足りない
    assert_eq!(braced("C5"), [(true, true), (false, false)]);
    // 筋かいだけの柱と、筋かいだけの向きは、省かない
    assert_eq!(braced("C11"), [(false, false); 2]);
    assert_eq!(braced("C3"), [(true, true), (false, false)]);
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
    assert!(find(&columns(&f), 1, "C9").checks[1].is_braced);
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

/// 円は、囲む正方形でなく、同じ断面二次半径の正方形とみなす
#[test]
fn a_round_column_is_weaker_than_its_square() {
    let round = |f, diameter: u32| {
        let shape = format!(r#"{{ shape = "circle", diameter = {diameter} }}"#);
        columns(&resized(f, r#"to = ["X1", "Y1", "RFL"]"#, &shape))
    };
    // 120 角なら足りるが、直径 120 は 103.9 角とみなすので、どちらの向きも 107.1 に足りない
    // 面材をやめて、筋かいだけにする
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    for (id, side) in [("W1", "-Y"), ("W5", "-X")] {
        let row = t.lines().find(|l| l.starts_with(&format!("{id} = "))).unwrap().to_string();
        let brace = row.replace("spec = \"A\"", "spec = \"B\", foot = \"to\"");
        *t = t.replace(&row, &brace.replace(&format!(", side = \"{side}\""), ""));
    }
    for (diameter, ok) in [(120, false), (123, false), (124, true)] {
        let c = columns_of_c1(&round(f.clone(), diameter));
        for k in c.checks {
            near(k.size.0, f64::from(diameter), 1e-12);
            near(k.effective_size.0, 0.75f64.sqrt() * f64::from(diameter), 1e-12);
            near(k.slenderness, 4.0 * 2620.0 / f64::from(diameter), 1e-12);
            assert!(!k.is_braced && k.ok == ok, "{diameter}");
        }
    }
    assert!(round(sample(), 120).assumptions.iter().any(|a| a.contains("0.866 倍")));
    // 直径 69 は 151.9 で、面材があっても細長い
    assert!(!columns_of_c1(&round(sample(), 69)).ok && columns_of_c1(&round(sample(), 70)).ok);

    // 告示の算定式では、小径をどの寸法とするか決められないので止める。通し柱でも1度だけ知らせる
    let c = round(change(sample(), BUCKLING, FORMULA), 120);
    assert!(c.undecided.len() == 1 && !c.ok, "{:?}", c.undecided);
    assert!(c.undecided[0].item == "members.C1" && c.undecided[0].message.contains("断面が円"));
}

fn columns_of_c1(c: &Columns) -> ColumnCheck {
    find(c, 1, "C1").clone()
}

#[test]
fn slenderness_is_checked_even_behind_a_board() {
    // 60 角は √12×2620/60 = 151.3 で、両方向に面材があっても足りない
    let c = columns(&resized(sample(), r#"to = ["X1", "Y1", "RFL"]"#, &rectangle(60, 120)));
    let x = find(&c, 1, "C1");
    assert!(x.checks[0].is_braced && !x.checks[0].ok && x.checks[1].ok && !x.ok && !c.ok);
    // 2階は √12×2520/60 = 145.5
    assert!(find(&c, 2, "C1").ok);
}

#[test]
fn a_flat_column_does_not_gain_from_its_long_side() {
    // Y方向にだけ検討がいる柱。90×130 の断面積は 108.2 角と同じ
    let flat = |x, y| columns(&resized(sample(), r#"to = ["X2", "Y1", "2F梁"]"#, &rectangle(x, y)));
    let c = flat(90, 130);
    let y = &find(&c, 1, "C5").checks[1];
    near(y.effective_size.0, (90.0f64 * 130.0).sqrt(), 1e-12);
    assert!(y.ok && c.assumptions.iter().any(|a| a.contains("断面積も断面二次半径も")));
    // 60×150 は 94.9 角と同じで、150 でも足りない
    assert!(!find(&flat(60, 150), 1, "C5").checks[1].ok);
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
    // 直交する胴差が残っていれば、それで支える
    assert!(columns(&f).undecided.is_empty());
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
    near(find(&c, 1, "C1").length.0, 2620.0, 1e-12);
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
    let c = columns(&common::enclosed(f));
    assert!(c.undecided[0].message.contains("2階の床面積が1階より大きい"), "{:?}", c.undecided);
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
    assert!(columns(&f).assumptions.iter().any(|a| a.contains("吹抜けがあります")));
}

#[test]
fn wrong_inputs_are_named() {
    for (from, to, message) in [
        (BUCKLING, "method = \"tool\"", "\"formula\"(告示の算定式)か"),
        ("load_area = 5.0", "", "load_area がありません"),
        ("load_area = 5.0", "load_area = 0", "範囲外です"),
        ("compressive_strength = 17.7", "compressive_strength = 17700", "範囲外です"),
        ("\"すぎ無等級\" = {", "\"ひのき\" = {", "\"すぎ無等級\" が materials にありません"),
        ("frame = 1.30", "frame = 1300", "範囲外です"),
        ("load_area = 5.0", "load_area = 5.0\nspecies = \"すぎ\"", "species"),
    ] {
        let a = analyze(&edited("project.toml", from, to));
        assert!(a.diagnostics.iter().any(|d| d.message.contains(message)), "{to}: {:?}", a.diagnostics);
    }
    // 使わない負担面積は、算定式なら省ける
    let f = edited("project.toml", "load_area = 5.0", "");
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
    for (f, first) in [(one, 2620.0), (both, 2320.0)] {
        let c = columns(&f);
        assert!(!c.undecided.iter().any(|u| u.item == "members.C1"), "{:?}", c.undecided);
        near(find(&c, 1, "C1").length.0, first, 1e-12);
        near(find(&c, 2, "C1").length.0, 2820.0, 1e-12);
    }
}

#[test]
fn unchecked_columns_are_never_called_enough() {
    let row = "C99 = { role = \"柱\", from = [\"X2\", \"Y2\", \"2F梁\"], to = [\"X3\", \"Y2\", \"RFL\"], alignment = \"center\", section = \"120x120\" }";
    let c = columns(&change(sample(), "\nC29 = ", &format!("\n{row}\nC29 = ")));
    assert!(!c.ok && c.undecided.len() == 1, "{:?}", c.undecided);
    assert!(c.undecided[0].item == "members.C99" && c.undecided[0].message.contains("傾いた柱"));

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

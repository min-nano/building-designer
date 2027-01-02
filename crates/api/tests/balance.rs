//! 壁の配置(四分割法)。期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Direction, Files, WallQuantity, analyze};
use bd_wood::{Balance, BalanceCheck};
use common::{at_level, edited, enclosed, sample};

fn ok(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

fn near(found: f64, expected: f64) {
    assert!((found - expected).abs() < 1e-5, "{found} と {expected}");
}

fn balance(w: &WallQuantity, storey: usize, direction: Direction) -> &Balance {
    w.balances.iter().find(|x| x.storey == storey && x.direction == direction).unwrap()
}

fn is(c: &BalanceCheck, sufficiency: [f64; 2], ratio: f64) {
    for (found, expected) in c.sufficiency.iter().zip(sufficiency) {
        near(found.unwrap(), expected);
    }
    near(c.ratio.unwrap(), ratio);
}

#[test]
fn sample_matches_hand_calculation() {
    let w = ok(&sample());
    assert!(w.ok && w.balances.len() == 4 && w.balance_steps.is_empty());
    for (storey, direction, required, sufficiency, ratio) in [
        (1, Direction::X, 204.351852, [2.226552, 3.117173], 0.714286),
        (1, Direction::Y, 204.351852, [4.453104, 2.894517], 0.65),
        (2, Direction::X, 112.592213, [4.041132, 4.041132], 1.0),
        (2, Direction::Y, 112.592213, [4.041132, 4.041132], 1.0),
    ] {
        let x = balance(&w, storey, direction);
        for side in &x.sides {
            near(side.area.0, 0.91 * 3.64);
            near(side.required.0, required);
            assert_eq!(side.as_storeys, None);
        }
        assert_eq!(x.checks.len(), 1);
        is(&x.checks[0], sufficiency, ratio);
    }
    let names = |d| balance(&w, 1, d).sides.each_ref().map(|s| (s.name.clone(), s.lines[0].label.clone()));
    assert_eq!(names(Direction::X), [("Y1側".into(), "Y1".into()), ("Y5側".into(), "Y5".into())]);
    assert_eq!(names(Direction::Y), [("X1側".into(), "X1".into()), ("X5側".into(), "X5".into())]);
}

/// 壁量は足りていても、片側に寄っていれば NG にする
#[test]
fn walls_on_one_side_are_ng() {
    let mut f = sample();
    let t = f.get_mut("floor-2.toml").unwrap();
    *t =
        t.lines().filter(|l| !l.starts_with("W21 ") && !l.starts_with("W22 ")).collect::<Vec<_>>().join("\n");
    let w = ok(&f);
    assert!(w.judgements.iter().all(|j| j.ok), "{:?}", w.judgements);
    let c = &balance(&w, 2, Direction::X).checks[0];
    assert_eq!((c.ok, c.is_sufficient, c.ratio_text.as_str()), (false, false, "0.00 < 0.5"));
    assert!(balance(&w, 2, Direction::Y).ok && !w.ok);
}

/// 和が 7 を超えれば、上限をかけた値とかけない値の両方で確かめる
#[test]
fn a_sum_over_the_limit_is_checked_twice() {
    let wall = |id: &str, side: &str| {
        format!(
            r#"{id} = {{ spec = "A", from = ["X5", "Y4"], to = ["X5", "Y5"], bottom = "1F土台", top = "2F梁", side = "{side}" }}"#
        )
    };
    let more = format!("[walls]\n{}\n{}\n", wall("P1", "+X"), wall("P2", "-X"));
    let w = ok(&edited("floor-1.toml", "[walls]\n", &more));
    let x = balance(&w, 1, Direction::Y);
    assert_eq!(x.checks.iter().map(|c| c.is_uncapped).collect::<Vec<_>>(), [false, true]);
    is(&x.checks[0], [4.453104, 4.230449], 0.95);
    is(&x.checks[1], [4.453104, 5.121069], 0.869565);
    assert!(w.sources.contains(&bd_wood::UNCAPPED));
    assert_eq!(balance(&w, 1, Direction::X).checks.len(), 1);
}

/// 端から 1/4 の線の上の壁は側端部分に入れて、前提に書く。線から離れた壁は入れない
#[test]
fn a_wall_on_the_quarter_line_is_counted_and_reported() {
    let build = |offset: f64| {
        let wall = format!(
            "[walls]\nZ1 = {{ spec = \"B\", from = [\"X2\", \"Y2\"], to = [\"X3\", \"Y2\"], bottom = \"1F土台\", top = \"2F梁\", foot = \"to\", offset = [0, {offset}, 0] }}\n"
        );
        let mut f = edited("floor-1.toml", "[walls]\n", &wall);
        // 壁の両端に柱を置く
        let t = f.get_mut("floor-1.toml").unwrap();
        let column = |id: &str, x: &str| {
            format!(
                "{id} = {{ role = \"柱\", from = [\"{x}\", \"Y2\", \"1F土台\"], to = [\"{x}\", \"Y2\", \"2F梁\"], section = \"120x120\", offset = [0, {offset}, 0] }}\n"
            )
        };
        *t = t.replace("[members]\n", &format!("[members]\n{}{}", column("ZA", "X2"), column("ZB", "X3")));
        ok(&f)
    };
    let of = |w: &WallQuantity| {
        let c = balance(w, 1, Direction::X).checks[0].existing[0].0;
        (c, w.assumptions.iter().any(|a| a.starts_with("壁 Z1 は、端から 1/4 の線の上")))
    };
    let w = build(0.0);
    let (on, is_told) = of(&w);
    // 455 と、長さ 91 cm × 倍率 2.0
    near(on, 455.0 + 182.0);
    assert!(is_told);
    let (off, is_told) = of(&build(0.0001));
    near(off, 455.0);
    assert!(!is_told);
}

/// 2階が X1 から `x` mm まで載る、1階が 3.64 m 角の建物。残りは下屋
fn partly_upstairs(x: f64) -> Files {
    partly_upstairs_in(sample(), x)
}

fn partly_upstairs_in(mut f: Files, x: f64) -> Files {
    let whole = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]]"#;
    // 平面の `from` を、X1 から x の位置へ動かす
    let moved = |from: &str, level: &str| {
        let at = |y: &str| format!("{{ at = [\"X1\", \"{y}\", \"{level}\"], offset = [{x}, 0, 0] }}");
        ["Y1", "Y5"].into_iter().fold(at_level(whole, level), |t, y| {
            t.replace(&format!("[\"{from}\", \"{y}\", \"{level}\"]"), &at(y))
        })
    };
    for (file, level) in [("floor-2.toml", "2F梁"), ("roof.toml", "RFL")] {
        let t = f.get_mut(file).unwrap();
        *t = t.replace(&at_level(whole, level), &moved("X5", level));
        // 2階の東の壁は、2階の範囲の外になる
        let outside = ["W22 ", "W24 ", "W27 ", "W28 "];
        *t = t
            .lines()
            .filter(|l| !outside.iter().any(|w| l.starts_with(w)))
            .fold(String::new(), |a, l| a + l + "\n");
        if level == "2F梁" {
            let lean_to = moved("X1", level);
            *t = t.replace(
                "[walls]",
                &format!(
                    "[surfaces.LF]\nrole = \"床\"\ndead_load = \"天井断熱\"\noutline = {lean_to}\n[walls]"
                ),
            );
        }
    }
    enclosed(f)
}

/// 2階が少しでもかかる側端部分は、平屋とみなさない
#[test]
fn a_side_is_one_storey_only_without_any_floor_upstairs() {
    for (x, one_storey) in [
        (2000.0, true),
        (2729.0, true),
        (2730.0, true),
        (2730.000001, false),
        (2730.25, false),
        (2780.0, false),
    ] {
        let w = ok(&partly_upstairs(x));
        let sides = |d| balance(&w, 1, d).sides.each_ref().map(|s| s.as_storeys == Some(1));
        assert_eq!(sides(Direction::Y), [false, one_storey], "{x}");
        assert_eq!(sides(Direction::X), [false, false], "{x}");
        assert_eq!(w.balance_steps.len(), if one_storey { 6 } else { 0 }, "{x}");
        // 2階の側端部分は、2階の範囲の両端から測る
        let upstairs = balance(&w, 2, Direction::Y).sides.each_ref().map(|s| s.half.at.0);
        near(upstairs[0], x / 4.0);
        near(upstairs[1], x * 0.75);
        // 端が通りの上になくても、一番近い通りの名前を借りる
        let names = balance(&w, 2, Direction::Y).sides.each_ref().map(|s| s.name.clone());
        assert_eq!(names, ["X1側", if x < 2275.0 { "X3側" } else { "X4側" }]);
    }
}

/// 側端部分がすべて吹抜けなら必要壁量が 0 になるので、判定できない理由を書いて NG にする
#[test]
fn a_side_without_a_floor_is_ng_with_a_reason() {
    let f = edited(
        "floor-2.toml",
        r#"[["X1", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]]"#,
        r#"[["X2", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X2", "Y5", "2F梁"]]"#,
    );
    let open = r#"[["X1", "Y1", "2F梁"], ["X2", "Y1", "2F梁"], ["X2", "Y5", "2F梁"], ["X1", "Y5", "2F梁"]]"#;
    let f = common::with_void(f, "floor-2.toml", open);
    let w = ok(&f);
    let x = balance(&w, 2, Direction::Y);
    // 端は吹抜けを含む屋内の範囲から測る
    near(x.sides[0].half.at.0, 910.0);
    assert!(x.sides[0].parts.is_empty() && !x.ok && !w.ok);
    // 計算書で -0.00 と書かれないように、負の 0 にしない
    assert_eq!([x.sides[0].area.0, x.sides[0].required.0].map(|v| v.to_string()), ["0", "0"]);
    assert_eq!((x.checks[0].sufficiency[0], x.checks[0].ratio), (None, None));
    assert!(w.assumptions.iter().any(|a| a.starts_with("2階 X1側 の側端部分には床がなく")));
}

/// 小数の寸法で 1/4 の線の位置に計算機の端数が出ても、線の上の壁と階は、線の上にあると判定する
#[test]
fn round_off_of_decimal_dimensions_is_ignored() {
    // X1 と、通りの間隔を小数にする。どちらも計算機では正確に表せないので、X4 と 1/4 の線の位置に端数が出る
    let mut rounded = 0;
    for (first, pitch) in [(2988.3, 895.3), (2988.5, 913.1), (1047.8, 910.1), (-3942.7, 910.1), (0.1, 910.1)]
    {
        // 入力に書くとおりの、小数第1位までの値
        let tenth = |v: f64| (v * 10.0).round() / 10.0;
        let mut f = sample();
        let t = f.get_mut("frame.toml").unwrap();
        for (label, i) in [("X1", 0.0), ("X2", 1.0), ("X3", 2.0), ("X4", 3.0), ("X5", 4.0)] {
            let from = format!("{label} = {}", i * 910.0);
            assert_eq!(t.matches(&from).count(), 1, "{from}");
            *t = t.replace(&from, &format!("{label} = {}", tenth(first + i * pitch)));
        }
        let f = partly_upstairs_in(f, tenth(3.0 * pitch));
        let a = analyze(&f);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{first}: {:?} {:?}", a.diagnostics, a.stops));
        let x = balance(&w, 1, Direction::Y);
        // 端数の分だけ、2階が線を越えて見える建物
        let upstairs = &a.building.unwrap().enclosure.unwrap().storeys[1].indoor;
        rounded += i32::from(upstairs.iter().flatten().any(|p| x.sides[1].half.depth(*p) > 0.0));
        assert_eq!(x.sides[1].as_storeys, Some(1), "{first}");
    }
    assert!(rounded > 0, "端数の出る寸法を1つも試していない");
}

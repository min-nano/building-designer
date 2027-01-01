//! 平面で斜めの外形と耐力壁。期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze};
use bd_model::Direction::{self, X, Y};
use common::read;

fn slanted() -> Files {
    read("sample-slanted")
}

fn with(from: &str, to: &str) -> Files {
    let mut f = slanted();
    let text = f.get_mut("project.toml").unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from}");
    *text = text.replace(from, to);
    f
}

fn calc(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

#[track_caller]
fn near(found: f64, expected: f64) {
    assert!((found - expected).abs() < 1e-5, "{found} と {expected}");
}

fn existing(w: &WallQuantity, storey: usize, direction: Direction) -> f64 {
    w.judgements.iter().find(|j| j.storey == storey && j.direction == direction).unwrap().existing.0
}

/// 側端部分の存在壁量。(下、上)か(左、右)の順
fn sides(w: &WallQuantity, storey: usize, direction: Direction) -> [f64; 2] {
    let b = w.balances.iter().find(|b| b.storey == storey && b.direction == direction).unwrap();
    [0, 1].map(|i| b.checks[0].existing[i].0)
}

#[test]
fn quantities_match_the_hand_calculation() {
    let a = analyze(&slanted());
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let w = calc(&slanted());
    assert!(w.ok);
    for (storey, direction, seismic, quantity, slanted) in [
        (1, X, 1413.575231, 2186.267935, 366.267935),
        (1, Y, 1413.575231, 2139.066984, 91.566984),
        (2, X, 624.204736, 2023.482186, 203.482186),
        (2, Y, 624.204736, 1643.370546, 50.870546),
    ] {
        let j = w.judgements.iter().find(|j| j.storey == storey && j.direction == direction).unwrap();
        near(j.seismic.0, seismic);
        near(j.existing.0, quantity);
        near(j.slanted.0, slanted);
    }
    // 風を受ける面は、外壁の厚み 103 mm を足した投影。Y方向の風は斜めの壁も受けるので、幅は変わらない
    let wind =
        |direction| w.judgements.iter().find(|j| j.storey == 2 && j.direction == direction).unwrap().wind.0;
    near(wind(X) / wind(Y), (5.46 + 0.206) / (7.28 + 0.206));
}

#[test]
fn balance_matches_the_hand_calculation() {
    let w = calc(&slanted());
    for (storey, direction, sufficiency) in [
        (1, X, [3.857697, 2.521384]),
        (1, Y, [2.521384, 3.715025]),
        (2, X, [7.621867, 5.709932]),
        (2, Y, [5.709932, 5.019975]),
    ] {
        let b = w.balances.iter().find(|b| b.storey == storey && b.direction == direction).unwrap();
        for (found, expected) in b.checks[0].sufficiency.iter().zip(sufficiency) {
            near(found.unwrap(), expected);
        }
    }
}

/// 端から 1/4 の線をまたぐ斜めの壁は、側端部分に入る長さだけを数える
#[test]
fn counts_the_part_of_a_slanted_wall_within_a_side() {
    let wall = "[walls]\nW11 = { spec = \"A\", from = [\"X3\", \"Y3\"], to = [\"X4\", \"Y4\"], bottom = \"1F土台\", top = \"2F梁\", side = \"-X\" }\n";
    let w = calc(&with("[walls]\n", wall));
    near(existing(&w, 1, X), 2438.656524);
    near(existing(&w, 1, Y), 2706.941310);
    near(sides(&w, 1, X)[1], 1036.194295);
    near(sides(&w, 1, Y)[1], 1229.066984);
    assert!(w.assumptions.iter().any(|a| a.contains("W11(斜め56.3°)")), "{:?}", w.assumptions);
}

#[test]
fn tension_matches_the_hand_calculation() {
    let w = calc(&slanted());
    for (storey, place, direction, n) in [
        (2, "X4Y1", Some(X), -0.188854),
        (2, "X4Y1", None, -0.188854),
        (2, "X4+910Y1+455", None, 0.65),
        (1, "X4Y1", Some(X), 0.788854),
        (1, "X4Y1", None, 1.422291),
        (1, "X4+910Y1+455", None, 1.65),
    ] {
        let c = w.joints.columns[storey - 1].iter().find(|c| c.at.concat() == place).unwrap();
        near(c.checks.iter().find(|c| c.bearing.axis() == direction).unwrap().n, n);
    }
}

/// 斜めの壁の向きを逆に書いても、面材の側を別の軸で書いても同じ
#[test]
fn does_not_depend_on_how_the_wall_is_written() {
    let w = calc(&slanted());
    let wall = r#"W3 = { spec = "A", from = ["X4", "Y1"], to = { at = ["X4", "Y1"], offset = [910, 455] }, bottom = "1F土台", top = "2F梁", side = "-Y" }"#;
    let other = r#"W3 = { spec = "A", from = { at = ["X4", "Y1"], offset = [910, 455] }, to = ["X4", "Y1"], bottom = "1F土台", top = "2F梁", side = "+X" }"#;
    let v = calc(&with(wall, other));
    for d in [X, Y] {
        near(existing(&v, 1, d), existing(&w, 1, d));
    }
}

#[test]
fn tells_how_slanted_walls_are_counted() {
    let w = calc(&slanted());
    let has = |text: &str| w.assumptions.iter().any(|a| a.contains(text));
    // 1階X は 366.3 / 1820 = 20.2 %、2階X は 203.5 / 1820 = 11.2 %。Y は 4.5 % と 3.2 %
    assert!(has("W3、W10(斜め26.6°)") && has("1階X方向(20.2 %)、2階X方向(11.2 %)。"), "{:?}", w.assumptions);
    assert!(w.sources.iter().any(|s| s.title.contains("斜め壁")));
}

fn warnings(f: &Files) -> Vec<(String, String)> {
    analyze(f).warnings.into_iter().map(|w| (w.item, w.message)).collect()
}

/// 桁を切って書いた位置が斜めの壁の線からずれると、重ねた壁や付く柱とみなされない。黙って進めない
#[test]
fn warns_about_points_slightly_off_a_slanted_wall() {
    let wall = |x: &str, y: &str| {
        let column = format!(
            "[members]\nC50 = {{ role = \"柱\", from = {{ at = [\"X4\", \"Y1\", \"1F土台\"], offset = [{x}, {y}, 0] }}, to = {{ at = [\"X4\", \"Y1\", \"2F梁\"], offset = [{x}, {y}, 0] }}, section = \"120x120\", material = \"すぎ無等級\" }}\n"
        );
        let wall = format!(
            "[walls]\nW50 = {{ spec = \"A\", from = [\"X4\", \"Y1\"], to = {{ at = [\"X4\", \"Y1\"], offset = [{x}, {y}] }}, bottom = \"1F土台\", top = \"2F梁\", side = \"+Y\" }}\n"
        );
        let mut f = with("[members]\n", &column);
        let text = f.get_mut("project.toml").unwrap();
        *text = text.replace("[walls]\n", &wall);
        f
    };
    // 合板2面と筋かい。同じ線の上なら、重ねた壁として数える
    let exact = wall("\"1820/3\"", "\"910/3\"");
    assert!(warnings(&exact).iter().all(|(item, _)| item != "walls.W50" && item != "walls.W3"));
    let rounded = warnings(&wall("606.667", "303.33"));
    for (item, text) in [
        ("walls.W3", "壁 W50 と重なりますが、線が"),
        ("walls.W10", "別々の壁として両方の壁量を足し"),
        ("members.C50", "斜めの耐力壁 W3 の線から、柱の芯が"),
    ] {
        assert!(rounded.iter().any(|(i, m)| i == item && m.contains(text)), "{item} {rounded:?}");
    }
}

/// 斜めの梁に載る2階の柱の引抜き力をたどれないとき、その梁の両端の1階の柱も決めない
#[test]
fn does_not_decide_columns_under_a_slanted_beam() {
    let mut f = slanted();
    let text = f.get_mut("project.toml").unwrap();
    // 斜めの壁と、1階の途中の柱をなくし、2階に X方向の壁を付ける
    let drop = ["C5 = ", "W3 = ", "W10 = ", "W23 = "];
    let rows: Vec<&str> = text.lines().filter(|l| !drop.iter().any(|d| l.starts_with(d))).collect();
    *text = rows.join("\n")
        .replace("[members]\n", "[members]\nC50 = { role = \"柱\", from = { at = [\"X4\", \"Y1\", \"2F梁\"], offset = [0, 455, 0] }, to = { at = [\"X4\", \"Y1\", \"RFL\"], offset = [0, 455, 0] }, section = \"120x120\", material = \"すぎ無等級\" }\n")
        .replace("[walls]\n", "[walls]\nW50 = { spec = \"A\", from = { at = [\"X4\", \"Y1\"], offset = [0, 455] }, to = { at = [\"X4\", \"Y1\"], offset = [910, 455] }, bottom = \"2F梁\", top = \"RFL\", side = \"+Y\" }\n");
    let w = calc(&f);
    let found = w.joints.undecided.iter().find(|u| u.message.contains("X4+910 Y1+455")).unwrap();
    assert!(found.message.contains("X4 Y1") && found.message.contains("X5 Y2"), "{}", found.message);
}

/// 右下がりの壁と、Y方向の壁が、柱の同じ側(Yの小さい側)に付く。倍率は打ち消さずに足す
#[test]
fn walls_on_the_same_side_add_up() {
    let w = calc(&with(
        "[walls]\n",
        r#"[walls]
W11 = { spec = "A", from = ["X3", "Y3"], to = ["X4", "Y1"], bottom = "1F土台", top = "2F梁", side = "-X" }
W12 = { spec = "A", from = ["X3", "Y1"], to = ["X3", "Y3"], bottom = "1F土台", top = "2F梁", side = "-X" }
"#,
    ));
    let c = w.joints.columns[0].iter().find(|c| c.at.concat() == "X3Y3").unwrap();
    // 壁と Y軸のなす角の余弦は 2.73/√(1.82² + 2.73²)。2.5 × (1 + 0.83205) × 0.5 − 1.6
    let n = 2.5 * (1.0 + 2.73 / 1.82f64.hypot(2.73)) * 0.5 - 1.6;
    near(c.checks.iter().find(|c| c.bearing.axis() == Some(Y)).unwrap().n, n);
    // 画面に渡す向きは、X軸からの角度
    let json = serde_json::to_value(&w.walls[0]).unwrap();
    let wall = json.as_array().unwrap().iter().find(|r| r["id"] == "W11").unwrap();
    near(wall["direction"].as_f64().unwrap(), -(2.73f64 / 1.82).atan().to_degrees());
}

/// 側端部分に、壁の始まりの側だけが入る
#[test]
fn counts_the_part_from_the_start_of_a_slanted_wall() {
    let wall = "[walls]\nW11 = { spec = \"A\", from = [\"X2\", \"Y4\"], to = [\"X3\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\", side = \"-X\" }\n";
    let w = calc(&with("[walls]\n", wall));
    near(sides(&w, 1, X)[1], 1036.194295);
    near(sides(&w, 1, Y)[0], 910.0);
}

/// 少しだけ傾いた壁は、まっすぐに直さず、斜めの壁として数えることを知らせる
#[test]
fn warns_about_a_wall_slightly_out_of_line() {
    let mut f = slanted();
    let text = f.get_mut("project.toml").unwrap();
    *text = text.replace(r#"["X2", "Y1"]"#, r#"{ at = ["X2", "Y1"], offset = [0, 5] }"#);
    for level in ["1F土台", "2F梁", "RFL"] {
        *text = text.replace(
            &format!(r#"["X2", "Y1", "{level}"]"#),
            &format!(r#"{{ at = ["X2", "Y1", "{level}"], offset = [0, 5, 0] }}"#),
        );
    }
    let found = warnings(&f);
    for item in ["walls.W1", "walls.W21"] {
        let is = |(i, m): &(String, String)| {
            i == item && m.contains("5.0 mm だけずれて") && m.contains("斜めの耐力壁として")
        };
        assert!(found.iter().any(is), "{found:?}");
    }
}

#[test]
fn tells_when_only_slanted_walls_resist() {
    let mut f = slanted();
    let text = f.get_mut("project.toml").unwrap();
    let drop = ["W1 = ", "W2 = ", "W5 = ", "W6 = "];
    let rows: Vec<&str> = text.lines().filter(|l| !drop.iter().any(|d| l.starts_with(d))).collect();
    *text = rows.join("\n");
    let w = calc(&f);
    near(existing(&w, 1, X), 366.267935);
    assert!(w.assumptions.iter().any(|a| a.contains("1階X方向(斜めの壁だけ)")), "{:?}", w.assumptions);
}

/// 斜めの壁は1枚ずつ、中央の位置と角度で集計する。同じ線の上に離れて並んでいても、1つにまとめない
#[test]
fn slanted_walls_are_listed_by_their_centers() {
    let wall = r#"[walls]
W11 = { spec = "A", from = { at = ["X4", "Y1"], offset = [910, 455] }, to = ["X5", "Y2"], bottom = "1F土台", top = "2F梁", side = "-Y" }
"#;
    let w = calc(&with("[walls]\n", wall));
    let labels = |direction| {
        let lines = w.lines[0].iter().filter(move |l| l.direction == direction);
        lines.filter(|l| l.slant.is_some()).map(|l| l.label.as_str()).collect::<Vec<_>>()
    };
    assert_eq!((labels(X), labels(Y)), (vec!["Y1+227.5", "Y1+682.5"], vec!["X4+455", "X4+1365"]));
    // 側端部分では、入る所だけの中央。壁の上の半分 Y4095〜5460 の中央は 4777.5
    let wall = "[walls]\nW11 = { spec = \"A\", from = [\"X3\", \"Y3\"], to = [\"X4\", \"Y4\"], bottom = \"1F土台\", top = \"2F梁\", side = \"-X\" }\n";
    let w = calc(&with("[walls]\n", wall));
    let side = &w.balances.iter().find(|b| b.storey == 1 && b.direction == X).unwrap().sides[1];
    assert_eq!(side.lines.iter().find(|l| l.slant.is_some()).unwrap().label, "Y3+2047.5");
}

/// 出隅を外壁の角度で決めたことは、斜めの耐力壁がなくても印字する
#[test]
fn tells_how_corners_of_a_slanted_outline_are_decided() {
    let text = |f: &Files| calc(f).joints.assumptions.concat();
    let by_angle = "近くに斜めの外壁があるので、まわりの4か所でなく、外壁の角の角度で出隅かを決めています";
    let mut f = slanted();
    assert!(text(&f).contains(by_angle) && text(&f).contains("180° との差が 3° 以下の角は"), "{}", text(&f));
    let toml = f.get_mut("project.toml").unwrap();
    let is_slanted = |l: &&str| ["W3 = ", "W10 = ", "W23 = "].iter().any(|w| l.starts_with(w));
    *toml = toml.lines().filter(|l| !is_slanted(l)).collect::<Vec<_>>().join("\n");
    assert!(text(&f).contains(by_angle) && !text(&f).contains("斜めの耐力壁が付く柱"), "{}", text(&f));
    assert!(!text(&read("sample-2x2")).contains(by_angle));
}

/// 通し柱は両方の階に現れるが、前提には1度だけ書く
#[test]
fn names_a_column_through_both_storeys_once() {
    let mut f = slanted();
    let toml = f.get_mut("project.toml").unwrap();
    let rows = toml.lines().filter(|l| !l.starts_with("C24 = ") && !l.starts_with("C26 = "));
    let rise = |l: &str| {
        let is_through = l.starts_with("C4 = ") || l.starts_with("C6 = ");
        if is_through { l.replace("\"2F梁\"", "\"RFL\"") } else { l.to_string() }
    };
    *toml = rows.map(rise).collect::<Vec<_>>().join("\n");
    let w = calc(&f);
    let about = |text: &str| w.joints.assumptions.iter().find(|a| a.contains(text)).unwrap();
    for text in [about("近くに斜めの外壁がある"), about("斜めの耐力壁が付く柱")] {
        assert_eq!(text.matches("C4(X4 Y1)").count(), 1, "{text}");
    }
}

/// 屋外床の角が斜めの外壁の線からわずかにずれていれば、床面積に入れず、前提の最初に知らせる
#[test]
fn outdoor_floors_just_off_a_slanted_wall_are_told() {
    let at = |x: i32, y: i32, level: &str| {
        format!("{{ at = [\"X4\", \"Y1\", \"{level}\"], offset = [{x}, {y}, 0] }}")
    };
    let cover = [(0, 0), (0, -900), (1820, -900), (1820, 910)];
    let outline = |corners: &[(i32, i32)], level: &str| {
        corners.iter().map(|&(x, y)| at(x, y, level)).collect::<Vec<_>>().join(", ")
    };
    let back: Vec<(i32, i32)> = cover.iter().rev().copied().collect();
    let with_floor = |y: i32| {
        with(
            "[surfaces]\n",
            &format!(
                "[surfaces]\nKR = {{ role = \"屋根\", dead_load = \"屋根\", thickness = 0, outline = [{}] }}\nKS = {{ role = \"外壁\", dead_load = \"外壁\", thickness = 0, outline = [{}] }}\nPF = {{ role = \"屋外床\", dead_load = \"合板24\", thickness = 0, outline = [{}] }}\n",
                outline(&cover, "2F梁"),
                outline(&back, "2F梁"),
                outline(&[(456, y), (0, 0), (456, -500)], "1F土台"),
            ),
        )
    };
    let told = |y: i32| calc(&with_floor(y)).assumptions[0].contains("斜めの外壁の線からわずかにずれている");
    // 線の上の点は 228。線の上にあれば、柱のない角 (456, -500) だけを知らせる
    assert!(told(226) && !told(228));
}

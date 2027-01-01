//! 柱頭・柱脚の接合部。
//! N値の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze};
use bd_model::Direction::{self, X, Y};
use bd_wood::ColumnJoint;
use common::{edited, enclosed, sample};

fn calc(f: &Files) -> WallQuantity {
    let a = analyze(f);
    a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops))
}

fn replace(f: &mut Files, file: &str, from: &str, to: &str) {
    let text = f.get_mut(file).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{file}: {from}");
    *text = text.replace(from, to);
}

/// `X1Y5` のように位置で柱を選ぶ
fn at<'a>(w: &'a WallQuantity, storey: usize, place: &str) -> &'a ColumnJoint {
    w.joints.columns[storey - 1].iter().find(|c| c.at.concat() == place).unwrap()
}

fn n(w: &WallQuantity, storey: usize, place: &str, direction: Direction) -> f64 {
    at(w, storey, place).checks.iter().find(|c| c.bearing.axis() == Some(direction)).unwrap().n
}

/// 柱頭と柱脚の符号。継ぎ目がなければ「-」、柱脚を決められなければ「?」、告示の表の範囲を超えれば「超」
fn ends(w: &WallQuantity, storey: usize, place: &str) -> [&'static str; 2] {
    let c = at(w, storey, place);
    if c.is_foot_undecided {
        assert!(c.foot.is_none());
        return [c.head.map_or("-", |c| c.symbol.unwrap()), "?"];
    }
    [c.head, c.foot].map(|c| c.map_or("-", |c| c.symbol.unwrap_or("超")))
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} と {b}");
}

#[test]
fn sample_matches_the_hand_calculation() {
    let w = calc(&sample());
    for (place, direction, value) in [
        ("X1Y5", X, 5.0),
        ("X1Y5", Y, 1.0),
        ("X2Y5", X, 1.65),
        ("X4Y5", X, 0.9),
        ("X5Y5", X, 3.0),
        ("X5Y5", Y, 4.2),
        ("X5Y4", Y, 1.65),
        ("X1Y3", Y, -0.35),
        ("X5Y2", Y, 0.9),
        ("X1Y1", X, 3.0),
        ("X1Y1", Y, 3.0),
        ("X2Y1", X, 0.9),
        ("X4Y1", X, 0.9),
        ("X5Y1", X, 3.0),
        ("X5Y1", Y, 3.0),
    ] {
        near(n(&w, 1, place, direction), value);
    }
    for c in &w.joints.columns[1] {
        near(c.n, if c.is_corner { 1.6 } else { 0.65 });
    }
    // 四隅の通し柱には、2階の床に継ぎ目がない
    assert_eq!(ends(&w, 1, "X1Y5"), ["-", "ぬ"]);
    assert_eq!(ends(&w, 1, "X5Y5"), ["-", "り"]);
    assert_eq!(ends(&w, 1, "X1Y1"), ["-", "ち"]);
    assert_eq!(ends(&w, 2, "X1Y5"), ["ほ", "-"]);
    assert_eq!(ends(&w, 1, "X2Y5"), ["へ", "へ"]);
    // 1階のN値は負でも、2階の柱と同じ強さにする。2階の柱脚は、真下の1階の柱頭にそろえる
    assert_eq!(ends(&w, 1, "X1Y3"), ["ろ", "ろ"]);
    assert_eq!(ends(&w, 2, "X2Y5"), ["ろ", "へ"]);
    assert!(w.joints.ok && w.joints.undecided.is_empty());
}

#[test]
fn multipliers_over_seven_are_used_as_they_are() {
    // 面材2面とたすき掛け。和は 2.5 + 2.5 + 4.0 = 9.0
    let mut f = sample();
    replace(&mut f, "floor-1.toml", r#"W9 = { spec = "B""#, r#"W9 = { spec = "C""#);
    replace(
        &mut f,
        "floor-1.toml",
        r#"top = "2F梁", foot = "to" }"#,
        r#"top = "2F梁" }
W10 = { spec = "A", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台", top = "2F梁", side = "-Y" }"#,
    );
    let w = calc(&f);
    // 壁量は上限 7 のまま
    let segment = w.segments[0].iter().find(|s| s.walls.iter().any(|w| w == "W10")).unwrap();
    near(segment.multiplier, 7.0);
    near(at(&w, 1, "X2Y5").checks[0].term.sides[0].multiplier, 9.0);
    near(n(&w, 1, "X2Y5", X), 4.15);
    assert_eq!(ends(&w, 1, "X2Y5"), ["り", "り"]);
    // 告示の表の範囲を超えると、必要な耐力だけを示す。壁量の判定は変えない
    near(n(&w, 1, "X1Y5", X), 8.2);
    assert_eq!(ends(&w, 1, "X1Y5"), ["-", "超"]);
    near(at(&w, 1, "X1Y5").foot.unwrap().strength, 8.2 * 1.96 * 2.7);
    assert!(!w.joints.ok && w.ok);
}

#[test]
fn tall_storeys_use_their_height_and_the_reduced_brace() {
    let mut f = sample();
    replace(&mut f, "frame.toml", "2FL = { height = 3350 }", "2FL = { height = 3950 }");
    replace(&mut f, "frame.toml", "RFL = { height = 6022 }", "RFL = { height = 6622 }");
    let w = calc(&f);
    near(n(&w, 1, "X1Y5", X), 5.909630);
    near(n(&w, 1, "X2Y5", X), 2.088889);
    near(n(&w, 1, "X5Y5", Y), 4.774815);
    near(n(&w, 1, "X2Y1", X), 1.224074);
    // 2階は 2.7 m のまま
    near(n(&w, 2, "X2Y5", X), 0.65);
}

/// X3〜X5 を平屋にする。`posts` なら、2階の出隅の下に1階の柱を立てる
fn lean_to(posts: bool) -> Files {
    let mut f = sample();
    let floor = f.get_mut("floor-1.toml").unwrap();
    for c in ["C2", "C3"] {
        let row = floor.lines().find(|l| l.starts_with(&format!("{c} = "))).unwrap().to_string();
        *floor = floor.replace(&row, &row.replace("RFL", "2F梁"));
    }
    if posts {
        *floor = floor.replace(
            "[members]\n",
            r#"[members]
C12 = { role = "柱", from = ["X3", "Y1", "1F土台"], to = ["X3", "Y1", "2F梁"], section = "120x120" }
C13 = { role = "柱", from = ["X3", "Y5", "1F土台"], to = ["X3", "Y5", "2F梁"], section = "120x120" }
"#,
        );
    }
    // 2階の X4〜X5 を X2〜X3 へ、X5 を X3 へ寄せる
    let upper = f.get_mut("floor-2.toml").unwrap();
    let moved = |l: &str| match l.split(' ').next().unwrap() {
        "C26" | "C28" | "C30" | "C31" | "W27" | "W28" | "F2" => l.replace("X4", "X3").replace("X5", "X3"),
        "W22" | "W24" => l.replace("X4", "X2").replace("X5", "X3"),
        _ => l.into(),
    };
    *upper = upper.lines().map(|l| moved(l) + "\n").collect();
    let roof = f.get_mut("roof.toml").unwrap();
    let row = roof.lines().find(|l| l.starts_with("RF = ")).unwrap().to_string();
    let low = row.replace("RF = ", "RL = ").replace("X1", "X3").replace("RFL", "2F梁");
    *roof = roof.replace(&row, &format!("{}\n{low}", row.replace("X5", "X3")));
    enclosed(f)
}

#[test]
fn columns_under_a_lower_roof_use_the_single_storey_formula() {
    let w = calc(&lean_to(true));
    for (place, direction, value) in [
        ("X5Y1", X, 1.6),
        ("X5Y5", Y, 2.8),
        ("X4Y1", X, 0.65),
        ("X5Y4", Y, 1.4),
        ("X3Y1", X, 0.4),
        ("X3Y1", Y, 2.9),
        ("X2Y1", X, -0.35),
        ("X2Y5", X, 0.4),
        ("X1Y5", X, 5.0),
    ] {
        near(n(&w, 1, place, direction), value);
    }
    assert!(!at(&w, 1, "X5Y1").has_storey_above && at(&w, 1, "X3Y1").has_storey_above);
    // ちょうど 2.8 と 1.4 は、端数の誤差で1つ上の接合方法にしない
    assert_eq!(ends(&w, 1, "X5Y5"), ["と", "と"]);
    assert_eq!(ends(&w, 1, "X5Y4"), ["に", "に"]);
    assert_eq!(ends(&w, 1, "X2Y1"), ["い", "い"]);
    // 真上の出隅のほかに、同じ梁に載る2階の柱2本の引抜き力も受ける
    assert_eq!(ends(&w, 1, "X3Y1"), ["ち", "ち"]);
    assert!(w.joints.ok);
}

#[test]
fn a_post_above_a_lower_roof_is_not_a_second_storey() {
    // 下屋の出隅の柱を、2階の梁より上の屋根まで延ばす
    let mut f = lean_to(true);
    replace(
        &mut f,
        "floor-1.toml",
        r#"to = ["X5", "Y5", "2F梁"], section = "120x120""#,
        r#"to = { at = ["X5", "Y5", "2F梁"], offset = [0, 0, 500] }, section = "120x120""#,
    );
    let w = calc(&f);
    near(n(&w, 1, "X5Y5", Y), 2.8);
    assert_eq!(ends(&w, 1, "X5Y5"), ["と", "と"]);
}

#[test]
fn pull_that_cannot_be_traced_is_reported() {
    // 2階の出隅の下に1階の柱がなく、下屋の柱が梁から引抜き力を受ける
    let w = calc(&lean_to(false));
    let messages: Vec<&str> = w.joints.undecided.iter().map(|u| u.message.as_str()).collect();
    assert!(messages.iter().any(|m| m.contains("1階の柱 C5(X2 Y1) C6(X4 Y1) の接合部")), "{messages:?}");
    // X3 の梁の上の柱は、両側に1階の柱がない
    assert!(messages.iter().any(|m| m.contains("柱 C30(X3 Y2) の真下に1階の柱がなく")), "{messages:?}");
    assert!(messages.iter().any(|m| m.contains("引抜き力を受ける1階の柱が分からない")), "{messages:?}");
    assert!(!w.joints.ok);
    // 決められない柱の結果は出さない
    assert!(w.joints.columns[0].iter().all(|c| c.at.concat() != "X4Y1"));
    let u = w.joints.undecided.iter().find(|u| u.item == "members.C30").unwrap();
    assert_eq!(u.file, "floor-2.toml");
    assert!(sample()["floor-2.toml"].lines().nth(u.line - 1).unwrap().starts_with("C30"));

    // 梁をたどれても、下屋の柱が受けるなら決められない
    let mut f = lean_to(false);
    let upper = f.get_mut("floor-2.toml").unwrap();
    let is_kept = |l: &&str| !l.starts_with("W27 ") && !l.starts_with("W28 ");
    *upper = upper.lines().filter(is_kept).map(|l| format!("{l}\n")).collect();
    let w = calc(&f);
    let messages: Vec<&str> = w.joints.undecided.iter().map(|u| u.message.as_str()).collect();
    assert!(messages.iter().any(|m| m.contains("上に2階のない柱 C6(X4 Y1)")), "{messages:?}");
    assert!(w.joints.columns[0].iter().all(|c| c.at.concat() != "X4Y1"));
}

#[test]
fn a_column_on_a_beam_pulls_both_neighbours() {
    let mut f = moved_to_the_beam(ON_BEAM);
    let w = calc(&f);
    near(n(&w, 1, "X2Y1", X), 0.9);
    assert_eq!(at(&w, 1, "X2Y1").checks[0].upper[0].columns, ["C25"]);
    // 真上にも2階の柱がある柱は、両方の項を足す
    near(n(&w, 1, "X4Y1", X), 2.15);
    assert_eq!(at(&w, 1, "X4Y1").checks[0].upper.len(), 2);
    assert_eq!((ends(&w, 1, "X4Y1"), ends(&w, 2, "X4Y1")), (["と", "と"], ["ろ", "と"]));
    assert!(w.joints.assumptions.iter().any(|a| a.contains("すべて足しています")));
    assert!(w.joints.assumptions.iter().any(|a| a.contains("柱 C25(X3 Y1) の真下には1階の柱がない")));
    // 梁の上に立つ2階の柱の柱脚は、その柱だけで決まる
    assert_eq!(ends(&w, 2, "X3Y1"), ["ろ", "ろ"]);
    assert!(w.joints.ok);

    // 真下に2階の梁まで届かない束を立てても、束は支えにならない
    let short = r#"[members]
S1 = { role = "柱", from = ["X3", "Y1", "1F土台"], to = { at = ["X3", "Y1", "1F土台"], offset = [0, 0, 1000] }, section = "120x120" }
"#;
    replace(&mut f, "floor-1.toml", "[members]\n", short);
    let w = calc(&f);
    near(n(&w, 1, "X2Y1", X), 0.9);
    // 梁の下端まで届けば支えになる
    let tall = r#"to = { at = ["X3", "Y1", "2F梁"], offset = [0, 0, -240] }"#;
    replace(&mut f, "floor-1.toml", r#"to = { at = ["X3", "Y1", "1F土台"], offset = [0, 0, 1000] }"#, tall);
    let w = calc(&f);
    near(n(&w, 1, "X2Y1", X), -0.35);
    near(n(&w, 1, "X3Y1", X), -0.35);
}

#[test]
fn beams_at_different_heights_do_not_carry_a_column_together() {
    // 2階の柱 X3Y1 を載せる梁を X3 で切り、東の半分を `drop` mm 下げる
    let stepped = |drop: u32| {
        let mut f = moved_to_the_beam(ON_BEAM);
        let whole = r#"G1 = { role = "胴差", from = ["X1", "Y1", "2F梁"], to = ["X5", "Y1", "2F梁"], alignment = "top", section = "120x240" }"#;
        let west = whole.replace(r#"to = ["X5""#, r#"to = ["X3""#);
        let east = whole.replace("G1 =", "G1E =").replace(r#"from = ["X1""#, r#"from = ["X3""#);
        let east = if drop > 0 { east.replace("2F梁", "2F段差") } else { east };
        replace(&mut f, "floor-2.toml", whole, &format!("{west}\n{east}"));
        if drop > 0 {
            lowered_level(&mut f, drop);
        }
        calc(&f)
    };
    // 同じ高さなら、継いだ梁も切れ目のない1本と同じ
    let level = stepped(0);
    near(n(&level, 1, "X4Y1", X), 2.15);
    assert!(level.joints.ok);
    // 段差があれば、東の柱が引抜き力を受けるとはみなさず、決められないと示す
    let w = stepped(150);
    let messages: Vec<&str> = w.joints.undecided.iter().map(|u| u.message.as_str()).collect();
    assert!(
        messages.len() == 1 && messages[0].contains("1階の柱 C5(X2 Y1) C6(X4 Y1) の接合部"),
        "{messages:?}"
    );
    // たどれない側の X4Y1 も、2階の柱の引抜き力を抜いた弱い結果を出さない
    assert!(w.joints.columns[0].iter().all(|c| !["X2Y1", "X4Y1"].contains(&c.at.concat().as_str())));
    assert_eq!(ends(&w, 2, "X4Y1"), ["ろ", "?"]);
    let unresolved: Vec<String> = w.joints.unresolved.iter().map(|c| c.at.concat()).collect();
    assert_eq!(unresolved, ["X2Y1", "X4Y1"]);
}

/// 2階の柱 C25 を X2Y1 から、1階の柱のない X3Y1 へ移す。`foot` は下端の位置
fn moved_to_the_beam(foot: &str) -> Files {
    let mut f = edited(
        "floor-2.toml",
        r#"C25 = { role = "柱", from = ["X2", "Y1", "2F梁"], to = ["X2""#,
        &format!(r#"C25 = {{ role = "柱", from = {foot}, to = ["X3""#),
    );
    replace(
        &mut f,
        "floor-2.toml",
        r#"W21 = { spec = "A", from = ["X1", "Y1"], to = ["X2""#,
        r#"W21 = { spec = "A", from = ["X1", "Y1"], to = ["X3""#,
    );
    f
}

/// 1階の X3Y1 に、上端が `to` の柱を足す
fn under_the_beam(f: &mut Files, to: &str) {
    let row = format!(
        "S1 = {{ role = \"柱\", from = [\"X3\", \"Y1\", \"1F土台\"], to = {to}, section = \"120x120\" }}"
    );
    replace(f, "floor-1.toml", "[members]\n", &format!("[members]\n{row}\n"));
}

const ON_BEAM: &str = r#"["X3", "Y1", "2F梁"]"#;
const INTO_BEAM: &str = r#"{ at = ["X3", "Y1", "2F梁"], offset = [0, 0, -240] }"#;

#[test]
fn a_column_set_into_a_beam_is_not_a_lower_column() {
    // 下端を、天端の代わりに梁の下端まで書く。途中で終わる束が真下にあっても、つながっていない
    let short = r#"{ at = ["X3", "Y1", "1F土台"], offset = [0, 0, 1000] }"#;
    for stub in [None, Some(short)] {
        let mut f = moved_to_the_beam(INTO_BEAM);
        if let Some(to) = stub {
            under_the_beam(&mut f, to);
        }
        let w = calc(&f);
        near(n(&w, 1, "X2Y1", X), 0.9);
        near(n(&w, 1, "X4Y1", X), 2.15);
        assert_eq!(ends(&w, 2, "X3Y1"), ["ろ", "ろ"]);
        assert!(w.joints.columns[0].iter().all(|c| c.at.concat() != "X3Y1"));
    }
    // 真下を1階の壁が通っても、1階の柱はない
    let mut f = moved_to_the_beam(INTO_BEAM);
    let wall = r#"[walls]
W19 = { spec = "A", from = ["X2", "Y1"], to = ["X4", "Y1"], bottom = "1F土台", top = "2F梁", side = "-Y" }
"#;
    replace(&mut f, "floor-1.toml", "[walls]\n", wall);
    let w = calc(&f);
    assert!(!at(&w, 1, "X2Y1").checks.is_empty());
    assert!(w.joints.columns[0].iter().all(|c| c.at.concat() != "X3Y1"));
    // 梁の下端で止めた1階の柱に載せれば、2本に分かれた柱として、継ぎ目の両側を示す
    let mut f = moved_to_the_beam(INTO_BEAM);
    under_the_beam(&mut f, INTO_BEAM);
    let w = calc(&f);
    near(n(&w, 1, "X2Y1", X), -0.35);
    // 土台でなく床の高さから立つ柱も、同じに扱う
    replace(&mut f, "floor-1.toml", r#"["X3", "Y1", "1F土台"]"#, r#"["X3", "Y1", "1FL"]"#);
    let w = calc(&f);
    near(n(&w, 1, "X2Y1", X), -0.35);
    assert_eq!((ends(&w, 1, "X3Y1"), ends(&w, 2, "X3Y1")), (["ろ", "ろ"], ["ろ", "ろ"]));
}

#[test]
fn a_porch_post_takes_its_corner_from_the_storey_above() {
    // 1階の東の1モジュールを屋外にし、2階の張り出しを X5 の柱で支える
    let mut f = sample();
    let row = f["floor-1.toml"].lines().find(|l| l.starts_with("F1 = ")).unwrap().to_string();
    replace(&mut f, "floor-1.toml", &row, &row.replace("X5", "X4"));
    let floor = f.get_mut("floor-1.toml").unwrap();
    let is_kept = |l: &&str| !["W2 ", "W4 ", "W7 ", "W8 "].iter().any(|w| l.starts_with(w));
    *floor = floor.lines().filter(is_kept).map(|l| format!("{l}\n")).collect();
    let w = calc(&enclosed(f));
    // 2階の出隅を受ける隅の柱と、平部の柱
    let corner = at(&w, 1, "X5Y1");
    assert!(corner.is_corner && corner.has_storey_above);
    near(corner.checks[0].l, 1.0);
    near(n(&w, 1, "X5Y1", X), 1.0);
    let side = at(&w, 1, "X5Y2");
    assert!(!side.is_corner);
    near(side.checks[0].l, 1.6);
    near(n(&w, 1, "X5Y2", Y), -0.35);
}

#[test]
fn a_column_that_stops_at_the_lower_level_carries_nothing() {
    // 真下の1階の柱が、梁より 600 mm 低い段差の高さで終わる
    let mut f = moved_to_the_beam(ON_BEAM);
    lowered_level(&mut f, 600);
    under_the_beam(&mut f, r#"["X3", "Y1", "2F段差"]"#);
    let w = calc(&f);
    near(n(&w, 1, "X2Y1", X), 0.9);
    near(n(&w, 1, "X4Y1", X), 2.15);
}

#[test]
fn a_column_written_from_the_floor_stands_on_the_beam() {
    // 2階の柱を、梁の天端より 28 mm 高い床の高さから書く。壁の端の柱は、壁の下端から要るので、壁の途中の柱で確かめる
    let mut f = sample();
    under_the_beam(&mut f, ON_BEAM);
    let upper = r#"[members]
P1 = { role = "柱", from = ["X3", "Y1", "2FL"], to = ["X3", "Y1", "RFL"], section = "120x120" }
"#;
    replace(&mut f, "floor-2.toml", "[members]\n", upper);
    replace(
        &mut f,
        "floor-2.toml",
        r#"W21 = { spec = "A", from = ["X1", "Y1"], to = ["X2""#,
        r#"W21 = { spec = "A", from = ["X1", "Y1"], to = ["X4""#,
    );
    // 階高のために代表の高さをずらしても、実際の梁の高さは変わらない
    for beam_level in
        [r#""2F梁""#, r#"{ level = "2F梁", offset = 20 }"#, r#"{ level = "2F梁", offset = 28 }"#]
    {
        let mut f = f.clone();
        replace(&mut f, "frame.toml", r#"beam_level = "2F梁""#, &format!("beam_level = {beam_level}"));
        let w = calc(&f);
        assert_eq!(at(&w, 1, "X3Y1").checks[0].upper[0].columns, ["P1"]);
        assert!(w.joints.ok);
    }
}

#[test]
fn a_column_just_below_a_step_is_undecided() {
    // 真下の1階の柱と梁が 150 mm 低く、2階の柱の下端に届かない
    let mut f = moved_to_the_beam(ON_BEAM);
    lowered_level(&mut f, 150);
    let floor = f.get_mut("floor-2.toml").unwrap();
    let is_beam = |l: &str| l.starts_with("G1 = ") || l.starts_with("G5 = ");
    *floor = floor
        .lines()
        .map(|l| if is_beam(l) { l.replace("2F梁", "2F段差") } else { l.into() } + "\n")
        .collect();
    under_the_beam(&mut f, r#"["X3", "Y1", "2F段差"]"#);
    let w = calc(&f);
    let message = &w.joints.undecided.iter().find(|u| u.item == "members.C25").unwrap().message;
    assert!(message.contains("S1(X3 Y1)"), "{message}");
    assert_eq!(ends(&w, 2, "X3Y1"), ["ろ", "?"]);
}

/// 2階の床の層に、`drop` mm 低い天端のレベル「2F段差」を足す
fn lowered_level(f: &mut Files, drop: u32) {
    let level = format!("\"2F段差\" = {{ base = \"2F梁\", offset = -{drop} }}\n[layers]\n");
    replace(f, "frame.toml", "[layers]\n", &level);
    let layer = r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#;
    replace(f, "frame.toml", r#"beam_level = "2F梁""#, layer);
}

#[test]
fn columns_under_a_crossing_beam_are_undecided_too() {
    // X3 の大梁の途中に2階の柱を立て、大梁と直交する向きの壁を付ける。大梁は両端の1階の柱が支える
    let mut f = sample();
    for y in ["Y1", "Y5"] {
        let row = format!(
            "[members]\nS{y} = {{ role = \"柱\", from = [\"X3\", \"{y}\", \"1F土台\"], to = [\"X3\", \"{y}\", \"2F梁\"], section = \"120x120\" }}\n"
        );
        replace(&mut f, "floor-1.toml", "[members]\n", &row);
    }
    let upper = r#"[members]
P1 = { role = "柱", from = ["X3", "Y3", "2F梁"], to = ["X3", "Y3", "RFL"], section = "120x120" }
P2 = { role = "柱", from = ["X4", "Y3", "2F梁"], to = ["X4", "Y3", "RFL"], section = "120x120" }
"#;
    replace(&mut f, "floor-2.toml", "[members]\n", upper);
    let wall = r#"[walls]
W29 = { spec = "A", from = ["X3", "Y3"], to = ["X4", "Y3"], bottom = "2F梁", top = "RFL", side = "+Y" }
"#;
    replace(&mut f, "floor-2.toml", "[walls]\n", wall);
    // 1階の壁を X3 まで延ばし、X3Y1 の柱にも自分の壁を付ける
    let own = r#"[walls]
W19 = { spec = "A", from = ["X3", "Y1"], to = ["X4", "Y1"], bottom = "1F土台", top = "2F梁", side = "-Y" }
"#;
    replace(&mut f, "floor-1.toml", "[walls]\n", own);
    let w = calc(&f);
    let message = &w.joints.undecided.iter().find(|u| u.item == "members.P1").unwrap().message;
    assert!(message.contains("SY1(X3 Y1)") && message.contains("SY5(X3 Y5)"), "{message}");
    assert!(w.joints.columns[0].iter().all(|c| c.at.concat() != "X3Y1"));
}

#[test]
fn a_brace_never_adds_to_the_hold_down() {
    // 90 角の片筋かい(3.0)の下端と、反対側の面材(2.5)が付く柱。差 0.5 と補正値 −2.0 の和は負になる
    let mut f = sample();
    replace(
        &mut f,
        "project.toml",
        "\nC = { type",
        r#"
D = { type = "timber-brace", arrangement = "single", size = [90, 90] }
C = { type"#,
    );
    replace(
        &mut f,
        "floor-1.toml",
        r#"W3 = { spec = "A", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台", top = "2F梁", side = "+Y" }
W9 = { spec = "B""#,
        r#"W3 = { spec = "A", from = ["X2", "Y5"], to = ["X4", "Y5"], bottom = "1F土台", top = "2F梁", side = "+Y" }
W9 = { spec = "D""#,
    );
    let w = calc(&f);
    let term = &at(&w, 1, "X2Y5").checks[0].term;
    near(term.correction, -2.0);
    near(term.a, 0.0);
    near(n(&w, 1, "X2Y5", X), -0.35);
    assert!(w.joints.assumptions.iter().any(|a| a.contains("(A)が負になる所")));
}

#[test]
fn a_cantilever_blocks_the_only_support() {
    // 1階の X5Y1 の柱をなくすと、2階の X5Y1 の柱を受ける梁は、X方向もY方向も片側だけで支えられる
    let mut f = sample();
    replace(
        &mut f,
        "floor-1.toml",
        r#"C2 = { role = "柱", from = ["X5", "Y1", "1F土台"]"#,
        r#"C2 = { role = "柱", from = ["X5", "Y1", "2F梁"]"#,
    );
    let floor = f.get_mut("floor-1.toml").unwrap();
    *floor = floor
        .lines()
        .filter(|l| !l.starts_with("W2 ") && !l.starts_with("W7 "))
        .map(|l| format!("{l}\n"))
        .collect();
    let w = calc(&f);
    let messages: Vec<&str> = w.joints.undecided.iter().map(|u| u.message.as_str()).collect();
    assert!(
        messages.iter().any(|m| m.contains("引抜き力を受ける1階の柱 C10(X5 Y2) C6(X4 Y1) の接合部")),
        "{messages:?}"
    );
    assert!(messages.iter().any(|m| m.contains("Y方向の耐力壁に沿う")), "{messages:?}");
    // 引抜き力の一部しか見ていない結果は出さない
    assert!(w.joints.columns[0].iter().all(|c| !["X4Y1", "X5Y2"].contains(&c.at.concat().as_str())));
    // その真上の2階の柱脚も、2階だけで決まる弱い接合方法を出さない
    assert_eq!((ends(&w, 2, "X4Y1"), ends(&w, 2, "X5Y2")), (["ろ", "?"], ["ろ", "?"]));
    assert_eq!(ends(&w, 2, "X2Y1"), ["ろ", "は"]);
    assert!(!w.joints.ok);
}

#[test]
fn the_lean_of_a_brace_changes_the_pull() {
    // 見本の片筋かいの下端を、出隅の側にする
    let w = calc(&edited("floor-1.toml", r#"foot = "to""#, r#"foot = "from""#));
    near(n(&w, 1, "X1Y5", X), 4.2);
    near(n(&w, 1, "X2Y5", X), 2.15);
}

#[test]
fn a_column_between_grid_lines_is_named_by_its_offset() {
    let mut f = sample();
    for (file, column, wall) in [("floor-1.toml", "C5 = ", "W1 = "), ("floor-2.toml", "C25 = ", "W21 = ")] {
        let text = f.get_mut(file).unwrap();
        let moved = |l: &str| {
            if l.starts_with(column) {
                l.replace("section =", "offset = [455, 0, 0], section =")
            } else if l.starts_with(wall) {
                l.replace(r#"to = ["X2", "Y1"]"#, r#"to = { at = ["X2", "Y1"], offset = [455, 0] }"#)
            } else {
                l.into()
            }
        };
        *text = text.lines().map(|l| moved(l) + "\n").collect();
    }
    let w = calc(&f);
    assert_eq!(at(&w, 1, "X2+455Y1").checks[0].upper[0].at, ["X2+455", "Y1"]);
    near(n(&w, 1, "X2+455Y1", X), 0.9);
}

//! 屋外の耐力壁。柱と上下の横架材に囲まれていれば、屋内の壁と同じように数える。期待値は手計算による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, WallQuantity, analyze};
use bd_model::Direction::{self, X, Y};
use common::sample;

/// 見本の東の外に、X5 から 0.91 m 離して柱を3本立て、土台と梁でつなぎ、面材(2.5倍)の壁を2枚付けたポーチ。
/// 1行は、部材か壁の1件
const PORCH: [&str; 11] = [
    r#"PA = { role = "柱", from = ["X5", "Y1", "1F土台"], to = ["X5", "Y1", "2F梁"], offset = [910, 0, 0], section = "120x120" }"#,
    r#"PB = { role = "柱", from = ["X5", "Y2", "1F土台"], to = ["X5", "Y2", "2F梁"], offset = [910, 0, 0], section = "120x120" }"#,
    r#"PC = { role = "柱", from = ["X5", "Y3", "1F土台"], to = ["X5", "Y3", "2F梁"], offset = [910, 0, 0], section = "120x120" }"#,
    r#"SX = { role = "土台", from = ["X5", "Y1", "1F土台"], to = { at = ["X5", "Y1", "1F土台"], offset = [910, 0, 0] }, alignment = "top", section = "120x120" }"#,
    r#"SY = { role = "土台", from = ["X5", "Y1", "1F土台"], to = ["X5", "Y3", "1F土台"], offset = [910, 0, 0], alignment = "top", section = "120x120" }"#,
    r#"BX = { role = "床大梁", from = ["X5", "Y1", "2F梁"], to = { at = ["X5", "Y1", "2F梁"], offset = [910, 0, 0] }, alignment = "top", section = "120x180" }"#,
    r#"BY = { role = "床大梁", from = ["X5", "Y1", "2F梁"], to = ["X5", "Y3", "2F梁"], offset = [910, 0, 0], alignment = "top", section = "120x180" }"#,
    r#"BZ = { role = "床大梁", from = ["X5", "Y3", "2F梁"], to = { at = ["X5", "Y3", "2F梁"], offset = [910, 0, 0] }, alignment = "top", section = "120x180" }"#,
    "[walls]",
    r#"ZX = { spec = "A", from = ["X5", "Y1"], to = { at = ["X5", "Y1"], offset = [910, 0] }, bottom = "1F土台", top = "2F梁", side = "-Y" }"#,
    r#"ZY = { spec = "A", from = ["X5", "Y1"], to = ["X5", "Y2"], offset = [910, 0, 0], bottom = "1F土台", top = "2F梁", side = "+X" }"#,
];

/// ポーチの `from` を `to` に書き換えて、見本に足す
fn porch(from: &str, to: &str) -> Files {
    let rows = PORCH.join("\n");
    assert!(from.is_empty() || rows.matches(from).count() == 1, "{from}");
    let rows = if from.is_empty() { rows } else { rows.replace(from, to) };
    let (members, walls) = rows.split_once("[walls]\n").unwrap();
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("[members]\n", &format!("[members]\n{members}"));
    *t = t.replace("[walls]\n", &format!("[walls]\n{walls}\n"));
    f
}

fn ok(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

fn stops(f: &Files) -> Vec<(String, String)> {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
    a.stops.into_iter().map(|s| (s.item, s.message)).collect()
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} と {b}");
}

/// 存在壁量と、端の側端部分に入る。必要壁量は変わらない
#[test]
fn framed_walls_outside_are_counted() {
    let (before, after) = (ok(&sample()), ok(&porch("", "")));
    for (direction, side) in [(X, 0), (Y, 1)] {
        let of = |w: &WallQuantity| {
            let j = w.judgements.iter().find(|j| j.storey == 1 && j.direction == direction).unwrap();
            let x = w.balances.iter().find(|x| x.storey == 1 && x.direction == direction).unwrap();
            (j.required.0, j.existing.0, x.checks[0].existing.map(|v| v.0))
        };
        let (old, new) = (of(&before), of(&after));
        near(new.0, old.0);
        // 91 cm × 2.5
        near(new.1, old.1 + 227.5);
        near(new.2[side], old.2[side] + 227.5);
        near(new.2[1 - side], old.2[1 - side]);
    }
    let told = |w: &WallQuantity| {
        w.assumptions.iter().any(|a| a.starts_with("壁 ZX、ZY は、屋内の範囲に接していない"))
    };
    assert!(told(&after) && !told(&before));
}

/// まわりに屋内のない柱は、梁が両側へ続くかどうかで、出隅か平部かが決まる
#[test]
fn posts_outside_take_their_corner_from_the_beams() {
    let check = |f: &Files, place: &str, direction: Direction, is_corner: bool, n: f64, symbol: &str| {
        let w = ok(f);
        let c = w.joints.columns[0].iter().find(|c| c.at.concat() == place).unwrap();
        assert_eq!((c.is_corner, c.has_storey_above), (is_corner, false), "{place}");
        near(c.checks.iter().find(|c| c.direction == direction).unwrap().n, n);
        assert_eq!(c.foot.unwrap().symbol, Some(symbol), "{place}");
    };
    let f = porch("", "");
    // 2.5 × 0.8 − 0.4 と、2.5 × 0.5 − 0.6
    check(&f, "X5+910Y1", X, true, 1.6, "ほ");
    check(&f, "X5+910Y1", Y, true, 1.6, "ほ");
    check(&f, "X5+910Y2", Y, false, 0.65, "ろ");
    // 梁が Y2 の柱で終われば、その柱が端になる
    let row = PORCH.iter().find(|l| l.starts_with("BY")).unwrap();
    let short = porch(row, &row.replace("Y3", "Y2"));
    check(&short, "X5+910Y2", Y, true, 1.6, "ほ");
}

/// 短い延びと、天端の高さが違う梁では、柱の両側へ続くとみなさない
#[test]
fn stubs_and_stepped_beams_leave_a_corner() {
    let corner = |f: &Files, place: &str| {
        let w = ok(f);
        w.joints.columns[0].iter().find(|c| c.at.concat() == place).unwrap().is_corner
    };
    let row = PORCH.iter().find(|l| l.starts_with("BY")).unwrap();
    let from = r#"from = ["X5", "Y1", "2F梁"]"#;
    let to = r#"to = ["X5", "Y3", "2F梁"]"#;
    assert!(row.contains(from) && row.contains(to));
    // 隅の柱より 200 mm 延ばした木鼻
    let nose = row.replace(from, r#"from = { at = ["X5", "Y1", "2F梁"], offset = [0, -200, 0] }"#);
    assert!(corner(&porch(row, &nose), "X5+910Y1"));
    // Y2 から先の梁を 150 mm 下げる
    let near = row.replace(to, r#"to = ["X5", "Y2", "2F梁"]"#);
    let split = |level: &str| {
        let far = row.replace("BY =", "BW =").replace(from, r#"from = ["X5", "Y2", "2F梁"]"#);
        let mut f = porch(row, &format!("{near}\n{}", far.replace("2F梁", level)));
        let t = f.get_mut("frame.toml").unwrap();
        *t = t.replace("[layers]\n", "\"2F段差\" = { base = \"2F梁\", offset = -150 }\n[layers]\n");
        *t = t.replace(r#"beam_level = "2F梁""#, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
        f
    };
    assert!(!corner(&split("2F梁"), "X5+910Y2"));
    assert!(corner(&split("2F段差"), "X5+910Y2"));
}

/// 柱の近くで継いだ梁も、上下に継いだ柱の上の梁も、柱の両側へ続くとみなす
#[test]
fn joined_beams_and_columns_do_not_make_a_corner() {
    let is_corner = |f: &Files| {
        let w = ok(f);
        w.joints.columns[0].iter().find(|c| c.at.concat() == "X5+910Y2").unwrap().is_corner
    };
    let row = |id: &str| *PORCH.iter().find(|l| l.starts_with(id)).unwrap();
    let beam = row("BY");
    for off in [-150, 150] {
        let joint = format!("{{ at = [\"X5\", \"Y2\", \"2F梁\"], offset = [0, {off}, 0] }}");
        let first = beam.replace(r#"to = ["X5", "Y3", "2F梁"]"#, &format!("to = {joint}"));
        let second = beam
            .replace("BY =", "BW =")
            .replace(r#"from = ["X5", "Y1", "2F梁"]"#, &format!("from = {joint}"));
        assert!(!is_corner(&porch(beam, &format!("{first}\n{second}"))), "{off}");
    }
    // 柱の外の面にそろえて、芯をずらした梁
    assert!(!is_corner(&porch(beam, &beam.replace("offset = [910, 0, 0]", "offset = [917.5, 0, 0]"))));
    let post = row("PB");
    let joint = r#"{ at = ["X5", "Y2", "1F土台"], offset = [0, 0, 900] }"#;
    let lower = post.replace(r#"to = ["X5", "Y2", "2F梁"]"#, &format!("to = {joint}"));
    let upper =
        post.replace("PB =", "PD =").replace(r#"from = ["X5", "Y2", "1F土台"]"#, &format!("from = {joint}"));
    assert!(!is_corner(&porch(post, &format!("{lower}\n{upper}"))));
    assert!(!is_corner(&porch(post, &format!("{upper}\n{lower}"))));
}

/// 上下のどちらかに横架材がなければ止まる
#[test]
fn walls_outside_without_beams_are_stopped() {
    let without = |id: &str| {
        let row = PORCH.iter().find(|l| l.starts_with(id)).unwrap();
        stops(&porch(&format!("{row}\n"), ""))
    };
    for (id, wall, end) in [
        ("SX", "walls.ZX", "あり、下端に"),
        ("BX", "walls.ZX", "あり、上端に"),
        ("SY", "walls.ZY", "あり、下端に"),
        ("BY", "walls.ZY", "あり、上端に"),
    ] {
        let s = without(id);
        assert!(s.len() == 1 && s[0].0 == wall && s[0].1.contains(end), "{id} {s:?}");
    }
    // 壁の途中で終わる梁と、高さの違う梁
    let end = r#"{ at = ["X5", "Y1", "2F梁"], offset = [910, 0, 0] }"#;
    for other in [
        r#"{ at = ["X5", "Y1", "2F梁"], offset = [700, 0, 0] }"#,
        r#"{ at = ["X5", "Y1", "2F梁"], offset = [910, 0, 0] }, offset = [0, 0, -400]"#,
    ] {
        let s = stops(&porch(end, other));
        assert!(s.len() == 1 && s[0].0 == "walls.ZX" && s[0].1.contains("上端に"), "{s:?}");
    }
}

/// 柱の面で止めた梁や、途中で継いだ梁でもよい
#[test]
fn beams_may_stop_at_the_columns_or_be_joined() {
    let row = PORCH.iter().find(|l| l.starts_with("BX")).unwrap();
    let beam = |id: &str, from: u32, to: u32| {
        let at = |x| format!("{{ at = [\"X5\", \"Y1\", \"2F梁\"], offset = [{x}, 0, 0] }}");
        format!(
            "{id} = {{ role = \"床大梁\", from = {}, to = {}, alignment = \"top\", section = \"120x180\" }}",
            at(from),
            at(to)
        )
    };
    ok(&porch(row, &beam("BX", 60, 850)));
    ok(&porch(row, &[beam("BX", 0, 400), beam("BW", 400, 910)].join("\n")));
    let s = stops(&porch(row, &[beam("BX", 0, 400), beam("BW", 410, 910)].join("\n")));
    assert_eq!(s[0].0, "walls.ZX");
    // 梁まで届かない柱は、梁のすき間を埋めない
    let stub = |top: &str| {
        format!(
            "PS = {{ role = \"柱\", from = {{ at = [\"X5\", \"Y1\", \"1F土台\"], offset = [460, 0, 0] }}, to = {{ at = [\"X5\", \"Y1\", {top}], offset = [460, 0, 0] }}, section = \"120x120\" }}"
        )
    };
    let split = |post: String| porch(row, &[beam("BX", 0, 400), beam("BW", 520, 910), post].join("\n"));
    ok(&split(stub("\"2F梁\"")));
    let s = stops(&split(
        stub("\"1F土台\"").replace("offset = [460, 0, 0] }, section", "offset = [460, 0, 1000] }, section"),
    ));
    assert_eq!(s[0].0, "walls.ZX");
}

/// 柱の外の面にそろえて芯をずらした梁でもよい。途中の高さを横切る梁があれば止まる
#[test]
fn beams_may_be_off_the_centre_but_not_cross_the_wall() {
    let row = PORCH.iter().find(|l| l.starts_with("BX")).unwrap();
    ok(&porch(row, &row.replace("alignment", "offset = [0, -7.5, 0], alignment")));
    let crossing = row.replace("BX =", "BW =").replace("2F梁", "2F段差");
    let mut f = porch(row, &format!("{row}\n{crossing}"));
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("[layers]\n", "\"2F段差\" = { base = \"2F梁\", offset = -400 }\n[layers]\n");
    *t = t.replace(r#"beam_level = "2F梁""#, r#"beam_level = "2F梁", other_beam_levels = ["2F段差"]"#);
    let s = stops(&f);
    assert!(s.len() == 1 && s[0].0 == "walls.ZX" && s[0].1.contains("横切って"), "{s:?}");
}

/// 柱 PA、PB、PC と外壁の芯で囲まれた、0.91 m × 1.82 m のポーチの床
const FLOOR: &str = r#"PF = { role = "ポーチ", dead_load = "合板24", outline = [["X5", "Y1", "1F土台"], { at = ["X5", "Y1", "1F土台"], offset = [910, 0, 0] }, { at = ["X5", "Y3", "1F土台"], offset = [910, 0, 0] }, ["X5", "Y3", "1F土台"]] }"#;

/// ポーチの床 `floor` を、ポーチの骨組みに足す
fn with_floor(floor: &str) -> Files {
    let mut f = porch("", "");
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replacen("\nF1 = ", &format!("\n{floor}\nF1 = "), 1);
    assert!(t.contains(floor));
    f
}

/// 長方形と仮定する集計に替える
fn as_rectangle(mut f: Files) -> Files {
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
    f
}

/// 1階の床面積に入り、四分割法の端はポーチの端になる。存在壁量は変わらない。期待値は scripts/hand_calc.py による
#[test]
fn a_porch_is_part_of_the_first_floor() {
    let (before, after) = (ok(&porch("", "")), ok(&with_floor(FLOOR)));
    near(before.floor_areas[0].area.0, 13.2496);
    near(after.floor_areas[0].area.0, 14.9058);
    near(after.floor_areas[1].area.0, 13.2496);
    for (a, b) in before.judgements.iter().zip(&after.judgements) {
        // 実荷重では、地盤が受けるポーチの床の重さを入れないので、階の必要壁量は変わらない
        near(a.required.0, b.required.0);
        near(a.existing.0, b.existing.0);
    }
    let x = after.balances.iter().find(|x| x.storey == 1 && x.direction == Y).unwrap();
    near(x.sides[0].area.0, 4.1405);
    near(x.sides[1].area.0, 2.4843);
    near(x.sides[0].required.0, 227.057613);
    near(x.sides[1].required.0, 136.234568);
    assert!(after.assumptions.iter().any(|a| a.starts_with("ポーチ PF の 1.66 m² を")));
    let left = |w: &WallQuantity| w.assumptions.iter().any(|a| a.contains("のそばの屋外は、床面積に入れて"));
    assert!(left(&before) && !left(&after));
    // 屋外の判定は変わらない
    for (a, b) in before.joints.columns[0].iter().zip(&after.joints.columns[0]) {
        assert_eq!((a.is_corner, a.n), (b.is_corner, b.n));
    }
}

/// 長方形と仮定する集計では、床面積にも、床面積あたりの重さにも入り、必要壁量が増える
#[test]
fn a_porch_adds_to_the_rectangle() {
    let required = |f: Files| {
        let w = ok(&as_rectangle(f));
        // 風圧力に対する値と比べる前の、地震力に対する値
        w.balances[0].sides[0].per_area * w.floor_areas[0].area.0
    };
    near(required(porch("", "")), 516.7344);
    near(required(with_floor(FLOOR)), 551.5146000000001);
}

/// 角に柱がない所、屋内、1階でない層には書けない
#[test]
fn a_porch_is_held_by_columns() {
    let s = stops(&with_floor(&FLOOR.replace("910", "1000")));
    assert!(s.len() == 2 && s.iter().all(|s| s.0 == "surfaces.PF" && s.1.contains("X5+1000")), "{s:?}");
    // 2枚に分けても、つながっていれば、間の角に柱は要らない
    let half = |y: &str, other: &str| {
        let at = |y: &str, x: u32| {
            let off = if y == "Y2" { 300 } else { 0 };
            format!("{{ at = [\"X5\", \"{y}\", \"1F土台\"], offset = [{x}, {off}, 0] }}")
        };
        let corners = [at(y, 0), at(y, 910), at(other, 910), at(other, 0)].join(", ");
        format!("P{y} = {{ role = \"ポーチ\", dead_load = \"合板24\", outline = [{corners}] }}")
    };
    let w = ok(&with_floor(&format!("{}\n{}", half("Y1", "Y2"), half("Y2", "Y3"))));
    near(w.floor_areas[0].area.0, 14.9058);
    assert_eq!(stops(&with_floor(&half("Y1", "Y2"))).len(), 1);

    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("F1 = { role = \"床\"", "F1 = { role = \"ポーチ\"");
    assert!(!stops(&f).is_empty());
    let s = stops(&with_floor(&FLOOR.replace("1F土台", "2F梁")));
    assert!(s.iter().any(|s| s.0 == "surfaces.PF" && s.1.contains("1階の床の層にだけ")), "{s:?}");
    // 柱があっても、屋外を床とは書けない
    let s = stops(&with_floor(&FLOOR.replace("ポーチ", "床")));
    assert!(s.iter().any(|s| s.0 == "surfaces.PF" && s.1.contains("role をポーチに")), "{s:?}");
}

/// 柱が負担する床面積は、ポーチも合わせて割り振る
#[test]
fn a_porch_is_shared_among_columns() {
    let mut f = with_floor(FLOOR);
    for t in f.values_mut() {
        for id in ["PA", "PB", "PC"] {
            *t = t.replace(
                &format!("{id} = {{ role = \"柱\", "),
                &format!("{id} = {{ role = \"柱\", material = \"すぎ無等級\", "),
            );
        }
    }
    let w = ok(&f);
    let c = w.columns.unwrap();
    assert!(c.undecided.is_empty(), "{:?}", c.undecided);
    let areas = c.load_areas.unwrap();
    near(areas[0].cells.iter().map(|c| c.area.0).sum::<f64>(), 14.9058);
    let post = areas[0].cells.iter().find(|c| (c.position.x.0, c.position.y.0) == (4550.0, 910.0)).unwrap();
    // 芯から 455 mm までと、上下の柱との中間まで
    near(post.area.0, 0.455 * 0.91);
    let wall = areas[0].cells.iter().find(|c| (c.position.x.0, c.position.y.0) == (3640.0, 910.0)).unwrap();
    assert!(post.is_outer && wall.is_outer);
}

/// 建物を囲むポーチは、本当の角にだけ柱が要る。角の柱が階の高さの中央を通らなければ、柱と数えない
#[test]
fn only_real_corners_need_a_full_post() {
    let around = |height: u32| {
        let at = |x: i32, y: i32, z: u32| {
            format!("{{ at = [\"X1\", \"Y1\", \"1F土台\"], offset = [{x}, {y}, {z}] }}")
        };
        let post = |id: &str, x, y| {
            let (from, to) = (at(x, y, 0), at(x, y, height));
            format!("{id} = {{ role = \"柱\", from = {from}, to = {to}, section = \"120x120\" }}")
        };
        let face = |id: &str, [x0, x1]: [i32; 2], [y0, y1]: [i32; 2]| {
            let corners = [at(x0, y0, 0), at(x1, y0, 0), at(x1, y1, 0), at(x0, y1, 0)].join(", ");
            format!("{id} = {{ role = \"ポーチ\", dead_load = \"合板24\", outline = [{corners}] }}")
        };
        let (low, high) = (-910, 4550);
        let posts =
            [post("Q1", low, low), post("Q2", high, low), post("Q3", high, high), post("Q4", low, high)];
        let faces = [
            face("V1", [low, high], [low, 0]),
            face("V2", [low, high], [3640, high]),
            face("V3", [low, 0], [0, 3640]),
            face("V4", [3640, high], [0, 3640]),
        ];
        let mut f = sample();
        let t = f.get_mut("floor-1.toml").unwrap();
        *t = t.replace("[members]\n", &format!("[members]\n{}\n", posts.join("\n")));
        *t = t.replacen("\nF1 = ", &format!("\n{}\nF1 = ", faces.join("\n")), 1);
        f
    };
    let a = analyze(&around(2800));
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    near(a.wall_quantity.unwrap().floor_areas[0].area.0, 5.46 * 5.46);
    // 開いているのが正しいので、すき間として知らせない
    assert!(a.building.unwrap().enclosure.unwrap().floors.iter().all(|f| f.opening.is_none()));
    let s = analyze(&around(300)).stops;
    assert!(s.len() == 4 && s.iter().all(|s| s.message.contains("1階の柱がなく")), "{s:?}");
}

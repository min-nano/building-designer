//! 部材の下端と上端。階の途中で終わる部材と、階をまたぐ部材を確かめる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Analysis, Files, Timestamp, analyze, ifc};
use common::{edited, rectangle, sample, with_sections};

/// 横架材の天端(設計GLから)
const TOPS: [f64; 3] = [522.0, 3322.0, 6022.0];

/// 見本の1階のファイルの表に、部材を書き足す
fn with(columns: &str, walls: &str) -> Files {
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t
        .replace("[members]\n", &format!("[members]\n{columns}\n"))
        .replace("[walls]\n", &format!("[walls]\n{walls}\n"));
    f
}

/// 材軸の下と上の高さ
fn heights(a: &Analysis, item: &str) -> [f64; 2] {
    let b = a.bars.iter().find(|b| b.item == item).unwrap_or_else(|| panic!("{item} {:?}", a.diagnostics));
    [b.start[2], b.end[2]]
}

fn messages(f: &Files) -> Vec<String> {
    analyze(f).diagnostics.iter().map(|d| d.message.clone()).collect()
}

#[test]
fn a_column_ends_where_it_is_written() {
    let columns = r#"P1 = { role = "柱", from = ["X2", "Y3", "1F土台"], to = ["X2", "Y3", "RFL"], section = "120x120" }
P2 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"], section = "120x120" }
P3 = { role = "柱", from = { at = ["X4", "Y3", "2F梁"], offset = [0, 0, -300] }, to = { at = ["X4", "Y3", "RFL"], offset = [0, 0, -450] }, section = "120x120" }"#;
    let a = analyze(&with(columns, ""));
    // P1 の上には横架材がない。P2 は床大梁 G5(せい 270)の下で止まる
    assert_eq!(heights(&a, "members.P1"), [TOPS[0], TOPS[2]]);
    assert_eq!(heights(&a, "members.P2"), [TOPS[0], TOPS[1] - 270.0]);
    assert_eq!(heights(&a, "members.P3"), [TOPS[1] - 300.0, TOPS[2] - 450.0]);
    let text = ifc(&with(columns, ""), Timestamp { unix_seconds: 0 }).unwrap();
    assert!(text.contains("'EndStorey',$,IFCLABEL('RFL')") && text.contains("'EndStorey',$,IFCLABEL('2FL')"));
}

/// 柱は床大梁 G5(せい 270)の下で止まる。長さが残らなければ誤りにし、壊れた形を書き出さない
#[test]
fn a_column_needs_length_below_the_beam() {
    let short = |down: f64| {
        let from = format!(r#"{{ at = ["X3", "Y3", "2F梁"], offset = [0, 0, -{down}] }}"#);
        with(
            &format!(
                r#"P1 = {{ role = "柱", from = {from}, to = ["X3", "Y3", "2F梁"], section = "120x120" }}"#
            ),
            "",
        )
    };
    for down in [200.0, 270.0] {
        let f = short(down);
        let m = messages(&f);
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].starts_with("members.P1: ") && m[0].contains("部材が残りません"), "{m:?}");
        assert!(ifc(&f, Timestamp { unix_seconds: 0 }).is_err());
    }
    let f = short(300.0);
    assert_eq!(heights(&analyze(&f), "members.P1"), [TOPS[1] - 300.0, TOPS[1] - 270.0]);
    assert!(!ifc(&f, Timestamp { unix_seconds: 0 }).unwrap().contains("(NaN"));
}

#[test]
fn a_beam_can_be_lowered() {
    let g5 = r#"from = ["X3", "Y1", "2F梁"], to = ["X3", "Y5", "2F梁"]"#;
    let f = edited("floor-2.toml", g5, &format!("{g5}, offset = [0, 0, -300]"));
    let a = analyze(&f);
    assert_eq!(heights(&a, "members.G5"), [TOPS[1] - 300.0 - 135.0; 2]);
}

/// Y3 通りの、1階から小屋までの通し柱2本
const TALL: &str = r#"P1 = { role = "柱", from = ["X2", "Y3", "1F土台"], to = ["X2", "Y3", "RFL"], section = "120x120" }
P2 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "RFL"], section = "120x120" }"#;

#[test]
fn only_walls_of_one_storey_are_counted() {
    let before = analyze(&sample()).wall_quantity.unwrap();
    assert!(before.uncounted.is_empty());
    let wall = |id: &str, bottom: &str, top: &str| {
        format!(
            "{id} = {{ spec = \"A\", from = [\"X2\", \"Y3\"], to = [\"X3\", \"Y3\"], bottom = {bottom}, top = {top}, side = \"+Y\" }}\n"
        )
    };
    // 腰壁、垂れ壁、階をまたぐ壁。どれも算入せず、id を知らせる
    for (bottom, top, z) in [
        (r#""1F土台""#, r#"{ level = "1F土台", offset = 900 }"#, [TOPS[0], TOPS[0] + 900.0]),
        (r#"{ level = "2F梁", offset = -600 }"#, r#""2F梁""#, [TOPS[1] - 600.0, TOPS[1]]),
        (r#""1F土台""#, r#""RFL""#, [TOPS[0], TOPS[2]]),
        (
            r#"{ level = "1F土台", offset = 1400 }"#,
            r#"{ level = "2F梁", offset = 1400 }"#,
            [TOPS[0] + 1400.0, TOPS[1] + 1400.0],
        ),
    ] {
        let f = with(TALL, &wall("Q1", bottom, top));
        let a = analyze(&f);
        let w = a.wall_quantity.as_ref().unwrap();
        assert_eq!(w.uncounted, ["Q1"], "{bottom} {top}");
        assert!(w.assumptions[0].contains("壁 Q1 は"));
        for (b, w) in before.judgements.iter().zip(&w.judgements) {
            assert_eq!(b.existing.0, w.existing.0);
        }
        let panel = a.bars.iter().find(|b| b.item == "walls.Q1").unwrap();
        let (middle, half) = (panel.start[2], panel.depth / 2.0);
        assert!((middle - half - z[0]).abs() < 1e-9 && (middle + half - z[1]).abs() < 1e-9);
        assert!(ifc(&f, Timestamp { unix_seconds: 0 }).is_ok());
    }
    // ほかのレベルからのずれで書いても、階の高さにそろえば算入する
    let a = analyze(&with(
        TALL,
        &wall("Q1", r#"{ level = "2F梁", offset = -2800 }"#, r#"{ level = "1F土台", offset = 2800 }"#),
    ));
    let w = a.wall_quantity.unwrap();
    assert!(w.uncounted.is_empty());
    assert_eq!(w.judgements[0].existing.0, before.judgements[0].existing.0 + 91.0 * 2.5);
    // 上下に並べた壁は、同じ面でも重なりにならない
    let stacked = wall("Q1", r#""1F土台""#, r#"{ level = "1F土台", offset = 900 }"#)
        + &wall("Q2", r#"{ level = "1F土台", offset = 900 }"#, r#""2F梁""#);
    assert!(messages(&with(TALL, &stacked)).is_empty());
    let stacked = wall("Q1", r#""1F土台""#, r#"{ level = "1F土台", offset = 900 }"#)
        + &wall("Q2", r#"{ level = "1F土台", offset = 800 }"#, r#""2F梁""#);
    assert!(messages(&with(TALL, &stacked))[0].contains("Q1 と同じ面で重なって"));
}

#[test]
fn a_wall_needs_columns_over_its_height() {
    let wall = r#"Q1 = { spec = "A", from = ["X2", "Y3"], to = ["X3", "Y3"], bottom = "1F土台", top = "RFL", side = "+Y" }"#;
    // 上下に継いだ柱でもよい
    let joined = TALL.replace(
        r#"P2 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "RFL"]"#,
        r#"P3 = { role = "柱", from = ["X3", "Y3", "2F梁"], to = ["X3", "Y3", "RFL"], section = "120x120" }
P2 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"]"#,
    );
    assert!(messages(&with(&joined, wall)).is_empty());
    let gap = joined.replace(
        r#"P3 = { role = "柱", from = ["X3", "Y3", "2F梁"]"#,
        r#"P3 = { role = "柱", from = { at = ["X3", "Y3", "2F梁"], offset = [0, 0, 300] }"#,
    );
    let short = TALL.replace(
        r#"role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "RFL"]"#,
        r#"role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"]"#,
    );
    for columns in [gap, short] {
        let m = messages(&with(&columns, wall));
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].contains("to の位置の柱が、壁の下端から上端まで続いていません"), "{m:?}");
    }
}

/// 床大梁 G5(せい 270)の下に納まらない壁は、つぶれた形を書き出さずに誤りにする
#[test]
fn a_wall_needs_height_below_the_beam() {
    let columns = TALL.replace("RFL", "2F梁");
    let low = |spec: &str, height: f64| {
        let rest = match spec {
            "N" | "A" => ", side = \"+Y\"",
            "B" => ", foot = \"from\"",
            _ => "",
        };
        let wall = format!(
            r#"Q1 = {{ spec = "{spec}", from = ["X2", "Y3"], to = ["X3", "Y3"], bottom = {{ level = "2F梁", offset = -{height} }}, top = "2F梁"{rest} }}"#
        );
        let mut f = with(&columns, &wall);
        let p = f.get_mut("project.toml").unwrap();
        *p = p.replace(
            "[wall_specs]\n",
            "[wall_specs]\nN = { type = \"plywood\", mount = \"inset\", thickness = 9, nail = \"CN50\", spacing = [75, 150] }\nK = { type = \"example-damper\" }\n",
        );
        f
    };
    // 真壁の面材は、梁の下に高さが残ればよい。筋かいは断面のせい 90、ダンパーは箱の高さ 300 も要る
    for (spec, short, enough) in [
        ("N", [200.0, 270.0], 300.0),
        ("B", [270.0, 350.0], 370.0),
        ("C", [270.0, 350.0], 370.0),
        ("K", [400.0, 570.0], 600.0),
    ] {
        for height in short {
            let f = low(spec, height);
            let m = messages(&f);
            assert_eq!(m.len(), 1, "{spec} {height} {m:?}");
            assert!(m[0].starts_with("walls.Q1: ") && m[0].contains("せい 270 mm を引くと"), "{m:?}");
            assert!(ifc(&f, Timestamp { unix_seconds: 0 }).is_err());
        }
        let f = low(spec, enough);
        assert!(messages(&f).is_empty(), "{spec} {:?}", messages(&f));
        assert!(!ifc(&f, Timestamp { unix_seconds: 0 }).unwrap().contains("(NaN"));
    }
    // 壁に沿うせい 120 の梁があれば、端の柱に直交する G5 のせいは関係しない。
    // G5 の幅が柱の面からはみ出すときは、その下に納まる高さが要る
    let beam = |id: &str, from: &str, to: &str| {
        format!(
            r#"{id} = {{ role = "床小梁", from = {from}, to = {to}, alignment = "top", section = "120x120" }}"#
        )
    };
    let deep = |from: &str, to: &str| beam("G7", from, to).replace("120x120", "150x390");
    let (x1, x2, x3) = (r#"["X1", "Y3", "2F梁"]"#, r#"["X2", "Y3", "2F梁"]"#, r#"["X3", "Y3", "2F梁"]"#);
    let half = r#"{ at = ["X2", "Y3", "2F梁"], offset = [300, 0, 0] }"#;
    let jointed = format!("{}\n{}", beam("G8", x3, half), beam("G9", x2, half));
    for (beams, width, fits) in [
        (beam("G9", x3, x1), 120, true),
        (jointed, 120, true),
        (beam("G9", x2, half), 120, true),
        // 柱の外面に寄せた、幅の狭い梁
        (
            beam("G9", x3, x1)
                .replace("section = \"120x120\"", "offset = [0, 7.5, 0], section = \"105x120\""),
            120,
            true,
        ),
        // 断面の中心で高さを書いた梁
        (
            beam("G9", x3, x1)
                .replace(r#"alignment = "top""#, r#"alignment = "center", offset = [0, 0, -60]"#),
            120,
            true,
        ),
        // 壁に沿う梁がなければ、端の柱に載る G5 を数える
        (String::new(), 120, false),
        // 壁の線の上で外へ延びる深い梁は関係しない。斜めに載る梁は、壁の側へはみ出すときだけ数える
        (format!("{}\n{}", beam("G8", x3, x2), deep(x2, r#"["X1", "Y3", "2F梁"]"#)), 120, true),
        (format!("{}\n{}", beam("G9", x3, x1), deep(x2, r#"["X3", "Y5", "2F梁"]"#)), 120, false),
        (
            format!(
                "{}\n{}",
                beam("G9", x3, x1),
                deep(x2, r#"["X1", "Y5", "2F梁"]"#).replace("150x390", "120x390")
            ),
            120,
            true,
        ),
        // 柱の面から面までで書いた梁
        (
            beam(
                "G9",
                r#"{ at = ["X2", "Y3", "2F梁"], offset = [60, 0, 0] }"#,
                r#"{ at = ["X3", "Y3", "2F梁"], offset = [-60, 0, 0] }"#,
            ),
            120,
            true,
        ),
        (beam("G9", x3, x1), 180, false),
    ] {
        let mut f = low("N", 250.0);
        let t = f.get_mut("floor-1.toml").unwrap();
        *t = t.replace("[members]\n", &format!("[members]\n{beams}\n"));
        let t = f.get_mut("floor-2.toml").unwrap();
        assert_eq!(t.matches("\"120x270\"").count(), 1);
        *t = t.replace("\"120x270\"", &format!("\"{width}x270\""));
        let sizes = [(105, 120), (150, 390), (120, 390), (180, 270)];
        let f = with_sections(f, &sizes.map(|(w, d)| rectangle(w, d)).join("\n"));
        let a = analyze(&f);
        let depth = a.bars.iter().find(|b| b.item == "walls.Q1").map(|b| b.depth);
        assert_eq!(depth, fits.then_some(250.0 - 120.0), "{beams} {width} {:?}", a.diagnostics);
    }
    // 柱の間に隙間のない短い壁
    let mut f = low("B", 200.0);
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace(r#"["X3", "Y3""#, r#"["X2", "Y3""#);
    *t = t.replace(r#"P2 = { role = "柱", "#, r#"P2 = { role = "柱", offset = [100, 0, 0], "#);
    *t =
        t.replace(r#"to = ["X2", "Y3"], bottom"#, r#"to = { at = ["X2", "Y3"], offset = [100, 0] }, bottom"#);
    *t = t.replace("[members]\n", &format!("[members]\n{}\n", deep(x1, x3)));
    let m = messages(&with_sections(f, &rectangle(150, 390)));
    assert!(m.len() == 1 && m[0].contains("せい 390 mm を引くと"), "{m:?}");
    // 上に横架材が載らない腰壁
    let f = low("K", 200.0);
    let wainscot = f["floor-1.toml"].replace(
        r#"bottom = { level = "2F梁", offset = -200 }, top = "2F梁""#,
        r#"bottom = "1F土台", top = { level = "1F土台", offset = 200 }"#,
    );
    let m = messages(&f.into_iter().chain([("floor-1.toml".to_string(), wainscot)]).collect());
    assert!(m.len() == 1 && m[0].contains("高さが、200 mm で、仕様 K"), "{m:?}");
    // 大壁の面材は横架材の天端から天端まで張るので、低くても形になる
    assert!(messages(&low("A", 200.0)).is_empty());
}

/// 3階建てでは、通し柱が何階までかを区別できる。この入力には3階の面がないので、壁量計算は止まる
#[test]
fn through_columns_are_told_apart_in_three_storeys() {
    let mut f = sample();
    let p = f.get_mut("project.toml").unwrap();
    *p = p.replace("height = 7.2 ", "height = 10.2 ");
    let r = f.get_mut("frame.toml").unwrap();
    *r = r
        .replace("[layers]\n", "\"3F梁\" = { height = 6022 }\n[layers]\n")
        .replace("RFL = { height = 6022 }", "RFL = { height = 8800 }")
        .replace("\"小屋\" = {", "\"3F床\" = { beam_level = \"3F梁\", floor_level = \"3F梁\" }\n\"小屋\" = {")
        .replace("upper_layer = \"小屋\"", "upper_layer = \"3F床\"")
        + r#"3F = { lower_layer = "3F床", upper_layer = "小屋", wind_area = { x = 1, y = 1 } }"#;
    for name in ["floor-1.toml", "floor-2.toml", "roof.toml"] {
        let t = f.get_mut(name).unwrap();
        *t = t.replace("\"RFL\"", "\"3F梁\"");
    }
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace(
        r#"C2 = { role = "柱", from = ["X5", "Y1", "1F土台"], to = ["X5", "Y1", "3F梁"]"#,
        r#"C2 = { role = "柱", from = ["X5", "Y1", "1F土台"], to = ["X5", "Y1", "RFL"]"#,
    );
    let a = analyze(&f);
    assert_eq!(heights(&a, "members.C1")[1], 6022.0 - 180.0);
    assert_eq!(heights(&a, "members.C2")[1], 8800.0);
    assert!(a.wall_quantity.is_none());
    assert!(a.stops[0].message.contains("3F の小屋梁面がありません"), "{:?}", a.stops);
}

/// 見本の1階のファイルに書き足した線材の、軸の両端
fn axis(a: &Analysis, id: &str) -> [[f64; 3]; 2] {
    let b = a.bars.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("{:?}", a.diagnostics));
    [b.start, b.end]
}

fn assert_near(got: [[f64; 3]; 2], expected: [[f64; 3]; 2]) {
    let near = got.iter().flatten().zip(expected.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(near, "{got:?} {expected:?}");
}

#[test]
fn an_inclined_member_keeps_its_line() {
    // X に 1820、Z に 2800 上がる部材を、中心と上面で押さえる
    let line = r#"from = ["X3", "Y3", "1F土台"], to = ["X5", "Y3", "2F梁"], section = "90x120""#;
    let members = format!(
        "S1 = {{ role = \"斜材\", alignment = \"center\", {line} }}\nS2 = {{ role = \"小屋梁\", alignment = \"top\", {} }}",
        line.replace("Y3", "Y4")
    );
    let a = analyze(&with_sections(with(&members, ""), &rectangle(90, 120)));
    // 上の端は、胴差 G2(幅 120)の面で切れる。線は書いた位置のまま
    let on_face = |x: f64| [x, 1820.0, TOPS[0] + (x - 1820.0) * 2800.0 / 1820.0];
    assert_near(axis(&a, "S1"), [on_face(1820.0), on_face(3580.0)]);
    // 上面から、材軸に直交して 60 mm 下がった所が中心
    let length = 1820f64.hypot(2800.0);
    let down = [2800.0 / length * 60.0, 0.0, -1820.0 / length * 60.0];
    let start = [1820.0 + down[0], 2730.0, TOPS[0] + down[2]];
    let end = [3580.0, 2730.0, start[2] + (3580.0 - start[0]) * 2800.0 / 1820.0];
    assert_near(axis(&a, "S2"), [start, end]);
    // 上から書いても、低い方の端から同じ形になる
    let turned = r#"S1 = { role = "斜材", alignment = "center", from = ["X5", "Y3", "2F梁"], to = ["X3", "Y3", "1F土台"], section = "90x120" }"#;
    assert_eq!(axis(&analyze(&with_sections(with(turned, ""), &rectangle(90, 120))), "S1"), axis(&a, "S1"));
}

/// 同じ形でも、柱とみなすかどうかは role で決まる
#[test]
fn the_role_decides_what_counts_as_a_column() {
    let post = "C5 = { role = \"柱\"";
    let m = messages(&edited("floor-1.toml", post, "C5 = { role = \"斜材\""));
    assert!(m.iter().any(|m| m.contains("walls.W1: to の位置に柱がありません")), "{m:?}");

    let member = |role: &str| {
        with(
            &format!(
                "S1 = {{ role = \"{role}\", from = [\"X3\", \"Y3\", \"1F土台\"], to = [\"X4\", \"Y3\", \"2F梁\"], alignment = \"center\", section = \"120x120\" }}"
            ),
            "",
        )
    };
    let before = analyze(&sample()).wall_quantity.unwrap();
    for (role, class, note) in [
        ("柱", "IFCCOLUMN", "傾いた柱 S1 は"),
        ("斜材", "IFCMEMBER", "斜材 S1 は"),
        ("床小梁", "IFCBEAM", ""),
    ] {
        let f = member(role);
        let w = analyze(&f).wall_quantity.unwrap();
        // 役割を変えても、壁量の値は変わらない
        assert_eq!(w.judgements[0].existing.0, before.judgements[0].existing.0);
        let notes = w.assumptions.iter().filter(|a| a.contains("S1")).count();
        assert_eq!(notes, usize::from(!note.is_empty()));
        assert!(w.assumptions.iter().any(|a| a.starts_with(note)), "{role}");
        let count = |f: &Files| {
            let text = ifc(f, Timestamp { unix_seconds: 0 }).unwrap();
            text.matches(&format!("={class}(")).count()
        };
        assert_eq!(count(&f), count(&sample()) + 1, "{role}");
    }
}

#[test]
fn an_inclined_column_is_drawn_at_its_lowest_point_of_the_storey() {
    // 1階から小屋まで X に 1820 傾く柱。幅は傾く向きに直交する
    let f = with(
        r#"S1 = { role = "柱", from = ["X2", "Y3", "1F土台"], to = ["X4", "Y3", "RFL"], alignment = "center", section = "90x120" }"#,
        "",
    );
    let b = analyze(&with_sections(f, &rectangle(90, 120))).building.unwrap();
    let on = |storey| {
        let mut found = b.columns_on_plan(storey).filter(|(at, _)| at.y.0 == 1820.0 && at.x.0 > 0.0);
        let (at, shape) = found.next().unwrap();
        (at.x.0, shape.bounds().map(|s| s.0))
    };
    assert_eq!(on(0), (910.0, [120.0, 90.0]));
    let (x, _) = on(1);
    assert!((x - (910.0 + 1820.0 * 2800.0 / 5500.0)).abs() < 1e-9);
}

/// 斜めの梁の下でも、柱は梁の下で止まる。立体が重なるかで決めるので、柱の芯が梁の線から少しずれていてもよい
#[test]
fn a_column_stops_under_a_diagonal_beam() {
    let beam = r#"G9 = { role = "床小梁", from = ["X1", "Y1", "2F梁"], to = ["X5", "Y4", "2F梁"], alignment = "top", section = "120x240" }"#;
    for offset in ["\"910/3\"", "303.333", "304"] {
        let column = format!(
            r#"P1 = {{ role = "柱", from = ["X2", "Y2", "1F土台"], to = ["X2", "Y2", "2F梁"], offset = [{offset}, 0, 0], section = "120x120" }}"#
        );
        let f = with(&format!("{beam}\n{column}"), "");
        assert_eq!(heights(&analyze(&f), "members.P1"), [TOPS[0], TOPS[1] - 240.0], "{offset}");
    }
}

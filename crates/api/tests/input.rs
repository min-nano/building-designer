//! 入力の誤りは、ファイル名と行番号を付けて知らせる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::analyze;
use common::{edited, sample};

/// 誤りが1件だけ出て、その行と文が合うこと
fn one(files: &bd_api::Files, file: &str, line_has: &str, message_has: &str) {
    let a = analyze(files);
    assert_eq!(a.diagnostics.len(), 1, "{:?}", a.diagnostics);
    let d = &a.diagnostics[0];
    assert_eq!(d.file, file);
    let line = files[file].lines().nth(d.line - 1).unwrap();
    assert!(line.contains(line_has), "{}行目: {line}", d.line);
    assert!(d.message.contains(message_has), "{}", d.message);
    assert!(a.building.is_none() && a.wall_quantity.is_none());
}

#[test]
fn points_at_the_wrong_line() {
    for (file, from, to, message) in [
        ("project.toml", "roof = 0.95", "rooof = 0.95", ""),
        ("project.toml", "co = 0.2 ", "co = 2.0 ", "範囲外"),
        ("project.toml", "co = 0.2 ", "co = nan ", "数値"),
        ("project.toml", "height = 7.2", "height = 5.0", "軒高"),
        ("project.toml", "format = 1", "format = 2", "形式"),
        ("frame.toml", "eaves = 6022", "eaves = 4000", "階高"),
        ("frame.toml", "X5 = 3640", "X5 = 3640, X6 = 3000", "小さい順"),
        ("floor-1.toml", r#"C9 = { at = "X1 Y3""#, r#"C9 = { at = "X9 Y3""#, "X9"),
        ("floor-1.toml", r#"C9 = { at = "X1 Y3""#, r#"C9 = { at = "X1+abc Y3""#, "ずれ"),
        (
            "floor-1.toml",
            r#"C9 = { at = "X1 Y3", size"#,
            r#"C9 = { at = "X1 Y3", sise = 1, size"#,
            "知らない項目",
        ),
        ("floor-1.toml", r#"C11 = { at = "X5 Y4""#, r#"C11 = { at = "X5 Y1""#, "同じ位置"),
        (
            "floor-1.toml",
            r#"W7 = { spec = "A", from = "X5 Y1", to = "X5 Y2""#,
            r#"W7 = { spec = "A", from = "X5 Y1", to = "X4 Y2""#,
            "斜め",
        ),
        ("floor-1.toml", r#"foot = "to""#, r#"foot = "left""#, "\"to\""),
        ("floor-1.toml", r#", foot = "to""#, "", "\"to\""),
        ("floor-1.toml", r#"from = "X5 Y4", to = "X5 Y5""#, r#"from = "X5 Y2", to = "X5 Y5""#, "途中に柱"),
        (
            "floor-2.toml",
            r#"W2 = { spec = "A", from = "X4 Y1""#,
            r#"W2 = { spec = "A", from = "X1 Y1""#,
            "重なって",
        ),
        (
            "floor-2.toml",
            r#"C5 = { at = "X2 Y1", size = [120, 120] }"#,
            r#"C5 = { at = "X2 Y1", size = [120, 120], through = true }"#,
            "通し柱は1階",
        ),
        ("roof.toml", r#"R1 = { kind = "軒桁""#, r#"R1 = { kind = "けた""#, "どれか"),
        ("roof.toml", "[beams]", "[beams", "TOML"),
    ] {
        let f = edited(file, from, to);
        if message.is_empty() {
            // つづりの間違いは「知らない項目」と「足りない項目」の2件になる
            let a = analyze(&f);
            let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
            assert!(m.iter().any(|m| m.contains("loads.roof がありません")), "{m:?}");
            assert!(m.iter().any(|m| m.contains("loads.rooof") && m.contains("知らない")), "{m:?}");
        } else {
            let key = to.split([' ', '=']).next().unwrap();
            one(
                &f,
                file,
                if to.starts_with(['f', '[']) && file.starts_with("floor") { "" } else { key },
                message,
            );
        }
    }
}

#[test]
fn wrong_wall_specs() {
    let b = r#"B = { multiplier = 4.5, outer = "plywood-9-n50", brace = "45x90" }"#;
    for (to, message) in [
        // 使っている壁の側では重ねて知らせない
        (r#"B = { outer = "plywood-9-n50", brace = "45x90" }"#, "multiplier がありません"),
        (r#"B = { multiplier = 7.1, outer = "plywood-9-n50", brace = "45x90" }"#, "範囲外"),
        ("B = { multiplier = 4.5 }", "どれか"),
        (r#"B = { multiplier = 4.5, outer = "plywood-9-n50", cross = true }"#, "筋かいを brace"),
    ] {
        one(&edited("project.toml", b, to), "project.toml", "B = ", message);
    }
    let long = format!("ABCDE = {{ multiplier = 2.5, outer = \"plywood-9-n50\" }}\n{b}");
    one(&edited("project.toml", b, &long), "project.toml", "ABCDE", "半角4文字");

    let w4 = r#"W4 = { spec = "A""#;
    for (to, message) in [
        (r#"W4 = { spec = "Z""#, "wall_specs にありません"),
        (r#"W4 = { foot = "to", spec = "A""#, "foot は書きません"),
        ("W4 = {", "spec がありません"),
    ] {
        let to = if to.ends_with('{') { format!("{to} ") } else { to.to_string() };
        let from = if to == "W4 = { " { format!("{w4}, ") } else { w4.to_string() };
        one(&edited("floor-1.toml", &from, &to), "floor-1.toml", "W4", message);
    }
    // 外周にない壁に、屋外側の面材を含む仕様を使う
    let f = edited("floor-1.toml", "C5 = {", "C12 = { at = \"X3 Y3\", size = [120, 120] }\nC5 = {");
    let mut f = f;
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("W4 = {", "W9 = { spec = \"A\", from = \"X1 Y3\", to = \"X3 Y3\" }\nW4 = {");
    one(&f, "floor-1.toml", "W9", "外周の線上");
    // 仕様の表そのものがなければ、その1件だけを知らせる
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("[wall_specs]", "[wall_spec]");
    let m: Vec<_> = analyze(&f).diagnostics.into_iter().map(|d| d.message).collect();
    assert_eq!(m.len(), 2, "{m:?}");
}

#[test]
fn wall_without_a_column() {
    let f = edited("floor-1.toml", "C5 = { at = \"X2 Y1\", size = [120, 120] }\n", "");
    one(&f, "floor-1.toml", "W1 =", "柱がありません");
}

#[test]
fn reports_every_mistake_at_once() {
    let mut f = edited("project.toml", "co = 0.2 ", "co = \"a\" ");
    let t = f.get_mut("floor-2.toml").unwrap();
    *t = t.replace("X4 Y1", "X4Y1");
    f.remove("roof.toml");
    let a = analyze(&f);
    let files: Vec<_> = a.diagnostics.iter().map(|d| d.file.as_str()).collect();
    assert_eq!(files.first(), Some(&"project.toml"));
    assert!(files.contains(&"floor-2.toml"));
    assert!(a.diagnostics.iter().any(|d| d.message.contains("\"roof.toml\" がありません")));
}

#[test]
fn rejects_crossing_outline() {
    for outline in [
        r#"["X1 Y1", "X5 Y1", "X5 Y5", "X2 Y5", "X2 Y1", "X1 Y1+1"]"#,
        r#"["X1 Y1", "X5 Y1", "X3 Y1", "X3 Y5", "X1 Y5"]"#,
        r#"["X1 Y1", "X5 Y5", "X1 Y5"]"#,
    ] {
        let f = edited("floor-2.toml", r#"["X1 Y1", "X5 Y1", "X5 Y5", "X1 Y5"]"#, outline);
        let a = analyze(&f);
        assert!(
            a.diagnostics.iter().any(|d| d.message.starts_with("floors.2.outline")),
            "{outline} {:?}",
            a.diagnostics
        );
    }
}

#[test]
fn never_panics_on_broken_input() {
    // 見本の各ファイルを途中で切ったもの、1文字ずつ壊したものでも止まらない
    let base = sample();
    for (name, text) in &base {
        for (i, c) in text.char_indices().step_by(3) {
            let mut f = base.clone();
            f.insert(name.clone(), text[..i].into());
            analyze(&f);
            let bad = if c.is_ascii_digit() { "-1e999" } else { "\"" };
            f.insert(name.clone(), format!("{}{bad}{}", &text[..i], &text[i + c.len_utf8()..]));
            analyze(&f);
        }
    }
}

#[test]
fn hash_changes_with_any_file() {
    let a = bd_api::input_hash(&sample());
    assert_eq!(a.len(), 64);
    assert_ne!(a, bd_api::input_hash(&edited("roof.toml", "# 小屋", "# 屋根")));
}

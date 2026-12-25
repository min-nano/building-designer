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
        ("project.toml", "\nroof = 0.74", "\nrooof = 0.74", ""),
        ("project.toml", "standard_shear_coefficient = 0.2 ", "standard_shear_coefficient = 2.0 ", "範囲外"),
        ("project.toml", "standard_shear_coefficient = 0.2 ", "standard_shear_coefficient = nan ", "数値"),
        ("project.toml", "height = 7.2", "height = 5.0", "levels.RF の横架材の天端"),
        ("project.toml", "format = 1", "format = 2", "形式"),
        ("project.toml", r#"paper = "A4""#, r#"paper = "B5""#, "A4横、A3"),
        ("project.toml", r#"scale = "auto""#, r#"scale = "100""#, "1/100"),
        ("project.toml", r#"scale = "auto""#, "", "scale がありません"),
        ("roof.toml", "reference_level = 6022", "reference_level = 4000", "2F の階高"),
        ("floor-2.toml", "reference_level = 3350", "reference_level = 1350", "1F の階高"),
        ("floor-2.toml", "beam_top_offset = -28", "", "levels.2F.beam_top_offset がありません"),
        ("frame.toml", "X5 = 3640", "X5 = 3640, X6 = 3000", "小さい順"),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F""#,
            r#"C9 = { role = "柱", from = "X9 Y3 1F""#,
            "X9",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F""#,
            r#"C9 = { role = "柱", from = "X1+abc Y3 1F""#,
            "ずれ",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F", size"#,
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F", sise = 1, size"#,
            "知らない項目",
        ),
        (
            "floor-1.toml",
            r#"C11 = { role = "柱", from = "X5 Y4 1F", to = "X5 Y4 2F""#,
            r#"C11 = { role = "柱", from = "X5 Y1 1F", to = "X5 Y1 2F""#,
            "同じ位置",
        ),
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
            r#"W22 = { spec = "A", from = "X4 Y1""#,
            r#"W22 = { spec = "A", from = "X1 Y1""#,
            "重なって",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F""#,
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 3F""#,
            "1F、2F、RF のどれか",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F""#,
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F+x""#,
            "ずれ",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F""#,
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 1F""#,
            "from と同じ位置",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = "X1 Y3 1F", to = "X1 Y3 2F""#,
            r#"C9 = { role = "柱", to = "X1 Y3 2F""#,
            "from がありません",
        ),
        // 階をまたぐ柱と、上の階の柱の高さが重なる
        (
            "floor-2.toml",
            r#"C29 = { role = "柱", from = "X1 Y3 2F""#,
            r#"C29 = { role = "柱", from = "X1 Y3 2F-300""#,
            "C9 と同じ位置で、高さも",
        ),
        (
            "floor-2.toml",
            r#"2F = { x = 7.6, y = 7.6 }"#,
            "RF = { x = 1, y = 1 }\n2F = { x = 7.6, y = 7.6 }",
            "見付面積は書きません",
        ),
        (
            "floor-2.toml",
            r#"2F = { x = 7.6, y = 7.6 }"#,
            "3F = { x = 1, y = 1 }\n2F = { x = 7.6, y = 7.6 }",
            "levels に \"3F\" がありません",
        ),
        (
            "floor-2.toml",
            r#"F2 = { height = "2F""#,
            r#"F2 = { height = "3F""#,
            "levels に \"3F\" がありません",
        ),
        ("floor-2.toml", r#"F2 = { height = "2F""#, r#"F2 = { height = "1F""#, "F1 と同じ高さで重なって"),
        ("roof.toml", r#"R1 = { role = "軒桁""#, r#"R1 = { role = "けた""#, "どれか"),
        (
            "roof.toml",
            r#"R1 = { role = "軒桁", from = "X1 Y1 RF""#,
            r#"R1 = { role = "軒桁", from = "X1 Y1""#,
            "X通り、Y通り、高さ",
        ),
        ("roof.toml", r#"to = "X3 Y5 RF", alignment = "top""#, r#"to = "X3 Y5 RF""#, "\"center\""),
        (
            "roof.toml",
            r#"to = "X3 Y5 RF", alignment = "top""#,
            r#"to = "X3 Y5 RF", alignment = "bottom""#,
            "\"center\"",
        ),
        ("roof.toml", r#"R4 = { role = "小屋梁""#, r#"R4 = { role = "柱""#, "柱が水平"),
        (
            "roof.toml",
            r#"R5 = { role = "小屋梁", from = "X3 Y1 RF", to = "X3 Y5 RF""#,
            r#"R5 = { role = "小屋梁", from = "X5 Y1 RF", to = "X5 Y5 RF""#,
            "R2 と同じ位置",
        ),
        (
            "floor-2.toml",
            r#"to = "X1 Y3 RF""#,
            r#"to = "X1 Y3 RF", alignment = "top""#,
            "alignment は書きません",
        ),
        ("roof.toml", "[members]", "[beams", "TOML"),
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
fn every_storey_needs_a_wind_area() {
    // 表がいくつかのファイルに分かれていれば、最初に書かれた所を示す
    let f = edited("floor-2.toml", "2F = { x = 7.6, y = 7.6 }", "");
    one(&f, "floor-1.toml", "[wind_area]", "wind_area.2F がありません");
}

#[test]
fn wrong_wall_specs() {
    let b = r#"B = { type = "timber-brace", arrangement = "single", size = [45, 90] }"#;
    for (from, to, message) in [
        // 使っている壁の側では重ねて知らせない
        (r#"type = "timber-brace", "#, "", "type がありません"),
        (r#""timber-brace""#, r#""brace""#, "plywood、timber-brace"),
        (", size = [45, 90]", "", "size がありません"),
        ("arrangement = \"single\", ", "", "arrangement がありません"),
        ("\"single\"", "\"double\"", "crossed"),
        ("[45, 90]", "[90, 45]", "[厚さ, 幅] の順"),
        // 倍率と名前は種類が決めるので、入力には書けない
        ("size", "multiplier = 2.0, size", "知らない項目"),
        ("size", "name = \"N\", size", "知らない項目"),
        (
            r#""timber-brace", arrangement = "single", size = [45, 90]"#,
            r#""plywood", mount = "outset", nail = "N50", spacing = [150, 150]"#,
            "thickness がありません",
        ),
        (
            r#""timber-brace", arrangement = "single", size = [45, 90]"#,
            r#""plywood", mount = "outset", thickness = 9, nail = "CN50", spacing = [150, 150]"#,
            "告示の表に",
        ),
        (
            r#""timber-brace", arrangement = "single", size = [45, 90]"#,
            r#""plywood", mount = "真壁", thickness = 9, nail = "N50", spacing = [150, 150]"#,
            "inset",
        ),
    ] {
        one(&edited("project.toml", b, &b.replace(from, to)), "project.toml", "B = ", message);
    }
    let long = format!("ABCDE = {{ type = \"example-damper\" }}\n{b}");
    one(&edited("project.toml", b, &long), "project.toml", "ABCDE", "半角4文字");
    // 仕様の表そのものがなければ、壁の1つずつでは知らせない
    let a = analyze(&edited("project.toml", "[wall_specs]", "[wall_spec]"));
    assert_eq!(a.diagnostics.len(), 2, "{:?}", a.diagnostics);
}

#[test]
fn wrong_loads() {
    for (from, to, line, message) in [
        (r#"aggregation = "outline""#, r#"aggregation = "actual""#, "aggregation", "rectangle"),
        ("roof_area_ratio = 1.3", "roof_area_ratio = 0.9", "roof_area_ratio", "範囲外"),
        ("opening_ratio = 0.09", "opening_ratio = 9", "opening_ratio", "範囲外"),
        // N/m² で書いた間違い
        ("outer_wall = 0.60", "outer_wall = 600", "outer_wall", "範囲外"),
    ] {
        one(&edited("project.toml", from, to), "project.toml", line, message);
    }
}

#[test]
fn wrong_wall_placements() {
    let w4 = r#"W4 = { spec = "A", from = "X4 Y5", to = "X5 Y5", bottom = "1F", top = "2F", side = "+Y" }"#;
    let edit = |from: &str, to: &str| edited("floor-1.toml", w4, &w4.replace(from, to));
    for (from, to, message) in [
        (r#""A""#, r#""Z""#, "wall_specs にありません"),
        (r#"spec = "A", "#, "", "spec がありません"),
        (r#"side = "+Y""#, r#"side = "+X""#, "\"+Y\" か \"-Y\""),
        (r#", side = "+Y""#, "", "\"+Y\" か \"-Y\""),
        ("side", r#"foot = "to", side"#, "foot は書きません"),
        (r#""A", from = "X4 Y5", to = "X5 Y5""#, r#""C", from = "X4 Y5", to = "X5 Y5""#, "side は書きません"),
    ] {
        one(&edit(from, to), "floor-1.toml", "W4", message);
    }
    for (extra, message) in [
        (
            r#"W10 = { spec = "A", from = "X5 Y5", to = "X4 Y5", bottom = "1F", top = "2F", side = "+Y" }"#,
            "W4 と同じ面で重なって",
        ),
        (
            r#"W10 = { spec = "C", from = "X1 Y5", to = "X2 Y5", bottom = "1F", top = "2F" }"#,
            "筋かいが W9 と重なって",
        ),
    ] {
        one(&edited("floor-1.toml", w4, &format!("{w4}\n{extra}")), "floor-1.toml", "W10", message);
    }
    // 同じ場所でも、反対の面なら重ねられる
    let other =
        r#"W10 = { spec = "A", from = "X5 Y5", to = "X4 Y5", bottom = "1F", top = "2F", side = "-Y" }"#;
    let a = analyze(&edited("floor-1.toml", w4, &format!("{w4}\n{other}")));
    assert!(a.wall_quantity.is_some());
}

#[test]
fn wrong_wall_combinations() {
    for (to, message) in [
        (r#"K1 = { specs = ["K", "A"] }"#, "max がありません"),
        (r#"K1 = { specs = ["K"], max = 7 }"#, "2つ以上"),
        (r#"K1 = { specs = "K", max = 7 }"#, "2つ以上"),
        (r#"K1 = { specs = ["K", []], max = 7 }"#, "2つ以上"),
        (r#"K1 = { specs = ["K", "Z"], max = 7 }"#, "\"Z\" が wall_specs にありません"),
        (r#"K1 = { specs = ["A", "B"], max = 7 }"#, "告示で決まっている"),
    ] {
        let list = format!("K = {{ type = \"example-damper\" }}\n[wall_combinations]\n{to}");
        let mut f = sample();
        f.get_mut("project.toml").unwrap().push_str(&list);
        one(&f, "project.toml", "K1", message);
    }
}

#[test]
fn wall_without_a_column() {
    let f = edited(
        "floor-1.toml",
        "C5 = { role = \"柱\", from = \"X2 Y1 1F\", to = \"X2 Y1 2F\", size = [120, 120] }\n",
        "",
    );
    one(&f, "floor-1.toml", "W1 =", "柱がありません");
}

#[test]
fn reports_every_mistake_at_once() {
    let mut f =
        edited("project.toml", "standard_shear_coefficient = 0.2 ", "standard_shear_coefficient = \"a\" ");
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
            a.diagnostics.iter().any(|d| d.message.starts_with("floors.F2.outline")),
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

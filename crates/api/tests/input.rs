//! 入力の誤りは、ファイル名と行番号を付けて知らせる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::analyze;
use common::{at_level, edited, sample};

const SQUARE: &str = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]]"#;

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
        ("project.toml", "roof = 0.74 ", "rooof = 0.74 ", ""),
        ("project.toml", "standard_shear_coefficient = 0.2 ", "standard_shear_coefficient = 2.0 ", "範囲外"),
        ("project.toml", "standard_shear_coefficient = 0.2 ", "standard_shear_coefficient = nan ", "数値"),
        ("project.toml", "height = 7.2", "height = 5.0", "いちばん高い層 小屋"),
        ("project.toml", "format = 1", "format = 2", "形式"),
        ("project.toml", r#"paper = "A4""#, r#"paper = "B5""#, "A4横、A3"),
        ("project.toml", r#"scale = "auto""#, r#"scale = "100""#, "1/100"),
        ("project.toml", r#"scale = "auto""#, "", "scale がありません"),
        ("frame.toml", "X5 = 3640", "X5 = 3640, X6 = 3000", "小さい順"),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"]"#,
            r#"C9 = { role = "柱", from = ["X9", "Y3", "1F土台"]"#,
            "X9",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"]"#,
            r#"C9 = { role = "柱", from = { at = ["X1", "Y3", "1F土台"], offset = ["a", 0, 0] }"#,
            "数値",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"], section"#,
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"], size = [120, 120], section"#,
            "知らない項目",
        ),
        (
            "floor-1.toml",
            r#"C11 = { role = "柱", from = ["X5", "Y4", "1F土台"], to = ["X5", "Y4", "2F梁"]"#,
            r#"C11 = { role = "柱", from = ["X5", "Y1", "1F土台"], to = ["X5", "Y1", "2F梁"]"#,
            "同じ位置",
        ),
        (
            "floor-1.toml",
            r#"W7 = { spec = "A", from = ["X5", "Y1"], to = ["X5", "Y2"]"#,
            r#"W7 = { spec = "A", from = ["X5", "Y1"], to = ["X5", "Y1"]"#,
            "同じ位置",
        ),
        ("floor-1.toml", r#"foot = "to""#, r#"foot = "left""#, "\"to\""),
        ("floor-1.toml", r#", foot = "to""#, "", "\"to\""),
        (
            "floor-1.toml",
            r#"from = ["X5", "Y4"], to = ["X5", "Y5"]"#,
            r#"from = ["X5", "Y2"], to = ["X5", "Y5"]"#,
            "途中に柱",
        ),
        (
            "floor-2.toml",
            r#"W22 = { spec = "A", from = ["X4", "Y1"]"#,
            r#"W22 = { spec = "A", from = ["X1", "Y1"]"#,
            "重なって",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"]"#,
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "3F梁"]"#,
            "1FL、1F土台、2FL、2F梁、RFL のどれか",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"]"#,
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = { at = ["X1", "Y3", "2F梁"], offset = [0, -300] }"#,
            "X、Y、高さ の向きのずれ",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"]"#,
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "1F土台"]"#,
            "from と同じ位置",
        ),
        (
            "floor-1.toml",
            r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"]"#,
            r#"C9 = { role = "柱", to = ["X1", "Y3", "2F梁"]"#,
            "from がありません",
        ),
        // 階をまたぐ柱と、上の階の柱の高さが重なる
        (
            "floor-2.toml",
            r#"C29 = { role = "柱", from = ["X1", "Y3", "2F梁"]"#,
            r#"C29 = { role = "柱", from = { at = ["X1", "Y3", "2F梁"], offset = [0, 0, -300] }"#,
            "C9 と同じ位置で、高さも",
        ),
        (
            "floor-2.toml",
            r#"[["X1", "Y1", "2F梁"], "#,
            r#"[["X1", "Y1", "3F梁"], "#,
            "levels に \"3F梁\" がありません",
        ),
        ("floor-2.toml", &at_level(SQUARE, "2F梁"), &at_level(SQUARE, "1F土台"), "F1 と同じ高さで重なって"),
        ("roof.toml", r#"R1 = { role = "軒桁""#, r#"R1 = { role = "けた""#, "どれか"),
        (
            "roof.toml",
            r#"R1 = { role = "軒桁", from = { at = ["X1", "Y1", "RFL"], offset = [-60, 0, 0] }"#,
            r#"R1 = { role = "軒桁", from = ["X1", "Y1"]"#,
            "offset = [455, 0, 0]",
        ),
        (
            "roof.toml",
            r#"to = ["X3", "Y5", "RFL"], alignment = "top""#,
            r#"to = ["X3", "Y5", "RFL"]"#,
            "\"center\"",
        ),
        (
            "roof.toml",
            r#"to = ["X3", "Y5", "RFL"], alignment = "top""#,
            r#"to = ["X3", "Y5", "RFL"], alignment = "bottom""#,
            "\"center\"",
        ),
        ("roof.toml", r#"R4 = { role = "小屋梁""#, r#"R4 = { role = "柱""#, "柱が水平"),
        (
            "roof.toml",
            r#"R5 = { role = "小屋梁", from = ["X3", "Y1", "RFL"], to = ["X3", "Y5", "RFL"]"#,
            r#"R5 = { role = "小屋梁", from = ["X5", "Y1", "RFL"], to = ["X5", "Y5", "RFL"]"#,
            "R2 と同じ位置",
        ),
        (
            "floor-2.toml",
            r#"to = ["X1", "Y3", "RFL"]"#,
            r#"to = ["X1", "Y3", "RFL"], alignment = "top""#,
            "alignment は書きません",
        ),
        ("roof.toml", "[members]", "[beams", "TOML"),
    ] {
        let f = edited(file, from, to);
        if message.is_empty() {
            // つづりの間違いは「知らない項目」と「足りない項目」の2件になる
            let a = analyze(&f);
            let m: Vec<_> = a.diagnostics.iter().map(|d| d.message.as_str()).collect();
            assert!(m.iter().any(|m| m.contains("loads.rectangle.roof がありません")), "{m:?}");
            assert!(m.iter().any(|m| m.contains("loads.rectangle.rooof") && m.contains("知らない")), "{m:?}");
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
fn wrong_levels_and_storeys() {
    for (line, from, to, message) in [
        (r#"2F = "#, "height = 6022", "height = 4000", "2F の階高"),
        (r#"1F = "#, "height = 3350", "height = 1350", "1F の階高"),
        (
            r#""2F梁" = "#,
            r#"base = "2FL", offset = -28"#,
            r#"base = "2FL""#,
            "levels.2F梁.offset がありません",
        ),
        (
            r#""2F梁" = "#,
            r#"base = "2FL", offset"#,
            r#"base = "3FL", offset"#,
            "\"3FL\" が levels にありません",
        ),
        (r#"2FL = "#, "2FL = { height = 3350 }", "2FL = { }", "どちらかで"),
        (r#"2FL = "#, "2FL = { height = 3350 }", r#"2FL = { height = 3350, base = "1FL" }"#, "どちらかで"),
        (r#""小屋" = "#, r#""RFL""#, r#""3FL""#, "levels に \"3FL\" がありません(1FL、1F土台"),
        (
            r#""小屋" = "#,
            r#"beam_level = "RFL""#,
            r#"beam_level = "RFL", other_beam_levels = "2FL""#,
            "レベルの名前を1つ以上並べて",
        ),
        (
            r#""小屋" = "#,
            r#"beam_level = "RFL""#,
            r#"beam_level = "RFL", other_beam_levels = []"#,
            "レベルの名前を1つ以上並べて",
        ),
        (
            r#""小屋" = "#,
            r#"beam_level = "RFL""#,
            r#"beam_level = "RFL", other_beam_levels = ["RFL"]"#,
            "beam_level に書いたレベルは、重ねて",
        ),
        (
            r#""小屋" = "#,
            r#"beam_level = "RFL""#,
            r#"beam_level = "RFL", other_beam_levels = ["2FL", "2FL"]"#,
            "\"2FL\" が2回書かれています",
        ),
        (
            r#""小屋" = "#,
            r#"beam_level = "RFL""#,
            r#"beam_level = "RFL", other_beam_levels = ["2F梁"]"#,
            "layers.小屋.other_beam_levels: \"2F梁\" は層 2F床 にも入っています",
        ),
        (
            r#""小屋" = "#,
            r#""RFL""#,
            r#""2F梁""#,
            "layers.小屋.beam_level: \"2F梁\" は層 2F床 にも入っています",
        ),
        (
            r#"2F = "#,
            "\"小屋\" = { beam_level = \"RFL\" }\n",
            "",
            "layers に \"小屋\" がありません(1F床、2F床 のどれか)",
        ),
        (
            r#"[storeys]"#,
            "[storeys]",
            "\"塔屋\" = { beam_level = \"2FL\" }\n[storeys]",
            "層 塔屋 を、下か上の層とする階がありません",
        ),
        (r#"2F = "#, r#"lower_layer = "2F床", "#, "", "storeys.2F.lower_layer がありません"),
        (r#"2F = "#, r#"upper_layer = "小屋""#, r#"upper_layer = "2F床""#, "下の層(lower_layer)と同じ"),
        // どの相手とも階高にならないレベルを、名前で示す
        (
            r#"2F = "#,
            r#"beam_level = "RFL""#,
            r#"beam_level = "RFL", other_beam_levels = ["2FL"]"#,
            "レベル \"2FL\" にはありません",
        ),
        (r#""2F床" = "#, r#"floor_level = "2FL""#, r#"floor_level = "1FL""#, "差が 600 mm"),
        (r#"2F = "#, r#", floor_level = "2FL""#, "", "層 2F床 に floor_level(床の代表の高さ)を書いて"),
        (r#""2F床" = "#, r#"beam_level = "2F梁", "#, "", "layers.2F床.beam_level がありません"),
        (r#""小屋" = "#, r#"{ beam_level = "RFL" }"#, r#"["RFL"]"#, "で書いてください"),
        (r#""2F床" = "#, r#"floor_level = "2FL""#, r#"floor_level = "2FL", top = "RFL""#, "知らない項目"),
        (
            r#"2F = "#,
            r#"upper_layer = "小屋""#,
            r#"upper_layer = "小屋", floor_level = "2FL""#,
            "知らない項目",
        ),
        (
            r#"2F = "#,
            "upper_layer = \"小屋\", wind_area = \"auto\"",
            "upper_layer = \"小屋\"",
            "storeys.2F.wind_area がありません",
        ),
        (
            r#"2F = "#,
            r#"upper_layer = "小屋", wind_area = "auto""#,
            r#"upper_layer = "小屋", wind_area = "自動""#,
            "storeys.2F.wind_area",
        ),
        (
            r#"2F = "#,
            r#"upper_layer = "小屋", wind_area = "auto""#,
            r#"upper_layer = "小屋", wind_area = { x = 7.6 }"#,
            "storeys.2F.wind_area.y がありません",
        ),
    ] {
        one(&edited("frame.toml", from, to), "frame.toml", line, message);
    }
}

#[test]
fn wrong_wall_specs() {
    let b = r#"B = { type = "timber-brace", arrangement = "single", size = [45, 90] }"#;
    for (from, to, message) in [
        // 使っている壁の側では重ねて知らせない
        (r#"type = "timber-brace", "#, "", "type がありません"),
        (r#""timber-brace""#, r#""brace""#, "plywood、timber-brace"),
        (", size = [45, 90]", "", "size がありません"),
        ("size = [45, 90]", "size = [45, 90, 90]", "2つの数値"),
        ("size = [45, 90]", "size = \"45\"", "2つの数値"),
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
        (r#"aggregation = "actual""#, r#"aggregation = "outline""#, "aggregation", "rectangle"),
        ("roof_area_ratio = 1.3", "roof_area_ratio = 0.9", "roof_area_ratio", "範囲外"),
        ("roof_area_ratio = 1.3", "roof_area_ratio = 1.3\neaves = 455", "[loads.rectangle]", "どちらか"),
        (
            "roof_area_ratio = 1.3",
            "roof_area_ratio = 1.3\nroof_slope = \"auto\"",
            "[loads.rectangle]",
            "どちらか",
        ),
        ("roof_area_ratio = 1.3", "eaves = \"自動\"", "eaves", "数値"),
        // m で書いた間違い
        ("roof_area_ratio = 1.3", "eaves = 0.455\nroof_slope = 0.4", "eaves", "mm で"),
        // 寸で書いた間違い
        ("roof_area_ratio = 1.3", "eaves = 455\nroof_slope = 4", "roof_slope", "4/10"),
        ("roof_area_ratio = 1.3", "eaves = 455\nroof_slope = 1", "roof_slope", "4/10"),
        ("\nopening_ratio = 0.09", "\nopening_ratio = 9", "opening_ratio", "範囲外"),
        // N/m² で書いた間違い
        ("outer_wall = 0.60", "outer_wall = 600", "outer_wall", "範囲外"),
        ("\"瓦屋根\" = 0.74", "\"瓦屋根\" = 740", "瓦屋根", "範囲外"),
        ("\"外壁\" = 0.67", "\"外壁\" = { weight = 0.67 }", "外壁", "数値"),
        ("\"瓦屋根\" = 0.74", "\"瓦屋根\" = \"0.74 kN\"", "瓦屋根", "数値"),
    ] {
        // 重さは集計の仕方ごとの表にあるので、先に書いた表の1か所だけを書き換える
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        assert!(t.contains(from));
        *t = t.replacen(from, to, 1);
        one(&f, "project.toml", line, message);
    }
}

#[test]
fn wrong_wall_placements() {
    let w4 = r#"W4 = { spec = "A", from = ["X4", "Y5"], to = ["X5", "Y5"], bottom = "1F土台", top = "2F梁", side = "+Y" }"#;
    let edit = |from: &str, to: &str| edited("floor-1.toml", w4, &w4.replace(from, to));
    for (from, to, message) in [
        (r#""A""#, r#""Z""#, "wall_specs にありません"),
        (r#"spec = "A", "#, "", "spec がありません"),
        (r#"side = "+Y""#, r#"side = "+X""#, "\"+Y\" か \"-Y\""),
        (r#", side = "+Y""#, "", "\"+Y\" か \"-Y\""),
        ("side", r#"foot = "to", side"#, "foot は書きません"),
        (
            r#""A", from = ["X4", "Y5"], to = ["X5", "Y5"]"#,
            r#""C", from = ["X4", "Y5"], to = ["X5", "Y5"]"#,
            "side は書きません",
        ),
    ] {
        one(&edit(from, to), "floor-1.toml", "W4", message);
    }
    for (extra, message) in [
        (
            r#"W10 = { spec = "A", from = ["X5", "Y5"], to = ["X4", "Y5"], bottom = "1F土台", top = "2F梁", side = "+Y" }"#,
            "W4 と同じ面で重なって",
        ),
        (
            r#"W10 = { spec = "C", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台", top = "2F梁" }"#,
            "筋かいが W9 と重なって",
        ),
    ] {
        one(&edited("floor-1.toml", w4, &format!("{w4}\n{extra}")), "floor-1.toml", "W10", message);
    }
    // 同じ場所でも、反対の面なら重ねられる
    let other = r#"W10 = { spec = "A", from = ["X5", "Y5"], to = ["X4", "Y5"], bottom = "1F土台", top = "2F梁", side = "-Y" }"#;
    let a = analyze(&edited("floor-1.toml", w4, &format!("{w4}\n{other}")));
    assert!(a.wall_quantity.is_some());
}

/// 形の違う値、長さや高さのない壁
#[test]
fn wrong_shapes_of_values() {
    let c9 = r#"C9 = { role = "柱", from = ["X1", "Y3", "1F土台"], to = ["X1", "Y3", "2F梁"], section = "#;
    let w1 = r#"W1 = { spec = "A", from = ["X1", "Y1"], to = ["X2", "Y1"], bottom = "1F土台", top = "2F梁""#;
    let c9_size = format!("{c9}[120, 120]");
    let c9 = format!("{c9}\"120x120\"");
    let s1 = r#"120x120 = { shape = "rectangle", width = 120, depth = 120 }"#;
    let f1 = at_level(SQUARE, "1F土台");
    for (file, from, to, line, message) in [
        ("floor-1.toml", c9.as_str(), c9_size.as_str(), "C9 =", "空でない文字列"),
        ("project.toml", s1, &s1.replace("width = 120", "width = [120]"), "120x120 =", "数値"),
        ("floor-1.toml", w1, &w1.replace("\"A\"", "\" \""), "W1 =", "空でない文字列"),
        ("floor-1.toml", w1, &w1.replace("2F梁", "1F土台"), "W1 =", "上端は下端"),
        ("floor-1.toml", w1, &w1.replace("X2", "X1"), "W1 =", "from と同じ位置"),
        ("floor-1.toml", &f1, "\"X1\"", "F1 =", "位置を並べて"),
    ] {
        one(&edited(file, from, to), file, line, message);
    }
    // 筋かいでも面材でもない部品は、同じ仕様を同じ場所に重ねられない
    let mut f = edited("project.toml", "[wall_specs]\n", "[wall_specs]\nK = { type = \"example-damper\" }\n");
    let t = f.get_mut("floor-1.toml").unwrap();
    for id in ["K1", "K2"] {
        *t = t.replace("[walls]\n", &format!("[walls]\n{id} = {{ spec = \"K\", from = [\"X1\", \"Y1\"], to = [\"X2\", \"Y1\"], bottom = \"1F土台\", top = \"2F梁\" }}\n"));
    }
    one(&f, "floor-1.toml", "K1 =", "K2 と同じ仕様が重なって");
}

/// 通り芯の誤りは、それを使う部材の誤りとは別に必ず知らせる
#[test]
fn wrong_grids() {
    let x = "x = { X1 = 0, X2 = 910, X3 = 1820, X4 = 2730, X5 = 3640 }";
    for (to, message) in [
        ("x = { X1 = 0 }", "2本以上"),
        ("x = 0", "表("),
        (r#"x = { X1 = 0, X2 = 910, X3 = 1820, X4 = 2730, X5 = 3640, " " = 4550 }"#, "空の名前"),
        ("x = { X1 = 0, X2 = 910, X3 = 1820, X4 = 2730, X5 = 3640, X6 = 3640 }", "違う位置"),
        ("x = { X1 = 0, X2 = 910, X3 = 1820, X4 = 2730, X5 = 3640, X6 = 3000 }", "小さい順"),
    ] {
        let a = analyze(&edited("frame.toml", x, to));
        let found = a.diagnostics.iter().find(|d| d.message.contains(message));
        let found = found.unwrap_or_else(|| panic!("{to} {:?}", a.diagnostics));
        assert_eq!((found.file.as_str(), found.line), ("frame.toml", 3));
        assert!(a.building.is_none());
    }
}

/// 近すぎる通り芯は、書き誤りかもしれないと知らせるだけで、計算は続ける
#[test]
fn grid_lines_close_together_are_warned_about() {
    for (at, warned) in [("3640.5", Some("0.5 mm")), ("3649.9", Some("9.9 mm")), ("3650", None)] {
        let a = analyze(&edited("frame.toml", "X5 = 3640", &format!("X5 = 3640, X6 = {at}")));
        assert!(a.wall_quantity.is_some(), "{:?} {:?}", a.diagnostics, a.stops);
        assert_eq!(a.warnings.len(), usize::from(warned.is_some()), "{at} {:?}", a.warnings);
        for (w, width) in a.warnings.iter().zip(warned) {
            assert_eq!((w.item.as_str(), w.file.as_str(), w.line), ("grid.x.X6", "frame.toml", 3));
            assert!(w.message.contains("X5 と X6 の間") && w.message.contains(width), "{}", w.message);
        }
    }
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
        "C5 = { role = \"柱\", from = [\"X2\", \"Y1\", \"1F土台\"], to = [\"X2\", \"Y1\", \"2F梁\"], section = \"120x120\", material = \"すぎ無等級\" }\n",
        "",
    );
    one(&f, "floor-1.toml", "W1 =", "柱がありません");
}

#[test]
fn reports_every_mistake_at_once() {
    let mut f =
        edited("project.toml", "standard_shear_coefficient = 0.2 ", "standard_shear_coefficient = \"a\" ");
    let t = f.get_mut("floor-2.toml").unwrap();
    *t = t.replace(r#"["X4", "Y1"]"#, r#""X4Y1""#);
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
        r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X2", "Y5"], ["X2", "Y1"], { at = ["X1", "Y1"], offset = [0, 1, 0] }]"#,
        r#"[["X1", "Y1"], ["X5", "Y1"], ["X3", "Y1"], ["X3", "Y5"], ["X1", "Y5"]]"#,
        r#"[["X1", "Y1"], ["X5", "Y5"]]"#,
        "[]",
    ] {
        let f = edited("floor-2.toml", &at_level(SQUARE, "2F梁"), &at_level(outline, "2F梁"));
        let a = analyze(&f);
        assert!(
            a.diagnostics.iter().any(|d| d.message.starts_with("surfaces.F2.outline")),
            "{outline} {:?}",
            a.diagnostics
        );
    }
}

#[test]
fn never_panics_on_broken_input() {
    // 見本の各ファイルを途中で切ったもの、1文字ずつ壊したものでも止まらない
    let base = sample();
    let broken = &|name: &str, text: String| {
        let mut f = base.clone();
        f.insert(name.into(), text);
        analyze(&f);
    };
    let places: Vec<_> =
        base.iter().flat_map(|(name, t)| t.char_indices().step_by(3).map(move |at| (name, t, at))).collect();
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|s| {
        for part in places.chunks(places.len().div_ceil(workers)) {
            s.spawn(move || {
                for (name, text, (i, c)) in part {
                    broken(name, text[..*i].into());
                    let bad = if c.is_ascii_digit() { "-1e999" } else { "\"" };
                    broken(name, format!("{}{bad}{}", &text[..*i], &text[i + c.len_utf8()..]));
                }
            });
        }
    });
}

#[test]
fn hash_changes_with_any_file() {
    let a = bd_api::input_hash(&sample());
    assert_eq!(a.len(), 64);
    assert_ne!(a, bd_api::input_hash(&edited("roof.toml", "# 小屋の", "# 屋根の")));
}

/// 厚みは見付面積に影響するので、表と裏のある面では省けない。ない面には書けない
#[test]
fn a_thickness_is_asked_only_where_a_face_has_a_finish() {
    let one = |f: &bd_api::Files, file: &str, message: &str| {
        let d = analyze(f).diagnostics;
        assert!(d.len() == 1 && d[0].file == file && d[0].message.contains(message), "{d:?}");
    };
    let row = r#"A1 = { role = "外壁", dead_load = "外壁", "#;
    let with = |t: &str| edited("surfaces.toml", &format!("{row}thickness = 103, "), &format!("{row}{t}"));
    one(&with(""), "surfaces.toml", "surfaces.A1.thickness がありません");
    one(&with("thickness = -1, "), "surfaces.toml", "範囲外");
    one(&with("thickness = 1001, "), "surfaces.toml", "範囲外");
    assert!(analyze(&with("thickness = 0, ")).diagnostics.is_empty());
    let p1 = r#"P1 = { role = "間仕切壁", "#;
    one(
        &edited("surfaces.toml", p1, &format!("{p1}thickness = 100, ")),
        "surfaces.toml",
        "surfaces.P1.thickness: 知らない項目",
    );
    let f1 = r#"F1 = { role = "床", "#;
    let f = edited("floor-1.toml", f1, &format!("{f1}thickness = 100, "));
    one(&f, "floor-1.toml", "surfaces.F1.thickness: 知らない項目");
    let f2 = r#"F2 = { role = "床", "#;
    one(
        &edited("floor-2.toml", f2, r#"F2 = { role = "屋外床", "#),
        "floor-2.toml",
        "surfaces.F2.thickness がありません",
    );
}

/// 引用符と注記の外にある数を、`write` で書き換える
fn rewrite_numbers(text: &str, write: impl Fn(&str) -> String) -> (String, usize) {
    let mut count = 0;
    let mut line = |line: &str| {
        let mut out = String::new();
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            let is_start = out.is_empty() || out.ends_with([' ', '[', ',', '=']);
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-').unwrap_or(rest.len());
            let step = if c == '#' {
                rest.len()
            } else if c == '"' {
                rest[1..].find('"').unwrap() + 2
            } else if is_start && end > 0 && rest[end..].chars().next().is_none_or(|c| " ,]}".contains(c)) {
                out += &write(&rest[..end]);
                rest = &rest[end..];
                count += 1;
                continue;
            } else {
                c.len_utf8()
            };
            out += &rest[..step];
            rest = &rest[step..];
        }
        out + "\n"
    };
    let out = text.lines().map(&mut line).collect();
    (out, count)
}

/// 数値を書く所にはどこでも、式を書ける。値が同じなら結果も同じになる
#[test]
fn every_number_can_be_a_formula() {
    let plain = serde_json::to_string(&analyze(&sample()).wall_quantity).unwrap();
    let mut f = sample();
    let mut count = 0;
    for text in f.values_mut() {
        let (new, n) = rewrite_numbers(text, |n| format!("\"({n}) * 2 / 2 + 0\""));
        // 形式の番号は、量ではないので式にしない
        *text = new.replace("format = \"(1) * 2 / 2 + 0\"", "format = 1");
        count += n;
    }
    assert!(count > 100, "{count}");
    let a = analyze(&f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    let numbers = serde_json::to_string(&a.wall_quantity).unwrap();
    assert_eq!(numbers, plain);
}

#[test]
fn wrong_formulas() {
    let height = "height = 7.2 ";
    for (to, message) in [
        ("height = \"7.2/0\" ", "\"1820/3\" のように"),
        ("height = \"7.2 m\" ", "\"1820/3\" のように"),
        ("height = \"\" ", "\"1820/3\" のように"),
        ("height = 21.6/3 ", "引用符で囲みます"),
        ("height = \"7.2*1000\" ", "範囲外"),
    ] {
        one(&edited("project.toml", height, to), "project.toml", "height", message);
    }
    // 式と関係のない書き誤りには、式の書き方を案内しない
    let a = analyze(&edited("project.toml", height, "height = 7.2.1 # 1/3 "));
    assert!(!a.diagnostics[0].message.contains("引用符"), "{:?}", a.diagnostics);
}

#[test]
fn voids_are_written_on_the_floor_layer_of_an_upper_storey() {
    let with = |rest: &str, outline: &str| {
        let row = format!("[surfaces]\nVF = {{ role = \"吹抜け\", {rest}outline = {outline} }}\n");
        let a = analyze(&edited("floor-2.toml", "[surfaces]\n", &row));
        a.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>()
    };
    let at =
        |level: &str| common::at_level(r#"[["X1", "Y1"], ["X3", "Y1"], ["X3", "Y3"], ["X1", "Y3"]]"#, level);
    for (rest, level, message) in [
        // 見本の床と重なる
        ("", "2F梁", "と同じ高さで重なっています"),
        ("", "1F土台", "2階から上の階の床の層のレベル"),
        ("", "RFL", "2階から上の階の床の層のレベル"),
        // 重さはない
        ("dead_load = \"合板24\", ", "2F梁", "dead_load"),
        ("live_load = \"居室\", ", "2F梁", "live_load"),
        ("thickness = 100, ", "2F梁", "thickness"),
    ] {
        let found = with(rest, &at(level));
        assert!(found.iter().any(|m| m.contains(message)), "{message}: {found:?}");
    }
}

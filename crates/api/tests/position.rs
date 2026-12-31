//! 位置の書き方。名前とずれを分け、レベルは階と別に決める。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Analysis, Files, Timestamp, analyze, ifc};
use common::{edited, sample};

fn bar(a: &Analysis, item: &str) -> [[f64; 3]; 2] {
    let b = a.bars.iter().find(|b| b.item == item).unwrap_or_else(|| panic!("{item} {:?}", a.diagnostics));
    [b.start, b.end]
}

fn result(f: &Files) -> String {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let bars: Vec<_> = a.bars.iter().map(|b| (&b.item, b.start, b.end, b.storey)).collect();
    format!("{bars:?} {}", serde_json::to_string(&a.wall_quantity.unwrap()).unwrap())
}

/// frame.toml の1行を足し、床大梁 G5 を書き換えた見本
fn stepped(level: &str, g5: &str) -> Files {
    let mut f = edited(
        "floor-2.toml",
        r#"from = ["X3", "Y1", "2F梁"], to = ["X3", "Y5", "2F梁"], alignment"#,
        &format!("{g5}, alignment"),
    );
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("[layers]\n", &format!("{level}\n[layers]\n"));
    f
}

#[test]
fn names_may_contain_any_character() {
    // 以前はずれと区別できなかった +、- や、空白のある名前
    let mut f = sample();
    for t in f.values_mut() {
        *t = t
            .replace("\"X3\"", "\"X-3 +a\"")
            .replace("X3 = ", "\"X-3 +a\" = ")
            .replace("\"2F梁\"", "\"2F-300 梁\"");
    }
    assert_eq!(result(&f), result(&sample()));
}

#[test]
fn offsets_can_be_given_in_several_ways() {
    // 高さを 300 mm 下げる4つの書き方が、同じ位置になる
    let plain = r#"from = ["X3", "Y1", "2F梁"], to = ["X3", "Y5", "2F梁"]"#;
    let level = "\"段差\" = { base = \"2F梁\", offset = -300 }";
    // 胴差(せい 240)より下がり、面で切られなくなる
    let [_, _, z] = bar(&analyze(&sample()), "members.G5")[0];
    let expected = [0.0, 3640.0].map(|y| [1820.0, y, z - 300.0]);
    for (level, g5) in [
        ("", format!("{plain}, offset = [0, 0, -300]")),
        (level, plain.replace("2F梁", "段差")),
        (
            "",
            r#"from = { at = ["X3", "Y1", "2F梁"], offset = [0, 0, -300] }, to = { at = ["X3", "Y5", "2F梁"], offset = [0, 0, -300] }"#
                .to_string(),
        ),
        // 部材全体のずれと、端のずれは足し合わせる
        (
            "",
            r#"offset = [455, 0, -300], from = { at = ["X3", "Y1", "2F梁"], offset = [-455, 0, 0] }, to = { at = ["X2", "Y5", "2F梁"], offset = [455, 0, 0] }"#
                .to_string(),
        ),
    ] {
        let a = analyze(&stepped(level, &g5));
        assert_eq!(bar(&a, "members.G5"), expected, "{g5}");
        // 段差の梁も2階に属する
        assert_eq!(a.bars.iter().find(|b| b.id == "G5").unwrap().storey, 1);
        // 段差のレベルは階ではないので、IFC の階は増えない
        let text = ifc(&stepped(level, &g5), Timestamp { unix_seconds: 0 }).unwrap();
        assert_eq!(text.matches("IFCBUILDINGSTOREY(").count(), 3);
    }
}

#[test]
fn walls_and_floors_can_be_shifted() {
    // 床と壁と柱を同じだけずらす
    let mut f = sample();
    for t in f.values_mut() {
        *t = t
            .lines()
            .map(|l| {
                let moved = l.contains("from = ") || l.contains("outline = ");
                let end = l.strip_suffix(" }").filter(|_| moved && !l.starts_with('#'));
                end.map_or(format!("{l}\n"), |l| format!("{l}, offset = [100, -50, 0] }}\n"))
            })
            .collect();
    }
    let (a, b) = (analyze(&sample()), analyze(&f));
    assert!(b.diagnostics.is_empty(), "{:?}", b.diagnostics);
    for (a, b) in a.bars.iter().zip(&b.bars) {
        for (p, q) in [(a.start, b.start), (a.end, b.end)] {
            let expected = [p[0] + 100.0, p[1] - 50.0, p[2]];
            assert!(q.iter().zip(expected).all(|(q, e)| (q - e).abs() < 1e-9), "{} {q:?}", b.item);
        }
    }
    let quantities = |a: Analysis| {
        let judgements = a.wall_quantity.unwrap().judgements;
        judgements.iter().map(|j| (j.required.0, j.existing.0)).collect::<Vec<_>>()
    };
    for ((a, b), (c, d)) in quantities(a).into_iter().zip(quantities(b)) {
        // 見付面積は座標から求めるので、端数の丸めだけが変わる
        assert!((a - c).abs() < 1e-6 && b == d, "{a} と {c}、{b} と {d}");
    }
}

#[test]
fn levels_follow_their_base() {
    // 2FL だけを 100 mm 上げると、それを基準にした梁の天端と、梁から決めた段差も動く
    let level = "\"段差\" = { base = \"2F梁\", offset = -300 }";
    let g5 = r#"from = ["X3", "Y1", "段差"], to = ["X3", "Y5", "段差"]"#;
    let mut f = stepped(level, g5);
    let before = analyze(&f);
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("2FL = { height = 3350 }", "2FL = { height = 3450 }");
    let after = analyze(&f);
    for item in ["members.G1", "members.G5"] {
        assert_eq!(bar(&after, item)[0][2] - bar(&before, item)[0][2], 100.0);
    }
    assert_eq!(after.building.unwrap().storey_height(0).0, 2900.0);
}

#[test]
fn levels_can_be_written_in_any_order() {
    let mut f = sample();
    let t = f.get_mut("frame.toml").unwrap();
    let line = "RFL = { height = 6022 }";
    let rfl = t.lines().find(|l| l.starts_with(line)).unwrap().to_string();
    *t = t.replace(&format!("{rfl}\n"), "").replace("[levels]\n", &format!("[levels]\n{rfl}\n"));
    assert_eq!(result(&f), result(&sample()));
}

#[test]
fn levels_that_go_around_are_reported() {
    let f = edited("frame.toml", "2FL = { height = 3350 }", "2FL = { base = \"2F梁\", offset = 28 }");
    let a = analyze(&f);
    assert_eq!(a.diagnostics.len(), 2, "{:?}", a.diagnostics);
    assert!(a.diagnostics.iter().all(|d| d.message.contains("元のレベルに戻り")));
}

#[test]
fn storeys_are_written_from_the_bottom() {
    let mut f = sample();
    let t = f.get_mut("frame.toml").unwrap();
    let line = t.lines().find(|l| l.starts_with("1F = ")).unwrap().to_string();
    *t = t.replace(&format!("{line}\n"), "") + &line;
    let a = analyze(&f);
    assert_eq!(a.diagnostics.len(), 1, "{:?}", a.diagnostics);
    assert!(a.diagnostics[0].message.contains("階 2F より先に"), "{:?}", a.diagnostics);
}

#[test]
fn free_levels_belong_to_a_storey_by_height() {
    // 階の床につながらないレベルは、高さで階を決める。1900 mm は1階、7000 mm は小屋
    for (z, storey) in [(1900, 0), (4000, 1), (7000, 2), (100, 0)] {
        let g5 = r#"from = ["X3", "Y1", "途中"], to = ["X3", "Y5", "途中"]"#;
        let a = analyze(&stepped(&format!("\"途中\" = {{ height = {z} }}"), g5));
        assert_eq!(a.bars.iter().find(|b| b.id == "G5").unwrap().storey, storey, "{z}");
    }
}

#[test]
fn wrong_offsets_are_reported() {
    for (g5, message) in [
        (
            r#"from = { at = ["X3", "Y1", "2F梁"], ofset = [0, 0, 1] }, to = ["X3", "Y5", "2F梁"]"#,
            "from.ofset: 知らない",
        ),
        (r#"from = { offset = [0, 0, 1] }, to = ["X3", "Y5", "2F梁"]"#, "from.at がありません"),
        (r#"from = "X3 Y1 2F梁", to = ["X3", "Y5", "2F梁"]"#, "のように書いてください"),
        (r#"from = ["X3+455", "Y1", "2F梁"], to = ["X3", "Y5", "2F梁"]"#, "X通りに \"X3+455\" がありません"),
        (r#"from = ["X3", "Y1", "2F梁"], to = ["X3", "Y5", "2F梁"], offset = -300"#, "[455, 0, -300]"),
    ] {
        let a = analyze(&stepped("", g5));
        assert_eq!(a.diagnostics.len(), 1, "{g5} {:?}", a.diagnostics);
        assert!(a.diagnostics[0].message.contains(message), "{}", a.diagnostics[0].message);
    }
    let f = edited(
        "floor-2.toml",
        r#"outline = [["X1", "Y1", "2F梁"], "#,
        r#"outline = [{ at = ["X1", "Y1", "2F梁"], offset = [0] }, "#,
    );
    let a = analyze(&f);
    assert_eq!(a.diagnostics.len(), 1, "{:?}", a.diagnostics);
    assert!(a.diagnostics[0].message.starts_with("surfaces.F2.outline[0].offset: "));
    // 壁の端のずれは、高さのない2つ
    let w1 = r#"W1 = { spec = "A", from = ["X1", "Y1"], "#;
    let shifted = r#"W1 = { spec = "A", from = { at = ["X1", "Y1"], offset = [455, 0, 0] }, "#;
    let a = analyze(&edited("floor-1.toml", w1, shifted));
    assert_eq!(a.diagnostics.len(), 1, "{:?}", a.diagnostics);
    assert!(a.diagnostics[0].message.contains("from.offset: [455, 0] のように X、Y"), "{:?}", a.diagnostics);
    // 位置を、並びでなく見出しの付いた表で書く
    let mut f = sample();
    *f.get_mut("floor-2.toml").unwrap() += r#"
[members.G9]
role = "床大梁"
alignment = "top"
section = "120x120"
to = ["X3", "Y5", "2F梁"]
[members.G9.from.at]
x = "X3"
"#;
    let a = analyze(&f);
    assert_eq!(a.diagnostics.len(), 1, "{:?}", a.diagnostics);
    assert!(a.diagnostics[0].message.starts_with("members.G9.from.at: "), "{:?}", a.diagnostics);
    assert!(a.diagnostics[0].message.contains("のように書いてください"), "{:?}", a.diagnostics);
}

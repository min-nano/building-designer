//! 部材の下端と上端。階の途中で終わる部材と、階をまたぐ部材を確かめる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Analysis, Files, Timestamp, analyze, ifc};
use common::{edited, sample};

/// 横架材の天端(設計GLから)
const TOPS: [f64; 3] = [522.0, 3322.0, 6022.0];

/// 見本の1階のファイルの表に、部材を書き足す
fn with(columns: &str, walls: &str) -> Files {
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t
        .replace("[columns]\n", &format!("[columns]\n{columns}\n"))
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
    let columns = r#"P1 = { at = "X2 Y3", bottom = "1F", top = "RF", size = [120, 120] }
P2 = { at = "X3 Y3", bottom = "1F", top = "2F", size = [120, 120] }
P3 = { at = "X4 Y3", bottom = "2F-300", top = "RF-450", size = [120, 120] }"#;
    let a = analyze(&with(columns, ""));
    // P1 の上には横架材がない。P2 は床大梁 G5(せい 270)の下で止まる
    assert_eq!(heights(&a, "columns.P1"), [TOPS[0], TOPS[2]]);
    assert_eq!(heights(&a, "columns.P2"), [TOPS[0], TOPS[1] - 270.0]);
    assert_eq!(heights(&a, "columns.P3"), [TOPS[1] - 300.0, TOPS[2] - 450.0]);
    let text = ifc(&with(columns, ""), Timestamp { unix_seconds: 0 }).unwrap();
    assert!(text.contains("'EndStorey',$,IFCLABEL('RFL')") && text.contains("'EndStorey',$,IFCLABEL('2FL')"));
}

#[test]
fn a_beam_can_be_lowered() {
    let g5 = r#"to = "X3 Y5", top = "2F""#;
    let f = edited("floor-2.toml", g5, r#"to = "X3 Y5", top = "2F-300""#);
    let a = analyze(&f);
    assert_eq!(heights(&a, "beams.G5"), [TOPS[1] - 300.0 - 135.0; 2]);
}

/// Y3 通りの、1階から小屋までの通し柱2本
const TALL: &str = r#"P1 = { at = "X2 Y3", bottom = "1F", top = "RF", size = [120, 120] }
P2 = { at = "X3 Y3", bottom = "1F", top = "RF", size = [120, 120] }"#;

#[test]
fn only_walls_of_one_storey_are_counted() {
    let before = analyze(&sample()).wall_quantity.unwrap();
    assert!(before.uncounted.is_empty());
    let wall = |id: &str, bottom: &str, top: &str| {
        format!(
            "{id} = {{ spec = \"A\", from = \"X2 Y3\", to = \"X3 Y3\", bottom = \"{bottom}\", top = \"{top}\", side = \"+Y\" }}\n"
        )
    };
    // 腰壁、垂れ壁、階をまたぐ壁。どれも算入せず、id を知らせる
    for (bottom, top, z) in [
        ("1F", "1F+900", [TOPS[0], TOPS[0] + 900.0]),
        ("2F-600", "2F", [TOPS[1] - 600.0, TOPS[1]]),
        ("1F", "RF", [TOPS[0], TOPS[2]]),
        ("1F+1400", "2F+1400", [TOPS[0] + 1400.0, TOPS[1] + 1400.0]),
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
    // 梁天端までの距離で書いても、階の高さにそろえば算入する
    let a = analyze(&with(TALL, &wall("Q1", "2F-2800", "1F+2800")));
    let w = a.wall_quantity.unwrap();
    assert!(w.uncounted.is_empty());
    assert_eq!(w.judgements[0].existing.0, before.judgements[0].existing.0 + 91.0 * 2.5);
    // 上下に並べた壁は、同じ面でも重なりにならない
    let stacked = wall("Q1", "1F", "1F+900") + &wall("Q2", "1F+900", "2F");
    assert!(messages(&with(TALL, &stacked)).is_empty());
    let stacked = wall("Q1", "1F", "1F+900") + &wall("Q2", "1F+800", "2F");
    assert!(messages(&with(TALL, &stacked))[0].contains("Q1 と同じ面で重なって"));
}

#[test]
fn a_wall_needs_columns_over_its_height() {
    let wall = r#"Q1 = { spec = "A", from = "X2 Y3", to = "X3 Y3", bottom = "1F", top = "RF", side = "+Y" }"#;
    // 上下に継いだ柱でもよい
    let joined = TALL.replace(
        r#"P2 = { at = "X3 Y3", bottom = "1F", top = "RF""#,
        r#"P3 = { at = "X3 Y3", bottom = "2F", top = "RF", size = [120, 120] }
P2 = { at = "X3 Y3", bottom = "1F", top = "2F""#,
    );
    assert!(messages(&with(&joined, wall)).is_empty());
    let gap = joined.replace(r#"bottom = "2F""#, r#"bottom = "2F+300""#);
    let short = TALL
        .replace(r#"at = "X3 Y3", bottom = "1F", top = "RF""#, r#"at = "X3 Y3", bottom = "1F", top = "2F""#);
    for columns in [gap, short] {
        let m = messages(&with(&columns, wall));
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].contains("to の位置の柱が、壁の下端から上端まで続いていません"), "{m:?}");
    }
}

/// 3階建てでは、通し柱が何階までかを区別できる。壁量計算は対応していないと知らせる
#[test]
fn three_storeys_are_read_but_not_calculated() {
    let mut f = sample();
    let p = f.get_mut("project.toml").unwrap();
    *p = p.replace("height = 7.2 ", "height = 10.2 ");
    let r = f.get_mut("roof.toml").unwrap();
    *r = r.replace("[levels.RF]\nreference_level = 6022", "[levels.3F]\nreference_level = 6022\noutline = [\"X1 Y1\", \"X5 Y1\", \"X5 Y5\", \"X1 Y5\"]\nwind_area = { x = 1, y = 1 }\n#")
        + "[levels.RF]\nreference_level = 8800\nbeam_top_offset = 0\n";
    for name in ["floor-1.toml", "floor-2.toml", "roof.toml"] {
        let t = f.get_mut(name).unwrap();
        *t = t.replace("top = \"RF\"", "top = \"3F\"");
    }
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace(
        r#"C2 = { at = "X5 Y1", bottom = "1F", top = "3F""#,
        r#"C2 = { at = "X5 Y1", bottom = "1F", top = "RF""#,
    );
    let a = analyze(&f);
    assert_eq!(heights(&a, "columns.C1")[1], 6022.0 - 180.0);
    assert_eq!(heights(&a, "columns.C2")[1], 8800.0);
    assert!(a.wall_quantity.is_none());
    assert!(a.stops[0].message.contains("3階建て"), "{:?}", a.stops);
}

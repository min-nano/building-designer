//! 線材の断面。`[sections]` の書き方と、円の断面の形を確かめる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, Timestamp, analyze, ifc};
use common::{edited, sample, with_sections};

const LOG: &str = "\"丸太150\" = { shape = \"circle\", diameter = 150 }";

/// 部材 `id` の断面を選び直す
fn chosen(mut f: Files, file: &str, id: &str, section: &str) -> Files {
    let t = f.get_mut(file).unwrap();
    let row = t.lines().find(|l| l.starts_with(&format!("{id} = {{ role"))).unwrap().to_string();
    let (head, _) = row.split_once("section = ").unwrap();
    *t = t.replace(&row, &format!("{head}section = \"{section}\" }}"));
    f
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn wrong_sections() {
    let row = r#"120x210 = { shape = "rectangle", width = 120, depth = 210 }"#;
    for (to, message) in [
        (r#"120x210 = { width = 120, depth = 210 }"#, "sections.120x210.shape がありません"),
        (r#"120x210 = { shape = "round", width = 120, depth = 210 }"#, "rectangle、circle のどれか"),
        (r#"120x210 = { shape = "rectangle", width = 120 }"#, "depth がありません"),
        (r#"120x210 = { shape = "rectangle", width = 120, depth = 2100 }"#, "範囲外"),
        (r#"120x210 = { shape = "circle", diameter = 10 }"#, "範囲外"),
        (r#"120x210 = { shape = "circle", diameter = 210, width = 120 }"#, "知らない項目"),
        ("120x210 = [120, 210]", "表([見出し] か { } )で書いてください"),
        // 使われている断面がない
        ("", "断面 \"120x210\" が sections にありません"),
    ] {
        let d = analyze(&edited("project.toml", row, to)).diagnostics;
        // 断面の誤りを、使った部材の側で重ねて知らせない
        assert_eq!(d.len(), 1, "{to} {d:?}");
        assert!(d[0].message.contains(message), "{to} {d:?}");
    }
}

#[test]
fn a_missing_table_is_reported_once() {
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    *t = t.lines().filter(|l| !l.contains("shape = \"rectangle\"") && *l != "[sections]").fold(
        String::new(),
        |mut s, l| {
            s.push_str(l);
            s.push('\n');
            s
        },
    );
    let d = analyze(&f).diagnostics;
    assert_eq!(d.len(), 1, "{d:?}");
    assert!(d[0].message.contains("sections がありません"));
}

/// 円の柱は、面材と筋かいの納まりでも、壁量でも、直径を1辺とする正方形と同じ位置に面を持つ
#[test]
fn a_round_column_meets_the_walls_at_its_diameter() {
    let square = with_sections(
        chosen(sample(), "floor-1.toml", "C7", "150角"),
        "\"150角\" = { shape = \"rectangle\", width = 150, depth = 150 }",
    );
    let round = with_sections(chosen(sample(), "floor-1.toml", "C7", "丸太150"), LOG);
    let [square, round] = [square, round].map(|f| analyze(&f));
    assert!(round.diagnostics.is_empty() && round.stops.is_empty());
    let place = |a: &bd_api::Analysis| -> Vec<_> {
        a.bars.iter().map(|b| (b.start, b.end, b.width, b.depth)).collect()
    };
    assert_eq!(place(&square), place(&round));
    let existing = |a: &bd_api::Analysis| -> Vec<f64> {
        a.wall_quantity.as_ref().unwrap().judgements.iter().map(|j| j.existing.0).collect()
    };
    assert_eq!(existing(&square), existing(&round));
    // 取り付く壁の id を前提に書く。C7 には W3 と W9 が付く
    let notes = |a: &bd_api::Analysis| -> Vec<String> {
        let all = &a.wall_quantity.as_ref().unwrap().assumptions;
        all.iter().filter(|t| t.contains("断面が円の柱")).cloned().collect()
    };
    assert!(notes(&square).is_empty());
    assert!(matches!(&notes(&round)[..], [n] if n.starts_with("壁 W3、W9 は")), "{:?}", notes(&round));
    let json = serde_json::to_value(&round).unwrap();
    let bar = json["bars"].as_array().unwrap().iter().find(|b| b["item"] == "members.C7").unwrap();
    assert_eq!(bar["section"], serde_json::json!({ "id": "丸太150", "shape": "circle", "diameter": 150.0 }));
}

/// 壁が付かず、2階の柱の引抜き力を受けるだけの丸い柱も、金物を確かめるように前提に書く
#[test]
fn a_round_column_without_walls_is_noted_for_its_joints() {
    let mut f = with_sections(chosen(sample(), "floor-1.toml", "C7", "丸太150"), LOG);
    let t = f.get_mut("floor-1.toml").unwrap();
    let rows: Vec<&str> = t.lines().filter(|l| !l.starts_with("W3 =") && !l.starts_with("W9 =")).collect();
    *t = rows.join("\n");
    let notes = |f: &Files| {
        let w = analyze(f).wall_quantity.unwrap();
        let of = |all: Vec<String>| all.into_iter().filter(|t| t.contains("円")).collect::<Vec<_>>();
        [of(w.assumptions), of(w.joints.assumptions)]
    };
    let [walls, joints] = notes(&f);
    assert!(walls.is_empty(), "{walls:?}");
    assert!(matches!(&joints[..], [n] if n.starts_with("柱 C7 は、断面が円です")), "{joints:?}");
    assert!(notes(&sample()).iter().all(Vec::is_empty));
}

/// 丸太の梁は、天端を円のいちばん上に合わせ、下の柱を直径だけ下げて止める
#[test]
fn a_round_beam_hangs_from_its_top() {
    let f = with_sections(chosen(sample(), "floor-2.toml", "G1", "丸太150"), LOG);
    let a = analyze(&f);
    let find = |id: &str| a.bars.iter().find(|b| b.item == format!("members.{id}")).unwrap();
    assert!(close(find("G1").start[2], 3322.0 - 75.0));
    assert!(close(find("C5").end[2], 3322.0 - 150.0));
}

/// 傾いた柱は、図で幅とせいの向きが入れ替わっても、円のまま描く
#[test]
fn a_leaning_round_column_stays_round_on_the_plan() {
    let leaning = r#"S1 = { role = "柱", from = ["X2", "Y3", "1F土台"], to = ["X4", "Y3", "RFL"], alignment = "center", section = "丸太150" }"#;
    let f = edited("floor-1.toml", "[members]\n", &format!("[members]\n{leaning}\n"));
    let b = analyze(&with_sections(f, LOG)).building.unwrap();
    let shapes: Vec<_> = b.columns_on_plan(0).map(|(_, shape)| shape).collect();
    assert!(shapes.contains(&bd_model::SectionShape::Circle { diameter: bd_model::units::Mm(150.0) }));
}

#[test]
fn a_circle_is_written_to_ifc() {
    let now = Timestamp { unix_seconds: 0 };
    let before = ifc(&sample(), now).unwrap();
    assert!(!before.contains("IFCCIRCLEPROFILEDEF"));
    let f = with_sections(chosen(sample(), "floor-1.toml", "C7", "丸太150"), LOG);
    let after = ifc(&f, now).unwrap();
    // 半径で書く
    assert_eq!(after.matches("=IFCCIRCLEPROFILEDEF(.AREA.,$,").count(), 1);
    assert!(after.lines().any(|l| l.contains("IFCCIRCLEPROFILEDEF") && l.ends_with(",75.0);")));
    let rectangles = |t: &str| t.matches("=IFCRECTANGLEPROFILEDEF(").count();
    assert_eq!(rectangles(&after) + 1, rectangles(&before));
}

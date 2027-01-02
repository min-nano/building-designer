//! 昭56建告1100号に定められた壁と筋かいの入力、倍率、併用。倍率の表そのものは crates/walls で確かめる

#![allow(clippy::unwrap_used)]

mod common;

use bd_api::{Files, Timestamp, analyze};
use bd_model::shape::Bar;
use common::{edited, rectangle, with_sections};

const MUD: &str = r#"M = { type = "mud-wall", coating = "both-sides", thickness = 70 }"#;
const HANGING: &str =
    r#"H = { type = "mud-hanging-wall", coating = "both-sides", thickness = 70, hanging_height = 800 }"#;
const WAIST: &str = r#"H = { type = "mud-hanging-and-waist-wall", coating = "both-sides", thickness = 70, hanging_height = 800, waist_height = 800 }"#;
const BOARDS: &str = r#"D = { type = "drop-in-boards", size = [27, 200], joint = "wood-dowel", joint_size = 15, joint_spacing = 450, fixing = "nailed-groove" }"#;
const ROD: &str = r#"R = { type = "steel-rod-brace", arrangement = "crossed", diameter = 9 }"#;
const LATH: &str = r#"L = { type = "wood-lath", thickness = 12 }"#;
const LATTICE: &str = r#"G = { type = "lattice-wall", size = [105, 105], pitch = 200 }"#;
const GYPSUM: &str = r#"B2 = { type = "gypsum-board", mount = "outset", thickness = 12.5, nail = "GNF40", spacing = [150, 150] }"#;
const MDF: &str =
    r#"E = { type = "structural-mdf", mount = "outset", thickness = 9, nail = "N50", spacing = [75, 150] }"#;

/// 1階の Y3 通りに、断面が `columns` の柱を X2 と X3 に足し、その間に壁を重ねる。
/// 壁は符号、終わりの通り、そのほかの項目
fn with_walls(specs: &[&str], columns: &str, walls: &[(&str, &str, &str)]) -> Files {
    let mut f = edited("project.toml", "C = {", &format!("{}\nC = {{", specs.join("\n")));
    f = with_sections(f, &rectangle(150, 150));
    let t = f.get_mut("floor-1.toml").unwrap();
    let posts: Vec<String> = ["X2", "X3"]
        .iter()
        .map(|x| format!("N{x} = {{ role = \"柱\", from = [\"{x}\", \"Y3\", \"1F土台\"], to = [\"{x}\", \"Y3\", \"2F梁\"], section = \"{columns}\" }}"))
        .collect();
    let rows: Vec<String> = walls
        .iter()
        .enumerate()
        .map(|(i, (spec, to, rest))| format!("P{i} = {{ spec = \"{spec}\", from = [\"X2\", \"Y3\"], to = [\"{to}\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\"{rest} }}"))
        .collect();
    *t = t
        .replace("[members]", &format!("[members]\n{}", posts.join("\n")))
        .replace("[walls]", &format!("[walls]\n{}", rows.join("\n")));
    f
}

/// X2〜X3 の区間の、倍率の和と使う倍率
fn between(f: &Files) -> Result<[f64; 2], String> {
    let a = analyze(f);
    let Some(w) = a.wall_quantity else {
        let all =
            a.diagnostics.iter().map(|d| d.message.clone()).chain(a.stops.iter().map(|s| s.message.clone()));
        return Err(all.collect::<Vec<_>>().join("\n"));
    };
    let s = w.segments[0].iter().find(|s| s.line == "Y3" && s.ends == ["X2", "X3"]).unwrap();
    Ok([s.sum, s.multiplier])
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} {b}");
}

const PLUS: &str = ", side = \"+Y\"";
const MINUS: &str = ", side = \"-Y\"";

#[test]
fn listed_walls_are_added() {
    let specs = [MUD, BOARDS, ROD, LATH, LATTICE, GYPSUM, MDF];
    for (walls, sum, used) in [
        (&[("E", PLUS)][..], 4.3, 4.3),
        // 面材の両面と筋かい。4.3 + 0.9 + 2.0 = 7.2 → 7
        (&[("E", PLUS), ("B2", MINUS), ("B", ", foot = \"from\"")], 7.2, 7.0),
        (&[("R", "")], 2.0, 2.0),
        // 木ずりの両面は 1
        (&[("L", PLUS), ("L", MINUS)], 1.0, 1.0),
        (&[("L", PLUS), ("L", MINUS), ("R", "")], 3.0, 3.0),
        (&[("E", PLUS), ("M", "")], 5.8, 5.8),
        (&[("B2", PLUS), ("G", ""), ("B2", MINUS)], 2.8, 2.8),
        (&[("D", ""), ("R", "")], 4.5, 4.5),
        // 別表第十三の4つの重なり。0.9 + 1.5 + 2.5 + 2.0
        (&[("B2", PLUS), ("M", ""), ("D", ""), ("R", "")], 6.9, 6.9),
    ] {
        let walls: Vec<_> = walls.iter().map(|(s, rest)| (*s, "X3", *rest)).collect();
        let got = between(&with_walls(&specs, "120x120", &walls)).unwrap_or_else(|e| panic!("{walls:?} {e}"));
        near(got[0], sum);
        near(got[1], used);
    }
}

/// X2〜X3(910 mm)の H に加えて、X3〜X5(1820 mm)に `spec` の壁を置く。柱はどれも `columns`
fn with_long_span(specs: &[&str], columns: &str, spec: &str) -> Files {
    let mut f = with_walls(specs, columns, &[("H", "X3", "")]);
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t
        .replace("[walls]", &format!("[walls]\nP9 = {{ spec = \"{spec}\", from = [\"X3\", \"Y3\"], to = [\"X5\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\" }}"))
        .replace("[members]", &format!("[members]\nNX5 = {{ role = \"柱\", from = [\"X5\", \"Y3\", \"1F土台\"], to = [\"X5\", \"Y3\", \"2F梁\"], section = \"{columns}\" }}"));
    f
}

/// 柱の細い軸組は、間隔が 1.5 m 以上になると告示の表の値が変わるので、仕様の表を条件ごとの行に分ける
#[test]
fn a_hanging_wall_is_listed_for_each_condition() {
    let w = analyze(&with_long_span(&[HANGING], "120x120", "H")).wall_quantity.unwrap();
    let spec = w.specs.iter().find(|s| s.symbol == "H").unwrap();
    let rows: Vec<_> = spec.variants.iter().map(|v| (v.condition, &*v.formula)).collect();
    assert_eq!(
        rows,
        [
            ("柱の小径150mm未満、柱間長さ450mm以上1500mm未満", "0.3÷柱間長さ"),
            ("柱の小径150mm未満、柱間長さ1500mm以上", "0.1÷柱間長さ"),
        ]
    );
    let heading = spec.heading.as_ref().unwrap();
    assert_eq!((&*heading.title, &*heading.mark), ("土塗りの垂れ壁", "※"));
}

/// 表の下に仕様を書くものが2つ以上あれば、印に番号を付ける
#[test]
fn marks_are_numbered_when_there_are_several() {
    let waist = WAIST.replacen('H', "K", 1);
    let w = analyze(&with_long_span(&[HANGING, &waist], "150x150", "K")).wall_quantity.unwrap();
    let headings = w.specs.iter().filter_map(|s| s.heading.as_ref());
    let found: Vec<_> = headings.map(|h| format!("{}{}", h.title, h.mark)).collect();
    assert_eq!(found, ["土塗りの垂れ壁※1", "土塗りの垂れ壁と腰壁※2"]);
}

#[test]
fn walls_not_listed_together_stop() {
    let specs = [MUD, BOARDS, LATH, LATTICE, HANGING];
    for walls in [
        &[("M", ""), ("B", ", foot = \"from\"")][..],
        &[("M", ""), ("G", "")],
        &[("D", ""), ("C", "")],
        &[("H", ""), ("A", PLUS)],
        &[("A", PLUS), ("L", MINUS), ("M", ""), ("C", "")],
    ] {
        let walls: Vec<_> = walls.iter().map(|(s, rest)| (*s, "X3", *rest)).collect();
        let e = between(&with_walls(&specs, "120x120", &walls)).unwrap_err();
        assert!(e.contains("別表第十一〜第十三にない組み合わせ"), "{walls:?} {e}");
    }
}

#[test]
fn a_hanging_wall_depends_on_the_columns() {
    // X2〜X3 は 910 mm。0.3 ÷ 0.91、0.8 ÷ 0.91
    for (spec, columns, k) in [(HANGING, "120x120", 0.3), (HANGING, "150x150", 0.3), (WAIST, "150x150", 0.8)]
    {
        let f = with_walls(&[spec], columns, &[("H", "X3", "")]);
        near(between(&f).unwrap()[0], k / 0.91);
        let w = analyze(&f).wall_quantity.unwrap();
        let row = w.walls[0].iter().find(|r| r.id == "P0").unwrap();
        assert_eq!(row.formula.as_ref().unwrap().substitution, format!("{k}/0.91"));
        let spec = w.specs.iter().find(|s| s.symbol == "H").unwrap();
        assert_eq!((spec.multiplier, spec.variants.len()), (None, 1));
        assert_eq!(spec.variants[0].formula, format!("{k}÷柱間長さ"));
        // 長さを掛けると、間隔によらず k m になる
        let line = w.lines[0].iter().find(|l| l.label == "Y3").unwrap();
        near(line.quantity.0, k * 100.0);
        assert!(line.groups.iter().any(|g| g.formula == Some(format!("{k}/0.91"))));
    }
    // 腰壁のある軸組は、柱の小径が 130 mm 以上でなければならない
    let e = between(&with_walls(&[WAIST], "120x120", &[("H", "X3", "")])).unwrap_err();
    assert!(e.contains("130 mm 以上"), "{e}");
    // 下の横架材や腰壁に届く垂れ壁は、軸組に納まらない
    for (spec, message) in [(HANGING, "下の横架材に届きます"), (WAIST, "間が開いていません")]
    {
        let tall = spec.replace("hanging_height = 800", "hanging_height = 5000");
        let e = between(&with_walls(&[&tall], "150x150", &[("H", "X3", "")])).unwrap_err();
        assert!(e.contains(message), "{e}");
    }
}

#[test]
fn boards_need_the_right_span() {
    // くぎで留めない壁は、柱の間隔が 1.8 m 以上
    let spec = BOARDS.replace("nailed-groove", "column-groove");
    let e = between(&with_walls(&[&spec], "120x120", &[("D", "X3", "")])).unwrap_err();
    assert!(e.contains("1800〜2300 mm"), "{e}");
}

#[test]
fn only_boards_free_the_columns() {
    // 見本の A(構造用合板)を、木ずりかせっこうボードに置き換える
    let freed = |spec: &str| {
        let plywood =
            r#"{ type = "plywood", mount = "outset", thickness = 9, nail = "N50", spacing = [150, 150] }"#;
        let spec = spec.split_once(" = ").unwrap().1;
        let c = analyze(&edited("project.toml", plywood, spec)).wall_quantity.unwrap().columns.unwrap();
        c.storeys.iter().flatten().flat_map(|x| &x.checks).filter(|x| x.is_enough.is_none()).count()
    };
    assert_eq!(freed(LATH), 0);
    assert!(freed(GYPSUM) > 0);
}

fn bars(f: &Files, id: &str) -> Vec<Bar> {
    analyze(f).bars.into_iter().filter(|b| b.id == id).collect()
}

#[test]
fn shapes_are_written_to_ifc() {
    let walls = [("M", "X3", ""), ("B2", "X3", PLUS), ("D", "X3", ""), ("R", "X3", "")];
    let f = with_walls(&[MUD, GYPSUM, BOARDS, ROD], "120x120", &walls);
    let mud = &bars(&f, "P0")[0];
    // 壁の芯に、柱の内面から内面まで
    assert_eq!((mud.name, mud.width, mud.start[1]), ("土塗壁", 70.0, 1820.0));
    assert_eq!([mud.start[0], mud.end[0]], [970.0, 1760.0]);
    assert!(bars(&f, "P3").iter().all(|b| b.section.is_some()) && bars(&f, "P3").len() == 2);
    let text = bd_api::ifc(&f, Timestamp { unix_seconds: 0 }).unwrap();
    assert!(text.contains("IFCCIRCLEPROFILEDEF"));
    let hanging = with_walls(&[WAIST], "150x150", &[("H", "X3", "")]);
    assert_eq!(bars(&hanging, "P0").len(), 2);
}

#[test]
fn walls_outside_the_tables_are_explained() {
    for (spec, from, to, message) in [
        (MUD, "both-sides", "three-sides", "\"plain\"(下地と塗り方の決まりなし)"),
        (MUD, "thickness = 70", "thickness = 54", "55 mm 以上"),
        (HANGING, "hanging_height = 800", "hanging_height = 749", "告示では 750 mm 以上"),
        (WAIST, "waist_height = 800", "waist_height = 799", "告示では 800 mm 以上"),
        (ROD, "diameter = 9", "diameter = 8", "径 9 mm 以上"),
        (LATTICE, "pitch = 200", "pitch = 170", "この木材と間隔の格子壁はありません"),
        (BOARDS, "wood-dowel", "nail", "\"wood-dowel\"(木のだぼ)"),
        (BOARDS, "nailed-groove", "nail", "\"column-groove\"(柱の溝に入れる)"),
        (BOARDS, "size = [27, 200]", "size = [26, 200]", "この落とし込み板の壁はありません"),
    ] {
        assert!(spec.contains(from), "{spec}");
        let e = between(&with_walls(&[&spec.replace(from, to)], "120x120", &[])).unwrap_err();
        assert!(e.contains(message), "{spec} {e}");
    }
    // 柱をまたぐ壁は、柱と柱の間ごとに分ける
    for (spec, id) in [(BOARDS, "D"), (HANGING, "H")] {
        let f = with_walls(&[spec], "120x120", &[(id, "X5", "")]);
        let e = between(&f).unwrap_err();
        assert!(e.contains("柱と柱の間ごとに分けて"), "{e}");
    }
}

//! IFC の中身。スキーマの検査と立体の確認は scripts/check_ifc.py が行う。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Timestamp, ifc};
use common::{edited, rectangle, sample, with_sections};
use std::collections::HashSet;

const T: Timestamp = Timestamp { unix_seconds: 1_798_761_600 };

/// 番号 → 名前(部材だけ)
fn elements(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let (_, e) = l.split_once('=')?;
            let class = e.split('(').next()?;
            ["IFCCOLUMN", "IFCBEAM", "IFCWALL", "IFCMEMBER", "IFCSLAB"].contains(&class).then(|| {
                let v: Vec<&str> = e.split('\'').collect();
                (v[1].to_string(), v[3].to_string())
            })
        })
        .collect()
}

#[test]
fn every_member_is_written_once() {
    let text = ifc(&sample(), T).unwrap();
    let e = elements(&text);
    // 柱 11+7、横架材 4+5+5、面材 7+7、筋かい 1+2、床版 2
    assert_eq!(e.len(), 18 + 14 + 14 + 3 + 2);
    assert_eq!(e.iter().map(|e| &e.0).collect::<HashSet<_>>().len(), e.len());
    assert!(text.is_ascii());
    let ids: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with('#'))
        .filter_map(|l| l.split_once("('").map(|v| &v.1[..v.1.find('\'').unwrap()]))
        .filter(|g| g.len() == 22 && !g.contains(['\\', ' ']))
        .collect();
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len(), "番号の重複");
}

#[test]
fn same_input_gives_the_same_file() {
    assert_eq!(ifc(&sample(), T).unwrap(), ifc(&sample(), T).unwrap());
}

#[test]
fn members_keep_their_number_after_an_edit() {
    let before = elements(&ifc(&sample(), T).unwrap());
    let f = edited(
        "floor-2.toml",
        r#"to = ["X5", "Y1", "2F梁"], alignment = "top", section = "120x240""#,
        r#"to = ["X5", "Y1", "2F梁"], alignment = "top", section = "120x300""#,
    );
    let f = with_sections(f, &rectangle(120, 300));
    assert_eq!(before, elements(&ifc(&f, T).unwrap()));
    // 別の物件では番号が変わる
    let other = elements(&ifc(&edited("project.toml", "\"sample-2x2\"", "\"other\""), T).unwrap());
    assert!(before.iter().zip(&other).all(|(a, b)| a.0 != b.0));
}

#[test]
fn an_inset_panel_is_split_by_the_columns() {
    let spec = "N = { type = \"plywood\", mount = \"inset\", thickness = 9, nail = \"CN50\", spacing = [75, 150] }\nC = {";
    let mut f = edited("project.toml", "C = {", spec);
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t
        .replace("[members]", "[members]\nC12 = { role = \"柱\", from = [\"X3\", \"Y3\", \"1F土台\"], to = [\"X3\", \"Y3\", \"2F梁\"], section = \"120x120\" }\nC13 = { role = \"柱\", from = [\"X2\", \"Y3\", \"1F土台\"], to = [\"X2\", \"Y3\", \"2F梁\"], section = \"120x120\" }")
        .replace("[walls]", "[walls]\nP1 = { spec = \"N\", from = [\"X1\", \"Y3\"], to = [\"X3\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\", side = \"+Y\" }");
    let bars = bd_api::analyze(&f).bars;
    let panels: Vec<_> = bars.iter().filter(|b| b.id == "P1").collect();
    assert_eq!(panels.len(), 2);
    // 柱の面(Y3 = 1820 から 60)に表をそろえるので、中心は厚さの半分だけ内側
    assert!(panels.iter().all(|p| p.start[1] == 1820.0 + 55.5));
    assert_eq!((panels[0].end[0], panels[1].start[0]), (850.0, 970.0));
    // 要素が2枚に分かれても、番号は重ならない
    let ids = elements(&ifc(&f, T).unwrap());
    assert_eq!(ids.len(), 55);
    let unique: std::collections::HashSet<_> = ids.iter().map(|e| &e.0).collect();
    assert_eq!(unique.len(), 55);
}

#[test]
fn a_partition_has_a_panel_on_the_chosen_side() {
    let spec = "N = { type = \"plywood\", mount = \"outset\", thickness = 12.5, nail = \"N50\", spacing = [150, 150] }\nC = {";
    for (side, y) in [("+Y", 1820.0 + 66.25), ("-Y", 1820.0 - 66.25)] {
        let mut f = edited("project.toml", "C = {", spec);
        let t = f.get_mut("floor-1.toml").unwrap();
        let wall = format!(
            "P1 = {{ spec = \"N\", from = [\"X1\", \"Y3\"], to = [\"X3\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\", side = \"{side}\" }}"
        );
        *t = t
            .replace(
                "[members]",
                "[members]\nC12 = { role = \"柱\", from = [\"X3\", \"Y3\", \"1F土台\"], to = [\"X3\", \"Y3\", \"2F梁\"], section = \"120x120\" }",
            )
            .replace("[walls]", &format!("[walls]\n{wall}"));
        let bars = bd_api::analyze(&f).bars;
        let p = bars.iter().find(|b| b.id == "P1").unwrap();
        // 柱の幅の半分 60 と、厚さの半分 6.25 だけ Y3 = 1820 から離れる
        assert_eq!((p.width, p.start[1]), (12.5, y));
        assert_eq!(elements(&ifc(&f, T).unwrap()).len(), 53);
    }
}

#[test]
fn a_product_type_is_written_with_its_own_parts() {
    let mut f = edited("project.toml", "C = {", "K = { type = \"example-damper\" }\nC = {");
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t
        .replace(
            "[members]",
            "[members]\nC12 = { role = \"柱\", from = [\"X2\", \"Y3\", \"1F土台\"], to = [\"X2\", \"Y3\", \"2F梁\"], section = \"120x120\" }",
        )
        .replace(
            "[walls]",
            "[walls]\nP1 = { spec = \"K\", from = [\"X1\", \"Y3\"], to = [\"X2\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\" }",
        );
    let bars = bd_api::analyze(&f).bars;
    let parts: Vec<_> = bars.iter().filter(|b| b.id == "P1").collect();
    assert_eq!(parts.len(), 3);
    // 束と箱が、下の横架材の天端から上の横架材の下端までつながる。真ん中は X = 455
    assert!(parts.windows(2).all(|p| p[0].end == p[1].start));
    assert!(parts.iter().all(|p| (p.start[0], p.start[1]) == (455.0, 1820.0)));
    let text = ifc(&f, T).unwrap();
    // 柱1本と部品3つが増える
    assert_eq!(elements(&text).len(), 51 + 4);
}

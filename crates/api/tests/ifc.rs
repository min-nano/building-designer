//! IFC の中身。スキーマの検査と立体の確認は scripts/check_ifc.py が行う。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Timestamp, ifc};
use common::{edited, sample};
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
    let f =
        edited("floor-2.toml", r#"to = "X5 Y1", size = [120, 240]"#, r#"to = "X5 Y1", size = [120, 300]"#);
    assert_eq!(before, elements(&ifc(&f, T).unwrap()));
    // 別の物件では番号が変わる
    let other = elements(&ifc(&edited("project.toml", "\"sample-2x2\"", "\"other\""), T).unwrap());
    assert!(before.iter().zip(&other).all(|(a, b)| a.0 != b.0));
}

#[test]
fn a_partition_has_a_panel_on_the_chosen_side() {
    let spec = "N = { type = \"panel\", name = \"例の面材\", multiplier = 3.0, thickness = 12.5 }\nC = {";
    for (side, y) in [("+Y", 1820.0 + 66.25), ("-Y", 1820.0 - 66.25)] {
        let mut f = edited("project.toml", "C = {", spec);
        let t = f.get_mut("floor-1.toml").unwrap();
        let wall = format!("P1 = {{ spec = \"N\", from = \"X1 Y3\", to = \"X3 Y3\", side = \"{side}\" }}");
        *t = t
            .replace("[columns]", "[columns]\nC12 = { at = \"X3 Y3\", size = [120, 120] }")
            .replace("[walls]", &format!("[walls]\n{wall}"));
        let bars = bd_api::analyze(&f).bars;
        let p = bars.iter().find(|b| b.id == "P1").unwrap();
        // 柱の幅の半分 60 と、厚さの半分 6.25 だけ Y3 = 1820 から離れる
        assert_eq!((p.width, p.start[1]), (12.5, y));
        assert_eq!(elements(&ifc(&f, T).unwrap()).len(), 53);
    }
}

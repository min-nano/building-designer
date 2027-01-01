//! 基礎の仕様。期待値は、平12建告1347号と国の審査マニュアル 117〜119頁を読んで書き起こした。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::analyze;
use common::{edited, sample};

/// 種類と地耐力を変えた見本の、基礎の行(部位、項目、仕様)と判定
fn items(kind: &str, capacity: &str) -> (Vec<[String; 3]>, bool) {
    let mut f = edited("project.toml", "type = \"べた基礎\"", &format!("type = \"{kind}\""));
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("capacity = 30 ", &format!("capacity = {capacity} "));
    let a = analyze(&f);
    let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
    let found = w.foundation.unwrap();
    assert_eq!(w.ok, found.ok);
    (found.items.into_iter().map(|x| [x.part.into(), x.name.into(), x.spec]).collect(), found.ok)
}

fn assert_specs(found: &[[String; 3]], expected: &[[&str; 3]]) {
    for [part, name, spec] in expected {
        let row = found.iter().find(|x| x[0] == *part && x[1] == *name);
        assert_eq!(row.map(|x| x[2].as_str()), Some(*spec), "{part} {name}");
    }
}

#[test]
fn a_mat_follows_the_notification() {
    let (found, ok) = items("べた基礎", "20");
    assert!(ok);
    assert_specs(
        &found,
        &[
            ["全体", "長期許容接地圧", "20 kN/m²以上"],
            ["全体", "根入れの深さ", "120 mm以上、かつ凍結深度より深く"],
            ["立上り部分", "地上部分の高さ", "300 mm以上"],
            ["立上り部分", "厚さ", "120 mm以上"],
            ["立上り部分", "立上り上端主筋", "1-D13以上、補強筋と緊結"],
            ["立上り部分", "縦筋", "D10以上@300以下"],
            ["立上り部分", "鉄筋のかぶり厚さ", "40 mm以上"],
            ["底盤", "厚さ", "120 mm以上"],
            ["底盤", "立上り下端主筋", "1-D13以上、補強筋と緊結"],
            ["底盤", "底盤補強筋", "縦横に D10以上@300以下"],
            ["底盤", "鉄筋のかぶり厚さ", "60 mm以上(捨コンクリートを除く)"],
        ],
    );
    assert!(!found.iter().any(|x| x[1] == "幅"));
}

#[test]
fn a_strip_follows_the_notification() {
    let (found, ok) = items("布基礎", "50");
    assert!(ok);
    assert_specs(
        &found,
        &[
            ["全体", "長期許容接地圧", "30 kN/m²以上"],
            ["全体", "根入れの深さ", "240 mm以上、かつ凍結深度より深く"],
            ["立上り部分", "地上部分の高さ", "300 mm以上"],
            ["立上り部分", "厚さ", "120 mm以上"],
            ["底盤", "厚さ", "150 mm以上"],
            ["底盤", "幅", "360 mm以上"],
            ["底盤", "底盤主筋", "D10以上@300以下"],
            ["底盤", "底盤端部配力筋", "両端部に各1-D10以上、補強筋と緊結"],
        ],
    );
}

#[test]
fn a_deeper_frost_line_deepens_the_embedment() {
    for (kind, frost, spec, required) in [
        (
            "べた基礎",
            "450",
            "450 mm以上、かつ凍結深度 450 mm より深く",
            "120 mm以上、かつ凍結深度 450 mm より深く",
        ),
        (
            "布基礎",
            "100",
            "240 mm以上、かつ凍結深度 100 mm より深く",
            "240 mm以上、かつ凍結深度 100 mm より深く",
        ),
    ] {
        let a = analyze(&edited(
            "project.toml",
            "type = \"べた基礎\"",
            &format!("type = \"{kind}\"\nfrost_depth = {frost}"),
        ));
        assert_eq!(a.frost_place.unwrap().path, ["foundation", "frost_depth"]);
        let found = a.wall_quantity.unwrap().foundation.unwrap();
        let row = found.items.iter().find(|x| x.name == "根入れの深さ").unwrap();
        assert_eq!([row.spec.as_str(), row.required.as_str()], [spec, required]);
    }
}

#[test]
fn a_kind_that_does_not_suit_the_ground_fails() {
    let (found, ok) = items("布基礎", "25");
    assert!(!ok);
    assert_eq!(found, [["全体", "基礎の種類", "布基礎"], ["全体", "長期許容接地圧", "30 kN/m²以上"]]);
}

#[test]
fn the_ground_decides_the_allowed_kinds() {
    for (capacity, required) in [
        ("19", "地耐力 19 kN/m² では、基礎ぐい"),
        ("20", "地耐力 20 kN/m² では、基礎ぐい、べた基礎のどちらか"),
        ("30", "地耐力 30 kN/m² では、基礎ぐい、べた基礎、布基礎のどれか"),
    ] {
        let f = edited("project.toml", "capacity = 30 ", &format!("capacity = {capacity} "));
        let items = analyze(&f).wall_quantity.unwrap().foundation.unwrap().items;
        assert_eq!([items[0].required.as_str(), &items[1].required], [required, "20 kN/m²以上(べた基礎)"]);
    }
}

#[test]
fn the_foundation_may_be_left_out() {
    let mut f = sample();
    let t = f.get_mut("project.toml").unwrap();
    let (head, rest) = t.split_once("[foundation]\n").unwrap();
    *t = format!("{head}{}", rest.split_once("\n\n").unwrap().1);
    let a = analyze(&f);
    let w = a.wall_quantity.unwrap();
    assert!(w.ok && w.foundation.is_none() && a.foundation_places.is_none());
    assert!(w.assumptions[0].contains("基礎、横架材は、この版では計算していません"));
}

#[test]
fn wrong_foundations() {
    const KIND: &str = "type = \"べた基礎\"";
    const CAPACITY: &str = "long_term_bearing_capacity = 30 ";
    for (from, to, message) in [
        (KIND, "type = \"杭基礎\"", "べた基礎、布基礎 のどれか"),
        (KIND, "", "foundation.type がありません"),
        (CAPACITY, "", "long_term_bearing_capacity がありません"),
        (CAPACITY, "long_term_bearing_capacity = 30000 ", "範囲外"),
        (KIND, "type = \"べた基礎\"\nfrost_depth = 4500", "範囲外"),
        (KIND, "type = \"べた基礎\"\nfrost_depth = 0.6", "mm で書いてください"),
        (KIND, "type = \"べた基礎\"\nwidth = 450", "知らない項目"),
    ] {
        let d = analyze(&edited("project.toml", from, to)).diagnostics;
        assert_eq!(d.len(), 1, "{to} {d:?}");
        assert!(d[0].message.contains(message), "{to} {d:?}");
    }
}

/// 3階建ての見本に、基礎を書き足したもの
fn three_storeys(kind: &str) -> bd_api::Analysis {
    let mut f = common::read("sample-three-storeys");
    let t = f.get_mut("project.toml").unwrap();
    t.push_str(&format!("\n[foundation]\ntype = \"{kind}\"\nlong_term_bearing_capacity = 50\n"));
    analyze(&f)
}

#[test]
fn three_storeys_take_a_mat_but_not_a_strip() {
    let w = three_storeys("べた基礎").wall_quantity.unwrap();
    assert!(w.foundation.as_ref().unwrap().ok);
    assert_eq!(w.checked(), "壁量、壁の配置と、基礎の仕様");
    let a = three_storeys("布基礎");
    assert!(a.wall_quantity.is_none() && a.stops[0].message.contains("3階建ての布基礎"), "{:?}", a.stops);
}

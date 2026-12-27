//! 入力は1つのファイルでも、モジュールに分けても同じ結果になる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, Timestamp, analyze, ifc};
use common::{edited, read, sample};
use serde_json::{Value, json};

fn files(list: &[(&str, &str)]) -> Files {
    list.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect()
}

/// 書かれた場所を除いた結果
fn result(f: &Files) -> Value {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.wall_quantity.is_some(), "{:?} {:?}", a.diagnostics, a.stops);
    let mut bars = serde_json::to_value(&a.bars).unwrap();
    for b in bars.as_array_mut().unwrap() {
        for key in ["file", "line", "path"] {
            b.as_object_mut().unwrap().remove(key).unwrap();
        }
    }
    json!([a.building, a.wall_quantity, bars])
}

fn messages(f: &Files) -> Vec<String> {
    analyze(f).diagnostics.iter().map(|d| d.to_string()).collect()
}

/// `text` の `[見出し]` 1つ分を切り取り、残りと中身を返す
fn cut(text: &str, header: &str) -> (String, String) {
    let start = text.find(header).unwrap() + header.len();
    let len = text[start..].find("\n[").unwrap_or(text.len() - start);
    (format!("{}{}", &text[..start], &text[start + len..]), text[start..start + len].to_string())
}

#[test]
fn one_file_and_modules_give_the_same_result() {
    let (one, modules) = (read("sample-2x2"), sample());
    assert_eq!(one.len(), 1);
    assert_eq!(modules.len(), 6);
    assert_eq!(result(&one), result(&modules));
    let t = Timestamp { unix_seconds: 0 };
    assert_eq!(ifc(&one, t).unwrap(), ifc(&modules, t).unwrap());
}

#[test]
fn any_section_can_be_a_module() {
    let one = read("sample-2x2");
    let expected = result(&one);
    let text = &one["project.toml"];
    for header in text.lines().filter(|l| l.starts_with('[')) {
        let (rest, body) = cut(text, header);
        let rest = rest.replace(header, &format!("{header}\nimport = \"parts/a.toml\""));
        let f = files(&[("project.toml", &rest), ("parts/a.toml", &body)]);
        assert_eq!(result(&f), expected, "{header}");
    }
}

#[test]
fn one_module_can_be_used_twice_and_added_to() {
    // 1階、2階、小屋で同じ外形を読み込み、それぞれの表に書き足す
    let mut one = read("sample-2x2");
    let text = one.get_mut("project.toml").unwrap();
    *text = text.replace("  # 小屋梁面\n", "\n");
    let outline = "outline = [[\"X1\", \"Y1\"], [\"X5\", \"Y1\"], [\"X5\", \"Y5\"], [\"X1\", \"Y5\"]]";
    let mut rest = text.replace("[floors]\n", "");
    let loads = ["spec = \"合板24\"", "live_load = \"居室\""];
    for (id, beam, loads) in [("F1", "1F土台", &[][..]), ("F2", "2F梁", &loads), ("RF", "RFL", &[])] {
        let level = format!("level = \"{beam}\"");
        let row = [&[level.as_str()], loads].concat();
        let line = format!("{id} = {{ {}, {outline} }}\n", row.join(", "));
        assert!(rest.contains(&line));
        rest = rest.replace(&line, "");
        rest += &format!("\n[floors.{id}]\n{}\nimport = \"outline.toml\"\n", row.join("\n"));
    }
    let f = files(&[("project.toml", &rest), ("outline.toml", outline)]);
    assert_eq!(result(&f), result(&one));
}

#[test]
fn a_member_knows_where_it_is_written() {
    let f = sample();
    let a = analyze(&f);
    let bar = a.bars.iter().find(|b| b.item == "members.R5").unwrap();
    assert_eq!((bar.place.file.as_str(), bar.place.path.join(".")), ("roof.toml", "members.R5".into()));
    assert!(f["roof.toml"].lines().nth(bar.place.line - 1).unwrap().starts_with("R5"));
    assert_eq!(
        a.files,
        ["project.toml", "frame.toml", "floor-1.toml", "floor-2.toml", "roof.toml", "surfaces.toml"]
    );
}

#[test]
fn reports_wrong_imports_once() {
    for (name, message) in [
        ("\"none.toml\"", "\"none.toml\" がありません"),
        ("\"../frame.toml\"", "フォルダから見た"),
        ("\"/etc/frame.toml\"", "フォルダから見た"),
        ("\"C:/frame.toml\"", "フォルダから見た"),
        ("\"frame.txt\"", "フォルダから見た"),
        ("3", "のように書いてください"),
        ("\"project.toml\"", "自分自身"),
    ] {
        let f = edited(
            "project.toml",
            "import = [\"frame.toml\", ",
            &format!("import = [{name}, \"frame.toml\", "),
        );
        let m = messages(&f);
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].starts_with("project.toml:3: import: ") && m[0].contains(message), "{m:?}");
    }
}

#[test]
fn finds_loops_and_duplicates() {
    let mut f = sample();
    f.insert("roof.toml".into(), format!("import = \"more.toml\"\n{}", f["roof.toml"]));
    f.insert("more.toml".into(), "import = \"roof.toml\"\n".into());
    let m = messages(&f);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].starts_with("more.toml:1: import: ") && m[0].contains("自分自身"));

    // 見出しの表どうしは合わせ、同じ部材や値が2つあれば誤りにする
    let extra = "[members]\nR5 = { role = \"小屋梁\", from = [\"X2\", \"Y1\", \"RFL\"], to = [\"X2\", \"Y5\", \"RFL\"], alignment = \"top\", size = [120, 210] }\n";
    f.insert("more.toml".into(), extra.into());
    let m = messages(&f);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].starts_with("more.toml:2: members.R5: roof.toml の"), "{m:?}");
    f.insert("more.toml".into(), extra.replace("R5", "R6"));
    assert_eq!(analyze(&f).building.unwrap().members.len(), 33);
}

#[test]
fn repeated_imports_stop() {
    // 1段ごとに2倍になる読み込みでも、すぐに誤りとして止まる
    let mut f = sample();
    for i in 0..40 {
        let next = i + 1;
        f.insert(format!("m{i}.toml"), format!("import = [\"m{next}.toml\", \"m{next}.toml\"]\n"));
    }
    f.insert("m40.toml".into(), String::new());
    f.insert("roof.toml".into(), "import = \"m0.toml\"\n".into());
    assert!(messages(&f).iter().any(|m| m.contains("超えました")));
}

#[test]
fn unused_files_do_not_change_the_result() {
    let mut f = sample();
    let before = analyze(&f).input_hash;
    f.insert("memo.toml".into(), "= broken".into());
    let a = analyze(&f);
    assert!(a.wall_quantity.is_some() && a.input_hash == before);
    assert!(!a.files.contains(&"memo.toml".to_string()));
}

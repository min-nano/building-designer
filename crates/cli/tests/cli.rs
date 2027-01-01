//! 実際のコマンドを動かし、終了コードと出力を確かめる。

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");

struct Outcome {
    code: i32,
    out: String,
    err: String,
}

fn run(args: &[&str]) -> Outcome {
    let o = Command::new(env!("CARGO_BIN_EXE_building-designer")).args(args).output().unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    Outcome { code: o.status.code().unwrap(), out: text(o.stdout), err: text(o.stderr) }
}

/// このテストだけが使う空のフォルダ
fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 見本を書き換えた物件のフォルダ
fn edited(name: &str, edit: impl Fn(&str) -> String) -> String {
    let dir = folder(name);
    let text = std::fs::read_to_string(format!("{SAMPLE}/project.toml")).unwrap();
    let new = edit(&text);
    assert_ne!(text, new, "書き換える場所がない");
    std::fs::write(dir.join("project.toml"), new).unwrap();
    dir.to_str().unwrap().into()
}

/// 通り芯の名前を間違えた物件
fn mistaken(name: &str) -> String {
    edited(name, |t| t.replace(r#"W1 = { spec = "A", from = ["X1""#, r#"W1 = { spec = "A", from = ["X9""#))
}

/// 2階の床がなく、対応範囲の外にある物件
fn unsupported(name: &str) -> String {
    edited(name, |t| t.lines().filter(|l| !l.starts_with("F2 = ")).collect::<Vec<_>>().join("\n"))
}

/// 1階X方向の壁が足りない物件
fn short(name: &str) -> String {
    let walls = ["W1 ", "W2 ", "W3 ", "W4 ", "W9 "];
    let keep = |l: &&str| !walls.iter().any(|w| l.starts_with(w));
    edited(name, |t| t.lines().filter(keep).collect::<Vec<_>>().join("\n"))
}

fn json(o: &Outcome) -> serde_json::Value {
    serde_json::from_str(&o.out).unwrap()
}

/// 3階建てでは、接合部を計算していない理由を示し、確かめたことに入れない
#[test]
fn calc_tells_that_joints_of_three_storeys_are_not_checked() {
    let o = run(&["calc", concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-three-storeys")]);
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("接合部は計算していません") && !o.out.contains("告示の表から"), "{}", o.out);
    assert!(o.out.contains("確かめたのは壁量、壁の配置だけです。"), "{}", o.out);
}

#[test]
fn check_reports_mistakes_with_their_lines() {
    let o = run(&["check", SAMPLE]);
    assert_eq!((o.code, o.out.trim(), o.err.as_str()), (0, "誤りはありません", ""));

    let dir = mistaken("check-mistaken");
    let text = std::fs::read_to_string(format!("{dir}/project.toml")).unwrap();
    let line = text.lines().position(|l| l.starts_with("W1 = ")).unwrap() + 1;
    let o = run(&["check", &dir]);
    assert_eq!((o.code, o.out.as_str()), (2, ""));
    assert!(o.err.contains("project.toml") && o.err.contains(&line.to_string()), "{}", o.err);
    assert!(o.err.contains("X9"), "{}", o.err);

    let o = run(&["check", "--json", &dir]);
    assert_eq!(o.code, 2);
    assert_eq!(json(&o)["diagnostics"][0]["line"], line);
}

#[test]
fn check_tells_what_is_not_supported() {
    let dir = unsupported("check-unsupported");
    let o = run(&["check", &dir]);
    assert_eq!(o.code, 2);
    assert!(o.err.contains("storeys.2F") && o.err.contains("床がありません"), "{}", o.err);
    let o = run(&["check", "--json", &dir]);
    assert_eq!(json(&o)["stops"][0]["item"], "storeys.2F");
}

#[test]
fn calc_tells_the_verdict_by_the_exit_code() {
    let o = run(&["calc", SAMPLE]);
    assert_eq!(o.code, 0, "{}", o.err);
    // 必要 17.827×50、存在 91×2.5×3 + 91×(2.5+2.0)(docs/verification.md)
    let first = o.out.lines().nth(1).unwrap();
    let cells: Vec<_> = first.split_whitespace().collect();
    assert_eq!(cells, ["1", "X", "891.4", "1092.0", "1.22", "OK"]);

    // 四分割法の1階Y方向。左 910.0、右 591.5 を、204.4 で割る
    assert!(
        o.out
            .lines()
            .any(|l| l.split_whitespace().eq(["1", "Y", "4.45", ">", "1.0", "2.89", ">", "1.0", "—", "OK"])),
        "{}",
        o.out
    );

    assert!(o.out.contains("柱頭・柱脚の接合方法は、すべて告示の表から選べました。"), "{}", o.out);
    assert!(o.out.contains("底盤 底盤補強筋: 縦横に D10以上@300以下  OK"), "{}", o.out);

    // 地耐力に合わない基礎だけでも NG とする
    let weak = edited("calc-weak-ground", |t| t.replace("capacity = 30 ", "capacity = 10 "));
    let o = run(&["calc", &weak]);
    assert!(o.code == 1 && o.out.contains("地耐力 10 kN/m²  NG"), "{}", o.out);
    let without = edited("calc-no-foundation", |t| {
        t.replace("[foundation]\ntype = \"べた基礎\"\n", "")
            .replace("long_term_bearing", "# long_term_bearing")
    });
    let o = run(&["calc", &without]);
    assert!(o.code == 0 && !o.out.contains("基礎"), "{}", o.out);

    // 壁量が足りていても、壁が片側に寄っていれば NG にする
    let dir = edited("calc-unbalanced", |t| {
        let wall = |id: &str, side: &str| {
            format!(
                "{id} = {{ spec = \"A\", from = [\"X5\", \"Y4\"], to = [\"X5\", \"Y5\"], bottom = \"1F土台\", top = \"2F梁\", side = \"{side}\" }}\n"
            )
        };
        let t = t
            .lines()
            .filter(|l| !l.starts_with("W21 ") && !l.starts_with("W22 "))
            .collect::<Vec<_>>()
            .join("\n");
        t.replace("[walls]\n", &format!("[walls]\n{}{}", wall("P1", "+X"), wall("P2", "-X")))
    });
    let o = run(&["calc", &dir]);
    assert_eq!(o.code, 1, "{}", o.err);
    assert!(o.out.lines().skip(1).take(4).all(|l| l.ends_with("OK")), "{}", o.out);
    assert!(o.out.lines().any(|l| l.starts_with("2  X") && l.ends_with("NG")), "{}", o.out);
    assert!(o.out.contains("上限 7 をかけない値"), "{}", o.out);

    // 接合部が表の範囲を超えても、終了コードは壁量と壁の配置の判定による
    let dir = edited("calc-joints", |t| {
        let more = r#"Z1 = { spec = "A", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台", top = "2F梁", side = "-Y" }"#;
        t.replace(r#"W9 = { spec = "B""#, r#"W9 = { spec = "C""#)
            .replace(r#", foot = "to" }"#, " }")
            .replace("[walls]\n", &format!("[walls]\n{more}\n"))
    });
    let o = run(&["calc", &dir]);
    assert_eq!(o.code, 0, "{}", o.err);
    assert!(o.out.contains("告示の表から選べない所があります。"), "{}", o.out);

    let dir = short("calc-short");
    let o = run(&["calc", &dir]);
    assert_eq!(o.code, 1, "{}", o.err);
    assert!(o.out.lines().nth(1).unwrap().ends_with("NG"), "{}", o.out);
    let o = run(&["calc", "--json", &dir]);
    assert_eq!((o.code, &json(&o)["wall_quantity"]["ok"]), (1, &false.into()));

    let dir = mistaken("calc-mistaken");
    let o = run(&["calc", &dir]);
    assert_eq!((o.code, o.out.as_str()), (2, ""));
    assert!(o.err.contains("X9"), "{}", o.err);
    let o = run(&["calc", "--json", &dir]);
    assert_eq!((o.code, json(&o)["wall_quantity"].is_null()), (2, true));
}

#[test]
fn export_writes_files() {
    let dir = folder("export");
    for (format, head) in [("pdf", "%PDF-"), ("ifc", "ISO-10303-21;")] {
        let path = dir.join(format!("見本.{format}"));
        let o = run(&["export", format, SAMPLE, "-o", path.to_str().unwrap()]);
        assert_eq!(o.code, 0, "{}", o.err);
        assert!(o.out.contains("書き出しました"));
        assert!(std::fs::read(&path).unwrap().starts_with(head.as_bytes()));
    }
}

#[test]
fn export_leaves_no_file_when_the_input_is_wrong() {
    let dir = mistaken("export-mistaken");
    for format in ["pdf", "ifc"] {
        let path = Path::new(&dir).join(format!("out.{format}"));
        let o = run(&["export", format, &dir, "-o", path.to_str().unwrap()]);
        assert_eq!(o.code, 2);
        assert!(o.err.contains("X9"), "{}", o.err);
        assert!(!path.exists());
    }
}

/// 物件のファイルの名前は自由で、ファイルでもフォルダでも指定できる。名前を変えても、入力のハッシュは変わらない
#[test]
fn the_project_file_can_have_any_name() {
    let sample = json(&run(&["calc", "--json", SAMPLE]));
    let text = std::fs::read_to_string(format!("{SAMPLE}/project.toml")).unwrap();
    let dir = folder("any-name");
    let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let o = run(&["check", &path("")]);
    assert!(o.code == 2 && o.err.contains("format = 1"), "{}", o.err);

    std::fs::write(path("memo.toml"), "a = 1").unwrap();
    std::fs::write(path("案A.toml"), &text).unwrap();
    for input in [path("案A.toml"), path("")] {
        let a = json(&run(&["calc", "--json", &input]));
        assert_eq!(a["files"], serde_json::json!(["案A.toml"]));
        assert_eq!(a["input_hash"], sample["input_hash"]);
        assert_eq!(a["wall_quantity"], sample["wall_quantity"]);
    }

    // 読めないファイルがあれば、それが物件のファイルかもしれないので止まる
    std::fs::write(path("sjis.toml"), [0x95, 0x5c]).unwrap();
    let o = run(&["check", &path("")]);
    assert!(o.code == 2 && o.err.contains("sjis.toml: "), "{}", o.err);
    assert_eq!(run(&["check", &path("案A.toml")]).code, 0);
    std::fs::remove_file(path("sjis.toml")).unwrap();

    // 2つあれば、どちらかを黙って選ばない。project.toml があれば、それを読む
    std::fs::write(path("案B.toml"), &text).unwrap();
    let o = run(&["check", &path("")]);
    assert!(o.code == 2 && o.err.contains("案A.toml、") && o.err.contains("案B.toml"), "{}", o.err);
    assert_eq!(run(&["check", &path("案B.toml")]).code, 0);
    std::fs::write(path("project.toml"), &text).unwrap();
    assert_eq!(json(&run(&["calc", "--json", &path("")]))["files"], serde_json::json!(["project.toml"]));
}

/// project.toml という名前のモジュールは、物件のファイルと取り違えない。format の書き忘れなら、別の物件を計算しない
#[test]
fn project_toml_without_format_is_a_module_or_a_mistake() {
    let dir = folder("module-named-project");
    for item in std::fs::read_dir(format!("{SAMPLE}-modules")).unwrap() {
        let path = item.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap().replace("\"roof.toml\"", "\"project.toml\"");
        let name = match path.file_name().unwrap().to_str().unwrap() {
            "project.toml" => "案A.toml",
            "roof.toml" => "project.toml",
            name => name,
        };
        std::fs::write(dir.join(name), text).unwrap();
    }
    let o = run(&["check", dir.to_str().unwrap()]);
    assert_eq!((o.code, o.out.trim()), (0, "誤りはありません"), "{}", o.err);
    // 書き間違いがあれば、その行を知らせる
    let text = std::fs::read_to_string(dir.join("案A.toml")).unwrap();
    std::fs::write(dir.join("案A.toml"), text.replace("format = 1", "format = 1\nname = ")).unwrap();
    let o = run(&["check", dir.to_str().unwrap()]);
    assert!(o.code == 2 && o.err.contains("TOML として読めません"), "{}", o.err);

    let dir = edited("format-forgotten", |t| t.replace("format = 1\n", ""));
    let o = run(&["check", &dir]);
    assert!(o.code == 2 && o.err.contains("project.toml:1: format がありません"), "{}", o.err);
    std::fs::copy(format!("{SAMPLE}/project.toml"), format!("{dir}/案B.toml")).unwrap();
    let o = run(&["check", &dir]);
    assert!(
        o.code == 2 && o.err.contains("format = 1 がありません") && o.err.contains("案B.toml"),
        "{}",
        o.err
    );
}

#[test]
fn tells_which_path_failed() {
    let o = run(&["check", &format!("{SAMPLE}/none.toml")]);
    assert_eq!(o.code, 2);
    assert!(o.err.contains("none.toml: "), "{}", o.err);

    // 読めないファイル(ここではフォルダ)は、ないファイルとは区別する
    let dir = folder("unreadable");
    std::fs::create_dir(dir.join("project.toml")).unwrap();
    let o = run(&["check", dir.to_str().unwrap()]);
    assert_eq!(o.code, 2);
    assert!(o.err.contains("project.toml: "), "{}", o.err);

    let o = run(&["export", "ifc", SAMPLE, "-o", dir.join("ない/out.ifc").to_str().unwrap()]);
    assert_eq!(o.code, 2);
    assert!(o.err.contains("out.ifc: "), "{}", o.err);
}

/// 同じ面を二重に書いた物件は、警告を標準エラーに出し、計算は続ける
#[test]
fn a_face_written_twice_is_a_warning() {
    let dir = edited("twice", |t| {
        let row = t.lines().find(|l| l.starts_with("A1 = ")).unwrap();
        t.replace(row, &format!("{row}\n{}", row.replace("A1 = ", "E99 = ")))
    });
    let is_warned = |o: &Outcome| {
        o.err.starts_with("警告: project.toml:") && o.err.contains("surfaces.A1: 面 E99 と、同じ所で重なって")
    };
    let o = run(&["check", &dir]);
    assert!(o.code == 0 && o.out.contains("警告があります") && is_warned(&o), "{} {}", o.out, o.err);
    let o = run(&["calc", &dir]);
    assert!(o.code < 2 && !o.out.contains("警告") && is_warned(&o), "{} {}", o.out, o.err);
    let o = run(&["check", &dir, "--json"]);
    assert_eq!(json(&o)["warnings"][0]["item"], "surfaces.A1");
}

#[test]
fn calc_tells_when_the_columns_are_too_thin() {
    let o = run(&["calc", SAMPLE]);
    assert!(o.code == 0 && o.out.contains("柱の小径は、すべての柱で足りています"), "{}", o.out);
    // 壁量が足りていても、柱が細ければ NG
    let formula = edited("thin-columns", |t| t.replace("method = \"buckling\"", "method = \"formula\""));
    let o = run(&["calc", &formula]);
    assert!(o.code == 1 && o.out.contains("柱の小径が足りないか"), "{}", o.out);
    let without = edited("no-column-method", |t| {
        let (head, rest) = t.split_once("[column_size]").unwrap();
        format!("{head}{}", &rest[rest.find("# 木材").unwrap()..])
    });
    let o = run(&["calc", &without]);
    assert!(o.code == 0 && o.out.contains("column_size がないので計算していません"), "{}", o.out);
}

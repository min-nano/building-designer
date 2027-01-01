//! コマンドライン。物件のファイルかフォルダを受け取り、検査・計算・書き出しをする。
//!
//! 終了コード: 0 = 成功(計算は OK)、1 = 計算はできたが NG、2 = 入力の誤り・対応範囲外・読み書きの失敗

use bd_api::{Analysis, ENTRY, Files, Stop, Timestamp, analyze, is_entry, load};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "building-designer",
    version,
    about = "みんなの建築設計 — 木造2・3階建ての壁量計算と柱の小径の検討"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 入力の誤りを調べる
    Check {
        /// 物件のファイル。フォルダなら、その中の format を書いた .toml(いくつかあれば project.toml)
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// 計算して判定を出す
    Calc {
        /// 物件のファイル。フォルダなら、その中の format を書いた .toml(いくつかあれば project.toml)
        input: PathBuf,
        /// 計算過程を含む結果を JSON で出す
        #[arg(long)]
        json: bool,
    },
    /// 計算書(pdf)や作図用データ(ifc)を書き出す
    Export {
        format: Format,
        /// 物件のファイル。フォルダなら、その中の format を書いた .toml(いくつかあれば project.toml)
        input: PathBuf,
        /// 書き出し先
        #[arg(short, long)]
        output: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Pdf,
    Ifc,
}

type Result<T> = std::result::Result<T, String>;

fn main() -> ExitCode {
    match run(Args::parse().command) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::Check { input, json } => {
            let a = analyze(&read(&input)?);
            if json {
                let [stops, warnings] = [&a.stops, &a.warnings];
                let found =
                    serde_json::json!({ "diagnostics": a.diagnostics, "stops": stops, "warnings": warnings });
                print_json(&found)?;
            } else if a.wall_quantity.is_some() {
                println!(
                    "{}",
                    if a.warnings.is_empty() {
                        "誤りはありません"
                    } else {
                        "計算できますが、警告があります"
                    }
                );
                warn(&a);
            } else {
                eprintln!("{}", problems(&a));
            }
            Ok(if a.wall_quantity.is_some() { ExitCode::SUCCESS } else { ExitCode::from(2) })
        }
        Command::Calc { input, json } => {
            let a = analyze(&read(&input)?);
            if json {
                print_json(&a)?;
            }
            let Some(w) = &a.wall_quantity else {
                return if json { Ok(ExitCode::from(2)) } else { Err(problems(&a)) };
            };
            if !json {
                warn(&a);
                println!("階 方向  必要壁量cm  存在壁量cm  壁量充足率  判定");
                for j in &w.judgements {
                    println!(
                        "{}  {:?}   {:>10}  {:>10}  {:>10}  {}",
                        j.storey,
                        j.direction,
                        bd_api::ceil_text(j.required.0, 1),
                        bd_api::floor_text(j.existing.0, 1),
                        j.sufficiency_text,
                        if j.ok { "OK" } else { "NG" }
                    );
                }
                println!("壁の配置(四分割法)");
                println!("階 方向  壁量充足率(下・左)  壁量充足率(上・右)  壁率比  判定");
                for x in &w.balances {
                    for c in &x.checks {
                        println!(
                            "{}  {:?}   {:>18}  {:>18}  {:>6}  {}{}",
                            x.storey,
                            x.direction,
                            c.sufficiency_text[0],
                            c.sufficiency_text[1],
                            c.ratio_text,
                            if c.ok { "OK" } else { "NG" },
                            if c.is_uncapped { "(倍率の和に上限 7 をかけない値)" } else { "" }
                        );
                    }
                }
                let joints = if let Some(reason) = w.joints.unsupported {
                    reason
                } else if w.joints.ok {
                    "柱頭・柱脚の接合方法は、すべて告示の表から選べました。"
                } else {
                    "柱頭・柱脚の接合方法に、告示の表から選べない所があります。"
                };
                println!("{joints}");
                let columns = match &w.columns {
                    Some(c) if c.ok => "柱の小径は、すべての柱で足りています。",
                    Some(_) => "柱の小径が足りないか、確かめられない柱があります。",
                    None => "柱の小径は、入力に column_size がないので計算していません。",
                };
                println!("{columns}柱ごとの結果と前提は計算書を見てください。");
                if let Some(f) = &w.foundation {
                    println!("基礎の仕様(平12建告1347号)");
                    for x in &f.items {
                        let verdict = if x.ok { "OK" } else { "NG" };
                        println!("{} {}: {}  {verdict}", x.part, x.name, x.spec);
                    }
                }
                println!("確かめたのは{}だけです。", w.checked());
            }
            let ok = w.ok && w.columns.as_ref().is_none_or(|c| c.ok);
            Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        Command::Export { format, input, output } => {
            let files = read(&input)?;
            let bytes = match format {
                Format::Pdf => bd_report::pdf(&files).map_err(|e| e.to_string())?,
                Format::Ifc => {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_err(|e| e.to_string())?;
                    let now = Timestamp { unix_seconds: now.as_secs() as i64 };
                    bd_api::ifc(&files, now).map_err(|_| problems(&analyze(&files)))?.into_bytes()
                }
            };
            std::fs::write(&output, bytes).map_err(|e| format!("{}: {e}", output.display()))?;
            println!("{} を書き出しました", output.display());
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn read(input: &Path) -> Result<Files> {
    if input.is_dir() { read_from(&find_entry(input)?) } else { read_from(input) }
}

/// `entry` から順に、読み込むファイルをたどって読む
fn read_from(entry: &Path) -> Result<Files> {
    let failed = |e: std::io::Error| format!("{}: {e}", entry.display());
    let name = entry.file_name().and_then(|n| n.to_str());
    let name = name.ok_or_else(|| format!("{} はファイルの名前として読めません", entry.display()))?;
    // 最初のファイルがないのは、入力の誤りではなく、指定の誤り
    std::fs::metadata(entry).map_err(failed)?;
    let dir = entry.parent().unwrap_or(Path::new(""));
    load(name, |name| {
        let path = dir.join(name);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            // ない場合は検査が知らせる
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    })
}

/// フォルダの中の、最初に読むファイル。`format` を書いた .toml を探し、いくつかあれば `project.toml` を選ぶ
fn find_entry(dir: &Path) -> Result<PathBuf> {
    let usual = dir.join(ENTRY);
    let has_usual = usual.exists();
    // 読めない project.toml は、読むときに理由を知らせる
    if has_usual && std::fs::read_to_string(&usual).map_or(true, |text| is_entry(&text)) {
        return Ok(usual);
    }
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut found = Vec::new();
    for item in std::fs::read_dir(dir).map_err(failed)? {
        let path = item.map_err(failed)?.path();
        let is_toml = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"));
        if !is_toml || !path.is_file() {
            continue;
        }
        // 読めないファイルが物件のファイルかもしれないので、黙って別の物件を計算しない
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("{}: {e}。物件のファイルを直接指定してください", path.display()))?;
        if is_entry(&text) {
            found.push(path);
        }
    }
    found.sort();
    // 誤りのあるファイルは、読んだときにその誤りを知らせるので、ここでは止めない
    let ignores_usual =
        |one: &Path| read_from(one).map(|f| !f.contains_key(ENTRY) && analyze(&f).diagnostics.is_empty());
    match found.as_slice() {
        // project.toml が読み込まれるモジュールでなければ、format の書き忘れかもしれないので、黙って別の物件を計算しない
        [one] if has_usual && ignores_usual(one)? => Err(format!(
            "{} の先頭に format = 1 がありません。別の物件のファイル {} を使うときは、それを直接指定してください",
            usual.display(),
            one.display()
        )),
        [one] => Ok(one.clone()),
        // format を書き忘れた project.toml も読み、誤りとして知らせる
        [] if has_usual => Ok(usual),
        [] => Err(format!(
            "{} に物件のファイルがありません。先頭に format = 1 と書いた .toml を置いてください",
            dir.display()
        )),
        _ => {
            let names: Vec<_> = found.iter().map(|p| p.display().to_string()).collect();
            Err(format!("物件のファイルが2つ以上あります。どれか1つを指定してください: {}", names.join("、")))
        }
    }
}

fn problems(a: &Analysis) -> String {
    let stops = a.stops.iter().map(place);
    let warnings = a.warnings.iter().map(|s| format!("警告: {}", place(s)));
    a.diagnostics.iter().map(ToString::to_string).chain(stops).chain(warnings).collect::<Vec<_>>().join("\n")
}

fn place(s: &Stop) -> String {
    format!("{}:{}: {}: {}", s.file, s.line, s.item, s.message)
}

/// 計算を止めない注意を、結果に混ざらないように標準エラーへ書く
fn warn(a: &Analysis) {
    for s in &a.warnings {
        eprintln!("警告: {}", place(s));
    }
}

fn print_json(v: &impl serde::Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(v).map_err(|e| e.to_string())?);
    Ok(())
}

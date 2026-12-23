//! 計算書PDF。計算過程([`bd_wood::Step`])をそのまま組版する。ここでは計算しない。

mod plan;
mod typeset;

pub use typeset::Error;

use bd_model::{BraceFoot, Building, Direction, input_hash};
use bd_wood::{Judgement, Segment, Step, WallQuantity, WallRow, floor_text};
use std::fmt::Write;
use typeset::text;

/// 計算書に載せる、入力と計算以外の情報
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta<'a> {
    pub input_hash: &'a str,
}

/// 入力ファイルから計算書を作る。
pub fn pdf(files: &bd_model::Files) -> Result<Vec<u8>, Error> {
    let b = bd_model::parse(files).map_err(|e| Error::Input(e.iter().map(ToString::to_string).collect()))?;
    let w = bd_wood::wall_quantity(&b).map_err(|s| {
        Error::Input(s.iter().map(|s| format!("{} {}: {}", s.file, s.item, s.message)).collect())
    })?;
    let hash = input_hash(files);
    typeset::pdf(source(&b, &w, Meta { input_hash: &hash }), &b.name)
}

fn direction(d: Direction) -> &'static str {
    match d {
        Direction::X => "X",
        Direction::Y => "Y",
    }
}

fn verdict(ok: bool) -> &'static str {
    if ok { "OK" } else { "#text(fill: ng, weight: \"bold\")[NG]" }
}

/// Typst の本文を作る。入力から来た文字は必ず [`text`] を通す。
pub(crate) fn source(b: &Building, w: &WallQuantity, meta: Meta) -> String {
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = write_source(&mut s, b, w, meta);
    s
}

fn write_source(s: &mut String, b: &Building, w: &WallQuantity, meta: Meta) -> std::fmt::Result {
    let version = env!("CARGO_PKG_VERSION");
    let short = meta.input_hash.get(..16).unwrap_or(meta.input_hash);
    writeln!(
        s,
        r##"#let ng = rgb("#b3261e")
#let sub = rgb("#555555")
#set document(title: {title}, date: none)
#set page(paper: "a4", margin: (x: 18mm, top: 20mm, bottom: 18mm),
  header: text(size: 7.5pt, fill: sub)[#{name} #h(1fr) みんなの建築設計 {version}],
  footer: context text(size: 7.5pt, fill: sub)[入力 {short} #h(1fr) #counter(page).display("1 / 1", both: true)])
#set text(font: "BIZ UDGothic", size: 9pt, lang: "ja", cjk-latin-spacing: none)
#set par(leading: 0.7em, justify: false)
#set table(stroke: 0.4pt + rgb("#999999"), inset: (x: 5pt, y: 4pt))
#show table.cell.where(y: 0): set text(weight: "bold")
#set heading(numbering: "1.")
#show heading.where(level: 1): set text(size: 12pt)
#show heading.where(level: 1): set block(above: 1.6em, below: 0.8em)
#show heading.where(level: 2): set text(size: 10pt)
#show heading.where(level: 2): set block(above: 1.4em, below: 0.8em)
#text(size: 18pt, weight: "bold")[壁量計算書]
#v(2mm)
#text(size: 11pt)[#{name}]
"##,
        title = text(&format!("壁量計算書 {}", b.name)),
        name = text(&b.name),
    )?;

    writeln!(s, "= 判定\n")?;
    let head = if w.ok {
        "各階・各方向とも、存在壁量が必要壁量以上です。"
    } else {
        "存在壁量が不足する階・方向があります。"
    };
    writeln!(
        s,
        "{head}この計算書が確かめたのは壁量だけです。 \\\n壁量充足率 = 存在壁量 ÷ 必要壁量で、1.00 以上を OK とします。\n"
    )?;
    writeln!(
        s,
        "#table(columns: (auto, auto, 1fr, 1fr, 1fr, 1fr, auto, auto), align: (x, y) => if x < 2 or x > 6 {{ center }} else {{ right }},"
    )?;
    writeln!(
        s,
        "table.header([階], [方向], [地震力 \\[cm\\]], [風圧力 \\[cm\\]], [必要壁量 \\[cm\\]], [存在壁量 \\[cm\\]], [壁量充足率], [判定]),"
    )?;
    for j in &w.judgements {
        judgement(s, j)?;
    }
    writeln!(s, ")\n")?;

    writeln!(s, "= 建物の概要と入力値\n")?;
    let l = &b.loads;
    let h = |i| b.levels.storey_height(i).0;
    let rows: Vec<(&str, String)> = vec![
        ("構造・階数", "木造軸組構法 2階建て".into()),
        ("建築物の高さ h", format!("{} [m]", b.height.0)),
        ("階高(横架材の天端の間)", format!("1階 {} [mm]、2階 {} [mm]", h(0), h(1))),
        ("標準せん断力係数 Co", b.co.to_string()),
        ("見付面積に乗じる値", format!("{} [cm/m²]", b.wind_factor)),
        ("屋根 G1", format!("{} [kN/m²]", l.roof.0)),
        ("外壁 G2", format!("{} [kN/m²]", l.outer_wall.0)),
        ("内壁 G3", format!("{} [kN/m²]", l.inner_wall.0)),
        ("床 G4", format!("{} [kN/m²]", l.floor.0)),
        ("積載(地震用) P1", format!("{} [kN/m²]", l.live.0)),
        ("天井(屋根)断熱材 D1", format!("{} [kN/m²]", l.ceiling_insulation.0)),
        ("太陽光発電設備等 D2", format!("{} [kN/m²]", l.solar.0)),
        ("外壁断熱材 D3", format!("{} [kN/m²]", l.wall_insulation.0)),
        ("高断熱窓 D4", format!("{} [kN/m²]", l.window.0)),
    ];
    writeln!(s, "#columns(2, gutter: 6mm)[")?;
    for (i, half) in rows.chunks(rows.len().div_ceil(2)).enumerate() {
        if i > 0 {
            writeln!(s, "#colbreak()")?;
        }
        writeln!(s, "#table(columns: (1fr, auto), align: (left, right), [項目], [値],")?;
        for (k, v) in half {
            writeln!(s, "[#{}], [#{}],", text(k), text(v))?;
        }
        writeln!(s, ")")?;
    }
    writeln!(s, "]\n重さは、床面積あたりに直した入力値です。\n")?;

    writeln!(s, "= 前提と、この版で確かめていないこと\n")?;
    for a in &w.assumptions {
        writeln!(s, "- #{}", text(a))?;
    }

    writeln!(s, "\n= 必要壁量\n")?;
    for x in &w.steps {
        step(s, x, &w.sources)?;
    }

    writeln!(s, "#pagebreak(weak: true)\n= 存在壁量\n")?;
    writeln!(
        s,
        "壁量 = 倍率 × 壁の長さ。X方向の壁は Y通りごとに図の右へ、Y方向の壁は X通りごとに図の上へ集計します。\
         青い形が耐力壁、四角が柱で、文字は下の表の記号です。A+B のように並ぶ所と縦に積んだ所は、要素が重なっていて、倍率を足します。表示は端数を切り捨て、合計は切り捨てる前の値で求めます。\n"
    )?;
    specs(s, b, w)?;
    for i in [0, 1] {
        writeln!(s, "#block(breakable: false)[*{}階* #v(1mm) #{}]\n", i + 1, plan::plan(b, w, i))?;
    }
    corrections(s, w)?;
    writeln!(s, "= 根拠\n")?;
    writeln!(
        s,
        "「未確認」は、この版の作成時に確かめられていない点です。申請に使う前に最新の告示で確かめてください。\n"
    )?;
    writeln!(s, "#table(columns: (auto, 1.3fr, auto, 1fr), [番号], [根拠], [確認日], [未確認の点],")?;
    for (i, x) in w.sources.iter().enumerate() {
        let note = if x.unverified.is_empty() { "—" } else { x.unverified };
        writeln!(s, "[{}], [#{}], [{}], [#{}],", i + 1, text(x.title), x.checked_on, text(note))?;
    }
    writeln!(s, ")\n")?;

    writeln!(s, "= 作成に使ったプログラムと入力\n")?;
    writeln!(s, "- みんなの建築設計 {version}(行列計算は使っていません)")?;
    writeln!(s, "- 入力ファイルの SHA-256: #{}", text(&spaced(meta.input_hash)))
}

/// 長い番号を折り返せるように区切る
fn spaced(hash: &str) -> String {
    hash.as_bytes().chunks(16).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(" ")
}

fn judgement(s: &mut String, j: &Judgement) -> std::fmt::Result {
    let up = |v: f64| bd_wood::ceil_text(v, 1);
    writeln!(
        s,
        "[{}階], [{}], [{}], [{}], [{}], [{}], [{}], [{}],",
        j.storey,
        direction(j.direction),
        up(j.seismic.0),
        up(j.wind.0),
        up(j.required.0),
        floor_text(j.existing.0, 1),
        j.sufficiency_text,
        verdict(j.ok)
    )
}

fn step(s: &mut String, x: &Step, sources: &[bd_wood::Source]) -> std::fmt::Result {
    let no = sources.iter().position(|v| *v == x.source).map_or(0, |i| i + 1);
    writeln!(
        s,
        "#block(breakable: false, width: 100%, below: 1.1em)[*#{}* #h(1fr) #text(size: 7.5pt, fill: sub)[根拠 {no}] \\\n#text(fill: sub)[#{}] \\\n#{} \\\n*#{}*]\n",
        text(&x.title),
        text(&x.formula),
        text(&format!("= {}", x.substitution)),
        text(&format!("= {}", x.result))
    )
}

fn specs(s: &mut String, b: &Building, w: &WallQuantity) -> std::fmt::Result {
    let drawn: Vec<Option<String>> = w
        .specs
        .iter()
        .map(|x| {
            let symbol = b.symbol_of(b.wall_spec(&x.symbol)?)?;
            // たすき掛けとしてだけ使う仕様は、その形で示す
            let mut placed = b.floors.iter().flat_map(|f| &f.walls).filter(|p| p.spec == x.symbol);
            Some(plan::symbol_sample(symbol, placed.all(|p| p.foot == Some(BraceFoot::Both))))
        })
        .collect();
    let with_shape = drawn.iter().any(Option::is_some);
    let (columns, align) =
        if with_shape { ("auto, auto, 1fr, auto", "center, center") } else { ("auto, 1fr, auto", "center") };
    writeln!(s, "#table(columns: ({columns}), align: ({align}, left, right),")?;
    let head = if with_shape { "[図の形], " } else { "" };
    writeln!(s, "table.header([記号], {head}[壁の仕様], [倍率]),")?;
    for (x, shape) in w.specs.iter().zip(&drawn) {
        write!(s, "[*#{}*], ", text(&x.symbol))?;
        match shape {
            Some(shape) => write!(s, "[#{shape}], ")?,
            None if with_shape => write!(s, "[太い線], ")?,
            None => {}
        }
        writeln!(s, "[#{}], [{}],", text(&x.spec), floor_text(x.multiplier, 2))?;
    }
    writeln!(s, ")\n")
}

/// 図の倍率が、仕様の倍率の和と違う所の説明
fn corrections(s: &mut String, w: &WallQuantity) -> std::fmt::Result {
    // 階高による低減。同じ階・仕様・αh の壁をまとめる
    let mut reduced: Vec<(usize, &WallRow, Vec<&str>)> = Vec::new();
    for (storey, row) in w.walls.iter().enumerate().flat_map(|(i, rows)| rows.iter().map(move |r| (i, r))) {
        if row.alpha.is_none() {
            continue;
        }
        let same = |(i, r, _): &&mut (usize, &WallRow, Vec<&str>)| {
            *i == storey && r.symbol == row.symbol && r.alpha == row.alpha
        };
        match reduced.iter_mut().find(same) {
            Some((_, _, ids)) => ids.push(&row.id),
            None => reduced.push((storey, row, vec![&row.id])),
        }
    }
    if !reduced.is_empty() {
        writeln!(s, "階高が 3.2 m を超える階では、筋かいの倍率に αh を掛けて低減します。\n")?;
        writeln!(
            s,
            "#table(columns: (auto, auto, 1fr, auto, auto), align: (center, center, left, right, right),"
        )?;
        writeln!(s, "table.header([階], [記号], [壁], [αh], [低減後の倍率]),")?;
        for (storey, row, ids) in reduced {
            writeln!(
                s,
                "[{}階], [*#{}*], [#{}], [{}], [{}],",
                storey + 1,
                text(&row.symbol),
                text(&ids.join("、")),
                floor_text(row.alpha.unwrap_or(1.0), 3),
                floor_text(row.multiplier, 2)
            )?;
        }
        writeln!(s, ")\n")?;
    }
    let capped = |s: &&Segment| s.sum - s.multiplier > 1e-9;
    if w.segments.iter().flatten().any(|s| capped(&s)) {
        writeln!(s, "次の区間では、重なった倍率の和が上限を超えるため、上限の値を使います。\n")?;
        writeln!(
            s,
            "#table(columns: (auto, auto, 1fr, 1fr, auto, auto, auto), align: (center, center, left, left, right, right, center),"
        )?;
        writeln!(s, "table.header([階], [通り], [区間], [記号], [倍率の和], [上限], [上限の出所]),")?;
        for (storey, segments) in w.segments.iter().enumerate() {
            for x in segments.iter().filter(capped) {
                writeln!(
                    s,
                    "[{}階], [#{}], [#{}], [#{}], [{}], [{}], [#{}],",
                    storey + 1,
                    text(&x.line),
                    text(&x.ends.join("〜")),
                    text(&x.symbols.join("+")),
                    floor_text(x.sum, 2),
                    floor_text(x.multiplier, 2),
                    text(x.combination.as_deref().unwrap_or("告示"))
                )?;
            }
        }
        writeln!(s, ")\n")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::Files;

    fn sample() -> Files {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample-2x2");
        bd_model::load(|n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some)).unwrap()
    }

    fn body(files: &Files) -> String {
        let b = bd_model::parse(files).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        source(&b, &w, Meta { input_hash: "0123456789abcdef0123" })
    }

    #[test]
    fn typesets_without_warnings() {
        let (doc, warnings) = typeset::typeset(body(&sample())).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!((2..=8).contains(&doc.pages().len()));
    }

    #[test]
    fn crowded_lines_fit_on_the_page() {
        // 近い位置に壁の列が何本もあり、行をずらして並べる建物
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let (mut columns, mut walls) = (String::new(), String::new());
        for i in 0..24 {
            let x = 200 + i * 130;
            for (n, y) in [(0, "Y2"), (1, "Y3")] {
                columns += &format!("P{i}_{n} = {{ at = \"X1+{x} {y}\", size = [105, 105] }}\n");
            }
            walls += &format!(
                "P{i} = {{ spec = \"C\", from = \"X1+{x} Y2\", to = \"X1+{x} Y3\", foot = \"both\" }}\n"
            );
        }
        *t = t
            .replace("[floors.1.columns]\n", &format!("[floors.1.columns]\n{columns}"))
            .replace("[floors.1.walls]\n", &format!("[floors.1.walls]\n{walls}"));
        let (_, warnings) = typeset::typeset(body(&f)).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let b = bd_model::parse(&f).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        assert_eq!(w.lines[0].iter().filter(|l| l.direction == Direction::Y).count(), 26);
        // 紙に収まらない分は図全体を縮める
        assert!(!plan::plan(&b, &w, 0).starts_with("scale(100.00%"));
        assert!(plan::plan(&b, &w, 1).starts_with("scale(100.00%"));
    }

    #[test]
    fn same_input_gives_the_same_pdf() {
        let a = pdf(&sample()).unwrap();
        assert!(a.starts_with(b"%PDF-"));
        assert!(a == pdf(&sample()).unwrap());
    }

    #[test]
    fn names_are_never_read_as_commands() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("見本 総2階 2間×2間", r##"#panic() ] *$ \\ \" #read(\"/etc/passwd\") <a> @b"##);
        assert!(typeset::typeset(body(&f)).is_ok());
    }

    #[test]
    fn refuses_wrong_input() {
        let mut f = sample();
        f.clear();
        assert!(matches!(pdf(&f), Err(Error::Input(_))));
    }
}

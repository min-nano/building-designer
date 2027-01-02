//! 計算書PDF。計算過程([`bd_wood::Step`])をそのまま組版する。ここでは計算しない。

mod columns;
mod foundation;
mod joints;
mod labels;
mod plan;
mod typeset;

pub use typeset::Error;

use bd_model::roof::Auto;
use bd_model::seismic::{ActualLoads, RoofArea, Weights};
use bd_model::units::KnPerM2;
use bd_model::wall::Reduction;
use bd_model::{Building, Direction, LineWidth, SectionShape, input_hash};
use bd_wood::{Balance, Judgement, Segment, Step, WallQuantity, WallRow, floor_text};
use std::fmt::Write;
use typeset::{math, text};

/// 計算書に載せる、入力と計算以外の情報
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta<'a> {
    pub input_hash: &'a str,
}

/// 入力ファイルから計算書を作る。
pub fn pdf(files: &bd_model::Files) -> Result<Vec<u8>, Error> {
    let b = bd_model::parse(files, bd_walls::TYPES)
        .map_err(|e| Error::Input(e.iter().map(ToString::to_string).collect()))?;
    let w = bd_wood::wall_quantity(&b).map_err(|s| {
        Error::Input(s.iter().map(|s| format!("{} {}: {}", s.file, s.item, s.message)).collect())
    })?;
    let scale = plan::scale(&b, &w).map_err(|message| {
        let place =
            b.report.place.as_ref().map_or_else(String::new, |p| format!("{} {}行目 ", p.file, p.line));
        Error::Input(vec![format!("{place}[report]: {message}")])
    })?;
    let hash = input_hash(files);
    typeset::pdf(source(&b, &w, scale, Meta { input_hash: &hash }), &b.name)
}

fn direction(d: Direction) -> &'static str {
    match d {
        Direction::X => "X",
        Direction::Y => "Y",
    }
}

fn verdict(ok: bool) -> &'static str {
    if ok { "OK" } else { "#text(fill: ng)[*NG*]" }
}

/// Typst の本文を作る。入力から来た文字は必ず [`text`] を通す。
pub(crate) fn source(b: &Building, w: &WallQuantity, scale: u32, meta: Meta) -> String {
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = write_source(&mut s, b, w, scale, meta);
    s
}

fn write_source(s: &mut String, b: &Building, w: &WallQuantity, scale: u32, meta: Meta) -> std::fmt::Result {
    let version = env!("CARGO_PKG_VERSION");
    let short = meta.input_hash.get(..16).unwrap_or(meta.input_hash);
    let (paper, flipped) = (b.report.paper.kind, b.report.paper.landscape);
    let [side, top, bottom] = plan::MARGIN;
    let rule = LineWidth::ExtraFine.mm();
    let [normal, strong] = typeset::WEIGHTS;
    let delta = strong - normal;
    writeln!(
        s,
        r##"#let ng = rgb("#b3261e")
#let sub = rgb("#555555")
#set document(title: {title}, date: none)
#set page(paper: "{paper}", flipped: {flipped}, margin: (x: {side}mm, top: {top}mm, bottom: {bottom}mm),
  header: text(size: 7.5pt, fill: sub)[#{name} #h(1fr) みんなの建築設計 {version}],
  footer: context text(size: 7.5pt, fill: sub)[入力 {short} #h(1fr) #counter(page).display("1 / 1", both: true)])
#set text(font: "Noto Sans JP", weight: {normal}, size: 9pt, lang: "ja", cjk-latin-spacing: none)
#set par(leading: 0.7em, justify: false)
#set table(stroke: {rule}mm + rgb("#999999"), inset: (x: 5pt, y: 4pt))
#show table.cell.where(y: 0): set text(weight: {strong})
#set strong(delta: {delta})
#set heading(numbering: "1.")
#show heading: set text(weight: {strong})
#show heading.where(level: 1): set text(size: 12pt)
#show heading.where(level: 1): set block(above: 1.6em, below: 0.8em)
#show heading.where(level: 2): set text(size: 10pt)
#show heading.where(level: 2): set block(above: 1.4em, below: 0.8em)
#text(size: 18pt, weight: {strong})[壁量計算書]
#v(2mm)
#text(size: 11pt)[#{name}]
"##,
        title = text(&format!("壁量計算書 {}", b.name)),
        name = text(&b.name),
    )?;
    s.push_str(columns::MERGED_TABLE);

    writeln!(s, "= 判定\n")?;
    let head = if w.judgements.iter().all(|j| j.ok) {
        "各階・各方向とも、存在壁量が必要壁量以上です。"
    } else {
        "存在壁量が不足する階・方向があります。"
    };
    let placement = if w.balances.iter().all(|x| x.ok) {
        "壁の配置(四分割法)も、各階・各方向とも基準を満たします。"
    } else {
        "壁の配置(四分割法)が基準を満たさない階・方向があります。"
    };
    writeln!(
        s,
        "{head}{placement}この計算書が確かめたのは、{}だけです。 \\\n壁量充足率 = 存在壁量 ÷ 必要壁量で、1.00 以上を OK とします。\n",
        w.checked()
    )?;
    writeln!(
        s,
        "#table(columns: (auto, auto, 1fr, 1fr, 1fr, 1fr, auto, auto), align: (x, y) => if x < 2 or x > 6 {{ center }} else {{ right }},"
    )?;
    writeln!(
        s,
        "table.header([階], [方向], [地震力 \\[cm\\]], [風圧力 \\[cm\\]], [必要壁量 \\[cm\\]], [存在壁量 \\[cm\\]], [壁量充足率], [判定]),"
    )?;
    // 階が並ぶ表は、建物と同じに、上の階を上に書く
    for j in w.judgements.chunk_by(|a, b| a.storey == b.storey).rev().flatten() {
        judgement(s, j)?;
    }
    writeln!(s, ")\n")?;
    balances(s, &w.balances);
    joints::summary(s, &w.joints)?;
    if let Some(columns) = &w.columns {
        columns::summary(s, columns)?;
    }
    if let Some(f) = &w.foundation {
        foundation::summary(s, f);
    }
    let warnings = bd_wood::warnings(b);
    if !warnings.is_empty() {
        s.push_str("#text(fill: ng)[*警告: 入力に、書き誤りかもしれない所があります。*]\n\n");
        for x in &warnings {
            writeln!(s, "- #{}", text(&format!("{}: {}。", x.item, x.message)))?;
        }
        s.push('\n');
    }

    writeln!(s, "= 建物の概要と入力値\n")?;
    let h = |i| (b.storey_height(i).0 * 100.0).round() / 100.0;
    let height_name = if b.has_representative_heights() {
        "階高(層の代表の高さの間)"
    } else {
        "階高(横架材の天端の間)"
    };
    let heights: Vec<String> = (0..b.storeys.len()).map(|i| format!("{}階 {} [mm]", i + 1, h(i))).collect();
    let mut rows: Vec<(&str, String)> = vec![
        ("構造・階数", format!("木造軸組構法 {}階建て", b.storeys.len())),
        ("建築物の高さ h", with_origin(bd_wood::height_text(b.height.0), b.auto.height)),
        (height_name, heights.join(if heights.len() > 2 { "\n" } else { "、" })),
        ("標準せん断力係数 Co", b.standard_shear_coefficient.to_string()),
        ("見付面積に乗じる値", format!("{} [cm/m²]", b.wind_wall_quantity_per_area)),
    ];
    rows.extend(b.foundation.iter().flat_map(|f| {
        let capacity = format!("{} [kN/m²]", f.bearing_capacity.0);
        [("基礎の種類", f.kind.label().to_string()), ("地耐力(地盤の長期許容応力度)", capacity)]
    }));
    rows.extend(load_rows(&b.loads.weights, b.auto));
    rows.extend(w.columns.as_ref().and_then(|_| columns::frame_live(b)));
    writeln!(s, "#columns(2, gutter: 6mm)[")?;
    for (i, half) in rows.chunks(rows.len().div_ceil(2)).enumerate() {
        if i > 0 {
            writeln!(s, "#colbreak()")?;
        }
        writeln!(s, "#table(columns: (1fr, auto), align: (left, right), [項目], [値],")?;
        for (k, v) in half {
            let lines: Vec<String> = v.lines().map(text).collect();
            writeln!(s, "[#{}], [#{{{}}}],", math(k), lines.join(" + linebreak() + "))?;
        }
        writeln!(s, ")")?;
    }
    writeln!(s, "]\n")?;
    match &b.loads.weights {
        Weights::Actual(loads) => surface_loads(s, w, loads)?,
        Weights::Rectangle(_) => writeln!(
            s,
            "重さは、かっこの中の面積 1 m² あたりの入力値です。内壁は階高 2.8 m のときの値で、階高に比例させます。\n"
        )?,
    }

    writeln!(s, "= 前提と、この版で確かめていないこと\n")?;
    let of_columns = w.columns.iter().flat_map(|c| &c.assumptions);
    let of_foundation = w.foundation.iter().flat_map(|f| &f.assumptions);
    for a in w.assumptions.iter().chain(&w.joints.assumptions).chain(of_columns).chain(of_foundation) {
        writeln!(s, "- #{}", text(a))?;
    }
    for (note, titles) in unverified(w.steps.iter().map(|x| (x.source, x.source.title))) {
        writeln!(s, "- #{}", text(&format!("必要壁量の根拠({}): {note}。", titles.join("、"))))?;
    }

    for note in w.columns.iter().flat_map(columns::notes) {
        writeln!(s, "- #{}", text(&note))?;
    }

    // 各階の床面積の図を、なるべく同じページに並べる
    writeln!(s, "\n#pagebreak(weak: true)\n= 必要壁量\n")?;
    let void = if w.floor_areas.iter().any(|a| a.counts_voids) {
        "単位面積あたりの必要壁量は除いて求め、それに掛ける床面積には含めています"
    } else {
        "床面積に入れていません"
    };
    let loft = if w.floor_areas.iter().any(|a| !a.lofts.is_empty()) {
        "破線は、掛ける床面積に小屋裏面積を加える、この階か上の階の小屋裏です。"
    } else {
        ""
    };
    s.push_str(&format!(
        "床面積は、下の図の薄い茶色の範囲です。階の床のうち外皮(外壁、屋根、屋外床)で囲まれた屋内の部分と、屋根か上の階の下の屋外床のうち外壁と柱の芯で囲まれた面で、壁の芯など、入力した面の位置で測ります。\
         太い線が範囲の縁、丸囲みの数字が表の符号(各階を通した番号)、寸法の単位は [mm] です。×印は入力で役割を吹抜けとした所で、{void}。{loft}\n\n",
    ));
    for i in 0..b.storeys.len() {
        if let Some(x) = w.steps.iter().find(|x| x.id == format!("area-{}", i + 1)) {
            floor_area(s, b, w, i, scale, x)?;
        }
    }
    loft_table(s, w);
    let (wind, seismic): (Vec<&Step>, Vec<&Step>) = w.steps.iter().partition(|x| x.id.starts_with("wind-"));
    side_areas(s, b, w, scale);
    // 側端部分の必要壁量に使う値の表を、同じページに置く
    s.push_str("#pagebreak(weak: true)\n");
    seismic_table(s, w, &seismic)?;
    required_table(s, w);
    wind_quantity(s, b, w, &wind)?;

    writeln!(s, "#pagebreak(weak: true)\n= 存在壁量\n")?;
    let is_round = |shape| matches!(shape, SectionShape::Circle { .. });
    let has_round = (0..b.storeys.len()).any(|i| b.columns_on_plan(i).any(|(_, shape)| is_round(shape)));
    let columns = if has_round { "四角と丸" } else { "四角" };
    writeln!(
        s,
        "壁量 = 倍率 × 壁の長さ。X方向の壁は Y通りごとに図の右へ、Y方向の壁は X通りごとに図の上へ集計します。\
         赤い形が耐力壁、対角線入りの{columns}が柱、薄い茶色が床で、寸法の単位は [mm]、文字は下の表の符号です。A+B のように並ぶ所は、要素が重なっていて、倍率を足します。表示は端数を切り捨て、合計は切り捨てる前の値で求めます。\n"
    )?;
    specs(s, b, w, scale)?;
    for i in 0..b.storeys.len() {
        writeln!(
            s,
            "#block(breakable: false)[*{}階* #h(2mm) S=1/{scale}({}) #v(1mm) #{}]\n",
            i + 1,
            b.report.paper.name,
            plan::plan(b, w, i, scale)
        )?;
    }
    corrections(s, w)?;
    placement_section(s, b, w, scale);
    joints::section(s, b, w, scale)?;
    if let Some(columns) = &w.columns {
        columns::section(s, b, columns, scale)?;
    }
    if let Some(f) = &w.foundation {
        foundation::section(s, b, f);
    }
    writeln!(s, "= 作成に使ったプログラムと入力\n")?;
    writeln!(s, "- みんなの建築設計 {version}(行列計算は使っていません)")?;
    writeln!(s, "- 入力ファイルの SHA-256: #{}", text(&spaced(meta.input_hash)))
}

/// 面の形から求めた値には、入力値と区別できるように添える
fn with_origin(value: String, is_auto: bool) -> String {
    if is_auto { format!("{value}(形から算定)") } else { value }
}

/// 重さの集計の仕方と、長方形と仮定するときの重さ
fn load_rows(loads: &Weights, auto: Auto) -> Vec<(&'static str, String)> {
    let l = match loads {
        Weights::Actual(_) => return vec![("重さの集計", "実荷重".into())],
        Weights::Rectangle(l) => l,
    };
    let mut rows = vec![("重さの集計", "長方形と仮定".to_string())];
    match l.roof_area {
        RoofArea::Ratio { roof_area_ratio } => rows.push(("屋根面の面積の比", roof_area_ratio.to_string())),
        RoofArea::Shape { eaves, roof_slope } => {
            rows.push(("軒の出", with_origin(bd_wood::eaves_text(eaves.0), auto.eaves)));
            rows.push(("屋根の勾配", with_origin(bd_wood::slope_text(roof_slope), auto.slope)));
        }
    }
    rows.push(("開口の比", l.opening_ratio.to_string()));
    let weights = [
        ("屋根 G1(屋根面)", l.roof),
        ("太陽光発電設備等 D2(屋根面)", l.solar),
        ("天井断熱材 D1(床面積)", l.ceiling_insulation),
        ("外壁 G2(壁面)", l.outer_wall),
        ("外壁断熱材 D3(壁面)", l.wall_insulation),
        ("窓 D4(開口面)", l.window),
        ("内壁 G3(床面積)", l.inner_wall),
        ("床 G4(床面積)", l.floor),
        ("積載(地震用)P1(床面積)", l.live),
    ];
    rows.extend(weights.map(|(name, v)| (name, format!("{} [kN/m²]", v.0))));
    rows
}

/// 使った固定荷重と積載の値と、それを選んだ面。役割と荷重の組が同じ面は1行にまとめる
fn surface_loads(s: &mut String, w: &WallQuantity, loads: &ActualLoads) -> std::fmt::Result {
    let kn = |v: KnPerM2| bd_wood::number(v.0);
    let count = w.floor_areas.len();
    let names: String = (1..=count).map(|n| format!("[{n}階], ")).collect();
    writeln!(
        s,
        "面ごとに選んだ荷重です。重さは面積 1 m² あたりの値で、傾いた面では勾配なりの面積に、開口を除かずに掛けます。間仕切壁は、両面を合わせた、片側から見た面積あたりの値です。\n"
    )?;
    let is_used = |id: &str| w.surface_loads.iter().any(|l| l.dead.iter().any(|d| d == id));
    let used: Vec<_> = loads.dead.iter().filter(|d| is_used(&d.id)).collect();
    writeln!(s, "#grid(columns: (1fr, 1fr), gutter: 6mm, [")?;
    writeln!(s, "#table(columns: (1fr, auto), align: (left, right),")?;
    writeln!(s, "table.header([固定荷重], [重さ \\[kN/m²\\]]),")?;
    for d in used {
        writeln!(s, "[#{}], [{}],", text(&d.id), kn(d.weight))?;
    }
    writeln!(s, ")], [")?;
    let has_frame = w.columns.is_some();
    let (more, header) = if has_frame { (", auto", ", [架構用 \\[kN/m²\\]]") } else { ("", "") };
    let table =
        format!("#table(columns: (1fr, auto{more}), align: (x, _) => if x == 0 {{ left }} else {{ right }},");
    writeln!(s, "{table}")?;
    writeln!(s, "table.header([積載], [地震用 \\[kN/m²\\]]{header}),")?;
    for l in loads.live.iter().filter(|l| w.surface_loads.iter().any(|x| x.live.as_ref() == Some(&l.id))) {
        write!(s, "[#{}], [{}],", text(&l.id), kn(l.seismic))?;
        if has_frame {
            write!(s, " [{}],", l.frame.map_or("—".into(), kn))?;
        }
        writeln!(s)?;
    }
    writeln!(s, ")])\n")?;
    writeln!(
        s,
        "#table(columns: (auto, 1fr, 1fr, auto, auto, ..(auto,) * {}), align: (x, y) => if x < 4 {{ left }} else {{ right }},",
        2 * count
    )?;
    writeln!(
        s,
        "table.header(table.cell(rowspan: 2)[役割], table.cell(rowspan: 2)[面], table.cell(rowspan: 2)[固定荷重], table.cell(rowspan: 2)[積載], table.cell(rowspan: 2)[重さ g \\ \\[kN/m²\\]], table.cell(colspan: {count}, align: center)[階の上 \\[m²\\]], table.cell(colspan: {count}, align: center)[階の壁 \\[m²\\]], {names}{names}),"
    )?;
    for l in &w.surface_loads {
        write!(
            s,
            "[{}], [#{}], [#{}], [#{}], [{}], ",
            l.role,
            text(&l.ids.join("、")),
            text(&l.dead.join(" + ")),
            text(l.live.as_deref().unwrap_or("—")),
            kn(l.weight)
        )?;
        for a in l.tops.iter().chain(&l.rooms) {
            write!(s, "[{}], ", if a.0 > 0.0 { format!("{:.2}", a.0) } else { "—".into() })?;
        }
        writeln!(s)?;
    }
    writeln!(
        s,
        ")\n\n「階の上」は、重さが階の上の層に全部入る面積、「階の壁」は、階の上下の層に半分ずつ入る面積です。1階の床の重さは、地震力に入れていません。\n"
    )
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

/// 壁の配置の判定の表。側端部分を1行にし、壁率比は2行を合わせて書く
fn balances(s: &mut String, all: &[Balance]) {
    s.push_str(&format!(
        "*壁の配置(四分割法)*\n\n平面の両端から 1/4 の側端部分ごとに壁量充足率を求め、どちらも 1 を超えれば OK とします。そうでないときは、壁率比(小さい方 ÷ 大きい方)が 0.5 以上なら OK とします(#{})。\n\n",
        text(bd_wood::BALANCE.title)
    ));
    s.push_str("#table(columns: (auto, auto, auto, 1fr, 1fr, 1fr, 1fr, auto, auto, auto), align: (x, y) => if x < 3 or x > 7 { center + horizon } else { right + horizon },\n");
    s.push_str(&format!(
        "table.header([階], [方向], [側端 \\ 部分], [床面積 \\ \\[m²\\]], [#{} \\ \\[cm/m²\\]], [必要壁量 \\ \\[cm\\]], [存在壁量 \\ \\[cm\\]], [壁量 \\ 充足率], [壁率比], [判定]),\n",
        math("Lwi")
    ));
    for x in all.chunk_by(|a, b| a.storey == b.storey).rev().flatten() {
        for c in &x.checks {
            let note = if c.is_uncapped { " \\ #text(size: 7pt)[上限なし]" } else { "" };
            s.push_str(&format!(
                "table.cell(rowspan: 2)[{}階], table.cell(rowspan: 2)[{}{note}], ",
                x.storey,
                direction(x.direction)
            ));
            for (row, side) in plan::on_paper(x).into_iter().enumerate() {
                let i = usize::from(side.half.upper);
                s.push_str(&format!(
                    "[#{}], [{:.2}], [{}], [{}], [{}], [{}], ",
                    text(&side.name),
                    side.area.0,
                    bd_wood::ceil_text(side.per_area, 2),
                    bd_wood::ceil_text(side.required.0, 1),
                    floor_text(c.existing[i].0, 1),
                    c.sufficiency_text[i]
                ));
                if row == 0 {
                    s.push_str(&format!(
                        "table.cell(rowspan: 2)[{}], table.cell(rowspan: 2)[{}], ",
                        c.ratio_text,
                        verdict(c.ok)
                    ));
                }
            }
            s.push('\n');
        }
    }
    s.push_str(")\n\n");
    if all.iter().any(|x| x.checks.len() > 1) {
        s.push_str(&format!(
            "「上限なし」は、重なった倍率の和に上限 7 をかけない値で求めた行です。和が 7 を超える壁がある方向では、どちらの値でも基準を満たすことを確かめます(#{})。\n\n",
            text(bd_wood::UNCAPPED.title)
        ));
    }
}

/// 壁の配置の節。側端部分ごとの存在壁量と充足率の図
fn placement_section(s: &mut String, b: &Building, w: &WallQuantity, scale: u32) {
    s.push_str("#pagebreak(weak: true)\n= 壁の配置(四分割法)\n\n");
    s.push_str(
        "黒い一点鎖線が屋内の範囲(床面積に入れた屋外床を含む)の端から 1/4 の線、緑色がX方向の壁を確かめる側端部分、青色がY方向の壁を確かめる側端部分の床で、隅では重なります。側端部分は、端に一番近い通りの名前で「X1側」のように呼びます。\
         赤い形が側端部分の存在壁量に入れた耐力壁で、灰色の壁は入れていません。側端部分ごとの集計は、その側端部分の並びに置きます。必要壁量は「必要壁量」の節で求めた値です。\
         寸法の単位は [mm] です。\n\n",
    );
    if w.balances.iter().any(|x| x.checks.len() > 1) {
        s.push_str("図の値は、重なった倍率の和に上限 7 をかけたものです。かけない値での結果は「判定」の表にあります。\n\n");
    }
    for i in 0..b.storeys.len() {
        s.push_str(&format!(
            "#block(breakable: false)[*{}階* #h(2mm) S=1/{scale}({}) #v(1mm) #{}]\n\n",
            i + 1,
            b.report.paper.name,
            plan::balance_plan(b, w, i, scale)
        ));
    }
}

/// 四分割法の側端部分の、階ごとの床面積の図と表
fn side_areas(s: &mut String, b: &Building, w: &WallQuantity, scale: u32) {
    for i in 0..b.storeys.len() {
        let [figure, table] = plan::side_area_plan(b, w, i, scale);
        let mut note = if i == 0 {
            "壁の配置(四分割法)の検討に使う面積です。黒い一点鎖線が屋内の範囲(床面積に入れた屋外床を含む)の端から 1/4 の線で、緑色がX方向の壁を、青色がY方向の壁を確かめる側端部分です。隅では重なります。同じ色の線は、面積を求めるときに分けた形の境です。端に一番近い通りの名前で「X1側」のように呼びます。\n\n".to_string()
        } else {
            String::new()
        };
        if w.floor_areas[i].counts_voids {
            note += "床面積には、対角線を引いた吹抜けを含めています。\n\n";
        }
        if !w.floor_areas[i].lofts.is_empty() {
            note += "床面積には、破線の小屋裏の、側端部分に入る部分の小屋裏面積を加えています。\n\n";
        }
        s.push_str(&format!(
            "#block(breakable: false, width: 100%, below: 1.1em)[*{}階の側端部分の床面積* #h(2mm) S=1/{scale}({}) #h(1fr) #text(size: 7.5pt, fill: sub)[#{}]\n\n{note}#v(1mm)\n{figure}]\n\n{table}\n",
            i + 1,
            b.report.paper.name,
            text(bd_wood::BALANCE.title)
        ));
    }
}

/// 地震力に対する必要壁量。階全体と側端部分を1つの表にまとめ、単位面積あたりの必要壁量に床面積を掛ける
fn required_table(s: &mut String, w: &WallQuantity) {
    let has = |of: fn(&bd_wood::FloorArea) -> bool| w.floor_areas.iter().any(of);
    let added = match (has(|a| a.counts_voids), has(|a| !a.lofts.is_empty())) {
        (true, true) => "吹抜けと小屋裏面積",
        (true, false) => "吹抜け",
        (false, true) => "小屋裏面積",
        (false, false) => "",
    };
    s.push_str(&format!(
        "#block(breakable: false, sticky: true, width: 100%, above: 1.6em)[*地震力に対する必要壁量*\n\n#{}\n#set text(size: 8pt)\n{}]\n",
        text(&format!(
            "前の表の値に{}床面積を掛けます。側端部分の値は、壁の配置(四分割法)の検討に使います。符号は床面積の図の番号です。",
            if added.is_empty() { String::new() } else { format!("、{added}を含む") }
        )),
        plan::required(w)
    ));
    let usual = match (w.balance_steps.is_empty(), w.floor_areas.len()) {
        (true, _) => "前の表の、その階の値",
        (_, 2) => "前の表の値。上に2階が少しもかからない側端部分は、平屋建ての部分の値",
        _ => {
            "前の表の値。側端部分では、上に3階がかかれば3階建て、2階までなら2階建て、どちらもなければ平屋建ての部分の値"
        }
    };
    let source = format!("{}(階全体)、第四(側端部分)", bd_wood::LW.title);
    // 階によって、吹抜けと小屋裏のどちらを加えるかが違うことがある
    let mut titles: Vec<&str> = Vec::new();
    for x in w.steps.iter().filter(|x| x.id.starts_with("multiplied-")) {
        if !titles.contains(&x.source.title) {
            titles.push(x.source.title);
        }
    }
    let (area, quantity) = if titles.is_empty() {
        (["Af", "符号の所の面積の合計。階全体では Afi"].map(String::from), "Lwi·Af")
    } else {
        let text = format!("符号の所の面積の合計。{added}を含む");
        (["掛ける床面積".into(), text], "Lwi·掛ける床面積")
    };
    let of_area =
        if titles.is_empty() { source.clone() } else { format!("{}(階全体)", titles.join("、")) };
    let row = |name: &str, formula: &str, source| [math(name), math(formula), source];
    let rows = [
        row(&area[0], &area[1], of_area),
        row("Lwi", usual, source.clone()),
        row("必要壁量", quantity, source),
    ];
    formula_table(s, &rows);
}

/// 式の一覧。行は、記号、式、根拠。続く行の根拠が同じなら、欄をつなげて1度だけ書く
fn formula_table(s: &mut String, rows: &[[String; 3]]) {
    s.push_str(
        "#block(breakable: false, width: 100%, below: 1.6em)[#set text(size: 8pt)\n\
         #table(columns: (auto, 2.6fr, 1fr), inset: (x: 5pt, y: 3pt), align: left + horizon, table.header([記号], [式], [根拠]),\n",
    );
    for group in rows.chunk_by(|a, b| a[2] == b[2]) {
        for (i, [name, formula, source]) in group.iter().enumerate() {
            s.push_str(&format!("[#{name}], [#{{{formula}}}], "));
            if i == 0 {
                s.push_str(&format!("table.cell(rowspan: {})[#{}],", group.len(), text(source)));
            }
            s.push('\n');
        }
    }
    s.push_str(")]\n\n");
}

/// 床面積の段。代入の式の代わりに、算定範囲の図と長方形ごとの面積の表を示す
fn floor_area(
    s: &mut String,
    b: &Building,
    w: &WallQuantity,
    storey: usize,
    scale: u32,
    x: &Step,
) -> std::fmt::Result {
    // 単位は表の見出しにあるので、合計の欄では省く
    let title = format!("{0}階床面積 Af{0}", storey + 1);
    let value = |x: &Step| split_unit(&x.result).0.to_string();
    // 吹抜けか小屋裏面積を含めるときは、除いた床面積を小計にし、掛ける床面積を合計にする
    let multiplied = w.steps.iter().find(|m| m.id == format!("multiplied-{}", storey + 1));
    let floor = [title.clone(), value(x)];
    let (subtotal, total) = match multiplied {
        Some(m) => (Some(floor), [m.title.clone(), value(m)]),
        None => (None, floor),
    };
    let source = match multiplied {
        Some(m) if m.source.title.starts_with(x.source.title) => m.source.title.to_string(),
        Some(m) => format!("{}、{}", x.source.title, m.source.title),
        None => x.source.title.to_string(),
    };
    let [figure, table] = plan::area_plan(b, &w.floor_areas, storey, scale, subtotal, total);
    writeln!(
        s,
        "#block(breakable: false, width: 100%, below: 1.1em)[*#{}* #h(2mm) S=1/{scale}({}) #h(1fr) #text(size: 7.5pt, fill: sub)[#{}]\n#v(1mm)\n{figure}]\n\n{table}",
        math(&title),
        b.report.paper.name,
        text(&source)
    )
}

/// 物置などに使う小屋裏のある階ごとの、小屋裏面積。上の階を上に書く。小屋裏がなければ何も書かない
fn loft_table(s: &mut String, w: &WallQuantity) {
    if w.lofts.is_empty() {
        return;
    }
    s.push_str(&format!(
        "#block(breakable: false, width: 100%, above: 1.6em, below: 1.6em)[*小屋裏面積* #h(1fr) #text(size: 7.5pt, fill: sub)[#{}]\n\n#{}\n#set text(size: 8pt)\n\
         #table(columns: (auto, 1.4fr, 1fr, 1fr, 1fr, 1.3fr, 1fr), align: (x, y) => if x < 2 or y == 0 {{ center + horizon }} else {{ right + horizon }}, table.header([階], [小屋裏の面], [水平投影面積 A \\ \\[m²\\]], [階の床面積 \\ \\[m²\\]], [A ÷ 階の床面積], [内法高さの平均 h \\ \\[m\\]], [小屋裏面積 a \\ \\[m²\\]]),\n",
        text(bd_wood::LOFT_AREA.title),
        text("a = h/2.1 × A。A が階の床面積の 1/8(0.125)以下なら、a = 0 とします。小屋裏のある階と、それより下のすべての階の床面積に加えます。同じ階に2つ以上あれば、A は合計、h は最大の値です。")
    ));
    for l in w.lofts.iter().rev() {
        // 1/8 をわずかに超える値が 0.125 に見えないように、切り上げる
        s.push_str(&format!(
            "[{}階], [#{}], [{:.4}], [{:.4}], [{}], [{}], [*{}*],\n",
            l.storey,
            text(&l.ids.join("、")),
            l.plan.0,
            l.floor.0,
            bd_wood::ceil_text(l.plan.0 / l.floor.0, 4),
            bd_wood::meters(l.height),
            if l.is_counted { format!("{:.4}", l.whole().0) } else { "0".into() }
        ));
    }
    s.push_str(")]\n\n");
}

/// 風圧力に対する必要壁量。見付面積の図と、階と方向ごとの値の表。
/// 入力した値を使うときも、確かめられるように、面の形から求めた値を並べる
fn wind_quantity(s: &mut String, b: &Building, w: &WallQuantity, steps: &[&Step]) -> std::fmt::Result {
    let (figure, scale) = plan::projection_plan(b, &w.projections);
    let upper = if b.storeys.len() > 2 {
        "そのうち濃い所が2階、さらに濃い所が3階"
    } else {
        "そのうち濃い所が2階"
    };
    writeln!(
        s,
        "#block(breakable: false, width: 100%, above: 1.6em, sticky: true)[*風圧力に対する必要壁量* #h(1fr) #text(size: 7.5pt, fill: sub)[#{}]\n\n\
         必要壁量 = 見付面積 × 見付面積に乗じる値 {} [cm/m²]。見付面積は、外側の面(外壁、屋根、屋外床)の仕上げ面までの形を鉛直な面に投影し、重なる所を1度だけ数えます。\
         青い範囲が1階、{upper}の見付面積で、灰色は入れていない所です。\
         輪郭に沿う一点鎖線は面の角を書いた線(通り芯、垂木の下端など)で、添えた数値はそこから仕上げ面までの厚み \\[mm\\] です。水平な一点鎖線は各階の床の高さ、破線は数える範囲の下端です。図の縮尺は S=1/{scale}({}) です。\n\n{figure}]\n",
        text(bd_wood::PROJECTED.title),
        b.wind_wall_quantity_per_area,
        b.report.paper.name
    )?;
    writeln!(
        s,
        "#block(breakable: false, width: 100%, below: 1.6em)[#table(columns: (auto, auto, 1.5fr, 1fr, 1fr, 1fr), align: (x, y) => if x < 2 {{ center + horizon }} else {{ right + horizon }}, table.header([階], [方向], [数える範囲の下端 \\ (設計GLから) \\[mm\\]], [形から求めた \\ 見付面積 \\[m²\\]], [計算に使う \\ 見付面積 \\[m²\\]], [必要壁量 \\ \\[cm\\]]),"
    )?;
    for (i, storey) in b.storeys.iter().enumerate().rev() {
        for p in &w.projections {
            let found = bd_wood::ceil_text(p.areas[i].0, 3);
            let used = match (storey.wind_area, p.direction) {
                (None, _) => found.clone(),
                (Some(a), Direction::X) => format!("{}(入力値)", a.x.0),
                (Some(a), Direction::Y) => format!("{}(入力値)", a.y.0),
            };
            let name = direction(p.direction);
            let id = format!("wind-{}{}", i + 1, name.to_lowercase());
            let quantity = steps.iter().find(|x| x.id == id).map_or("—", |x| split_unit(&x.result).0);
            writeln!(
                s,
                "[{}階], [{name}], [{}], [{found}], [{used}], [*{quantity}*],",
                i + 1,
                bd_wood::number(p.bottoms[i].0)
            )?;
        }
    }
    writeln!(s, ")]\n")
}

/// 結果を、値と、かっこ付きの単位に分ける
fn split_unit(result: &str) -> (&str, &str) {
    result.split_once(' ').unwrap_or((result, ""))
}

/// 階だけが違う段の集まり。階によらない段は1つだけになる
fn storey_items<'a>(steps: impl IntoIterator<Item = &'a Step>) -> Vec<Vec<&'a Step>> {
    let mut items: Vec<Vec<&Step>> = Vec::new();
    for x in steps {
        match items.iter_mut().find(|r| r[0].title == x.title) {
            Some(r) => r.push(x),
            None => items.push(vec![x]),
        }
    }
    items
}

/// 単位面積あたりの必要壁量まで。階を行に、項目を欄に並べた値の表と、式の一覧に分け、式は1度だけ書く。
/// 行の数は決まっていて、どちらもA4横の1ページに収まるので、ページをまたがせない
fn seismic_table(s: &mut String, w: &WallQuantity, steps: &[&Step]) -> std::fmt::Result {
    // 床面積を掛けた後は、次の表に書く
    let items = storey_items(
        steps.iter().copied().filter(|x| !["multiplied-", "seismic-"].iter().any(|id| x.id.starts_with(id))),
    );
    let by_surfaces = steps.iter().any(|x| x.id.starts_with("top-"));
    let inputs = if by_surfaces { " g、Co と面の面積" } else { " G1、D1、Co など" };
    let mut note = format!(
        "記号の添え字 i は階です。式の{inputs}は「建物の概要と入力値」の値で、計算には、表示のために丸める前の値を使います。"
    );
    if steps
        .iter()
        .any(|x| x.id.starts_with("lw-") && plan::per_area_text(x.value) != split_unit(&x.result).0)
    {
        note.push_str("Lwi は、次の表の掛け算を確かめられるよう小数第4位まで書きます。");
    }
    // 建物より階数の少ない側端部分に使う段を、みなす階数ごとに分ける。階数の多い順
    let lower: Vec<&[Step]> = w.balance_steps.chunk_by(|a, b| a.as_storeys == b.as_storeys).collect();
    for storeys in lower.iter().filter_map(|part| part[0].as_storeys) {
        note.push_str(&format!(
            "「{}の部分」は、四分割法で、上に{}階が少しもかからない側端部分に使う値です。",
            bd_wood::storeys_name(storeys),
            storeys + 1
        ));
    }
    s.push_str(&format!(
        "#block(breakable: false, width: 100%, above: 1.6em)[*地震力に対する、単位面積あたりの必要壁量*\n\n#{}\n#set text(size: 8pt)\n",
        math(&note)
    ));
    // 欄が多いので、重さを求めるための値と、階の重さから後の値とで、表を分ける。床面積は、後の表で使う
    let by_storey: Vec<&Vec<&Step>> = items.iter().filter(|r| r[0].storey.is_some()).collect();
    let first_weight = by_storey.iter().position(|r| split_unit(&r[0].result).1 == "[kN]").unwrap_or(0);
    let (before, after) = by_storey.split_at(first_weight);
    let (area, before): (Vec<_>, Vec<_>) =
        before.iter().partition(|r| ["area-", "loft-"].iter().any(|id| r[0].id.starts_with(id)));
    if !before.is_empty() {
        storey_table(s, &before, &[])?;
    }
    storey_table(s, &[area, after.to_vec()].concat(), &lower)?;
    s.push_str("]\n");
    let symbol = |x: &Step| x.title.rsplit(' ').next().unwrap_or(&x.title).to_string();
    let with_value = |x: &Step| {
        let value = math(&format!("= {} = {}", x.substitution, x.result));
        format!("{} + linebreak() + {value}", math(&x.formula))
    };
    let mut rows: Vec<[String; 3]> = items
        .iter()
        .map(|r| {
            let x = r[0];
            let source = x.source.title.to_string();
            match x.storey {
                // 名前は値の表にあるので、記号だけにする
                Some(_) => [math(&symbol(x)), math(&x.formula), source],
                // 値の表に載らないので、代入と結果も添える
                None => [math(&x.title), with_value(x), source],
            }
        })
        .collect();
    // 階数を減らして求めるときは、式が違うものだけを書く
    let is_different =
        |x: &&Step| !by_surfaces || ["side-floor-", "side-top-"].iter().any(|kind| x.id.starts_with(kind));
    for x in w.balance_steps.iter().filter(is_different) {
        let own = symbol(x);
        let is_shared = items.iter().any(|r| symbol(r[0]) == own);
        let part = bd_wood::storeys_name(x.as_storeys.unwrap_or(1));
        let row = [
            math(&if is_shared { format!("{part}の部分の {own}") } else { own }),
            with_value(x),
            // 除く床の重さは、みなす階数によらず同じ値
            x.source.title.to_string(),
        ];
        if is_shared || !rows.iter().any(|r| r[0] == row[0]) {
            rows.push(row);
        }
    }
    formula_table(s, &rows);
    for (note, titles) in unverified(w.balance_steps.iter().map(|x| (x.source, x.source.title))) {
        s.push_str(&format!("- #{}\n\n", text(&format!("根拠({}): {note}。", titles.join("、")))));
    }
    Ok(())
}

/// 階を行に、項目を欄に並べた値の表。建物と同じに、上の階を上に書く。`lower` は、みなす階数ごとの段で、
/// あれば「2階建ての部分」「平屋建ての部分」のように分けてまとめる
fn storey_table(s: &mut String, items: &[&Vec<&Step>], lower: &[&[Step]]) -> std::fmt::Result {
    let (names, head) = if lower.is_empty() { (1, "[階]") } else { (2, "[部分], [階]") };
    write!(s, "#table(columns: (..(auto,) * {names}, ..(1fr,) * {}), ", items.len())?;
    writeln!(
        s,
        "align: (x, y) => if x < {names} or y == 0 {{ center + horizon }} else {{ right + horizon }},"
    )?;
    write!(s, "table.header({head}, ")?;
    for x in items.iter().map(|r| r[0]) {
        // 単位の途中では折り返さない
        write!(s, "[#{} #box({})], ", math(&x.title), text(split_unit(&x.result).1))?;
    }
    writeln!(s, "),")?;
    let mut row = |name: &str, of: &dyn Fn(&[&Step]) -> Option<Step>| {
        write!(s, "{name}, ")?;
        for item in items {
            let is_answer = ["lw-", "load-"].iter().any(|id| item[0].id.starts_with(id));
            let is_per_area = item[0].id.starts_with("lw-");
            let value = of(item).map_or("—".to_string(), |x| {
                if is_per_area { plan::per_area_text(x.value) } else { split_unit(&x.result).0.to_string() }
            });
            let value = text(&value);
            write!(s, "{}, ", if is_answer { format!("[*#{value}*]") } else { format!("[#{value}]") })?;
        }
        writeln!(s)
    };
    let mut storeys: Vec<usize> = items.iter().flat_map(|r| r.iter()).filter_map(|x| x.storey).collect();
    storeys.sort_unstable();
    storeys.dedup();
    let whole = |item: &[&Step], storey| item.iter().find(|x| x.storey == Some(storey)).map(|x| (*x).clone());
    let count = storeys.len();
    for (i, storey) in storeys.into_iter().rev().enumerate() {
        // まとめの欄は、最初の行にだけ書く
        let part = if i == 0 && !lower.is_empty() {
            format!("table.cell(rowspan: {count})[{}の部分], ", bd_wood::storeys_name(count))
        } else {
            String::new()
        };
        row(&format!("{part}[{storey}階]"), &|item| whole(item, storey))?;
    }
    for (part, storeys) in lower.iter().filter_map(|part| Some((part, part[0].as_storeys?))) {
        // 床面積と階の壁の重さは、階数を減らしても同じ値。床面積だけから求めるときは、重さの集計を分けていない
        let by_surfaces = part.iter().any(|x| x.id.starts_with("side-weight-"));
        for storey in (1..=storeys).rev() {
            let name = if storey == storeys {
                format!("table.cell(rowspan: {storeys})[{}の部分], ", bd_wood::storeys_name(storeys))
            } else {
                String::new()
            };
            row(&format!("{name}[{storey}階]"), &|item| {
                let kind = item[0].id.trim_end_matches(|c: char| c == '-' || c.is_ascii_digit());
                let id = format!("side-{kind}-{storeys}-{storey}");
                let is_same = ["area", "loft", "walls"].contains(&kind) || kind == "top" && storey < storeys;
                let same = || whole(item, storey).filter(|_| by_surfaces && is_same);
                part.iter().find(|x| x.id == id).cloned().or_else(same)
            })?;
        }
    }
    writeln!(s, ")\n")
}

fn specs(s: &mut String, b: &Building, w: &WallQuantity, scale: u32) -> std::fmt::Result {
    writeln!(
        s,
        "#table(columns: (auto, auto, 1.15fr, auto, 1fr), align: (center + horizon, center + horizon, left + horizon, right + horizon, left + horizon),"
    )?;
    writeln!(s, "table.header([符号], [凡例], [仕様], [倍率], [根拠]),")?;
    // 行の高さをそろえるため、どの凡例にも一番高い形と同じ高さを取る。仕様が折り返す行だけは高くなる
    let samples =
        w.specs.iter().map(|x| b.wall_spec(&x.symbol).map(|s| plan::symbol_sample(&*s.element, scale)));
    let samples: Vec<(String, f64)> = samples.map(Option::unwrap_or_default).collect();
    let tallest = samples.iter().map(|x| x.1).fold(0.0, f64::max);
    for (x, (shape, _)) in w.specs.iter().zip(samples) {
        let shape = format!("box(height: {tallest:.3}mm, align(horizon, {shape}))");
        let multiplier = floor_text(x.multiplier, 2);
        writeln!(
            s,
            "[#{}], [#{shape}], [#{}], [{multiplier}], [#{}],",
            text(&x.symbol),
            text(&x.spec),
            text(x.source.title)
        )?;
    }
    writeln!(s, ")\n")?;
    let mut notes = vec![format!("壁量の求め方: {}", bd_wood::EXISTING.title)];
    if w.sources.contains(&bd_wood::COMBINATION) {
        notes.push(format!("重ねたときの倍率: {}", bd_wood::COMBINATION.title));
    }
    if w.sources.contains(&bd_wood::SLANTED) {
        notes.push(format!("斜めの壁に掛ける cos²θ: {}", bd_wood::SLANTED.title));
        notes.push(format!("斜めの壁: {}", bd_wood::SLANTED.unverified));
    }
    let used = w.specs.iter().map(|x| (x.source, x.symbol.as_str()));
    notes.extend(
        unverified(used).into_iter().map(|(note, symbols)| format!("{}: {note}", symbols.join("、"))),
    );
    writeln!(s, "#text(size: 7.5pt)[")?;
    for x in notes {
        writeln!(s, "- #{}", text(&x))?;
    }
    writeln!(s, "]\n")
}

/// 根拠の確かめられていない点。同じ点は1つにまとめ、当てはまるものの名前を添える
fn unverified<'a>(
    used: impl Iterator<Item = (bd_model::Source, &'a str)>,
) -> Vec<(&'static str, Vec<&'a str>)> {
    let mut out: Vec<(&'static str, Vec<&'a str>)> = Vec::new();
    for (source, name) in used.filter(|(x, _)| !x.unverified.is_empty()) {
        match out.iter_mut().find(|(note, _)| *note == source.unverified) {
            Some((_, names)) if names.contains(&name) => {}
            Some((_, names)) => names.push(name),
            None => out.push((source.unverified, vec![name])),
        }
    }
    out
}

/// 図の倍率が、仕様の倍率の和と違う所の説明
fn corrections(s: &mut String, w: &WallQuantity) -> std::fmt::Result {
    // 配置による低減。理由ごとに表を分け、同じ階・仕様・値の壁をまとめる
    let mut reduced: Vec<(usize, &WallRow, &Reduction, Vec<&str>)> = Vec::new();
    for (storey, row) in w.walls.iter().enumerate().flat_map(|(i, rows)| rows.iter().map(move |r| (i, r))) {
        let Some(reduction) = &row.reduction else { continue };
        let same = |(i, r, x, _): &&mut (usize, &WallRow, &Reduction, Vec<&str>)| {
            *i == storey && r.symbol == row.symbol && *x == reduction
        };
        match reduced.iter_mut().find(same) {
            Some((.., ids)) => ids.push(&row.id),
            None => reduced.push((storey, row, reduction, vec![&row.id])),
        }
    }
    reduced.sort_by_key(|(storey, ..)| std::cmp::Reverse(*storey));
    let mut reasons: Vec<&Reduction> = Vec::new();
    for (_, _, r, _) in &reduced {
        if !reasons.iter().any(|x| x.reason == r.reason) {
            reasons.push(r);
        }
    }
    for x in reasons {
        writeln!(s, "#{}\n", text(&format!("{}({})", x.reason, x.source.title)))?;
        writeln!(
            s,
            "#table(columns: (auto, auto, 1fr, auto, auto), align: (center, center, left, right, right),"
        )?;
        writeln!(s, "table.header([階], [符号], [壁], [#{}], [低減後の倍率]),", text(x.symbol))?;
        for (storey, row, r, ids) in reduced.iter().filter(|(_, _, r, _)| r.reason == x.reason) {
            writeln!(
                s,
                "[{}階], [*#{}*], [#{}], [{}], [{}],",
                storey + 1,
                text(&row.symbol),
                text(&ids.join("、")),
                floor_text(r.factor, 3),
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
            "#table(columns: (auto, auto, 1fr, 1fr, auto, auto, 1.6fr), align: (center, center, left, left, right, right, left),"
        )?;
        writeln!(s, "table.header([階], [通り], [区間], [符号], [倍率の和], [上限], [上限の出所]),")?;
        for (storey, segments) in w.segments.iter().enumerate().rev() {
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
                    text(x.combination.as_deref().unwrap_or(bd_wood::COMBINATION.title))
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
        let read = |n: &str| std::fs::read_to_string(format!("{dir}/{n}")).map(Some);
        let mut f = bd_model::load(bd_model::ENTRY, read).unwrap();
        // 高さと屋根の形は、検算と同じ値にする
        let t = f.get_mut("project.toml").unwrap();
        *t = t
            .replace("height = \"auto\"", "height = 7.2")
            .replace("eaves = \"auto\"", "roof_area_ratio = 1.3")
            .replace("roof_slope = \"auto\"", "");
        f
    }

    fn body(files: &Files) -> String {
        let b = bd_model::parse(files, bd_walls::TYPES).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        source(&b, &w, plan::scale(&b, &w).unwrap(), Meta { input_hash: "0123456789abcdef0123" })
    }

    /// 小屋裏面積の求め方の表と、床面積の図と表の小屋裏の行。1/8 以下なら、加えない理由だけを書く
    #[test]
    fn prints_lofts() {
        let with = |x: &str, aggregation: &str| {
            let mut f = sample();
            let t = f.get_mut("project.toml").unwrap();
            let corner = |x: &str, y: &str| format!("[\"{x}\", \"{y}\", \"RFL\"]");
            let outline = [(x, "Y2"), ("X5", "Y2"), ("X5", "Y4"), (x, "Y4")].map(|(x, y)| corner(x, y));
            let row = format!(
                "LO = {{ role = \"小屋裏\", dead_load = \"合板24\", live_load = \"居室\", average_ceiling_height = 600, outline = [{}] }}",
                outline.join(", ")
            );
            *t = t
                .replace("[surfaces]\n", &format!("[surfaces]\n{row}\n"))
                .replace("aggregation = \"actual\"", &format!("aggregation = \"{aggregation}\""));
            body(&f)
        };
        for aggregation in ["actual", "rectangle"] {
            let t = with("X3", aggregation);
            for part in ["*小屋裏面積*", "1.820 × 1.820 × 0.600 / 2.1(2階の小屋裏)", "小屋裏面積を含む"]
            {
                assert!(t.contains(part), "{aggregation}: {part}");
            }
            // 表の合計は、単位面積あたりの必要壁量に掛ける面積
            assert!(t.contains("14.1960"), "{aggregation}");
        }
        let t = with("X4", "actual");
        assert!(t.contains("*小屋裏面積*") && !t.contains("2階の小屋裏)") && !t.contains("14.1960"));
        assert!(!body(&sample()).contains("*小屋裏面積*"));
        // 2階の東半分を吹抜けにすると、両方の名前を並べる
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let floor = r#"live_load = "居室", outline = [["X1", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"]"#;
        assert_eq!(t.matches(floor).count(), 1);
        let rows = r#"VF = { role = "吹抜け", outline = [["X3", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X3", "Y5", "2F梁"]] }
LO = { role = "小屋裏", average_ceiling_height = 600, outline = [["X3", "Y2", "RFL"], ["X5", "Y2", "RFL"], ["X5", "Y4", "RFL"], ["X3", "Y4", "RFL"]] }"#;
        *t = t
            .replace(floor, &floor.replace("X5", "X3"))
            .replace("[surfaces]\n", &format!("[surfaces]\n{rows}\n"))
            .replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        assert!(body(&f).contains("吹抜けと小屋裏面積を含む"));
    }

    #[test]
    fn prints_slanted_walls_and_floors() {
        let mut f = sample();
        let text = include_str!("../../../examples/sample-slanted/project.toml");
        f.texts = [("project.toml".into(), text.into())].into();
        let t = body(&f);
        // 台形の床、cos²θ を掛けた式、向きごとのN値、根拠
        for part in [
            "(5.460 + 7.280) × 0.910 ÷ 2",
            "4.50 × ",
            "\"91.0²\"",
            "\"91.0² + 45.5²\"",
            "\"45.5²\"",
            "\"45.5² + 91.0²\"",
            "Y1+227.5",
            "斜め26.6°",
            "建築基準整備促進事業",
        ] {
            assert!(t.contains(part), "{part}");
        }
        assert!(!t.contains("斜めは") && !t.contains("Y1〜Y1+455"));
        assert!(!body(&sample()).contains("斜め26.6°"));
        assert!(pdf(&f).unwrap().starts_with(b"%PDF"));
    }

    /// 表で見える文字を、書いた順に空白でつなぐ。色と、位置をそろえるための見えない文字は除く
    fn words(table: &str) -> String {
        let parts: Vec<&str> = table.split('"').collect();
        let quoted = parts.chunks(2).filter_map(|x| x.get(1).map(|t| (x[0], *t)));
        let seen = quoted.filter(|(before, t)| !t.starts_with('#') && !before.contains("hide("));
        seen.map(|(_, t)| t).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn typesets_without_warnings() {
        let (doc, warnings) = typeset::typeset(body(&sample())).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!((2..=18).contains(&doc.pages().len()));
    }

    #[test]
    fn faces_written_twice_are_warned_about_next_to_the_judgement() {
        assert!(!body(&sample()).contains("警告:"));
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let row = t.lines().find(|l| l.starts_with("A1 = ")).unwrap().to_string();
        *t = t.replace(&row, &format!("{row}\n{}", row.replace("A1 = ", "E99 = ")));
        let s = body(&f);
        let (before, after) = s.split_once("= 建物の概要と入力値").unwrap();
        assert!(
            before.contains("surfaces.A1: 面 E99 と、同じ所で重なって") && !after.contains("E99 と、同じ所")
        );
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn a_foot_above_an_undecided_column_is_marked() {
        // 1階の出隅の柱をなくす。両隣の1階の柱が決められず、その真上の2階の柱脚も決められない
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let from = r#"C2 = { role = "柱", from = ["X5", "Y1", "1F土台"]"#;
        assert!(t.contains(from) && !body(&sample()).contains("引抜き力をたどれず"));
        *t = t.replace(from, &from.replace("1F土台", "2F梁"));
        *t = t
            .lines()
            .filter(|l| !l.starts_with("W2 ") && !l.starts_with("W7 "))
            .map(|l| format!("{l}\n"))
            .collect();
        let whole = body(&f);
        let s = whole.split("= 柱頭・柱脚の接合部").nth(1).unwrap();
        assert!(s.contains("ろ/?") && s.contains("接合方法を決められない1階の柱と"));
        // 図では、1階の柱2本にも「?」を書く
        let lower = s.split("*1階*").nth(1).unwrap().split("階の柱*").next().unwrap();
        assert_eq!(lower.matches("\"?\"").count(), 2, "{lower}");
        let (_, warnings) = typeset::typeset(whole).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn joints_show_what_the_table_cannot_cover() {
        let whole = body(&sample());
        let s = whole.split("= 柱頭・柱脚の接合部").nth(1).unwrap();
        // 差 5.00 に補正値 0.50 を含む柱と、低い方の階の図の符号
        assert!(s.contains(r#"[#"0.00|＼4.50"], [0.50], [5.00], [0.8]"#), "{s}");
        assert!(s.contains("[*5.00*]") && s.contains("—/ぬ") && s.contains("ろ/へ"));
        assert!(!s.contains("超") && whole.contains("告示の表から選べました"));

        // 1階を 3.4 m にし、面材2面とたすき掛けを重ねる。引抜き力を受ける柱のない、2階だけの柱と壁も足す
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        for (from, to) in [
            ("2FL = { height = 3350 }", "2FL = { height = 3950 }"),
            ("RFL = { height = 6022 }", "RFL = { height = 6622 }"),
            (r#"W9 = { spec = "B""#, r#"W9 = { spec = "C""#),
            (r#", foot = "to" }"#, " }"),
            (
                "[walls]\n",
                r#"[walls]
Z1 = { spec = "A", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台", top = "2F梁", side = "-Y" }
Z2 = { spec = "A", from = ["X2", "Y2"], to = ["X4", "Y2"], bottom = "2F梁", top = "RFL", side = "+Y" }
"#,
            ),
            (
                "[members]\n",
                r#"[members]
P1 = { role = "柱", from = ["X2", "Y2", "2F梁"], to = ["X2", "Y2", "RFL"], section = "120x120" }
P2 = { role = "柱", from = ["X4", "Y2", "2F梁"], to = ["X4", "Y2", "RFL"], section = "120x120" }
"#,
            ),
        ] {
            assert!(t.contains(from), "{from}");
            *t = t.replacen(from, to, 1);
        }
        let whole = body(&f);
        assert!(
            whole.contains(
                "N値が告示の表の範囲を超える所が 1 か所、接合方法を決められない所が 2 か所あります"
            )
        );
        let s = whole.split("= 柱頭・柱脚の接合部").nth(1).unwrap();
        assert!(
            s.contains("—/超")
                && s.contains("5.6 を超える")
                && s.contains("柱 P1(X2 Y2) の真下に1階の柱がなく")
        );
        assert!(s.contains(&math("H1/2.7")) && s.contains("[1.260]"));
        let (_, warnings) = typeset::typeset(whole).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn a_column_under_two_columns_has_a_row_for_each() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        for (from, to) in [
            (
                r#"C25 = { role = "柱", from = ["X2", "Y1", "2F梁"], to = ["X2""#,
                r#"C25 = { role = "柱", from = ["X3", "Y1", "2F梁"], to = ["X3""#,
            ),
            (
                r#"W21 = { spec = "A", from = ["X1", "Y1"], to = ["X2""#,
                r#"W21 = { spec = "A", from = ["X1", "Y1"], to = ["X3""#,
            ),
        ] {
            assert!(t.contains(from), "{from}");
            *t = t.replace(from, to);
        }
        let s = body(&f);
        let row = s.lines().position(|l| l.contains("[*2.15*]")).unwrap();
        assert!(s.lines().nth(row).unwrap().contains("table.cell(rowspan: 2, breakable: false)[2.50]"));
        // 2行目は、2本目の2階の柱の欄だけ
        let next = s.lines().nth(row + 1).unwrap();
        assert_eq!(next.matches("], ").count(), 5, "{next}");
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 円の柱は丸で描き、図の説明にも書く。壁の符号の見本の柱は四角のまま
    #[test]
    fn a_round_column_is_drawn_as_a_circle() {
        let before = body(&sample());
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let row = r#"to = ["X2", "Y5", "2F梁"], section = "#;
        assert_eq!(t.matches(&format!("{row}\"120x120\"")).count(), 1);
        *t = t
            .replace(&format!("{row}\"120x120\""), &format!("{row}\"丸太\""))
            .replace("[sections]\n", "[sections]\n\"丸太\" = { shape = \"circle\", diameter = 120 }\n");
        let after = body(&f);
        let posts = |s: &str| s.matches("mm, fill: white, stroke:").count();
        // 存在壁量の図、四分割法の図、負担する床面積の図、接合部の図、断面の表の図に1つずつ
        assert_eq!(posts(&after), posts(&before) + 5);
        assert!(before.contains("対角線入りの四角が柱") && after.contains("対角線入りの四角と丸が柱"));
        let (_, warnings) = typeset::typeset(after).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn crowded_lines_fit_on_the_page() {
        // 近い位置に壁の列が何本もあり、行をずらして並べる建物
        let crowded = |count: usize| {
            let mut f = sample();
            let t = f.get_mut("project.toml").unwrap();
            let (mut columns, mut walls) = (String::new(), String::new());
            for i in 0..count {
                let x = 200 + i * 130;
                for (n, y) in [(0, "Y2"), (1, "Y3")] {
                    columns += &format!(
                        "P{i}_{n} = {{ role = \"柱\", from = [\"X1\", \"{y}\", \"1F土台\"], to = [\"X1\", \"{y}\", \"2F梁\"], offset = [{x}, 0, 0], section = \"105x105\" }}\n"
                    );
                }
                walls += &format!(
                    "P{i} = {{ spec = \"C\", from = [\"X1\", \"Y2\"], to = [\"X1\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\", offset = [{x}, 0, 0] }}\n"
                );
            }
            *t = t
                .replace("[members]\n", &format!("[members]\n{columns}"))
                .replace("[walls]\n", &format!("[walls]\n{walls}"))
                .replace(
                    "[sections]\n",
                    "[sections]\n105x105 = { shape = \"rectangle\", width = 105, depth = 105 }\n",
                );
            f
        };
        let f = crowded(23);
        let (_, warnings) = typeset::typeset(body(&f)).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        assert_eq!(w.lines[0].iter().filter(|l| l.direction == Direction::Y).count(), 25);
        // 紙に収まらない分は、縮尺を変えずに集計表と文字を縮める
        let scale = plan::scale(&b, &w).unwrap();
        assert_eq!(scale, 50);
        assert!(!plan::plan(&b, &w, 0, scale).starts_with("scale(100.0000%"));
        assert!(plan::plan(&b, &w, 1, scale).starts_with("scale(100.0000%"));
        // 文字を下限より小さくはせず、用紙を選び直してもらう
        let Err(Error::Input(message)) = pdf(&crowded(24)) else { panic!("収まらない集計表") };
        assert!(message[0].contains("6 ポイント"), "{message:?}");
        let mut wide = crowded(24);
        let t = wide.get_mut("project.toml").unwrap();
        *t = t.replace("paper = \"A4\"", "paper = \"A4横\"");
        assert!(pdf(&wide).is_ok());
    }

    #[test]
    fn paper_and_scale_can_be_chosen() {
        let with = |paper: &str, scale: &str| {
            let mut f = sample();
            let t = f.get_mut("project.toml").unwrap();
            *t = t.replace("paper = \"A4\"", &format!("paper = \"{paper}\""));
            *t = t.replace("scale = \"auto\"", &format!("scale = \"{scale}\""));
            f
        };
        // 用紙 mm、選んだ縮尺、図に書く縮尺
        for (paper, size, chosen, scale) in [
            ("A4", [210.0, 297.0], "auto", 50),
            ("A4横", [297.0, 210.0], "auto", 50),
            ("A3", [297.0, 420.0], "auto", 30),
            ("A3横", [420.0, 297.0], "1/100", 100),
            ("A4", [210.0, 297.0], "1/200", 200),
        ] {
            let source = body(&with(paper, chosen));
            assert!(source.contains(&format!("S=1/{scale}({paper})")), "{paper} {chosen}");
            let (doc, warnings) = typeset::typeset(source).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            let page = doc.pages()[0].frame.size();
            assert!((page.x.to_mm() - size[0]).abs() < 0.01 && (page.y.to_mm() - size[1]).abs() < 0.01);
        }
        let Err(Error::Input(message)) = pdf(&with("A4", "1/20")) else { panic!("収まらない縮尺") };
        assert!(message[0].contains("1/20") && message[0].contains("1/50"), "{message:?}");
    }

    /// 小さい縮尺でも、柱頭と柱脚の符号を1つの図に並べて書く
    #[test]
    fn both_ends_share_one_figure_at_small_scales() {
        for scale in ["1/200", "1/500"] {
            let mut f = sample();
            let t = f.get_mut("project.toml").unwrap();
            *t = t.replace("scale = \"auto\"", &format!("scale = \"{scale}\""));
            let whole = body(&f);
            let s = whole.split("= 柱頭・柱脚の接合部").nth(1).unwrap();
            let s = s.split("= 柱の小径").next().unwrap();
            assert_eq!(s.matches(&format!("S={scale}")).count(), 2);
            assert!(s.contains("text(size: 7pt, \"ろ/へ\")") && s.contains("text(size: 7pt, \"—/ぬ\")"));
            let (_, warnings) = typeset::typeset(whole).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }

    /// 代表の高さをずらせば、横架材の天端の間とは書かない
    #[test]
    fn a_shifted_storey_height_is_named_so() {
        let mut f = sample();
        assert!(body(&f).contains("階高(横架材の天端の間)"));
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace(r#"beam_level = "2F梁""#, r#"beam_level = { level = "2F梁", offset = -150.3 }"#);
        let text = body(&f);
        assert!(
            text.contains("階高(層の代表の高さの間)") && text.contains("1階 2649.7 [mm]、2階 2850.3 [mm]")
        );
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

    /// 2階の床を、幅 52 mm の溝で `count` 本に分けた見本。溝は吹抜けになる
    fn grooved(count: usize) -> Files {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let line = t.lines().find(|l| l.starts_with("F2 = ")).unwrap().to_string();
        let strip = |i: usize| {
            let (low, high) = (i * 104, if i + 1 == count { 3640 } else { i * 104 + 52 });
            let at =
                |y: &str, x: usize| format!("{{ at = [\"X1\", \"{y}\", \"2F梁\"], offset = [{x}, 0, 0] }}");
            format!(
                "F2-{i} = {{ role = \"床\", dead_load = \"合板24\", live_load = \"居室\", outline = [{}, {}, {}, {}] }}",
                at("Y1", low),
                at("Y1", high),
                at("Y5", high),
                at("Y5", low)
            )
        };
        let gap = |i: usize| {
            let at =
                |y: &str, x: usize| format!("{{ at = [\"X1\", \"{y}\", \"2F梁\"], offset = [{x}, 0, 0] }}");
            let (low, high) = (i * 104 + 52, (i + 1) * 104);
            let corners = [at("Y1", low), at("Y1", high), at("Y5", high), at("Y5", low)].join(", ");
            format!("V{i} = {{ role = \"吹抜け\", outline = [{corners}] }}")
        };
        let rows: Vec<String> = (0..count).map(strip).chain((0..count - 1).map(gap)).collect();
        *t = t.replace(&line, &rows.join("\n"));
        f
    }

    #[test]
    fn shows_where_the_floor_area_comes_from() {
        let s = body(&sample());
        // 3.64 × 3.64 = 13.2496。1階と2階に1つずつ
        assert_eq!(s.matches("\"3.640 × 3.640\"").count(), 2, "{s}");
        // 図の横の表と、必要壁量の表
        assert_eq!(s.matches("\"13.2496\"").count(), 4);
        let s = body(&grooved(3));
        assert!(s.contains("\"③\"") && s.contains("\"0.052 × 3.640\""));
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 含めた吹抜けは、図の横の表で見分けられる。側端部分は、吹抜けの有無で分けない
    #[test]
    fn a_counted_void_is_named_in_the_table() {
        let mut f = grooved(3);
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replacen("aggregation = \"actual\"", "aggregation = \"rectangle\"", 1);
        let s = body(&f);
        assert_eq!(s.matches("\"0.052 × 3.640(吹抜け)\"").count(), 2, "{s}");
        assert!(s.contains("それに掛ける床面積には含めています"));
        // 単位面積あたりの必要壁量に使う面積は、溝を除いた小計
        assert!(s.contains("2階床面積 Af2") && s.contains("吹抜けを含む床面積を掛けます"));
        assert!(s.contains("対角線を引いた吹抜けを含めています") && s.contains("吹抜けを含む"));
        // 階全体と、X1側。溝がないときと同じ大きさになる
        assert!(s.contains("\"13.2496\"") && s.contains("\"0.910 × 3.640\""));
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 階ごとの計算は、階を行にした表に並べ、式は1度だけ書く
    #[test]
    fn puts_the_seismic_quantity_of_every_storey_in_one_table() {
        let mut f = sample();
        let check = |s: &str, upper: &str, lower: &str, formulas: &[&str]| {
            // 上の階を上に書く
            let [upper, lower] = [upper, lower].map(|t| s.find(t).unwrap_or_else(|| panic!("{t}\n{s}")));
            assert!(upper < lower);
            for x in formulas {
                assert_eq!(s.matches(&math(x)).count(), 1, "{x}");
            }
            let (_, warnings) = typeset::typeset(s.into()).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
        };
        let common = ["Lwi·Af", "1 + (1/√αi − αi)·2T/(1+3T)"];
        let s = body(&f);
        check(
            &s,
            // Wt は 0.74×22.2976… + 0.10×13.2496 + 0.67×2.64992 と (0.61+0.60)×13.2496
            r##"[2階], [#"13.25"], [#"19.61"], [#"29.29"], [#"34.25"], [#"0.4275"], [#"1.289"], [*#"33.9912"*],"##,
            r##"[1階], [#"13.25"], [#"16.04"], [#"30.38"], [#"80.11"], [#"1.0000"], [#"1.000"], [*#"61.6930"*],"##,
            &common,
        );
        assert!(s.contains(r#""= 0.03×7.2 = 0.216 [秒]""#), "{s}");
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("\"actual\"", "\"rectangle\"").replace("paper = \"A4\"", "paper = \"A4横\"");
        check(
            &body(&f),
            r##"[#"0.4120"], [#"1.285"], [*#"21"*],"##,
            r##"[#"1.0000"], [#"1.000"], [*#"39"*],"##,
            &common,
        );
    }

    /// 長方形と仮定する集計の入力値には、屋根面の面積の比を、書かれた決め方のまま載せる
    #[test]
    fn lists_how_the_roof_area_was_written() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("\"actual\"", "\"rectangle\"");
        let s = body(&f);
        assert!(s.contains("屋根面の面積の比") && !s.contains("\"455 [mm]\""));
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("roof_area_ratio = 1.3", "eaves = 455\nroof_slope = \"4/10\"");
        let s = body(&f);
        for x in ["軒の出", "\"455 [mm]\"", "屋根の勾配", "\"4/10\"", "\"7.2 [m]\""] {
            assert!(s.contains(x), "{x}\n{s}");
        }
        // 面の形から求めた値は、入力値と区別する
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("height = 7.2", "").replace("eaves = 455", "").replace("\"4/10\"", "\"auto\"");
        let s = body(&f);
        for x in ["6.891 [m]", "455 [mm]", "4/10"] {
            assert!(s.contains(&format!("\"{x}(形から算定)\"")), "{x}\n{s}");
        }
    }

    /// 長方形が多く、図の右に収まらない表は、図の下に置いて次のページへ続ける
    #[test]
    fn a_long_table_of_areas_goes_below_the_figure() {
        for (count, is_below) in [(3, false), (35, true)] {
            let mut f = grooved(count);
            let t = f.get_mut("project.toml").unwrap();
            *t = t
                .replace("paper = \"A4\"", "paper = \"A4横\"")
                .replace("scale = \"auto\"", "scale = \"1/100\"");
            let s = body(&f);
            let below = |l: &str| l.starts_with("#table(") && l.contains("rows: 5.2mm");
            assert_eq!(s.lines().any(below), is_below, "{count}");
            let (_, warnings) = typeset::typeset(s).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }

    #[test]
    fn explains_reduced_and_capped_multipliers() {
        // 1階の階高を 3400 mm にし、W3 と筋かい W9 の区間に、面材とダンパー(架空の例)を重ねる
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        for (from, to) in [
            ("height = 7.2", "height = 7.8"),
            ("2FL = { height = 3350 }", "2FL = { height = 3950 }"),
            ("RFL = { height = 6022 }", "RFL = { height = 6622 }"),
            ("[wall_specs]\n", "[wall_specs]\nK = { type = \"example-damper\" }\n"),
            (
                "[walls]\n",
                "[walls]\nP1 = { spec = \"A\", from = [\"X1\", \"Y5\"], to = [\"X2\", \"Y5\"], bottom = \"1F土台\", top = \"2F梁\", side = \"-Y\" }\nP2 = { spec = \"K\", from = [\"X1\", \"Y5\"], to = [\"X2\", \"Y5\"], bottom = \"1F土台\", top = \"2F梁\" }\n",
            ),
        ] {
            assert_eq!(t.matches(from).count(), 1, "{from}");
            *t = t.replace(from, to);
        }
        *t += "\n[wall_combinations]\nK1 = { specs = [\"A\", \"A\", \"B\", \"K\"], max = 6 }\n";
        let s = body(&f);
        // αh = 3.5×910/3400 = 0.9367…。片側の筋かい 2.0 は 1.873…、たすき掛け 4.0 は 3.747…
        assert!(s.contains(r#"[1階], [*#"B"*], [#"W9"], [0.936], [1.87],"#), "{s}");
        assert!(s.contains(r#"[1階], [*#"C"*], [#"W8"], [0.936], [3.74],"#), "{s}");
        // 和は 2.5 + 2.5 + 1.873… + 3.5 = 10.373…。入力に書いた上限 6 と、その出所を示す
        let capped = s.lines().find(|l| l.contains("[10.37]")).unwrap();
        assert!(capped.starts_with(r#"[1階], [#"Y5"], [#"X1〜X2"], "#), "{capped}");
        assert!(capped.contains("[6.00]") && capped.contains("K1"), "{capped}");
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        // 低減も上限もない見本には、どちらの表も出さない
        let plain = body(&sample());
        assert!(!plain.contains("低減後の倍率") && !plain.contains("上限の出所"));
    }

    /// 見付面積を入力したときも、形から求めた値を並べる
    #[test]
    fn a_given_wind_area_is_shown_beside_the_found_one() {
        let mut f = sample();
        assert!(!body(&f).contains("(入力値)"));
        let t = f.get_mut("project.toml").unwrap();
        let from = r#"upper_layer = "小屋", wind_area = "auto""#;
        assert_eq!(t.matches(from).count(), 1);
        *t = t.replace(from, r#"upper_layer = "小屋", wind_area = { x = 7.6, y = 10 }"#);
        let s = body(&f);
        for row in [
            "[2階], [X], [4700], [7.058], [7.6(入力値)], [*380.0*],",
            "[2階], [Y], [4700], [9.170], [10(入力値)], [*500.0*],",
            "[1階], [X], [1900], [17.827], [17.827], [*891.4*],",
        ] {
            assert!(s.contains(row), "{row}\n{s}");
        }
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 真横から見える面の厚みを、外形になる所に1度ずつ書く。小屋の高さの線は引かない
    #[test]
    fn projections_show_thicknesses_and_floors() {
        let s = body(&sample());
        let (_, s) = s.split_once("X方向の風を受ける面").unwrap();
        let (x, y) = s.split_once("Y方向の風を受ける面").unwrap();
        let (y, _) = y.split_once("#table").unwrap();
        let count = |s: &str, text: &str| s.matches(&format!("text(size: 6pt, \"{text}\")")).count();
        for (text, expected) in [
            ("103", [2, 2]),
            ("130", [2, 0]),
            ("12", [2, 0]),
            ("1FL", [1, 1]),
            ("2FL", [1, 1]),
            ("2FL +1350", [1, 1]),
            ("RFL", [0, 0]),
        ] {
            assert_eq!([count(x, text), count(y, text)], expected, "{text}\n{x}");
        }
    }

    /// 階が並ぶ表は、1階を下に書く
    #[test]
    fn upper_storeys_come_first_in_tables() {
        let mut f = sample();
        let order = |s: &str, rows: &[&str]| {
            let at: Vec<usize> =
                rows.iter().map(|r| s.find(r).unwrap_or_else(|| panic!("{r}\n{s}"))).collect();
            assert!(at.is_sorted(), "{rows:?} {at:?}");
        };
        order(&body(&f), &["[2階], [X]", "[2階], [Y]", "[1階], [X]", "[1階], [Y]"]);
        // どちらの階も階高を 3200 mm より高くし、筋かいの倍率を低減させる
        let t = f.get_mut("project.toml").unwrap();
        for (from, to) in [
            ("height = 7.2", "height = 8.8"),
            ("2FL = { height = 3350 }", "2FL = { height = 3950 }"),
            ("RFL = { height = 6022 }", "RFL = { height = 7522 }"),
            ("W28 = { spec = \"A\"", "W28 = { spec = \"C\""),
            ("top = \"RFL\", side = \"+X\" }\n\n", "top = \"RFL\" }\n\n"),
        ] {
            assert_eq!(t.matches(from).count(), 1, "{from}");
            *t = t.replace(from, to);
        }
        order(&body(&f), &["低減後の倍率", "[2階], [*#", "[1階], [*#"]);
    }

    #[test]
    fn says_when_the_walls_are_short() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        *t = t
            .lines()
            .filter(|l| !l.starts_with("W1 ") && !l.starts_with("W2 "))
            .collect::<Vec<_>>()
            .join("\n");
        let s = body(&f);
        assert!(s.contains("存在壁量が不足する階・方向があります。"));
        assert!(!s.contains("各方向とも、存在壁量が必要壁量以上です。"));
    }

    /// 柱の小径の章。見本を書き換えて組版し、警告がないことも確かめる
    fn column_section(edits: &[(&str, &str)]) -> (String, String) {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        for (from, to) in edits {
            assert_eq!(t.matches(from).count(), 1, "{from}");
            *t = t.replace(from, to);
        }
        let whole = body(&f);
        let (_, warnings) = typeset::typeset(whole.clone()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (before, section) = whole.split_once("= 柱の小径\n").unwrap();
        let (section, _) = section.split_once("= 作成に使ったプログラムと入力").unwrap();
        (before.into(), section.into())
    }

    #[test]
    fn each_column_has_its_own_row() {
        let (before, s) = column_section(&[]);
        assert!(before.contains("柱の小径は、すべての柱で足りています"));
        assert!(
            before.contains("壁量、壁の配置、柱の小径、柱頭・柱脚の接合部と、基礎の仕様だけ")
                && before.contains("[0.6], [1.3],")
        );
        assert!(s.contains("[*#\"2585\"*]"), "{s}");
        assert!(
            s.contains("[2620]")
                && s.contains("[*2.42*]")
                && s.contains("[7.53]")
                && s.contains("すぎ無等級")
        );
        // 柱ごとの面積は図に書く。外周の柱だけなので、区分の説明と内部の柱の荷重は出さない
        assert_eq!(s.matches("\"1.71\"").count(), 4, "{s}");
        assert!(s.contains("どの柱も外周の柱") && !s.contains("濃い茶色"));
        // どの柱も同じなので、断面、材料、区分が続き、組版のときに1つに結合される
        let row = "((\"120x120\", \"すぎ無等級\", \"17.7\", \"外周\",), ([#\"X1 Y3\"], [*2.42*], [2620], [75.7], [OK], [7.53], [OK], [2620], [75.7], [OK], [—], [—],)),\n";
        assert!(s.contains(row), "{s}");
        // 部材の id は図にないので書かない
        assert!(!s.contains("C5") && !s.contains("NG"));
        assert!(s.find("*2階*").unwrap() < s.find("*1階*").unwrap());
    }

    #[test]
    fn short_and_unknown_columns_stand_out() {
        let (before, s) = column_section(&[("method = \"buckling\"", "method = \"formula\"")]);
        assert!(before.contains("1階に、小径が足りない柱が 8 本あります"), "{before}");
        assert!(s.contains("告示の算定式") && s.contains("NG") && !s.contains("すぎ無等級"));

        let (before, s) = column_section(&[
            ("aggregation = \"actual\"  ", "aggregation = \"rectangle\""),
            (
                "[sections]\n",
                "[sections]\n\"平\" = { shape = \"rectangle\", width = 105, depth = 150 }\n\"丸\" = { shape = \"circle\", diameter = 150 }\n",
            ),
            (
                "to = [\"X4\", \"Y5\", \"2F梁\"], section = \"120x120\"",
                "to = [\"X4\", \"Y5\", \"2F梁\"], section = \"丸\"",
            ),
            (
                "to = [\"X5\", \"Y2\", \"2F梁\"], section = \"120x120\", material = \"すぎ無等級\"",
                "to = [\"X5\", \"Y2\", \"2F梁\"], section = \"120x120\"",
            ),
            (
                "to = [\"X2\", \"Y5\", \"2F梁\"], section = \"120x120\"",
                "to = [\"X2\", \"Y5\", \"2F梁\"], section = \"平\"",
            ),
        ]);
        assert!(before.contains("確かめられない所が 1 か所あります"));
        assert!(
            before.contains("P\" + std.sub")
                && s.contains("[15750], [30.31], [43.30]")
                && s.contains("\"φ150\"")
                && s.contains("[17671], [37.50], [37.50]")
        );
        assert!(s.contains("X5 Y2 の柱。木材の名前 material がありません"));

        // どの柱も同じ面積と仮定すれば、図と区分を書かない
        let (_, s) = column_section(&[("load_area = \"nearest\"", "load_area = 5.0")]);
        assert!(s.contains("と仮定します") && s.contains("[*5.00*]"), "{s}");
        assert!(!s.contains("いちばん近い柱") && !s.contains("[#\"区分\"]"));

        // 中央に内部の柱を足すと、負担する床を濃く塗り、外壁を除いた荷重を書く
        let row = |id: &str, from: &str, to: &str| {
            format!(
                "\n{id} = {{ role = \"柱\", from = [\"X3\", \"Y3\", \"{from}\"], to = [\"X3\", \"Y3\", \"{to}\"], section = \"120x120\", material = \"すぎ無等級\" }}"
            )
        };
        let rows = row("C91", "1F土台", "2F梁") + &row("C92", "2F梁", "RFL") + "\nC29 = ";
        let (_, s) = column_section(&[("\nC29 = ", &rows)]);
        assert!(s.contains("濃い茶色は内部の柱") && s.contains("#ead9c0"));
        // 内部の柱は外周の柱の後にまとめ、同じ断面と材料は分けない
        let last =
            |storey: &str| s.split(storey).nth(1).unwrap().split("\n)]").next().unwrap().lines().last();
        for storey in ["*2階*", "*1階*"] {
            assert!(last(storey).unwrap().contains("\"内部\",), ([#\"X3 Y3\"]"), "{s}");
        }
        assert!(s.contains("[*#\"3594\"*]") && s.contains("[*3.39*]"), "{s}");

        // 荷重が決まらなければ、表を書かずに理由だけを書く
        let (_, s) = column_section(&[(", frame = 1.30", "")]);
        assert!(s.contains("架構用の積載 frame がありません") && !s.contains("柱の位置"));
    }

    #[test]
    fn a_report_without_the_column_method_says_so() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let (head, rest) = t.split_once("[column_size]").unwrap();
        *t = format!("{head}{}", &rest[rest.find("# 木材").unwrap()..]);
        let s = body(&f);
        assert!(
            !s.contains("= 柱の小径\n")
                && s.contains("確かめたのは、壁量、壁の配置、柱頭・柱脚の接合部と、基礎の仕様だけ")
                && !s.contains("架構用")
        );
    }

    /// 四分割法の結果は判定の節に1度だけ書き、上の階、紙の上の並びの順にする
    #[test]
    fn the_placement_of_walls_is_judged() {
        let mut f = sample();
        let s = body(&f);
        assert!(s.contains("壁の配置(四分割法)も、各階・各方向とも基準を満たします。"));
        assert!(!s.contains("上限なし") && !s.contains("平屋"));
        let row = "table.cell(rowspan: 2)[1階], table.cell(rowspan: 2)[X], [#\"Y5側\"], [3.31], [61.70], [204.4], [637.0], [3.11 > 1.0], table.cell(rowspan: 2)[—], table.cell(rowspan: 2)[OK], [#\"Y1側\"], [3.31], [61.70], [204.4], [455.0], [2.22 > 1.0], ";
        assert!(s.contains(row), "{s}");
        // 2階の壁を片側に寄せ、1階に倍率の和が 7 を超える所を作る
        let t = f.get_mut("project.toml").unwrap();
        *t = t
            .lines()
            .filter(|l| !l.starts_with("W21 ") && !l.starts_with("W22 "))
            .collect::<Vec<_>>()
            .join("\n");
        let wall = |id: &str, side: &str| {
            format!(
                "{id} = {{ spec = \"A\", from = [\"X5\", \"Y4\"], to = [\"X5\", \"Y5\"], bottom = \"1F土台\", top = \"2F梁\", side = \"{side}\" }}\n"
            )
        };
        *t = t.replace("[walls]\n", &format!("[walls]\n{}{}", wall("P1", "+X"), wall("P2", "-X")));
        let s = body(&f);
        assert!(s.contains("存在壁量が必要壁量以上です。壁の配置(四分割法)が基準を満たさない"));
        // 壁率比は、壁量充足率がどちらも 1 を超えない方向でだけ、しきい値と一緒に書く
        assert_eq!((s.matches("方向の壁率比").count(), s.matches(" < 0.5").count()), (1, 2), "{s}");
        assert!(s.contains("図の値は、重なった倍率の和に上限 7") && s.contains("「上限なし」は"));
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 必要壁量は、階全体と側端部分を1つの表にまとめる。床面積は図の横の表で求め、符号でたどれる
    #[test]
    fn requirements_of_storeys_and_sides_read_as_products() {
        let mut f = sample();
        let tables = |f: &Files| {
            let b = bd_model::parse(f, bd_walls::TYPES).unwrap();
            let w = bd_wood::wall_quantity(&b).unwrap();
            let areas = plan::side_area_plan(&b, &w, 0, 50).concat();
            [words(&areas), words(&plan::required(&w))]
        };
        let [areas, required] = tables(&f);
        let heads =
            "階 方向 側端部分 符号 床面積 A f  [m²] 単位面積あたりの必要壁量 L wi  [cm/m²] 必要壁量 [cm] ";
        // 上の階から、階全体の後に側端部分
        let rows = "② 13.2496 33.9912 450.4 \
                    Y5側 ⑦ 3.3124 33.9912 112.6 Y1側 ⑧ 3.3124 33.9912 112.6 \
                    X1側 ⑨ 3.3124 33.9912 112.6 X5側 ⑩ 3.3124 33.9912 112.6 \
                    ① 13.2496 61.6930 817.5 \
                    Y5側 ③ 3.3124 61.6930 204.4 Y1側 ④ 3.3124 61.6930 204.4 \
                    X1側 ⑤ 3.3124 61.6930 204.4 X5側 ⑥ 3.3124 61.6930 204.4";
        assert_eq!(required, format!("{heads}{rows}"));
        let rows = "方向 側端部分 符号 幅 [m] × 奥行 [m] 面積 [m²] \
                    X方向 Y5側 ③ 3.640 × 0.910 3.3124 Y1側 ④ 3.640 × 0.910 3.3124 \
                    Y方向 X1側 ⑤ 0.910 × 3.640 3.3124 X5側 ⑥ 0.910 × 3.640 3.3124";
        assert!(areas.ends_with(rows), "{areas}");
        // 小数第2位に切り上げた 34.00 を掛けると 112.7 になり、表の数字で確かめられない
        assert!(body(&f).contains("掛け算を確かめられるよう小数第4位まで書きます。"));
        // 表計算ツールと同じ式では整数
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        let required = &tables(&f)[1];
        assert!(required.contains("② 13.2496 21 278.3 Y5側"));
        assert!(required.contains("① 13.2496 39 516.8 Y5側 ③ 3.3124 39 129.2 Y1側"));
        assert!(!body(&f).contains("小数第4位"));
        assert_eq!(
            [61.692_987, 33.991_128, 39.0, 25.5].map(plan::per_area_text),
            ["61.6930", "33.9912", "39", "25.50"]
        );
    }

    /// 3階建てでは、単位面積あたりの必要壁量を「3階建て・2階建て・平屋建ての部分」でまとめる
    #[test]
    fn three_storeys_are_grouped_by_the_storeys_of_each_part() {
        let text = include_str!("../../../examples/sample-three-storeys/project.toml");
        let f = Files::from([("project.toml".to_string(), text.to_string())]);
        let s = body(&f);
        let table = s.split("*地震力に対する、単位面積あたりの必要壁量*").nth(1).unwrap();
        let table = table.split("*地震力に対する必要壁量*").next().unwrap();
        let row = |start: &str| {
            let line =
                table.lines().find(|l| l.starts_with(start)).unwrap_or_else(|| panic!("{start}: {table}"));
            words(&line[start.len()..])
        };
        for (start, values) in [
            ("table.cell(rowspan: 3)[3階建ての部分], [3階], ", "6.62 5.57 21.23 16.18 0.1725 1.667 41.5373"),
            ("table.cell(rowspan: 2)[2階建ての部分], [2階], ", "9.94 8.35 26.20 21.45 0.3323 1.419 31.2334"),
            (
                "table.cell(rowspan: 1)[平屋建ての部分], [1階], ",
                "13.25 11.13 30.38 26.32 1.0000 1.000 20.2669",
            ),
        ] {
            assert_eq!(row(start), values);
        }
        // 2階建ての部分の1階は、階の上に載る重さが建物全体と同じ
        let part = table.split("[2階建ての部分]").nth(1).unwrap();
        let first = part.lines().find(|l| l.starts_with("[1階], ")).unwrap();
        assert_eq!(words(first), "13.25 14.81 30.38 64.54 1.0000 1.000 49.6998");
        // 2つの部分で同じ値になる、除く床の重さは1度だけ書く
        assert_eq!(table.matches("3階の部屋の床と、床面積に入れた屋外床の面積").count(), 1);
        assert!(s.contains("接合部は計算していません") && !s.contains("= 柱頭・柱脚の接合部"));
        let (doc, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!((10..=16).contains(&doc.pages().len()));
    }

    /// 柱の小径は2階建てだけに対応している。3階建てでは理由だけを書く
    #[test]
    fn column_sizes_of_three_storeys_are_refused_with_a_reason() {
        let text = include_str!("../../../examples/sample-three-storeys/project.toml");
        let text = format!("{text}\n[column_size]\nmethod = \"formula\"\n");
        let s = body(&Files::from([("project.toml".to_string(), text)]));
        let section = s.split("\n= 柱の小径\n").nth(1).unwrap();
        assert!(section.contains("確かめられない所") && section.contains("2階建てだけに対応しています"));
        assert!(!s.contains("壁の配置、柱の小径") && !section.contains("必要な小径"));
        typeset::typeset(s).unwrap();
    }

    /// 横長の用紙では、見付面積の図と6行の表が1ページに収まらない。表をつぶさずに次のページへ送る
    #[test]
    fn a_wind_table_that_does_not_fit_moves_to_the_next_page() {
        let text = include_str!("../../../examples/sample-three-storeys/project.toml");
        let text = text.replace("paper = \"A4\"", "paper = \"A4横\"");
        let s = body(&Files::from([("project.toml".to_string(), text)]));
        let wind = s.split("*風圧力に対する必要壁量*").nth(1).unwrap();
        let (figure, table) =
            wind.split_once("#block(breakable: false, width: 100%, below: 1.6em)[#table(").unwrap();
        assert!(figure.trim_end().ends_with(")]") && table.contains("[1階], [Y], [1900], [19.545]"));
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 上に2階のない側端部分は、平屋とみなした計算を添える
    #[test]
    fn a_side_under_a_lean_to_shows_its_own_requirement() {
        let (s, _, w) = with_lean_to();
        assert_eq!(w.balance_steps.len(), 6);
        assert!(
            s.contains("table.cell(rowspan: 2)[2階建ての部分], [2階], ")
                && s.contains("table.cell(rowspan: 1)[平屋建ての部分], [1階], ")
                && s.contains("独自の解釈")
        );
        // 平屋とみなした右の側端部分だけ、値が違う
        let table = words(&plan::required(&w));
        assert!(
            table.contains("X3側 ⑩ 1.6562 33.6737 55.8 ① 13.2496 41.6540 551.9")
                && table.ends_with("X1側 ⑤ 3.3124 41.6540 138.0 X5側 ⑥ 3.3124 20.2669 67.2"),
            "{table}"
        );
        assert!(s.contains("(「階の上」の面積)"));
        let (_, warnings) = typeset::typeset(s).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 隅の欠けた床では、側端部分を長方形に分ける線を、方向の色で引く
    #[test]
    fn a_notched_side_is_divided_by_a_colored_line() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let old = t.lines().find(|l| l.starts_with("F2 = ")).unwrap().to_string();
        // X1・Y1 の隅の 455 mm 角が吹抜け
        let at = |x: &str, y: &str, [dx, dy]: [i32; 2]| {
            format!("{{ at = [\"{x}\", \"{y}\", \"2F梁\"], offset = [{dx}, {dy}, 0] }}")
        };
        let corners = [
            at("X1", "Y1", [455, 0]),
            at("X5", "Y1", [0, 0]),
            at("X5", "Y5", [0, 0]),
            at("X1", "Y5", [0, 0]),
            at("X1", "Y1", [0, 455]),
            at("X1", "Y1", [455, 455]),
        ];
        let open = [[0, 0], [455, 0], [455, 455], [0, 455]].map(|d| at("X1", "Y1", d)).join(", ");
        let new = format!(
            "{} outline = [{}] }}\nVF = {{ role = \"吹抜け\", outline = [{open}] }}",
            old.split("outline").next().unwrap(),
            corners.join(", ")
        );
        *t = t.replace(&old, &new);
        let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        let lines = |storey: usize, color: &str| {
            let [figure, _] = plan::side_area_plan(&b, &w, storey, 50);
            figure.lines().filter(|l| l.contains("line(") && l.contains(color)).count()
        };
        // X方向(緑)と Y方向(青)に1本ずつ。欠けていない1階にはない
        assert_eq!(["#1b6e20", "#0b4fa8"].map(|c| [lines(0, c), lines(1, c)]), [[0, 1], [0, 1]]);
        // 3.185×0.455 + 3.64×0.455
        assert!(words(&plan::required(&w)).contains("Y1側 ⑨+⑩ 3.1054 "), "{}", words(&plan::required(&w)));
        let (_, warnings) = typeset::typeset(body(&f)).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// 通り名に組版の記号があっても、側端部分の呼び方をそのまま書く
    #[test]
    fn a_grid_name_with_markup_is_shown_as_it_is() {
        for name in ["X[1", "$1", "#1"] {
            let mut f = sample();
            for t in f.values_mut() {
                *t = t.replace("\"X1\"", &format!("\"{name}\"")).replace("X1 =", &format!("\"{name}\" ="));
            }
            let s = body(&f);
            assert!(s.contains(&format!("[#{}], [3.31]", text(&format!("{name}側")))), "{name}");
            let (_, warnings) = typeset::typeset(s).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
        }
    }

    /// 四分割法の図は階ごとに1枚で、側端部分ごとに通りの壁量を集計し、入れていない壁を灰色にする
    #[test]
    fn walls_outside_the_sides_are_grayed_out() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let column = |id: &str, x: &str| {
            format!(
                "{id} = {{ role = \"柱\", from = [\"{x}\", \"Y3\", \"1F土台\"], to = [\"{x}\", \"Y3\", \"2F梁\"], section = \"120x120\" }}\n"
            )
        };
        *t = t.replace("[members]\n", &format!("[members]\n{}{}", column("P4", "X4"), column("P5", "X5")));
        *t = t.replace(
            "[walls]\n",
            "[walls]\nP1 = { spec = \"A\", from = [\"X4\", \"Y3\"], to = [\"X5\", \"Y3\"], bottom = \"1F土台\", top = \"2F梁\", side = \"+Y\" }\n",
        );
        let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        let figures = [0, 1].map(|i| plan::balance_plan(&b, &w, i, 50));
        // 灰色なのは、1階の Y3 の面材と符号だけ
        assert_eq!(figures.each_ref().map(|s| s.contains("#8c8c8c")), [true, false]);
        assert!(!plan::plan(&b, &w, 0, 50).contains("#8c8c8c"));
        // Y3 は集計しない。通り名の丸には出る
        let count = |s: &str, t: &str| s.matches(&format!("\"{t}\"")).count();
        assert_eq!(["Y1", "Y3", "Y5"].map(|t| count(&figures[0], t)), [2, 1, 2]);
        for t in ["Y5側の存在壁量", "Y1側の存在壁量", "X1側の存在壁量", "X5側の存在壁量"]
        {
            assert_eq!(figures.each_ref().map(|s| count(s, t)), [1, 1], "{t}");
        }
        // 必要壁量の表の符号は、図の符号と同じ。①と②は、各階の床面積の図で使っている
        let areas = [0, 1].map(|i| plan::side_area_plan(&b, &w, i, 50).concat());
        let required = plan::required(&w);
        for (area, marks) in areas.iter().zip([["③", "④", "⑤", "⑥"], ["⑦", "⑧", "⑨", "⑩"]]) {
            // 図と表に1つずつ
            assert!(marks.iter().all(|m| count(area, m) == 2 && count(&required, m) == 1));
        }
    }

    /// 吹抜けで分かれた側端部分は、長方形ごとの面積を書き、合計に掛ける。床がなければ、そのことを書く
    #[test]
    fn a_divided_side_shows_the_sum_of_its_parts() {
        let with_floor = |corners: &[[&str; 2]], open: [[&str; 2]; 4]| {
            let mut f = sample();
            let t = f.get_mut("project.toml").unwrap();
            let old = t.lines().find(|l| l.starts_with("F2 = ")).unwrap().to_string();
            let outline = |corners: &[[&str; 2]]| {
                let at = |[x, y]: &[&str; 2]| format!("[\"{x}\", \"{y}\", \"2F梁\"]");
                corners.iter().map(at).collect::<Vec<_>>().join(", ")
            };
            let start = &old[..old.find("outline").unwrap()];
            let (floor, open) = (outline(corners), outline(&open));
            let rows =
                format!("{start}outline = [{floor}] }}\nVF = {{ role = \"吹抜け\", outline = [{open}] }}");
            *t = t.replace(&old, &rows);
            let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
            let w = bd_wood::wall_quantity(&b).unwrap();
            let body = body(&f);
            let (_, warnings) = typeset::typeset(body.clone()).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            (words(&plan::side_area_plan(&b, &w, 1, 100).concat()), words(&plan::required(&w)), body)
        };
        // 左下の 0.91 m × 1.82 m が吹抜け。左の側端部分は上の半分だけになる
        let (areas, table, _) = with_floor(
            &[["X2", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"], ["X1", "Y3"], ["X2", "Y3"]],
            [["X1", "Y1"], ["X2", "Y1"], ["X2", "Y3"], ["X1", "Y3"]],
        );
        assert!(table.contains("X1側 ⑩ 1.6562 38.6083 64.0 X5側") && !areas.contains("合計"), "{table}");
        // 左の中ほどが吹抜けなら、X1側の側端部分は2つに分かれる
        let (areas, table, _) = with_floor(
            &[
                ["X1", "Y1"],
                ["X5", "Y1"],
                ["X5", "Y5"],
                ["X1", "Y5"],
                ["X1", "Y4"],
                ["X2", "Y4"],
                ["X2", "Y2"],
                ["X1", "Y2"],
            ],
            [["X1", "Y2"], ["X2", "Y2"], ["X2", "Y4"], ["X1", "Y4"]],
        );
        let divided = "X1側 ⑪ 0.910 × 0.910 0.8281 ⑫ 0.910 × 0.910 0.8281  合計 1.6562 X5側 ⑬";
        assert!(areas.contains(divided), "{areas}");
        assert!(table.contains("X1側 ⑪+⑫ 1.6562 38.6083 64.0 X5側"), "{table}");
        // 左の側端部分がすべて吹抜け。掛ける床がないので、式にしない
        let (areas, table, body) = with_floor(
            &[["X2", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X2", "Y5"]],
            [["X1", "Y1"], ["X2", "Y1"], ["X2", "Y5"], ["X1", "Y5"]],
        );
        assert!(areas.contains("X1側  床なし 0.0000 X5側 ⑨"), "{areas}");
        assert!(table.contains("X1側 床なし 0.0000 44.7568 0.0 X5側"), "{table}");
        assert!(
            body.contains(r#"[#"X1側"], [0.00], [44.76], [0.0], "#) && !body.contains("[-0.00]"),
            "{body}"
        );
    }

    /// 東の半分が平屋で、陸屋根の建物
    fn with_lean_to() -> (String, Building, WallQuantity) {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        let removed = [
            "W22 ",
            "W24 ",
            "W27 ",
            "W28 ",
            "S1 ",
            "S2 ",
            "R1 = { role = \"屋根",
            "R2 = { role = \"屋根",
            "G1 = { role = \"外壁",
            "G2 = { role = \"外壁",
            "F2 ",
            "RF ",
            "B1 ",
            "B2 ",
            "B3 ",
            "P2 ",
        ];
        *t = t
            .lines()
            .filter(|l| !removed.iter().any(|r| l.starts_with(r)))
            .fold(String::new(), |a, l| a + l + "\n");
        let level = |x: [&str; 2], z: &str| {
            let corner = |x: &str, y: &str| format!("[\"{x}\", \"{y}\", \"{z}\"]");
            format!(
                "[{}, {}, {}, {}]",
                corner(x[0], "Y1"),
                corner(x[1], "Y1"),
                corner(x[1], "Y5"),
                corner(x[0], "Y5")
            )
        };
        let wall = |[x0, y0, x1, y1]: [&str; 4]| {
            format!(
                "[[\"{x0}\", \"{y0}\", \"2F梁\"], [\"{x1}\", \"{y1}\", \"2F梁\"], [\"{x1}\", \"{y1}\", \"RFL\"], [\"{x0}\", \"{y0}\", \"RFL\"]]"
            )
        };
        for (id, role, load, outline) in [
            ("F2", "床", "合板24\", live_load = \"居室", level(["X1", "X3"], "2F梁")),
            ("LF", "床", "天井断熱", level(["X3", "X5"], "2F梁")),
            ("RF", "床", "天井断熱", level(["X1", "X3"], "RFL")),
            ("LR", "屋根", "瓦屋根", level(["X3", "X5"], "2F梁")),
            ("RR", "屋根", "瓦屋根", level(["X1", "X3"], "RFL")),
            ("B1", "外壁", "外壁", wall(["X1", "Y1", "X3", "Y1"])),
            ("B2", "外壁", "外壁", wall(["X3", "Y1", "X3", "Y5"])),
            ("B3", "外壁", "外壁", wall(["X3", "Y5", "X1", "Y5"])),
        ] {
            // 外皮の面には厚みが要る
            let thickness = if role == "床" { "" } else { "thickness = 100, " };
            *t += &format!(
                "{id} = {{ role = \"{role}\", dead_load = \"{load}\", {thickness}outline = {outline} }}\n"
            );
        }
        let b = bd_model::parse(&f, bd_walls::TYPES).unwrap();
        let w = bd_wood::wall_quantity(&b).unwrap();
        (source(&b, &w, plan::scale(&b, &w).unwrap(), Meta { input_hash: "0123456789abcdef0123" }), b, w)
    }

    #[test]
    fn tells_how_the_weights_are_added() {
        let mut f = sample();
        assert!(body(&f).contains("実荷重") && !body(&f).contains("長方形と仮定"));
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        assert!(body(&f).contains("長方形と仮定") && !body(&f).contains("実荷重"));
    }

    #[test]
    fn makes_no_report_outside_the_supported_range() {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.lines().filter(|l| !l.starts_with("F2 = ")).collect::<Vec<_>>().join("\n");
        let Err(Error::Input(message)) = pdf(&f) else { panic!("2階の床がない建物") };
        assert!(message[0].starts_with("project.toml storeys.2F: "), "{message:?}");
    }

    #[test]
    fn refuses_wrong_input() {
        let mut f = sample();
        f.clear();
        let e = pdf(&f).unwrap_err();
        assert!(matches!(e, Error::Input(_)));
        assert!(e.to_string().contains("project.toml"), "{e}");
    }

    /// 基礎の種類と地耐力を変えた見本の、判定から前提までと、基礎の章。組版の警告がないことも確かめる
    fn foundation_of(kind: &str, capacity: &str) -> (String, String) {
        let mut f = sample();
        let t = f.get_mut("project.toml").unwrap();
        *t = t
            .replace("type = \"べた基礎\"", &format!("type = \"{kind}\""))
            .replace("capacity = 30 ", &format!("capacity = {capacity} "));
        let whole = body(&f);
        let (_, warnings) = typeset::typeset(whole.clone()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let (before, section) = whole.split_once("= 基礎の仕様(").unwrap();
        (before.into(), section.into())
    }

    #[test]
    fn the_section_of_the_foundation_follows_its_kind() {
        let (before, s) = foundation_of("べた基礎", "30");
        assert!(
            before.contains("基礎(べた基礎)の寸法と鉄筋の仕様は") && before.contains("140 mm 以上の厚さ")
        );
        assert!(s.contains("\"底盤補強筋: D10以上@300以下\"") && s.contains("\"立上り上端主筋: 1-D13以上\""));
        assert!(
            !s.contains("底盤端部配力筋") && s.contains("布基礎の立上り部分と同じ値とするのは独自の解釈")
        );
        assert!(s.contains("*基礎断面図(外周部)*") && s.contains("地中梁の形は例で"));
        // 幅のいちばん狭い底盤まで描ける
        for (capacity, width) in [("30", "450"), ("50", "360"), ("70", "240")] {
            let (before, s) = foundation_of("布基礎", capacity);
            assert!(
                s.contains(&format!("\"{width}以上\"")) && s.contains("\"底盤端部配力筋: 1-D10以上\""),
                "{s}"
            );
            assert!(
                !s.contains("縦横")
                    && !before.contains("140 mm")
                    && before.contains("159 mm 以上の厚さ")
                    && before.contains("130 mm 以上の厚さ")
            );
        }
    }

    /// 浅い地中梁、文字を上へ引き出す深さ、右の空きに書く深さと、入力できるいちばん深い値
    #[test]
    fn a_deep_foundation_fits_on_the_sheet() {
        for (kind, frost) in
            [("べた基礎", "200"), ("べた基礎", "600"), ("べた基礎", "2000"), ("布基礎", "2000")]
        {
            let (_, s) = foundation_of(&format!("{kind}\"\nfrost_depth = {frost} # \""), "50");
            assert!(s.contains(&format!("\"{frost}以上\"")) && s.contains("\"立上り下端主筋: 1-D13以上\""));
        }
    }

    #[test]
    fn a_foundation_unfit_for_the_ground_is_not_drawn() {
        let (before, s) = foundation_of("布基礎", "25");
        assert!(before.contains("布基礎は、入力した地耐力の地盤に使えません"));
        assert!(s.contains("NG") && !s.contains("基礎断面図"));
    }

    #[test]
    fn tells_a_typesetting_failure_from_wrong_input() {
        // ファイルは読ませない
        for source in ["#read(\"/etc/passwd\")", "#include \"other.typ\"", "#nothing"] {
            let e = typeset::typeset(source.into()).unwrap_err();
            assert!(matches!(e, Error::Typeset(_)), "{source}");
            assert!(e.to_string().contains("プログラムの不具合"), "{e}");
        }
    }
}

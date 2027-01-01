//! 柱頭・柱脚の接合部の章。値は [`bd_wood::Joints`] のもので、ここでは計算しない。

use crate::typeset::{math, text};
use crate::{plan, unverified};
use bd_model::Building;
use bd_wood::{
    Check, ColumnJoint, Connection, End, Joints, METHODS, Side, Term, WallQuantity, ceil_text, direction_name,
};
use std::fmt::{Result, Write};

/// 接合方法を決められない所に書く字
pub(crate) const UNDECIDED: &str = "?";

/// 接合方法の符号。告示の表三で足りなければ「超」、継ぎ目がなければ「—」
fn symbol(c: Option<Connection>) -> &'static str {
    c.map_or("—", |c| c.symbol.unwrap_or("超"))
}

/// 柱頭と柱脚の符号。真下の柱を決められず、柱脚も決められなければ「?」
fn symbols(c: &ColumnJoint) -> [&'static str; 2] {
    [symbol(c.head), if c.is_foot_undecided { UNDECIDED } else { symbol(c.foot) }]
}

/// 図に書く、柱頭と柱脚の符号。同じなら1つだけにする
pub(crate) fn ends(c: &ColumnJoint) -> String {
    let [head, foot] = symbols(c);
    if head == foot { head.into() } else { format!("{head}/{foot}") }
}

/// 「判定」の章に書くまとめ
pub(crate) fn summary(s: &mut String, joints: &Joints) -> Result {
    if let Some(reason) = joints.unsupported {
        return writeln!(s, "#text(fill: ng)[*#{}*]\n", text(reason));
    }
    let over = joints.columns.iter().flatten().filter(|c| is_over(c)).count();
    if joints.ok {
        return writeln!(
            s,
            "柱頭・柱脚の接合部は、N値計算法で、必要な接合方法をすべての対象の柱について告示の表から選べました。\n"
        );
    }
    let mut rest = Vec::new();
    if over > 0 {
        rest.push(format!("N値が告示の表の範囲を超える所が {over} か所"));
    }
    if !joints.undecided.is_empty() {
        rest.push(format!("接合方法を決められない所が {} か所", joints.undecided.len()));
    }
    writeln!(
        s,
        "#text(fill: ng)[*柱頭・柱脚の接合部に、{}あります。別に検討してください。*]\n",
        rest.join("、")
    )
}

fn is_over(c: &ColumnJoint) -> bool {
    [c.head, c.foot].into_iter().flatten().any(|c| c.symbol.is_none())
}

pub(crate) fn section(s: &mut String, b: &Building, w: &WallQuantity, scale: u32) -> Result {
    let joints = &w.joints;
    // 計算していない理由は「判定」の章に書いてある
    if joints.unsupported.is_some() {
        return Ok(());
    }
    writeln!(s, "#pagebreak(weak: true)\n= 柱頭・柱脚の接合部(N値計算法)\n")?;
    let checks = || joints.columns.iter().flatten().flat_map(|c| &c.checks);
    let has_ratio = checks().any(|c| std::iter::once(&c.term).chain(&c.upper).any(|t| t.height_ratio != 1.0));
    s.push_str(
        "耐力壁の付く柱の引抜き力をN値で求め、告示の表から接合方法を選びます。壁の倍率は、存在壁量で使う上限(7)をかける前の、実際の和を使います。\n\n",
    );
    let formulas = [
        ("2階の柱と、上に2階のない1階の柱", "N = A1·B1·(H1/2.7) − L", "L は出隅 0.4、その他 0.6"),
        ("上に2階のある1階の柱", "N = A1·B1·(H1/2.7) + A2·B2·(H2/2.7) − L", "L は出隅 1.0、その他 1.6"),
    ];
    s.push_str(
        "#table(columns: (auto, auto, 1fr), align: left + horizon, table.header([柱], [式], [鉛直荷重の押さえ]),\n",
    );
    for (which, formula, l) in formulas {
        writeln!(s, "[{which}], [#{}], [{l}],", math(formula))?;
    }
    writeln!(s, ")\n")?;
    let height = if has_ratio {
        "H1 と H2 は横架材の天端の間の距離 [m] で、3.2 m 以下では 2.7 とします。"
    } else {
        "H1 と H2 は横架材の天端の間の距離 [m] で、どこも 3.2 m 以下なので 2.7 とし、下の表では H/2.7 = 1 を省きます。"
    };
    writeln!(
        s,
        "#{}\n",
        math(&format!(
            "A1 は柱の両側の倍率の差に筋かいの補正値を足した値、A2 は同じ値を2階の柱で求めたもの、B1 と B2 は周りの部材の押さえで、出隅 0.8、その他 0.5 です。{height}"
        ))
    )?;
    writeln!(s, "#text(size: 7.5pt)[")?;
    for x in &joints.sources {
        writeln!(s, "- 根拠: #{}", text(x.title))?;
    }
    for (note, _) in unverified(joints.sources.iter().map(|x| (*x, x.title))) {
        writeln!(s, "- 未確認: #{}", text(note))?;
    }
    writeln!(s, "]\n")?;

    s.push_str(
        "図の柱のそばの文字が、必要な接合方法の符号です。「ろ/へ」のように2つ並ぶ所は、柱頭/柱脚の順です。通し柱は、継ぎ目のない側を — と書きます。\n\n",
    );
    if !joints.unresolved.is_empty() || joints.columns.iter().flatten().any(|c| c.is_foot_undecided) {
        writeln!(
            s,
            "#text(fill: ng)[{UNDECIDED}] は、引抜き力をたどれず、接合方法を決められない1階の柱と、その真上の2階の柱脚です。理由は表の後に書きます。別に検討してください。\n"
        )?;
    }
    methods(s, joints)?;
    for (storey, figure) in plan::joint_plans(b, w, scale) {
        writeln!(
            s,
            "#block(breakable: false)[*{}階* #h(2mm) S=1/{scale}({}) #v(1mm) #{figure}]\n",
            storey + 1,
            b.report.paper.name,
        )?;
    }

    let is_slanted =
        joints.columns.iter().flatten().flat_map(|c| &c.checks).any(|x| x.bearing.axis().is_none());
    s.push_str(
        "柱は、図の通りの名前で表します。通りから外れた柱は、手前の通りからのずれ [mm] を付けて、X2+455 のように書きます。「左右の倍率」は、X方向では西(Xの小さい側)、Y方向では南(Yの小さい側)を左に書いた、柱の両側の倍率です。縦棒が柱で、／ と ＼ は片筋かいの傾き、× はたすき掛けです。柱頭と柱脚は、方向ごとのN値の大きい方で選び、上下の階でつながる所は強い方にそろえます。",
    );
    if is_slanted {
        s.push_str("「斜め」は、斜めの耐力壁に沿う向きです。角度はX軸から測り、左回りを正とします。左右の倍率は、Xの小さい側を左に書き、向きの違う壁の倍率には、なす角の余弦を掛けています。");
    }
    s.push_str("\n\n");
    for i in [1, 0] {
        table(s, &joints.columns[i], i, has_ratio)?;
    }
    if !joints.undecided.is_empty() {
        writeln!(s, "#text(fill: ng)[*接合方法を決められない柱*]\n")?;
        for x in &joints.undecided {
            writeln!(s, "- #{}", text(&x.message))?;
        }
        writeln!(s)?;
    }
    Ok(())
}

/// 使った接合方法の一覧
fn methods(s: &mut String, joints: &Joints) -> Result {
    let ends = || joints.columns.iter().flatten().flat_map(|c| [c.head, c.foot]).flatten();
    s.push_str(
        "#block(breakable: false)[#table(columns: (auto, auto, auto, 1fr), align: (center, right, right, left),\n",
    );
    writeln!(s, "table.header([符号], [N値], [必要耐力 \\[kN\\]], [接合方法(同等以上のものを含む)]),")?;
    for m in METHODS.iter().filter(|m| ends().any(|c| c.symbol == Some(m.symbol))) {
        writeln!(s, "[{}], [{} 以下], [{:.1}], [{}],", m.symbol, m.most, m.strength, m.name)?;
    }
    let over = ends().filter(|c| c.symbol.is_none()).map(|c| c.strength).fold(0.0, f64::max);
    if over > 0.0 {
        let most = METHODS[METHODS.len() - 1].most;
        writeln!(
            s,
            "[#text(fill: ng)[超]], [{most} を超える], [最大 {}], [告示の表にありません。N値 × 1.96 kN/m × 2.7 m の引張力に耐える接合部を、別に検討してください],",
            ceil_text(over, 1)
        )?;
    }
    writeln!(s, ")]\n")
}

fn table(s: &mut String, columns: &[ColumnJoint], storey: usize, has_ratio: bool) -> Result {
    writeln!(s, "#block(sticky: true)[*{}階の柱*]\n", storey + 1)?;
    if columns.is_empty() {
        return writeln!(s, "対象の柱はありません。\n");
    }
    // 1つの項の欄。左右の倍率、補正値、A、B と、必要なら H/2.7
    let term = if has_ratio { 5 } else { 4 };
    let heads = |i: u8| {
        let ratio = if has_ratio { format!(", [#{}]", math(&format!("H{i}/2.7"))) } else { String::new() };
        format!("[左右の倍率], [補正], [#{}], [#{}]{ratio}", math(&format!("A{i}")), math(&format!("B{i}")))
    };
    let is_lower = storey == 0;
    let widths = format!("(auto,) * {}", if is_lower { term * 2 + 8 } else { term + 7 });
    writeln!(
        s,
        "#[#set text(size: 7pt)\n#table(columns: {widths}, inset: (x: 2.5pt, y: 3pt), align: center + horizon,"
    )?;
    let tall = |t: &str| format!("table.cell(rowspan: 2)[{t}]");
    write!(s, "table.header({}, {}, {}, ", tall("柱の位置"), tall("隅"), tall("方向"))?;
    write!(s, "table.cell(colspan: {term})[この階], ")?;
    if is_lower {
        write!(s, "table.cell(colspan: {})[2階], ", term + 1)?;
    }
    write!(s, "{}, {}, {}, {}, {}", tall("L"), tall("N"), tall("柱頭"), tall("柱脚"), heads(1))?;
    if is_lower {
        write!(s, ", [位置], {}", heads(2))?;
    }
    writeln!(s, "),")?;
    for c in columns {
        let rows: usize = c.checks.iter().map(rows).sum();
        let cell = |t: &str| format!("table.cell(rowspan: {rows}, breakable: false)[#{}], ", text(t));
        for (i, x) in c.checks.iter().enumerate() {
            if i == 0 {
                let place = match (is_lower && !c.has_storey_above, c.is_corner) {
                    (true, true) => "下屋の出隅",
                    (true, false) => "下屋",
                    (false, true) => "出隅",
                    (false, false) => "—",
                };
                write!(s, "{}{}", cell(&position(&c.at)), cell(place))?;
            }
            write!(s, "{}[{}], ", spanned(x), direction_name(x.bearing))?;
            check(s, x, is_lower, has_ratio)?;
            if i == 0 {
                for t in symbols(c) {
                    let color = if t == "超" || t == UNDECIDED { "ng" } else { "black" };
                    write!(
                        s,
                        "table.cell(rowspan: {rows}, breakable: false)[#text(fill: {color})[*{t}*]], "
                    )?;
                }
            }
            writeln!(s)?;
            // 2本目からの2階の柱。Typst は、上の行からまたがる欄を飛ばして埋める
            for t in x.upper.iter().skip(1) {
                writeln!(s, "{}", upper(t, has_ratio))?;
            }
        }
    }
    writeln!(s, ")]\n")
}

/// 方向1つ分の行の数。受ける2階の柱が2本以上あれば、1本ずつ行を分ける
fn rows(x: &Check) -> usize {
    x.upper.len().max(1)
}

/// 方向1つ分の行にまたがる欄の、書き出し
fn spanned(x: &Check) -> String {
    match rows(x) {
        1 => String::new(),
        n => format!("table.cell(rowspan: {n}, breakable: false)"),
    }
}

/// 柱の位置を表す通りの名前。長くても欄の中で折り返せるように、どの文字の間でも切れるようにする
fn position(at: &[String; 2]) -> String {
    at.join(" ").chars().flat_map(|c| [c, '\u{200b}']).collect()
}

/// 方向1つ分の欄。項、L、N
fn check(s: &mut String, x: &Check, is_lower: bool, has_ratio: bool) -> Result {
    let cell = spanned(x);
    s.push_str(&term(&x.term, &cell, has_ratio));
    if is_lower {
        match x.upper.first() {
            Some(t) => s.push_str(&upper(t, has_ratio)),
            None => s.push_str(&"[—], ".repeat(if has_ratio { 6 } else { 5 })),
        }
    }
    write!(s, "{cell}[{}], {cell}[*{}*], ", ceil_text(x.l, 1), ceil_text(x.n, 2))
}

/// 項の欄。`cell` は、またがる欄の書き出し
fn term(t: &Term, cell: &str, has_ratio: bool) -> String {
    let ratio = if has_ratio { format!("{cell}[{}], ", ceil_text(t.height_ratio, 3)) } else { String::new() };
    let [a, correction] = [t.a, t.correction].map(|v| ceil_text(v, 2));
    format!(
        "{cell}[#{}], {cell}[{correction}], {cell}[{a}], {cell}[{}], {ratio}",
        text(&sides(&t.sides)),
        t.b
    )
}

/// 2階の柱の欄
fn upper(t: &Term, has_ratio: bool) -> String {
    format!("[#{}], {}", text(&position(&t.at)), term(t, "", has_ratio))
}

/// 柱の両側の倍率と筋かい。柱を縦棒で表す
fn sides([left, right]: &[Side; 2]) -> String {
    let brace = |side: &Side, is_left: bool| match side.brace {
        None => "",
        Some((_, End::Both)) => "×",
        // 左の筋かいは、上端が柱に付くと右上がりになる
        Some((_, end)) if (end == End::Top) == is_left => "／",
        Some(_) => "＼",
    };
    format!(
        "{}{}|{}{}",
        ceil_text(left.multiplier, 2),
        brace(left, true),
        brace(right, false),
        ceil_text(right.multiplier, 2)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::units::Mm;
    use bd_model::{Direction, Point};

    #[test]
    fn lower_roofs_and_empty_storeys_are_named() {
        let term = Term {
            columns: vec!["C1".into()],
            at: ["X1".into(), "Y1".into()],
            sides: [Side { multiplier: 4.0, ..Side::default() }, Side::default()],
            correction: 0.0,
            a: 4.0,
            is_corner: true,
            b: 0.8,
            height: Some(2800.0),
            height_ratio: 1.0,
        };
        let check = Check { bearing: Direction::Y.into(), term, upper: Vec::new(), l: 0.4, n: 2.8 };
        let column = |is_corner| ColumnJoint {
            columns: vec!["C1".into()],
            at: ["X1".into(), "Y1".into()],
            position: Point { x: Mm(0.0), y: Mm(0.0) },
            is_corner,
            has_storey_above: false,
            checks: vec![check.clone()],
            n: 2.8,
            head: None,
            foot: None,
            is_foot_undecided: false,
        };
        let shown = |columns: &[ColumnJoint], storey| {
            let mut s = String::new();
            table(&mut s, columns, storey, false).unwrap();
            s
        };
        let lower = shown(&[column(true), column(false)], 0);
        assert!(lower.contains("下屋の出隅") && lower.contains("\"下屋\""), "{lower}");
        // 2階の柱には、下屋の区別を書かない
        assert!(!shown(&[column(true)], 1).contains("下屋"));
        assert!(shown(&[], 1).contains("対象の柱はありません。"));
        // 決められない柱脚は、継ぎ目のない側と区別する
        let undecided = ColumnJoint { is_foot_undecided: true, ..column(true) };
        assert_eq!((ends(&column(true)).as_str(), ends(&undecided).as_str()), ("—", "—/?"));
        assert!(shown(&[undecided], 1).contains("#text(fill: ng)[*?*]"));
    }
}

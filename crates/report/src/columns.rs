//! 柱の小径の章。値は [`bd_wood::Columns`] のもので、ここでは計算しない。

use crate::typeset::{math, text};
use crate::{direction, storey_items, storey_table, unverified};
use bd_model::column::ColumnMethod;
use bd_model::seismic::Weights;
use bd_model::{Building, EPS_MM};
use bd_wood::{ColumnCheck, Columns, SizeCheck, ceil_text, floor_text, number};
use std::fmt::{Result, Write};

/// 「判定」の章に書くまとめ
pub(crate) fn summary(s: &mut String, columns: &Columns) -> Result {
    if columns.ok {
        return writeln!(s, "柱の小径は、すべての柱で足りています。\n");
    }
    let mut rest = Vec::new();
    for (i, checks) in columns.storeys.iter().enumerate().rev() {
        let count = checks.iter().filter(|c| !c.ok).count();
        if count > 0 {
            rest.push(format!("{}階に、小径が足りない柱が {count} 本", i + 1));
        }
    }
    if !columns.undecided.is_empty() {
        rest.push(format!("確かめられない所が {} か所", columns.undecided.len()));
    }
    writeln!(s, "#text(fill: ng)[*柱の小径の検討で、{}あります。*]\n", rest.join("、"))
}

pub(crate) fn section(s: &mut String, b: &Building, columns: &Columns) -> Result {
    writeln!(s, "#pagebreak(weak: true)\n= 柱の小径\n")?;
    let how = match columns.method {
        ColumnMethod::Formula => "告示の算定式",
        ColumnMethod::Buckling => "座屈の理論式",
    };
    let lead = format!(
        "柱ごと、方向ごとに、{how}で求めた必要な小径と、有効細長比を確かめます。使う荷重は長期の荷重で、階の高さの中央より上の、固定荷重と架構用の積載の合計です。積雪は含みません。{}\n",
        if matches!(b.loads.weights, Weights::Actual(_)) {
            "式の g は、面ごとに選んだ固定荷重と架構用の積載の合計 \\[kN/m²\\] で、面積は「建物の概要と入力値」の表の値です。"
        } else {
            ""
        }
    );
    writeln!(s, "{lead}")?;
    if !columns.steps.is_empty() {
        let items = storey_items(&columns.steps);
        writeln!(s, "#block(breakable: false, width: 100%)[#set text(size: 8pt)")?;
        storey_table(s, &items.iter().collect::<Vec<_>>())?;
        writeln!(s, "]")?;
    }
    s.push_str(
        "#block(breakable: false, width: 100%, below: 1.6em)[#set text(size: 8pt)\n\
         #table(columns: (auto, 2.2fr, 1.4fr), inset: (x: 5pt, y: 3pt), align: left + horizon, table.header([記号], [式], [根拠]),\n",
    );
    let steps = storey_items(&columns.steps).into_iter().map(|r| r[0]);
    let steps = steps.map(|x| (x.title.rsplit(' ').next().unwrap_or(&x.title), x.formula.as_str(), x.source));
    let rules = columns.rules.iter().map(|r| (r.symbol, r.formula, r.source));
    let rows: Vec<_> = steps.chain(rules).collect();
    for group in rows.chunk_by(|a, b| a.2.title == b.2.title) {
        for (i, (symbol, formula, source)) in group.iter().enumerate() {
            write!(s, "[#{}], [#{}], ", math(symbol), math(formula))?;
            if i == 0 {
                write!(s, "table.cell(rowspan: {})[#{}],", group.len(), text(source.title))?;
            }
            writeln!(s)?;
        }
    }
    writeln!(s, ")]\n")?;
    if let Some(area) = columns.load_area {
        writeln!(s, "#{}\n", math(&format!("柱1本が負担する床面積 Ae = {} [m²]", area.0)))?;
    }
    if columns.storeys.iter().any(|c| !c.is_empty()) {
        s.push_str(
            "柱は、図の通りの名前で表し、断面、長さ、判定が同じ柱を1行にまとめます。通りから外れた柱は、手前の通りからのずれ [mm] を付けて、X2+455 のように書きます。\
             「面材」は、面材の耐力壁がその向きに取り付くので、必要な小径の検討を要しない向きです。有効細長比は、どの向きでも確かめています。\n\n",
        );
    }
    for i in [1, 0] {
        table(s, &columns.storeys[i], i)?;
    }
    if !columns.undecided.is_empty() {
        writeln!(s, "#text(fill: ng)[*確かめられない所*]\n")?;
        for x in &columns.undecided {
            // 通りの名前は図で探せるが、部材の id は図にない
            let id = x.item.strip_prefix("members.");
            let member = id.and_then(|id| b.members.iter().find(|m| m.id == id));
            let place = member.map(|m| format!("{} の柱。", bd_wood::position_name(b, m.from.at).join(" ")));
            writeln!(s, "- #{}", text(&format!("{}{}", place.unwrap_or_default(), x.message)))?;
        }
        writeln!(s)?;
    }
    Ok(())
}

/// 前提の章に書く、根拠の未確認の点
pub(crate) fn notes(columns: &Columns) -> Vec<String> {
    let found = unverified(columns.sources.iter().map(|x| (*x, x.title)));
    found
        .into_iter()
        .map(|(note, titles)| format!("柱の小径の根拠({}): {note}。", titles.join("、")))
        .collect()
}

/// 「建物の概要と入力値」に書く、長方形と仮定するときの架構用の積載
pub(crate) fn frame_live(b: &Building) -> Option<(&'static str, String)> {
    let Weights::Rectangle(l) = &b.loads.weights else { return None };
    Some(("積載(架構用)P2(床面積)", format!("{} [kN/m²]", l.frame_live?.0)))
}

/// 同じ行にまとめてよいか
fn is_same(a: &ColumnCheck, b: &ColumnCheck) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < EPS_MM;
    let check =
        |a: &SizeCheck, b: &SizeCheck| near(a.size.0, b.size.0) && a.is_braced == b.is_braced && a.ok == b.ok;
    near(a.length.0, b.length.0)
        && near(a.required.0, b.required.0)
        && a.material == b.material
        && a.checks.iter().zip(&b.checks).all(|(a, b)| check(a, b))
}

fn table(s: &mut String, checks: &[ColumnCheck], storey: usize) -> Result {
    let mut groups: Vec<Vec<&ColumnCheck>> = Vec::new();
    for c in checks {
        match groups.iter_mut().find(|g| is_same(g[0], c)) {
            Some(g) => g.push(c),
            None => groups.push(vec![c]),
        }
    }
    if groups.is_empty() {
        return Ok(());
    }
    // 足りない柱と、必要な小径の大きい柱を先に書く
    groups.sort_by(|a, b| a[0].ok.cmp(&b[0].ok).then(b[0].required.0.total_cmp(&a[0].required.0)));
    let has_material = checks.iter().any(|c| c.material.is_some());
    let material = if has_material { "auto, " } else { "" };
    let table = format!(
        "*{}階*\n#[#set text(size: 8pt)\n#table(columns: (auto, {material}auto, auto, auto, auto, auto, auto, 1fr), align: (x, y) => if x == {last} and y > 0 {{ left + horizon }} else {{ center + horizon }},",
        storey + 1,
        last = if has_material { 8 } else { 7 }
    );
    writeln!(s, "{table}")?;
    let material =
        if has_material { format!("[#{} \\ \\[N/mm²\\]], ", math("木材と Fc")) } else { String::new() };
    let header = format!(
        "table.header([断面 X×Y \\ \\[mm\\]], {material}[l \\ \\[mm\\]], [#{} \\ \\[mm\\]], [方向], [d \\ \\[mm\\]], [λ], [判定], [柱の位置]),",
        math("de")
    );
    writeln!(s, "{header}")?;
    for g in &groups {
        let c = g[0];
        let whole = |t: String| format!("table.cell(rowspan: 2, breakable: false)[{t}], ");
        let [x, y] = c.checks.each_ref().map(|k| number(k.size.0));
        write!(s, "{}", whole(format!("{x}×{y}")))?;
        if let Some((name, strength)) = &c.material {
            write!(s, "{}", whole(format!("#{} \\ {}", text(name), number(strength.0))))?;
        }
        write!(s, "{}{}", whole(number(c.length.0)), whole(format!("*{}*", ceil_text(c.required.0, 1))))?;
        for (i, k) in c.checks.iter().enumerate() {
            let size = if k.effective_size.0 < k.size.0 - EPS_MM {
                format!("{} \\ (みなし {})", number(k.size.0), floor_text(k.effective_size.0, 1))
            } else {
                number(k.size.0)
            };
            let verdict = match (k.ok, k.is_braced) {
                (false, _) => crate::verdict(false),
                (true, true) => "OK(面材)",
                (true, false) => "OK",
            };
            let row = format!(
                "[{}], [{size}], [{}], [{verdict}], ",
                direction(k.direction),
                ceil_text(k.slenderness, 1)
            );
            write!(s, "{row}")?;
            if i == 0 {
                let at: Vec<String> = g.iter().map(|c| c.at.join(" ")).collect();
                write!(s, "{}", whole(format!("{} 本: #{}", g.len(), text(&at.join("、")))))?;
            }
        }
        writeln!(s)?;
    }
    writeln!(s, ")]\n")
}

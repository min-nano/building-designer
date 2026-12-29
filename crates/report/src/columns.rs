//! 柱の小径の章。値は [`bd_wood::Columns`] のもので、ここでは計算しない。

use crate::typeset::{math, text};
use crate::{direction, plan, storey_items, storey_table, unverified};
use bd_model::column::ColumnMethod;
use bd_model::seismic::Weights;
use bd_model::{Building, EPS_MM};
use bd_wood::{ColumnCheck, Columns, LoadAreas, SizeCheck, ceil_text, floor_text, number};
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

pub(crate) fn section(s: &mut String, b: &Building, columns: &Columns, scale: u32) -> Result {
    writeln!(s, "#pagebreak(weak: true)\n= 柱の小径\n")?;
    let how = match columns.method {
        ColumnMethod::Formula => "告示の算定式で求めた必要な小径 de と、柱の小径 d(円では直径)を比べます",
        ColumnMethod::Buckling => {
            "負担する床面積 Ae と、座屈の理論式で求めた、柱が負担できる床面積 Aa を比べます"
        }
    };
    let lead = format!(
        "柱ごと、方向ごとに、#{}。有効細長比 λ も確かめます。使う荷重は長期の荷重で、階の高さの中央より上の、固定荷重と架構用の積載の合計です。積雪は含みません。{}\n",
        math(how),
        if matches!(b.loads.weights, Weights::Actual(_)) {
            "式の g は、面ごとに選んだ固定荷重と架構用の積載の合計 \\[kN/m²\\] で、面積は「建物の概要と入力値」の表の値です。"
        } else {
            ""
        }
    );
    writeln!(s, "{lead}")?;
    if let Some(areas) = &columns.load_areas {
        load_areas(s, b, areas, scale)?;
    }
    if !columns.steps.is_empty() {
        let items = storey_items(&columns.steps);
        writeln!(s, "#block(breakable: false, width: 100%)[#set text(size: 8pt)")?;
        storey_table(s, &items.iter().collect::<Vec<_>>(), &[])?;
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
        let given = format!("どの柱も、負担する床面積 Ae = {} [m²] と仮定します。", area.0);
        writeln!(s, "#{}\n", math(&given))?;
    }
    if columns.storeys.iter().any(|c| !c.is_empty()) {
        s.push_str(
            "柱は、図の通りの名前で表し、断面、長さ、判定が同じ柱を1行にまとめます。通りから外れた柱は、手前の通りからのずれ [mm] を付けて、X2+455 のように書きます。\
             「面材」は、面材の耐力壁がその向きに取り付くので、小径の検討を要しない向きです。有効細長比は、どの向きでも確かめています。\n\n",
        );
        if columns.load_areas.is_some() {
            writeln!(s, "#{}\n", math("Ae は、まとめた柱のうち最大の値です。柱ごとの値は図のとおりです。"))?;
        }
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

/// 柱が負担する床面積の図
fn load_areas(s: &mut String, b: &Building, areas: &[LoadAreas; 2], scale: u32) -> Result {
    let title = |i: usize| {
        let name = math(&format!("{}階の柱が負担する床面積 Ae [m²]", i + 1));
        format!("*#{name}* #h(2mm) S=1/{scale}({}) ", b.report.paper.name)
    };
    let has_inner = areas.iter().flat_map(|a| &a.cells).any(|c| !c.is_outer);
    let inner = if has_inner {
        "濃い茶色は内部の柱が負担する床で、薄い茶色は外周の柱(外壁に面する柱)が負担する床です。内部の柱では、Aa の式の Wdi を、外壁の重さを除いた Wni に替えます。"
    } else {
        "どの柱も外周の柱(外壁に面する柱)です。"
    };
    let lead = format!(
        "階の床を、いちばん近い柱に割り振ります。青い線は、隣り合う柱から同じ距離にある境です。#{}面積は切り上げて書きます。",
        math(inner)
    );
    writeln!(s, "{lead}\n")?;
    writeln!(s, "{}", plan::load_area_plans(b, areas, scale, title))
}

/// 同じ行にまとめてよいか。負担する床面積は、最大の値を書くので違ってもよい
fn is_same(a: &ColumnCheck, b: &ColumnCheck) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < EPS_MM;
    let check =
        |a: &SizeCheck, b: &SizeCheck| near(a.size.0, b.size.0) && a.is_braced == b.is_braced && a.ok == b.ok;
    near(a.length.0, b.length.0)
        && a.material == b.material
        && a.section == b.section
        && a.is_outer == b.is_outer
        && a.checks.iter().zip(&b.checks).all(|(a, b)| check(a, b))
}

/// 柱の、床面積か小径の余裕の少なさ。大きいほど厳しい
fn severity(c: &ColumnCheck) -> f64 {
    let of = |k: &SizeCheck| {
        let area = c.load_area.zip(k.allowable).map(|(area, most)| area.0 / most.0);
        area.or(c.required.map(|v| v.0 / k.size.0)).unwrap_or_default()
    };
    c.checks.iter().filter(|k| !k.is_braced).map(of).fold(0.0, f64::max)
}

fn table(s: &mut String, checks: &[ColumnCheck], storey: usize) -> Result {
    let Some(first) = checks.first() else { return Ok(()) };
    let mut groups: Vec<Vec<&ColumnCheck>> = Vec::new();
    for c in checks {
        match groups.iter_mut().find(|g| is_same(g[0], c)) {
            Some(g) => g.push(c),
            None => groups.push(vec![c]),
        }
    }
    // 足りない柱と、余裕の少ない柱を先に書く
    let worst = |g: &[&ColumnCheck]| g.iter().map(|c| severity(c)).fold(0.0, f64::max);
    groups.sort_by(|a, b| a[0].ok.cmp(&b[0].ok).then(worst(b).total_cmp(&worst(a))));
    // 座屈の理論式だけで使う欄と、柱ごとに床面積を割り振るときだけの欄
    let (is_buckling, is_split) = (first.load_area.is_some(), first.is_outer.is_some());
    let mut heads = vec!["断面 X×Y [mm]"];
    heads.extend(is_split.then_some("区分"));
    heads.extend(is_buckling.then_some("木材と Fc [N/mm²]"));
    heads.extend(["l [mm]", if is_buckling { "Ae [m²]" } else { "de [mm]" }, "方向", "d [mm]", "λ"]);
    heads.extend(is_buckling.then_some("Aa [m²]"));
    heads.push("判定");
    let header: String = heads
        .iter()
        .map(|t| {
            let (name, unit) = t.split_once(" [").unwrap_or((t, ""));
            let unit =
                if unit.is_empty() { String::new() } else { format!(" \\ #{}", text(&format!("[{unit}"))) };
            format!("[#{}{unit}], ", math(name))
        })
        .collect();
    let count = heads.len();
    let table = format!(
        "*{}階*\n#[#set text(size: 8pt)\n#table(columns: (..(auto,) * {count}, 1fr), align: (x, y) => if x == {count} and y > 0 {{ left + horizon }} else {{ center + horizon }},",
        storey + 1
    );
    writeln!(s, "{table}")?;
    writeln!(s, "table.header({header}[柱の位置]),")?;
    for g in &groups {
        let c = g[0];
        let whole = |t: String| format!("table.cell(rowspan: 2, breakable: false)[{t}], ");
        write!(s, "{}", whole(c.section.label()))?;
        if let Some(is_outer) = c.is_outer {
            write!(s, "{}", whole(if is_outer { "外周" } else { "内部" }.into()))?;
        }
        if let Some((name, strength)) = &c.material {
            write!(s, "{}", whole(format!("#{} \\ {}", text(name), number(strength.0))))?;
        }
        let area = g.iter().filter_map(|c| c.load_area).map(|v| v.0).reduce(f64::max);
        let area = area.map(|v| ceil_text(v, 2));
        let demand = area.or(c.required.map(|v| ceil_text(v.0, 1))).unwrap_or_default();
        write!(s, "{}{}", whole(number(c.length.0)), whole(format!("*{demand}*")))?;
        for (i, k) in c.checks.iter().enumerate() {
            let verdict = match (k.ok, k.is_braced) {
                (false, _) => crate::verdict(false),
                (true, true) => "OK(面材)",
                (true, false) => "OK",
            };
            let allowable = k.allowable.map(|v| format!("[{}], ", floor_text(v.0, 2))).unwrap_or_default();
            let row = format!(
                "[{}], [{}], [{}], {allowable}[{verdict}], ",
                direction(k.direction),
                number(k.size.0),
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

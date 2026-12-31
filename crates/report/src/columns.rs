//! 柱の小径の章。値は [`bd_wood::Columns`] のもので、ここでは計算しない。

use crate::typeset::{math, text};
use crate::{plan, storey_items, storey_table, unverified};
use bd_model::column::ColumnMethod;
use bd_model::seismic::Weights;
use bd_model::{Building, Section};
use bd_wood::{ColumnCheck, Columns, LoadAreas, ceil_text, floor_text, number};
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
    if !columns.is_supported() {
        // 対応していない階数の建物。理由だけを書く
        return undecided(s, b, columns);
    }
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
        let compared = match columns.method {
            ColumnMethod::Formula => "柱の小径 d ≧ de",
            ColumnMethod::Buckling => "Aa ≧ Ae",
        };
        let guide = format!(
            "柱の位置は、図の通りの名前で表します。通りから外れた柱は、手前の通りからのずれ [mm] を付けて、X2+455 のように書きます。\
             判定は、有効細長比 λ ≦ 150 と、{compared} で分けています。「—」は、面材の耐力壁がその向きに取り付くので、小径の検討を要しない向きです。λ は、どの向きでも確かめています。"
        );
        writeln!(s, "#{}\n", math(&guide))?;
    }
    sections(s, columns)?;
    for i in [1, 0] {
        table(s, &columns.storeys[i], i)?;
    }
    undecided(s, b, columns)
}

/// 確かめられない柱と、その理由
fn undecided(s: &mut String, b: &Building, columns: &Columns) -> Result {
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

/// 柱に使った断面の名称、図、計算に使う値
fn sections(s: &mut String, columns: &Columns) -> Result {
    let mut used: Vec<&Section> = Vec::new();
    for c in columns.storeys.iter().rev().flatten() {
        if !used.iter().any(|x| x.id == c.section.id) {
            used.push(&c.section);
        }
    }
    if used.is_empty() {
        return Ok(());
    }
    let scale = plan::section_scale(used.iter().map(|x| x.shape));
    let table = format!(
        "#[#set text(size: 8pt)\n#table(columns: (auto, auto, auto, 17mm, 17mm), align: center + horizon, table.header(table.cell(rowspan: 2)[断面], table.cell(rowspan: 2)[形と寸法 \\[mm\\] S=1/{scale} \\ 横がX方向、縦がY方向], table.cell(rowspan: 2)[断面積 A \\ \\[mm²\\]], table.cell(colspan: 2)[断面二次半径 i \\[mm\\]], [X方向], [Y方向]),"
    );
    writeln!(s, "{table}")?;
    for x in used {
        let area = floor_text(x.shape.area(), 0);
        let [along_x, along_y] = x.shape.radii_of_gyration().map(|v| floor_text(v, 2));
        let (name, figure) = (text(&x.id), plan::section_figure(x.shape, scale));
        writeln!(
            s,
            "[#{name}], table.cell(breakable: false)[#{figure}], [{area}], [{along_x}], [{along_y}],"
        )?;
    }
    writeln!(s, ")]\n")
}

/// 断面、材料、区分の順に、同じものを続けて並べた柱。順番は、図の左上から見て初めて現れた順。
/// 並びの中の1つの組は、左の欄から順に細かく分かれる
fn grouped(checks: &[ColumnCheck]) -> Vec<&ColumnCheck> {
    let mut out: Vec<&ColumnCheck> = checks.iter().collect();
    out.sort_by_cached_key(|c| {
        let first = |is_same: &dyn Fn(&ColumnCheck) -> bool| checks.iter().position(is_same);
        (
            first(&|o| o.section.id == c.section.id),
            first(&|o| o.material == c.material),
            first(&|o| o.is_outer == c.is_outer),
        )
    });
    out
}

/// 左の欄の、同じ値の続く所を結合する表。`rows` は、結合する欄の文字と、ほかの欄の中身の組。
/// 左の欄が変わる所では、右の欄も分ける。改ページでも分けて、どのページにも値を書く。`id` は表ごとに変える
pub(crate) const MERGED_TABLE: &str = r#"#let merged-table(id, columns, header, ..rows) = context {
  let rows = rows.pos()
  let marks = query(label(id)).map(m => m.location().page())
  let page(i) = marks.at(i, default: 0)
  let cells = ()
  for (i, (keys, rest)) in rows.enumerate() {
    for (k, name) in keys.enumerate() {
      let same(j) = page(j) == page(i) and rows.at(j).first().slice(0, k + 1) == keys.slice(0, k + 1)
      if i > 0 and same(i - 1) { continue }
      let count = 1
      while i + count < rows.len() and same(i + count) { count += 1 }
      cells.push(table.cell(rowspan: count, name))
    }
    let (first, ..others) = rest
    cells.push([#first#metadata(none)#label(id)])
    cells += others
  }
  table(columns: columns, align: center + horizon, header, ..cells)
}
"#;

/// 1本を1行に書く。断面、材料、区分は、同じ値の続く所を結合する
fn table(s: &mut String, checks: &[ColumnCheck], storey: usize) -> Result {
    let rows = grouped(checks);
    let Some(first) = rows.first() else { return Ok(()) };
    // 座屈の理論式だけで使う欄と、柱ごとに床面積を割り振るときだけの欄
    let (is_buckling, is_split) = (first.load_area.is_some(), first.is_outer.is_some());
    let head = |t: &str| {
        let (name, unit) = t.split_once(" [").unwrap_or((t, ""));
        let unit =
            if unit.is_empty() { String::new() } else { format!(" \\ #{}", text(&format!("[{unit}"))) };
        format!("[#{}{unit}]", math(name))
    };
    let mut common = vec!["断面"];
    if is_buckling {
        common.extend(["使用材料", "Fc [N/mm²]"]);
    }
    common.extend(is_split.then_some("区分"));
    common.push("柱の位置");
    // 長さは向きごとに違うことがある
    let mut each = vec!["l [mm]", "λ", "判定"];
    if is_buckling {
        common.push("Ae [m²]");
        each.extend(["Aa [m²]", "判定"]);
    } else {
        each.extend(["de [mm]", "d [mm]", "判定"]);
    }
    let tall: String = common.iter().map(|t| format!("table.cell(rowspan: 2, {}), ", head(t))).collect();
    let wide: String =
        ["X方向", "Y方向"].map(|t| format!("table.cell(colspan: {}, {}), ", each.len(), head(t))).concat();
    let low: String = each.iter().chain(&each).map(|t| head(t).replace(" \\ ", " ") + ", ").collect();
    let table = format!(
        "#block(sticky: true)[*{}階*]\n#[#set text(size: 8pt)\n#set table(inset: (x: 3pt, y: 5pt))\n#merged-table(\"columns-{}\", (..(auto,) * {}, ..({}) * 2),",
        storey + 1,
        storey + 1,
        common.len(),
        // 判定の欄を広げる
        each.iter().map(|t| if *t == "判定" { "1fr" } else { "auto" }).collect::<Vec<_>>().join(", ")
    );
    writeln!(s, "{table}")?;
    writeln!(s, "table.header({tall}{wide}{low}),")?;
    for c in rows {
        // 結合する欄。どの行を結合するかは、改ページの位置によるので、組版のときに決める
        let mut keys = vec![text(&c.section.id)];
        keys.extend(c.material.iter().flat_map(|(name, v)| [text(name), text(&number(v.0))]));
        keys.extend(c.is_outer.map(|v| text(if v { "外周" } else { "内部" })));
        let mut row = vec![format!("#{}", text(&c.at.join(" ")))];
        row.extend(c.load_area.map(|v| format!("*{}*", ceil_text(v.0, 2))));
        for k in &c.checks {
            row.push(number(k.length.0));
            row.push(ceil_text(k.slenderness, 1));
            row.push(crate::verdict(k.is_stocky).into());
            row.extend(k.required.map(|v| format!("*{}*", ceil_text(v.0, 1))));
            // 面材の耐力壁が付く向きは、有効細長比だけを確かめる
            row.extend(match k.is_enough {
                Some(ok) => {
                    let size = k.allowable.map_or_else(|| number(k.size.0), |v| floor_text(v.0, 2));
                    [size, crate::verdict(ok).into()]
                }
                None => ["—".into(), "—".into()],
            });
        }
        writeln!(s, "(({},), ([{}],)),", keys.join(", "), row.join("], ["))?;
    }
    writeln!(s, ")]\n")
}

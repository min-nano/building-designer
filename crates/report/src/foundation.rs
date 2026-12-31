//! 基礎の章。値は [`bd_wood::FoundationCheck`] のもので、ここでは計算しない。

use crate::typeset::text;
use crate::{plan, unverified, verdict};
use bd_model::{Building, FoundationKind};
use bd_wood::FoundationCheck;

/// 「判定」の章に書くまとめ
pub(crate) fn summary(s: &mut String, f: &FoundationCheck) {
    let kind = f.kind.label();
    s.push_str(&if f.ok {
        format!("基礎({kind})の寸法と鉄筋の仕様は、平12建告1347号などの基準に適合します。\n\n")
    } else {
        format!("#text(fill: ng)[*{kind}は、入力した地耐力の地盤に使えません。*]\n\n")
    });
}

pub(crate) fn section(s: &mut String, b: &Building, f: &FoundationCheck) {
    let kind = f.kind.label();
    s.push_str(&format!("#pagebreak(weak: true)\n= 基礎の仕様({kind})\n\n"));
    if !f.ok {
        for a in &f.assumptions {
            s.push_str(&format!("#text(fill: ng)[#{}]\n\n", text(a)));
        }
    }
    s.push_str(
        "#block(width: 100%)[#set text(size: 8pt)\n#table(columns: (auto, auto, 1.1fr, 1.2fr, 1.1fr, auto), inset: (x: 4pt, y: 3.5pt), align: (x, _) => if x == 5 { center + horizon } else { left + horizon }, table.header([部位], [項目], [仕様], [法令の基準], [根拠], [判定]),\n",
    );
    for part in f.items.chunk_by(|a, b| a.part == b.part) {
        s.push_str(&format!("table.cell(rowspan: {})[{}], ", part.len(), part[0].part));
        for x in part {
            s.push_str(&format!(
                "[{}], [#{}], [#{}], [#{}], [{}],\n",
                x.name,
                text(&x.spec),
                text(&x.required),
                text(x.source.title),
                verdict(x.ok)
            ));
        }
    }
    s.push_str(")]\n\n");
    if let Some(section) = &f.section {
        let (figure, scale) = plan::foundation_section(section);
        // べた基礎は外周の断面を描く。底盤の高さと地中梁部分の形は、告示にない例
        let (place, example) = match f.kind {
            FoundationKind::Mat => ("(外周部)", "図。底盤の高さと地中梁の形は例で"),
            FoundationKind::Strip => ("", "図で"),
        };
        s.push_str(&format!(
            "#block(breakable: false)[*基礎断面図{place}* #h(2mm) S=1/{scale}({}) #h(1fr) #text(size: 7.5pt, fill: sub)[単位は \\[mm\\]。下限の寸法で描いた{example}、設計の寸法ではありません]\n#v(1mm)\n#align(center, {figure})]\n\n",
            b.report.paper.name
        ));
    }
    s.push_str("#text(size: 7.5pt)[\n");
    for (note, titles) in unverified(f.items.iter().map(|x| (x.source, x.source.title))) {
        // 告示の条項は表にあるので、告示の名前だけにする
        let mut names: Vec<&str> = titles.iter().map(|t| t.split(' ').next().unwrap_or(t)).collect();
        names.dedup();
        s.push_str(&format!("- 未確認: #{}\n", text(&format!("{note}({})。", names.join("、")))));
    }
    s.push_str("]\n\n");
}

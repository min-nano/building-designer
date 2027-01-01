//! 基礎の仕様。選んだ種類の基礎に告示が求める寸法と鉄筋を並べ、地盤の許容応力度に合う種類かを確かめる。
//!
//! 寸法は「300 mm以上」のように下限で示し、設計の寸法は決めない。鉄筋は、告示の径を満たすいちばん細い異形鉄筋で示す。

use bd_model::units::{KnPerM2, Mm};
use bd_model::{Building, FoundationKind, Source};
use serde::Serialize;

/// 告示の本文は平成12年の制定時のもの。その後の改正は、国の通知で見つかったものだけを確かめた
const AMENDED: &str = "平成12年の本文と、令和7年の改正(コンテナ等)の技術的助言、審査マニュアル(2024年11月)で確認。そのほかの改正の有無は未確認";

const fn notification(title: &'static str) -> Source {
    Source { title, checked_on: "2026-12-30", unverified: AMENDED }
}

const SELECTION: Source = notification("平12建告1347号 第一第1項");
const COVER: Source = Source { title: "令第79条第1項", checked_on: "2026-12-30", unverified: "" };
/// 令第79条は、べた基礎の立上り部分を名指ししていない
const MAT_STEM_COVER: Source = Source {
    unverified: "令第79条には、べた基礎の立上り部分の値が書かれていない。布基礎の立上り部分と同じ値とするのは独自の解釈",
    ..COVER
};
const HOOK: Source = Source {
    title: "木造軸組構法の確認申請・審査マニュアル(2024年11月 第3版)118〜119頁",
    ..COVER
};

/// 異形鉄筋の呼び名と公称直径 mm(JIS G 3112)。細い順
const BARS: [(&str, f64); 3] = [("D10", 9.53), ("D13", 12.7), ("D16", 15.9)];

/// 告示が求める鉄筋の径 mm と間隔 mm
const MAIN_DIAMETER: f64 = 12.0;
const TIE_DIAMETER: f64 = 9.0;
const SPACING: f64 = 300.0;

/// 告示の径以上の、いちばん細い異形鉄筋
fn bar(least: f64) -> (&'static str, Mm) {
    let found = BARS.into_iter().find(|(_, d)| *d >= least);
    let (name, diameter) = found.unwrap_or(BARS[BARS.len() - 1]);
    (name, Mm(diameter))
}

/// 断面図に使う寸法。どれも下限の値
#[derive(Debug, Clone, Serialize)]
pub struct FoundationSection {
    /// 立上り部分の、地面からの高さと厚さ
    pub stem_height: Mm,
    pub stem_thickness: Mm,
    /// 根入れの深さ
    pub embedment: Mm,
    pub base_thickness: Mm,
    /// 底盤の幅。べた基礎では None
    pub base_width: Option<Mm>,
    /// 立上り部分と底盤の、鉄筋のかぶり厚さ
    pub stem_cover: Mm,
    pub base_cover: Mm,
    /// 主筋と補強筋の公称直径
    pub main_diameter: Mm,
    pub tie_diameter: Mm,
    /// 補強筋の間隔(上限)
    pub spacing: Mm,
    /// 図に書く、鉄筋の仕様
    pub main: String,
    pub tie: String,
    /// 底盤端部配力筋。べた基礎では None
    pub end: Option<String>,
}

/// 表の1行
#[derive(Debug, Clone, Serialize)]
pub struct FoundationItem {
    /// 部位。例 "立上り部分"
    pub part: &'static str,
    pub name: &'static str,
    /// この建物の基礎の仕様
    pub spec: String,
    /// 法令の基準
    pub required: String,
    pub source: Source,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoundationCheck {
    #[serde(rename = "type")]
    pub kind: FoundationKind,
    pub bearing_capacity: KnPerM2,
    pub items: Vec<FoundationItem>,
    /// 地盤の許容応力度に合わない種類なら None
    pub section: Option<FoundationSection>,
    pub assumptions: Vec<String>,
    pub ok: bool,
}

/// 布基礎の底盤の幅の下限 mm。木造の平家建てと2階建ての値で、3階以上は None。
/// 告示の表の「木造」の欄に3階以上はなく、「その他の建築物」の欄を使ってよいかは確かめていない
fn strip_width(storeys: usize, capacity: KnPerM2) -> Option<Mm> {
    let row = match capacity.0 {
        v if v >= 70.0 => [180.0, 240.0],
        v if v >= 50.0 => [240.0, 360.0],
        v if v >= 30.0 => [300.0, 450.0],
        _ => return None,
    };
    storeys.checked_sub(1).and_then(|i| row.get(i)).copied().map(Mm)
}

/// 基礎の仕様。入力に基礎がなければ None。基準を決められなければ、項目と理由を返す
pub(crate) fn foundation(b: &Building) -> Result<Option<FoundationCheck>, (String, String)> {
    let Some(f) = &b.foundation else { return Ok(None) };
    check(f.kind, f.bearing_capacity, f.frost_depth, b.storeys.len())
        .map(Some)
        .map_err(|message| ("foundation".into(), message))
}

fn check(
    kind: FoundationKind,
    capacity: KnPerM2,
    frost_depth: Option<Mm>,
    storeys: usize,
) -> Result<FoundationCheck, String> {
    let strip = kind == FoundationKind::Strip;
    let least = if strip { 30.0 } else { 20.0 };
    let is_allowed = capacity.0 >= least;
    // 地耐力の区分ごとに、告示が認める種類
    let choices = match capacity.0 {
        v if v >= 30.0 => "基礎ぐい、べた基礎、布基礎のどれか",
        v if v >= 20.0 => "基礎ぐい、べた基礎のどちらか",
        _ => "基礎ぐい",
    };
    let pressure = format!("{least} kN/m²以上");
    let whole = |name, spec, required| FoundationItem {
        part: "全体",
        name,
        spec,
        required,
        source: SELECTION,
        ok: is_allowed,
    };
    let mut items = vec![
        whole("基礎の種類", kind.label().into(), format!("地耐力 {} kN/m² では、{choices}", capacity.0)),
        whole("長期許容接地圧", pressure.clone(), format!("{pressure}({})", kind.label())),
    ];
    if !is_allowed {
        let other = if strip && capacity.0 >= 20.0 { "べた基礎か基礎ぐい" } else { "基礎ぐい" };
        let assumptions = vec![format!(
            "地耐力 {} kN/m² の地盤には、{}を使えません。{other}を用いた構造にするか、地盤を改良してください。基礎ぐいには、この版は対応していません。",
            capacity.0,
            kind.label()
        )];
        return Ok(FoundationCheck {
            kind,
            bearing_capacity: capacity,
            items,
            section: None,
            assumptions,
            ok: false,
        });
    }
    let base_width = strip_width(storeys, capacity);
    if strip && base_width.is_none() {
        return Err(format!(
            "{storeys}階建ての布基礎の底盤の幅は、告示の表の木造の欄(平家建てと二階建て)にないので決められません"
        ));
    }
    let (least_embedment, base_thickness) = if strip { (240.0, 150.0) } else { (120.0, 120.0) };
    // 告示の下限と凍結深度の、深いほう
    let embedment = frost_depth.map_or(least_embedment, |d| d.0.max(least_embedment));
    let (stem_height, stem_thickness) = (300.0, 120.0);
    let (stem_cover, base_cover) = (40.0, 60.0);
    let ((main_name, main_diameter), (tie_name, tie_diameter)) = (bar(MAIN_DIAMETER), bar(TIE_DIAMETER));
    let main = format!("1-{main_name}以上");
    let tie = format!("{tie_name}以上@{SPACING}以下");
    let end = strip.then(|| format!("1-{tie_name}以上"));

    let mut add = |part, name, spec: String, required: String, source, ok| {
        items.push(FoundationItem { part, name, spec, required, source, ok });
    };
    // 布基礎は、第4項第一号が第3項の各号を引く
    let of = |mat, strip_title| notification(if strip { strip_title } else { mat });
    let at_least = |v: f64| format!("{v} mm以上");
    let has = |name: Mm, least: f64| name.0 >= least;
    add(
        "全体",
        "構造",
        "一体の鉄筋コンクリート造".into(),
        "一体の鉄筋コンクリート造".into(),
        of("平12建告1347号 第一第3項第一号", "平12建告1347号 第一第4項第一号(第3項第一号)"),
        true,
    );
    let frost = frost_depth.map_or("凍結深度".into(), |d| format!("凍結深度 {} mm ", d.0));
    add(
        "全体",
        "根入れの深さ",
        format!("{}、かつ{frost}より深く", at_least(embedment)),
        format!("{}、かつ{frost}より深く", at_least(least_embedment)),
        of("平12建告1347号 第一第3項第四号", "平12建告1347号 第一第4項第一号(第3項第四号)"),
        true,
    );
    let stem = "立上り部分";
    add(
        stem,
        "配置",
        "土台の下に連続して設ける".into(),
        "土台の下に連続して設ける".into(),
        of("平12建告1347号 第一第3項第二号", "平12建告1347号 第一第4項第一号(第3項第二号)"),
        true,
    );
    let sizes = of("平12建告1347号 第一第3項第三号", "平12建告1347号 第一第4項第一号(第3項第三号)");
    add(stem, "地上部分の高さ", at_least(stem_height), at_least(stem_height), sizes, true);
    add(stem, "厚さ", at_least(stem_thickness), at_least(stem_thickness), sizes, true);
    let mains = of("平12建告1347号 第一第3項第五号イ", "平12建告1347号 第一第4項第一号(第3項第五号イ)");
    let main_required = format!("径 {MAIN_DIAMETER} mm以上の異形鉄筋を1本以上、補強筋と緊結");
    let main_spec = format!("{main}、補強筋と緊結");
    let main_ok = has(main_diameter, MAIN_DIAMETER);
    add(stem, "立上り上端主筋", main_spec.clone(), main_required.clone(), mains, main_ok);
    let ties_ok = has(tie_diameter, TIE_DIAMETER);
    let ties_required = format!("径 {TIE_DIAMETER} mm以上を {SPACING} mm以下の間隔");
    add(
        stem,
        "縦筋",
        tie.clone(),
        ties_required.clone(),
        of("平12建告1347号 第一第3項第五号ロ", "平12建告1347号 第一第4項第一号(第3項第五号ロ)"),
        ties_ok,
    );
    let stem_source = if strip { COVER } else { MAT_STEM_COVER };
    add(stem, "鉄筋のかぶり厚さ", at_least(stem_cover), at_least(stem_cover), stem_source, true);
    let base = "底盤";
    let thickness = if strip { notification("平12建告1347号 第一第4項第一号") } else { sizes };
    add(base, "厚さ", at_least(base_thickness), at_least(base_thickness), thickness, true);
    if let Some(width) = base_width.filter(|_| strip) {
        let storey = if storeys == 1 { "平家建て" } else { "2階建て" };
        add(
            base,
            "幅",
            at_least(width.0),
            format!("{}(木造{storey}、地耐力 {} kN/m²)", at_least(width.0), capacity.0),
            notification("平12建告1347号 第一第4項第二号"),
            true,
        );
    }
    add(base, "立上り下端主筋", main_spec, main_required, mains, main_ok);
    if strip {
        let source = notification("平12建告1347号 第一第4項第三号");
        let wide = "(幅が 240 mm を超えるとき)";
        add(base, "底盤主筋", tie.clone(), format!("{ties_required}{wide}"), source, ties_ok);
        let ends = format!("両端部に各{}、補強筋と緊結", end.as_deref().unwrap_or_default());
        let required = format!("両端部に径 {TIE_DIAMETER} mm以上、補強筋と緊結{wide}");
        add(base, "底盤端部配力筋", ends, required, source, ties_ok);
    } else {
        let source = notification("平12建告1347号 第一第3項第五号ハ");
        add(base, "底盤補強筋", format!("縦横に {tie}"), format!("縦横に{ties_required}"), source, ties_ok);
    }
    let cover = format!("{}(捨コンクリートを除く)", at_least(base_cover));
    add(
        base,
        "鉄筋のかぶり厚さ",
        cover,
        format!("{}(捨コンクリートを除く)", at_least(base_cover)),
        COVER,
        true,
    );
    let around = "その他";
    add(
        around,
        "換気口の周辺",
        format!("設ける場合は {tie_name}以上で補強"),
        format!("設ける場合は径 {TIE_DIAMETER} mm以上の補強筋"),
        of("平12建告1347号 第一第3項第五号ニ", "平12建告1347号 第一第4項第一号(第3項第五号ニ)"),
        ties_ok,
    );
    add(
        around,
        "補強筋の端部",
        "フック付き、または同等以上のユニット鉄筋".into(),
        "フック付き、または同等以上のユニット鉄筋".into(),
        HOOK,
        true,
    );

    let mut assumptions = vec![
        "基礎の寸法と鉄筋は、告示の仕様の下限(鉄筋の間隔は上限)で示しています。この仕様で施工することを前提に適合としたもので、基礎の強さや沈下の構造計算はしていません。".to_string(),
        "鉄筋の D10 と D13 は、公称直径 9.53 mm と 12.7 mm を告示の径 9 mm、12 mm と比べています。".into(),
        "凍結深度は特定行政庁に、地耐力は地盤調査の結果などで、設計者が確かめてください。".into(),
    ];
    // D10 の 180 度フックの外側の幅。折曲げ内法直径 3d 以上で、d は呼び名の 10 mm
    let hook = 3.0 * 10.0 + 2.0 * tie_diameter.0;
    assumptions.push(format!(
        "断面図のフックは、折曲げ内法直径 3d(D10 で 30 mm、公共建築工事標準仕様書 令和7年版 表5.3.1)のものを、断面に対して斜めに倒した形で描いています。立上り部分の厚さが {stem_thickness} mm で、両面に {stem_cover} mm のかぶりを取るときは、縦筋のフックを斜めに配置してください(断面と平行に納めるには {} mm 以上の厚さが要ります)。",
        crate::ceil_text(2.0 * stem_cover + hook, 0)
    ));
    if strip {
        // 縦筋を曲げた先の上に、180 度に折り返した底盤主筋(中に底盤端部配力筋)が載る。フックを斜めに倒しても、
        // 4段の太さより薄くはならない
        let needed = 2.0 * base_cover + 4.0 * tie_diameter.0;
        assumptions.push(format!(
            "布基礎の底盤の上面にも {base_cover} mm のかぶりを取るときは、図のように縦筋を底盤主筋の下で曲げ、底盤主筋を 180 度に折り返すと、フックを斜めに倒しても {} mm 以上の厚さが要り、告示の下限の {base_thickness} mm では納まりません。底盤の厚さは、かぶりが取れるように決めてください。",
            crate::ceil_text(needed, 0)
        ));
    } else {
        // 上面にも同じかぶりを取るときの厚さ。縦と横の補強筋が1段ずつ重なる
        let needed = 2.0 * (base_cover + tie_diameter.0);
        assumptions.push(format!(
            "べた基礎の底盤の上面にも {base_cover} mm のかぶりを取るときは、縦横の補強筋が重なる所で {} mm 以上の厚さが要り、告示の下限の {base_thickness} mm では納まりません。底盤の厚さは、かぶりが取れるように決めてください。",
            crate::ceil_text(needed, 0)
        ));
    }
    let ok = items.iter().all(|x| x.ok);
    let section = FoundationSection {
        stem_height: Mm(stem_height),
        stem_thickness: Mm(stem_thickness),
        embedment: Mm(embedment),
        base_thickness: Mm(base_thickness),
        base_width: base_width.filter(|_| strip),
        stem_cover: Mm(stem_cover),
        base_cover: Mm(base_cover),
        main_diameter,
        tie_diameter,
        spacing: Mm(SPACING),
        main,
        tie,
        end,
    };
    Ok(FoundationCheck { kind, bearing_capacity: capacity, items, section: Some(section), assumptions, ok })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use FoundationKind::{Mat, Strip};

    /// 告示の表を読んで書き起こした値。境の値は上の区分に入る
    #[test]
    fn the_width_of_a_strip_follows_the_table() {
        for (capacity, one, two) in [
            (30.0, 300.0, 450.0),
            (49.9, 300.0, 450.0),
            (50.0, 240.0, 360.0),
            (69.9, 240.0, 360.0),
            (70.0, 180.0, 240.0),
            (200.0, 180.0, 240.0),
        ] {
            for (storeys, width) in [(1, one), (2, two)] {
                let found = check(Strip, KnPerM2(capacity), None, storeys).unwrap();
                assert!(found.ok);
                assert_eq!(found.section.unwrap().base_width, Some(Mm(width)), "{capacity} {storeys}");
            }
        }
        assert_eq!(strip_width(2, KnPerM2(29.9)), None);
        // 木造の欄にない階数では、近い値で代わりにしない
        assert!(check(Strip, KnPerM2(50.0), None, 3).unwrap_err().contains("3階建て"));
        assert!(check(Mat, KnPerM2(50.0), None, 3).unwrap().ok);
    }

    #[test]
    fn the_deeper_of_the_limit_and_the_frost_line_is_drawn() {
        for (kind, frost, depth) in [
            (Mat, None, 120.0),
            (Mat, Some(0.0), 120.0),
            (Mat, Some(450.0), 450.0),
            (Strip, Some(200.0), 240.0),
            (Strip, Some(600.0), 600.0),
        ] {
            let found = check(kind, KnPerM2(50.0), frost.map(Mm), 2).unwrap();
            assert_eq!(found.section.unwrap().embedment, Mm(depth), "{kind:?} {frost:?}");
        }
    }

    #[test]
    fn weak_ground_limits_the_kind() {
        for (kind, capacity, ok, other) in [
            (Mat, 20.0, true, ""),
            (Mat, 19.9, false, "基礎ぐいを用いた"),
            (Strip, 30.0, true, ""),
            (Strip, 29.9, false, "べた基礎か基礎ぐい"),
            (Strip, 19.9, false, "使えません。基礎ぐいを"),
        ] {
            let found = check(kind, KnPerM2(capacity), None, 2).unwrap();
            assert_eq!((found.ok, found.section.is_some()), (ok, ok), "{kind:?} {capacity}");
            assert!(found.assumptions[0].contains(other) || ok, "{:?}", found.assumptions);
        }
    }

    #[test]
    fn bars_are_the_thinnest_allowed() {
        assert_eq!((bar(9.0).0, bar(12.0).0, bar(13.0).0), ("D10", "D13", "D16"));
    }
}

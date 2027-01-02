//! 物置などに使う小屋裏の床から、告示の小屋裏面積を求める。

use crate::floor_area::{meters, part_formula};
use bd_model::units::{Mm, SquareMeter};
use bd_model::{Area, Building, Half, Point, Region, Source, Trapezoid};
use serde::Serialize;

/// 小屋裏面積の式と、零にできる条件。式は告示の図版で確かめた
pub const LOFT_AREA: Source =
    Source { title: "昭56建告1100号 第三第2項", checked_on: "2027-01-02", unverified: "" };

/// 小屋裏面積の式で、内法高さの平均を割る高さ m
const STANDARD_HEIGHT: f64 = 2.1;

/// 1つの階にある小屋裏の床を、まとめたもの
#[derive(Debug, Clone, Serialize)]
pub struct StoreyLofts {
    /// 小屋裏のある階。1 から
    pub storey: usize,
    pub ids: Vec<String>,
    /// 床を分けた長方形・台形・三角形。面の順
    pub parts: Vec<Trapezoid>,
    /// 水平投影面積の合計 A
    pub plan: SquareMeter,
    /// 内法高さの平均 h。同じ階に2つ以上あれば、そのうち最大の値
    pub height: Mm,
    /// 比べる階の床面積。屋外床は含まない
    pub floor: SquareMeter,
    /// 階の床面積の 1/8 を超えるか。超えなければ、小屋裏面積を 0 とする
    pub is_counted: bool,
}

impl StoreyLofts {
    /// 階にある小屋裏の全体の、小屋裏面積 a
    pub fn whole(&self) -> SquareMeter {
        SquareMeter(self.area(self.plan.0))
    }

    /// 水平投影面積 `plan` に対する小屋裏面積 a
    fn area(&self, plan: f64) -> f64 {
        if self.is_counted { self.height.0 / 1000.0 / STANDARD_HEIGHT * plan } else { 0.0 }
    }
}

/// 掛ける床面積に加える、小屋裏の床を分けた形1つ
#[derive(Debug, Clone, Serialize)]
pub struct LoftPart {
    /// 小屋裏のある階。1 から
    pub storey: usize,
    pub part: Trapezoid,
    /// 小屋裏面積の式の h
    pub height: Mm,
    /// この形の分の小屋裏面積
    pub area: SquareMeter,
}

impl LoftPart {
    /// 小屋裏面積の式。単位は m
    pub fn formula(&self) -> String {
        format!("{}×{}/{STANDARD_HEIGHT:.1}", part_formula(&self.part), meters(self.height))
    }
}

/// 階ごとにまとめた小屋裏。小屋裏のない階は入れない。属する階は、外皮の判定で面積のいちばん大きい階
pub(crate) fn lofts(b: &Building) -> Vec<StoreyLofts> {
    let Some(found) = &b.enclosure else { return Vec::new() };
    let mut out: Vec<StoreyLofts> = Vec::new();
    for (storey, s) in found.storeys.iter().enumerate() {
        let here: Vec<_> = (b.lofts.iter().zip(&found.lofts))
            .filter(|(_, space)| storey_of(&space.storeys) == Some(storey))
            .map(|(l, _)| l)
            .collect();
        if here.is_empty() {
            continue;
        }
        // 高さの違う小屋裏が平面で重なれば、どちらも数える
        let pieces = |l: &&bd_model::Loft| Area::of([&l.floor.region()], |[inside]| inside).pieces();
        let parts: Vec<Trapezoid> = here.iter().flat_map(pieces).collect();
        let plan: f64 = parts.iter().map(|r| r.area().0).sum();
        let floor = s.floor.0 - s.outdoor.0;
        out.push(StoreyLofts {
            storey: storey + 1,
            ids: here.iter().map(|l| l.floor.id.clone()).collect(),
            parts,
            plan: SquareMeter(plan),
            height: Mm(here.iter().map(|l| l.average_ceiling_height.0).fold(0.0, f64::max)),
            floor: SquareMeter(floor),
            // 計算機の端数では、超えたことにしない
            is_counted: plan * 8.0 > floor * (1.0 + crate::TOLERANCE),
        });
    }
    out
}

/// 面積のいちばん大きい階
pub(crate) fn storey_of(areas: &[SquareMeter]) -> Option<usize> {
    let (storey, most) = areas.iter().enumerate().max_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
    (most.0 > 0.0).then_some(storey)
}

/// 階 `storey`(0 から)の掛ける床面積に加える小屋裏。その階と上の階の分。`half` があれば、その側に入る部分だけ
pub(crate) fn added(lofts: &[StoreyLofts], storey: usize, half: Option<(&Half, f64)>) -> Vec<LoftPart> {
    let here = lofts.iter().filter(|l| l.storey > storey && l.is_counted);
    let cut = |r: &Trapezoid| {
        let Some((half, far)) = half else { return vec![*r] };
        let square = [(-far, -far), (far, -far), (far, far), (-far, far)].map(|(x, y)| Point::new(x, y));
        let (cover, corners) = (half.clip(&square), r.corners());
        let [within, part] = [cover.as_slice(), corners.as_slice()].map(|p| Region::from_iter([p]));
        Area::of([&part, &within], |[a, b]| a && b).pieces()
    };
    here.flat_map(|l| {
        l.parts.iter().flat_map(cut).map(|part| LoftPart {
            storey: l.storey,
            part,
            height: l.height,
            area: SquareMeter(l.area(part.area().0)),
        })
    })
    .collect()
}

/// 小屋裏面積の合計
pub(crate) fn total(parts: &[LoftPart]) -> f64 {
    parts.iter().fold(0.0, |sum, p| sum + p.area.0)
}

/// 階とみなされうる小屋裏の、階ごとの理由
pub(crate) fn storey_like(b: &Building) -> Vec<(String, String)> {
    /// 階とみなさない、最高の内法高さの上限 mm
    const HIGHEST: f64 = 1400.0;
    let mut out = Vec::new();
    for l in lofts(b) {
        let id = l.ids.first().cloned().unwrap_or_default();
        if l.height.0 > HIGHEST {
            out.push((id, format!("{}階の小屋裏は、内法高さの平均が {} mm です", l.storey, l.height.0)));
        } else if l.plan.0 * 2.0 >= l.floor.0 {
            let text = format!(
                "{}階の小屋裏は、水平投影面積 {:.2} m² が、階の床面積 {:.2} m² の 1/2 以上です",
                l.storey, l.plan.0, l.floor.0
            );
            out.push((id, text));
        }
    }
    let note = "。小屋裏の物置は、最高の内法高さが 1.4 m を超えるか、水平投影面積が階の床面積の 1/2 以上なら、階とみなされるのが一般的な取扱いです。階になるなら、この計算は使えません。特定行政庁の取扱いを確かめてください";
    out.into_iter().map(|(id, text)| (id, text + note)).collect()
}

/// 小屋裏の扱いの前提
pub(crate) fn assumptions(b: &Building) -> Vec<String> {
    let actual = b.loads.aggregation == bd_model::seismic::Aggregation::Actual;
    let mut v = Vec::new();
    for l in lofts(b) {
        let n = l.storey;
        let to = if n == 1 { "1階".to_string() } else { format!("{n}階と、それより下の階") };
        let area = if l.is_counted {
            format!(
                "1/8 を超えるので、小屋裏面積 {:.2} m²(内法高さの平均 {} m ÷ {STANDARD_HEIGHT} × 水平投影面積)を、{to}の掛ける床面積に加えています。四分割法の側端部分には、そこに入る範囲の分だけを加えています(独自の解釈です)。",
                l.whole().0,
                meters(l.height)
            )
        } else {
            "1/8 以下なので、告示のただし書により、小屋裏面積を 0 としています。".into()
        };
        let weight = if actual {
            format!("面に選んだ固定荷重と積載は、{n}階の上の層の重さに、面積の全体で加えています。")
        } else {
            "重さの集計には、小屋裏の床と積載を加えていません。".into()
        };
        v.push(format!(
            "役割が小屋裏の面 {} は、{n}階の小屋裏とみなしています。水平投影面積の合計 {:.2} m² は、{n}階の床面積 {:.2} m² の {area}{weight}",
            l.ids.join("、"),
            l.plan.0,
            l.floor.0
        ));
    }
    if !v.is_empty() {
        v.push("小屋裏が階とみなされないこと(最高の内法高さが 1.4 m 以下、水平投影面積が階の床面積の 1/2 未満など)は、特定行政庁の取扱いで確かめてください。小屋裏の床を支える部材と、はしごなどの設け方は確かめていません。".into());
    }
    v
}

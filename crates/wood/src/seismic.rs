//! 地震力に対する必要壁量。部位の面積あたりの重さを階ごとに集計して求める。
//!
//! 集計の仕方は2つで、式は同じ。違うのは、外周の壁の面積、固有周期に使う高さ、切り上げの3点。
//! 建物の外形から求めるときは途中の値を丸めず、長方形と仮定するときは表計算ツールと同じ段で切り上げる。

use crate::{AI, KN_PER_WALL_CM, LW, PERIOD, Step, TOLERANCE, WEIGHT, ceil_text, step};
use bd_model::seismic::{Aggregation, INNER_WALL_HEIGHT, Loads};
use bd_model::units::{KnPerM2, SquareMeter, WallCm};
use bd_model::{Area, Building, Floor, Source};
use serde::Serialize;

const TOOL: Source = Source {
    title: "日本住宅・木材技術センター 表計算ツール(在来軸組工法用)ver1.2",
    checked_on: "2026-12-25",
    unverified: "",
};

/// 長方形と仮定するときの2辺 m
const PLAN: [f64; 2] = [6.0, 16.5];
/// 長方形と仮定するときの、土台と基礎の高さと、屋根部分の高さの半分 m。屋根の勾配によらない
const BASE_HEIGHT: f64 = 0.5;
const HALF_ROOF_HEIGHT: f64 = 0.9;
/// 長方形と仮定するときに、壁の重さを切り上げる単位 kN/m²
const WALL_UNIT: f64 = 0.01;

/// 吹抜けのある階の重さについて、根拠の資料で確かめられていない点
const VOID: &str = "吹抜けのある階の重さの集計は、この資料に記載が見つからず、独自の解釈";

/// 1つの階の寸法。m と m²
#[derive(Debug, Clone, Copy)]
struct Storey {
    /// 床面積
    area: f64,
    /// 床のない所(吹抜け)を含む、屋内の面積
    indoor: f64,
    perimeter: f64,
    height: f64,
}

/// 層と、仕様と積載の組が同じ面の集まり
#[derive(Debug, Clone, Serialize)]
pub struct FloorLoad {
    /// 層の名前
    pub layer: String,
    /// 小屋の層か。そうでなければ2階の床の層
    pub is_roof: bool,
    /// 床の仕様の id
    pub spec: String,
    /// 積載の id
    pub live_load: String,
    /// G4 床の自重
    pub weight: KnPerM2,
    /// P1 積載(地震用)
    pub seismic: KnPerM2,
    pub floors: Vec<FloorPart>,
}

/// 仕様と積載を選んだ面1枚
#[derive(Debug, Clone, Serialize)]
pub struct FloorPart {
    pub id: String,
    pub area: SquareMeter,
}

impl FloorLoad {
    pub fn area(&self) -> SquareMeter {
        SquareMeter(self.floors.iter().map(|f| f.area.0).sum())
    }
}

/// 仕様と積載を選んだ2階の床の層と小屋の層の面を、組ごとにまとめる。順は、組が初めて現れた順。
/// 重さは、真上に面があるかどうかによらず、書かれた面の全体にかかる
pub(crate) fn floor_loads(b: &Building) -> Vec<FloorLoad> {
    let mut out: Vec<FloorLoad> = Vec::new();
    for (is_roof, layer) in [(false, b.storeys[1].lower_layer), (true, b.storeys[1].upper_layer)] {
        for f in b.layer_floors(layer) {
            // 2階の床で選んでいなければ、先に止めてある
            let spec = f.spec.as_ref().and_then(|c| b.floor_spec(&c.id));
            let live = f.live_load.as_ref().and_then(|c| b.live_load(&c.id));
            let (Some(spec), Some(live)) = (spec, live) else { continue };
            let part =
                FloorPart { id: f.id.clone(), area: Area::of([&f.region()], |[inside]| inside).area() };
            let same =
                |l: &&mut FloorLoad| l.is_roof == is_roof && l.spec == spec.id && l.live_load == live.id;
            match out.iter_mut().find(same) {
                Some(l) => l.floors.push(part),
                None => out.push(FloorLoad {
                    layer: b.layers[layer].name.clone(),
                    is_roof,
                    spec: spec.id.clone(),
                    live_load: live.id.clone(),
                    weight: spec.weight,
                    seismic: live.seismic,
                    floors: vec![part],
                }),
            }
        }
    }
    out
}

/// 位を指定して切り上げる。計算機の丸めで生じた端数では繰り上げない。
fn round_up(v: f64, unit: f64) -> f64 {
    let n = v / unit;
    (n - n.abs().max(1.0) * TOLERANCE).ceil() * unit
}

/// 層せん断力分布係数 Ai
pub(crate) fn ai(alpha: f64, t: f64) -> f64 {
    1.0 + (1.0 / alpha.sqrt() - alpha) * 2.0 * t / (1.0 + 3.0 * t)
}

/// 1階、2階の必要壁量と、そこまでの段。`height` は建築物の高さ m で、長方形と仮定するときは階の部分だけの高さ
fn calculate(
    l: &Loads,
    floors: &[FloorLoad],
    co: f64,
    storeys: [Storey; 2],
    height: f64,
) -> (Vec<Step>, [f64; 2]) {
    let rectangle = l.aggregation == Aggregation::Rectangle;
    let source = if rectangle { TOOL } else { WEIGHT };
    let mut steps = Vec::new();
    for (i, s) in storeys.iter().enumerate() {
        let n = i + 1;
        steps.push(step(
            format!("area-{n}"),
            format!("{n}階の床面積 Af{n}"),
            "床の外形で囲む面積",
            format!("{n}階の床の外形による"),
            s.area,
            format!("{:.2} [m²]", s.area),
            LW,
        ));
    }
    // 吹抜けがなければ、2階の屋根が載る面積は2階の床面積なので、分けて書かない
    let void = (storeys[1].indoor - storeys[1].area).abs() > TOLERANCE * storeys[1].indoor;
    let upper = storeys[1].indoor;
    let interpreted = |yes: bool| if yes { Source { unverified: VOID, ..source } } else { source };
    let (upper_name, upper_label) = if void { ("Ar2", "吹抜けを含む範囲") } else { ("Af2", "床") };
    if void {
        steps.push(step(
            "indoor-2",
            "2階の屋根が載る面積 Ar2",
            "2階の床面積 Af2 + 吹抜けの面積",
            format!("{:.3} + {:.3}", storeys[1].area, upper - storeys[1].area),
            upper,
            format!("{upper:.2} [m²]"),
            interpreted(true),
        ));
    }

    let roof = (l.roof.0 + l.solar.0) * l.roof_area_ratio + l.ceiling_insulation.0;
    steps.push(step(
        "roof",
        "屋根の床面積あたりの重さ gr",
        "(屋根 G1 + 太陽光 D2)·屋根面の面積の比 + 天井断熱材 D1",
        format!("({} + {})×{} + {}", l.roof.0, l.solar.0, l.roof_area_ratio, l.ceiling_insulation.0),
        roof,
        format!("{} [kN/m²]", ceil_text(roof, 3)),
        source,
    ));

    let [x, y] = PLAN;
    let up = |v: f64| if rectangle { round_up(v, WALL_UNIT) } else { v };
    let walls = [0, 1].map(|i| {
        let (n, s) = (i + 1, storeys[i]);
        let (perimeter, area) = if rectangle { (2.0 * (x + y), x * y) } else { (s.perimeter, s.area) };
        let void = void && i == 1;
        // 長方形の仮定は屋内の範囲に当てはめ、外壁の重さを、吹抜けを除く床面積あたりに直す
        let spread = if void && rectangle { s.indoor / s.area } else { 1.0 };
        let ratio = perimeter * s.height / area;
        let formula = if rectangle {
            format!("外周の長さ·階高/床面積、平面を {x} m × {y} m の長方形と仮定")
        } else {
            format!(
                "外周の長さ·階高/床面積、外周は {n}階の{}の外形による",
                if i == 1 { upper_label } else { "床" }
            )
        };
        steps.push(step(
            format!("wall-area-{n}"),
            format!("{n}階の床面積あたりの外周の壁の面積 r{n}"),
            &formula,
            format!("{perimeter:.3}×{:.3}/{area:.3}", s.height),
            ratio,
            format!("{ratio:.4} [m²/m²]"),
            interpreted(void && !rectangle),
        ));
        let solid = 1.0 - l.opening_ratio;
        let outer = up(l.outer_wall.0 * ratio * solid) * spread;
        let insulation = up(l.wall_insulation.0 * ratio * solid) * spread;
        let window = up(l.window.0 * ratio * l.opening_ratio) * spread;
        let inner = l.inner_wall.0 * s.height / INNER_WALL_HEIGHT;
        let sum = outer + insulation + window + inner;
        let note = match (rectangle, void) {
            (true, true) => "。内壁のほかは、それぞれ 0.01 kN/m² 単位に切り上げてから Ar2/Af2 を掛ける",
            (true, false) => "。内壁のほかは、それぞれ 0.01 kN/m² 単位に切り上げ",
            _ => "",
        };
        steps.push(step(
            format!("wall-{n}"),
            format!("{n}階の壁の床面積あたりの重さ g{n}"),
            &format!(
                "外壁 G2·r{n}·(1−w) + 断熱材 D3·r{n}·(1−w) + 窓 D4·r{n}·w + 内壁 G3·階高/{INNER_WALL_HEIGHT}、w = 開口の比 {}{note}",
                l.opening_ratio
            ),
            format!("{outer:.4} + {insulation:.4} + {window:.4} + {inner:.4}"),
            sum,
            format!("{} [kN/m²]", ceil_text(sum, 3)),
            interpreted(void),
        ));
        sum
    });

    let [a1, a2] = storeys.map(|s| s.area);
    let mut loaded = |is_roof: bool, id: &str, title: &str| {
        let floors: Vec<_> = floors.iter().filter(|f| f.is_roof == is_roof).collect();
        if floors.is_empty() {
            return None;
        }
        let sum = floors.iter().map(|f| (f.weight.0 + f.seismic.0) * f.area().0).sum::<f64>();
        let parts = floors.iter().map(|f| format!("({}+{})×{:.3}", f.weight.0, f.seismic.0, f.area().0));
        steps.push(step(
            id,
            title,
            "Σ(床 G4 + 積載 P1)·面積、仕様と積載の組ごと",
            parts.collect::<Vec<_>>().join(" + "),
            sum,
            format!("{} [kN]", ceil_text(sum, 2)),
            source,
        ));
        Some(sum)
    };
    let floor = loaded(false, "floor-2", "2階の床の層の、床と積載の重さ Wf2").unwrap_or(0.0);
    let on_roof = loaded(true, "floor-roof", "小屋の層の、床と積載の重さ Wfr");
    // 小屋の層に床の重さがなければ、式に書かない
    let (roof_term, roof_value) = match on_roof {
        Some(v) => (" + Wfr", format!(" + {v:.3}")),
        None => ("", String::new()),
    };
    let on_roof = on_roof.unwrap_or(0.0);
    let w2 = if void { roof * upper + 0.5 * walls[1] * a2 } else { (roof + 0.5 * walls[1]) * a2 } + on_roof;
    steps.push(step(
        "weight-2",
        "2階が地震時に負担する重さ Σw2",
        &format!("{}{roof_term}", if void { "gr·Ar2 + 0.5·g2·Af2" } else { "(gr + 0.5·g2)·Af2" }),
        if void {
            format!("{roof:.3}×{upper:.3} + 0.5×{:.3}×{a2:.3}{roof_value}", walls[1])
        } else {
            format!("({roof:.3} + 0.5×{:.3})×{a2:.3}{roof_value}", walls[1])
        },
        w2,
        format!("{} [kN]", ceil_text(w2, 2)),
        interpreted(void),
    ));
    let w1 = roof * a1.max(upper) + walls[1] * a2 + floor + on_roof + 0.5 * walls[0] * a1;
    steps.push(step(
        "weight-1",
        "1階が地震時に負担する重さ Σw1",
        &format!("gr·(Af1 と {upper_name} の大きい方) + g2·Af2 + Wf2{roof_term} + 0.5·g1·Af1"),
        format!(
            "{roof:.3}×{:.3} + {:.3}×{a2:.3} + {floor:.3}{roof_value} + 0.5×{:.3}×{a1:.3}",
            a1.max(upper),
            walls[1],
            walls[0]
        ),
        w1,
        format!("{} [kN]", ceil_text(w1, 2)),
        interpreted(void),
    ));

    let (t, formula, substitution) = if rectangle {
        (
            0.03 * (BASE_HEIGHT + height + HALF_ROOF_HEIGHT),
            "0.03·h、h = 土台と基礎 0.5 m + 最上階の上の層から最下階の下の層まで + 屋根部分の半分 0.9 m と仮定",
            format!("0.03×({BASE_HEIGHT}+{height:.3}+{HALF_ROOF_HEIGHT})"),
        )
    } else {
        (0.03 * height, "h·(0.02+0.01α) = 0.03·h", format!("0.03×{height}"))
    };
    steps.push(step(
        "period",
        "固有周期 T",
        formula,
        substitution,
        t,
        format!("{t:.3} [秒]"),
        if rectangle { TOOL } else { PERIOD },
    ));

    let required = [0, 1].map(|i| {
        let (n, w, a) = (i + 1, [w1, w2][i], storeys[i].area);
        let alpha = if w1 > 0.0 { w / w1 } else { 1.0 };
        let ai = ai(alpha, t);
        steps.push(step(
            format!("ai-{n}"),
            format!("{n}階の層せん断力分布係数 A{n}"),
            "Ai = 1 + (1/√αi − αi)·2T/(1+3T)、αi = Σwi/Σw1",
            format!("1 + (1/√{alpha:.4} − {alpha:.4})×2×{t:.3}/(1+3×{t:.3})"),
            ai,
            ceil_text(ai, 3),
            AI,
        ));
        let exact = ai * co * w / (KN_PER_WALL_CM * a);
        let substitution = format!("{ai:.4}×{co}×{w:.3}/(0.0196×{a:.3})");
        let (lw, formula, substitution, result) = if rectangle {
            let lw = round_up(exact, 1.0);
            let formula = "Lw = Ai·Co·Σwi/(0.0196·Afi) を整数に切り上げ";
            (lw, formula, format!("{substitution} = {exact:.3}"), lw.to_string())
        } else {
            (exact, "Lw = Ai·Co·Σwi/(0.0196·Afi)", substitution, ceil_text(exact, 2))
        };
        steps.push(step(
            format!("lw-{n}"),
            format!("{n}階の床面積あたりの必要壁量 Lw{n}"),
            formula,
            substitution,
            lw,
            format!("{result} [cm/m²]"),
            if rectangle { TOOL } else { LW },
        ));
        let quantity = lw * a;
        steps.push(step(
            format!("seismic-{n}"),
            format!("{n}階 地震力に対する必要壁量"),
            "Lw·Afi",
            if rectangle { format!("{lw}×{a:.3}") } else { format!("{lw:.3}×{a:.3}") },
            quantity,
            format!("{} [cm]", ceil_text(quantity, 1)),
            LW,
        ));
        quantity
    });
    (steps, required)
}

/// 重さを集計する階の寸法
fn size(b: &Building, storey: usize) -> Storey {
    let (faces, indoor) = (b.storey_region(storey), b.indoor(storey));
    let SquareMeter(area) = Area::of([&faces, &indoor], |[face, above]| face && above).area();
    // 1階は、床のない所の上に面があれば、2階の張り出しのほかは止めるので、床の範囲がそのまま屋内になる
    let indoor = Area::of([if storey == 0 { &faces } else { &indoor }], |[inside]| inside);
    Storey {
        area,
        indoor: indoor.area().0,
        perimeter: indoor.perimeter().0 / 1000.0,
        height: b.storey_height(storey).0 / 1000.0,
    }
}

/// 地震力に対する必要壁量。結果は1階、2階の順。
pub(crate) fn required(b: &Building, floors: &[FloorLoad]) -> (Vec<Step>, [WallCm; 2]) {
    let storeys = [0, 1].map(|i| size(b, i));
    let height = match b.loads.aggregation {
        Aggregation::Outline => b.height.0,
        Aggregation::Rectangle => b.stack_height().0 / 1000.0,
    };
    let (steps, required) = calculate(&b.loads, floors, b.standard_shear_coefficient, storeys, height);
    (steps, required.map(WallCm))
}

/// 重さと集計の前提
pub(crate) fn assumptions(b: &Building) -> Vec<String> {
    let mut v = vec![
        "荷重、屋根面の面積の比、開口の比は入力値です。仕様や形に合う値かどうかは設計者が確かめてください。"
            .to_string(),
    ];
    v.push(match b.loads.aggregation {
        Aggregation::Outline => {
            "外壁の重さは、屋内の範囲(吹抜けを含む)の外形の周長と階高から求めた面積によります。妻壁の三角形の部分、バルコニーの手すりやパラペットの重さは加えていません。".into()
        }
        Aggregation::Rectangle => {
            let [x, y] = PLAN;
            format!("地震力に対する必要壁量は、平面を {x} m × {y} m の長方形と仮定する、表計算ツールの方法で重さを集計しています。この建物の外壁の長さと、建築物の高さの入力値は使っていません。固有周期に使う高さは、屋根の勾配によらず、屋根部分の高さの半分を {HALF_ROOF_HEIGHT} m と仮定しています。")
        }
    });
    let top = b.storeys[1].upper_layer;
    let name = &b.layers[top].name;
    let (loaded, plain): (Vec<&Floor>, Vec<&Floor>) = b.layer_floors(top).partition(|f| f.spec.is_some());
    let ids = |floors: &[&Floor]| floors.iter().map(|f| f.id.as_str()).collect::<Vec<_>>().join("、");
    if !plain.is_empty() {
        v.push(format!("層 {name} の面 {} には、仕様と積載が選ばれていないので、屋根と天井断熱材の重さだけを見込んでいます。屋上や小屋裏の床があるのに選んでいなければ、必要壁量が小さく出ます。", ids(&plain)));
    }
    if !loaded.is_empty() {
        v.push(format!("層 {name} の面 {} には、屋根と天井断熱材の重さに加えて、選んだ床と積載の重さを見込んでいます。小屋裏の床でも屋上でも同じです。屋上なら、屋根の重さが重なっています。", ids(&loaded)));
    }
    let (floors, indoor) = (b.storey_region(1), b.indoor(1));
    let uncovered = b.storey_floors(1).filter(|f| !indoor.contains(&f.region()));
    let (loaded, plain): (Vec<&Floor>, Vec<&Floor>) = uncovered.partition(|f| f.spec.is_some());
    let open_area = |of: &[&Floor]| {
        let region = of.iter().map(|f| f.outline.as_slice()).collect();
        Area::of([&region, &indoor], |[face, above]| face && !above).area().0
    };
    if !plain.is_empty() {
        v.push(format!("2階の床の層の面 {} のうち、真上に小屋梁面のない {:.2} m² は、下屋の小屋梁面とみなしています。2階の床面積に入れず、仕様と積載が選ばれていないので、床と積載の重さも加えていません。屋上やバルコニーなら、選ばないと必要壁量が小さく出ます。", ids(&plain), open_area(&plain)));
    }
    if !loaded.is_empty() {
        v.push(format!("2階の床の層の面 {} のうち、真上に小屋梁面のない {:.2} m² は、屋上かバルコニーとみなして、選んだ床と積載の重さを加えています。2階の床面積には入れていません。床面積に算入する部分(建築基準法施行令第2条)があれば、必要壁量が小さく出ます。真下に1階の床がある所では、屋根の重さも重ねて見込んでいます。真下に1階の床のない所では、屋根の重さは見込まず、張り出しを支える部材は確かめていません。", ids(&loaded), open_area(&loaded)));
    }
    let void = Area::of([&indoor, &floors], |[above, face]| above && !face);
    if !void.is_empty() {
        let SquareMeter(area) = void.area();
        v.push(format!("2階の小屋梁面の下に、2階の床のない所(吹抜け)が {area:.2} m² あります。2階の床面積に入れず、屋根と外壁の重さは加えています。吹抜けのまわりの床が力を伝えられるかと、2階分の高さの柱と壁は確かめていません。"));
    }
    let courtyard = |i| !Area::of([&b.indoor(i)], |[inside]| inside).holes().is_empty();
    if b.loads.aggregation == Aggregation::Rectangle && [0, 1].into_iter().any(courtyard) {
        v.push("中庭など、屋内の範囲に囲まれた屋外があります。長方形と仮定する集計なので、それに面する外壁の重さは、別には加えていません。".into());
    }
    if b.has_representative_heights() {
        v.push("壁の重さは、場所ごとの横架材の高さでなく、設計者が決めた層の代表の高さ(beam_level)の間を階高として求めています。代表の高さが壁の重さを小さく見積もらないかは、設計者が確かめてください。".into());
    }
    if b.storeys.iter().any(|s| b.is_stepped(s.lower_layer)) {
        v.push("床に段差があります。壁量は建物全体で階ごとに集計しています。段差で分けた部分ごとの壁量、段差の境界での力の伝わり方、境界の柱は確かめていません。".into());
    }
    v
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// 実物の表計算ツール(ver1.2)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn rectangle_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let loads = Loads {
                aggregation: Aggregation::Rectangle,
                // ツールの屋根と太陽光の重さは、割増を済ませた床面積あたりの値
                roof_area_ratio: 1.0,
                opening_ratio: 0.09,
                roof: kn(5),
                solar: kn(6),
                ceiling_insulation: kn(7),
                outer_wall: kn(8),
                wall_insulation: kn(9),
                window: KnPerM2(0.4),
                inner_wall: KnPerM2(0.2),
                aggregation_place: Default::default(),
            };
            // 周長は使わない
            let storey = |area, height| Storey { area, indoor: area, perimeter: f64::NAN, height };
            let floor = FloorPart { id: String::new(), area: SquareMeter(c[4]) };
            let floors = [FloorLoad {
                layer: String::new(),
                is_roof: false,
                spec: String::new(),
                live_load: String::new(),
                weight: KnPerM2(0.61),
                seismic: KnPerM2(0.6),
                floors: vec![floor],
            }];
            let (steps, _) =
                calculate(&loads, &floors, c[2], [storey(c[3], c[0]), storey(c[4], c[1])], c[0] + c[1]);
            let value = |id: &str| steps.iter().find(|s| s.id == id).unwrap().value;
            // ツールの重さは1階の床面積あたり
            for (id, expected) in [("weight-1", c[10]), ("weight-2", c[11])] {
                assert!((value(id) / c[3] - expected).abs() < 1e-9, "{line}: {id} {}", value(id));
            }
            assert_eq!([value("lw-1"), value("lw-2")], [c[12], c[13]], "{line}");
            count += 1;
        }
        assert_eq!(count, 60);
    }

    #[test]
    fn rounding_noise_does_not_carry() {
        assert!((round_up(0.7 + 1e-13, 0.01) - 0.7).abs() < 1e-12);
        assert!((round_up(0.7001, 0.01) - 0.71).abs() < 1e-12);
        assert_eq!(round_up(0.0, 0.01), 0.0);
    }
}

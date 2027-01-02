//! 地震力に対する必要壁量。面積あたりの重さを階ごとに集計して求める。
//!
//! 集計の仕方は2つ。実荷重を拾うときは、面ごとに選んだ固定荷重と積載に面の面積を掛け、途中の値を丸めない。
//! 長方形と仮定するときは、床面積だけを使い、表計算ツールと同じ段で切り上げる。

use crate::floor_area::{FloorArea, part_formula};
use crate::lofts::{self, LOFT_AREA, LoftPart, StoreyLofts, storey_of};
use crate::{AI, KN_PER_WALL_CM, LW, PERIOD, Step, TOLERANCE, WEIGHT, ceil_text, step};
use bd_model::envelope::{Enclosure, FaceRole, FloorSpace, FloorUse};
use bd_model::roof::Found;
use bd_model::seismic::{
    ActualLoads, Aggregation, INNER_WALL_HEIGHT, LiveLoad, RectangleWeights, RoofArea, Weights,
};
use bd_model::units::{KnPerM2, SquareMeter, WallCm};
use bd_model::{Area, Building, Source, SurfaceLoads, area};
use serde::Serialize;

pub(crate) const TOOL: Source = Source {
    title: "日本住宅・木材技術センター 表計算ツール(多機能版)ver1.2.1",
    checked_on: "2027-01-01",
    unverified: "",
};

/// 長方形と仮定するときの2辺 m
const PLAN: [f64; 2] = [6.0, 16.5];
/// 長方形と仮定するときの、土台と基礎の高さ m
const BASE_HEIGHT: f64 = 0.5;
/// 長方形と仮定するときに、壁の重さを切り上げる単位 kN/m²
const WALL_UNIT: f64 = 0.01;

/// 床面積。告示の後の改正([`bd_model::LATER_AMENDMENT`] と同じ文)と、天井の低い部分の扱いを確かめていない
const FLOOR_AREA: Source = Source {
    unverified: "令和6年告示第447号までの条文で確認。令和7年告示第976号による改正の内容は未確認。また、傾いた外壁の下など、天井の低い部分を床面積に入れる扱いは、法令や取扱基準で確かめていない",
    ..LW
};

/// 面の面積による集計について、根拠の資料で確かめられていない点
const FACES: &str = "面ごとに選んだ固定荷重と積載に面の面積(傾いた面では勾配なり)を掛けて合計することと、その面積を階に分ける方法は、この資料に記載が見つからず、独自の解釈";

/// 掛ける床面積に、吹抜けを含めるとき。見上げの面積の方が大きければ、安全側の値として使えるとしている
const AREA_WITH_VOID: Source = Source {
    title: "国の質疑応答集(令和8年11月2日時点)81頁 No.35",
    checked_on: "2027-01-01",
    unverified: "",
};

/// 掛ける床面積に、小屋裏面積を加えるとき
const AREA_WITH_LOFT: Source =
    Source {
        title: "昭56建告1100号 第三第一号、第2項", checked_on: "2027-01-02", unverified: ""
    };

/// 掛ける床面積に、吹抜けと小屋裏面積の両方を加えるとき
const AREA_WITH_BOTH: Source = Source {
    title: "昭56建告1100号 第三第一号、第2項、国の質疑応答集(令和8年11月2日時点)81頁 No.35",
    checked_on: "2027-01-02",
    unverified: "",
};

/// 1つの階の寸法。m と m²
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Storey {
    /// 床面積。吹抜けは含まない
    pub area: f64,
    /// 階の床の高さでの、吹抜けの面積
    pub void: f64,
    /// この階と上の階の小屋裏面積の合計
    pub loft: f64,
    pub height: f64,
}

/// 役割と荷重が同じ面の集まり
#[derive(Debug, Clone, Serialize)]
pub struct SurfaceLoad {
    pub role: &'static str,
    /// 固定荷重の id
    pub dead: Vec<String>,
    /// 積載の id
    pub live: Option<String>,
    /// 固定荷重と地震用の積載を合わせた、面積あたりの重さ
    pub weight: KnPerM2,
    /// 固定荷重と架構用の積載を合わせた、面積あたりの重さ。選んだ積載に架構用の値がなければ None
    pub frame_weight: Option<KnPerM2>,
    pub ids: Vec<String>,
    /// 1階からの階ごとの、階の上の層に全部入る面積。屋根、小屋裏の壁、上の階の床、小屋梁面、屋外床など
    pub tops: Vec<SquareMeter>,
    /// 1階からの階ごとの、階の上下の層に半分ずつ入る面積。部屋を囲む外壁と、部屋の内壁と間仕切壁
    pub rooms: Vec<SquareMeter>,
}

/// 地震力に入る面を、役割と荷重の組ごとにまとめる。役割の順、組が初めて現れた順。長方形と仮定するときは使わないので、空
pub(crate) fn surface_loads(b: &Building) -> Vec<SurfaceLoad> {
    b.enclosure.as_ref().map(|found| surface_loads_in(b, found)).unwrap_or_default()
}

fn surface_loads_in(b: &Building, found: &Enclosure) -> Vec<SurfaceLoad> {
    let mut out: Vec<SurfaceLoad> = Vec::new();
    let Weights::Actual(loads) = &b.loads.weights else { return out };
    let count = b.storeys.len();
    let mut add = |role, id: &str, of: &SurfaceLoads, tops: Vec<f64>, rooms: Vec<f64>| {
        let dead: Vec<String> = of.dead.iter().map(|c| c.id.clone()).collect();
        let live = of.live.as_ref().map(|c| c.id.clone());
        let same = |l: &SurfaceLoad| l.role == role && l.dead == dead && l.live == live;
        let i = out.iter().position(same).unwrap_or_else(|| {
            let frame_weight = weight(loads, of, |l| l.frame);
            let weight = weight(loads, of, |l| Some(l.seismic)).unwrap_or_default();
            let none = vec![SquareMeter(0.0); count];
            out.push(SurfaceLoad {
                role,
                dead,
                live,
                weight,
                frame_weight,
                ids: Vec::new(),
                tops: none.clone(),
                rooms: none,
            });
            out.len() - 1
        });
        let l = &mut out[i];
        l.ids.push(id.to_string());
        for i in 0..count {
            l.tops[i].0 += tops[i];
            l.rooms[i].0 += rooms[i];
        }
    };
    for role in [FaceRole::Roof, FaceRole::Wall, FaceRole::Inner, FaceRole::Partition] {
        for (f, space) in b.surfaces.iter().zip(&found.faces).filter(|(f, _)| f.role == role) {
            let of = |areas: &[SquareMeter]| {
                (0..count).map(|i| areas.get(i).map_or(0.0, |a| a.0)).collect::<Vec<f64>>()
            };
            add(role.label(), &f.id, &f.loads, of(&space.tops), of(&space.rooms));
        }
    }
    // 1階の床の重さは、地盤が受けるので入れない
    for f in &b.floors {
        let here = b.storeys.iter().position(|s| b.layer_of(f.height) == Some(s.upper_layer));
        if let Some(here) = here {
            let area = area(&f.outline).0;
            // 小屋裏の下の部分は、部屋の床と1枚で書いてあっても小屋梁面なので、積載を除く
            let attic =
                found.floors.iter().find(|s| s.id == f.id).map_or(0.0, |s| s.area(FloorUse::UnderAttic).0);
            let attic = if f.loads.live.is_some() { attic } else { 0.0 };
            let tops =
                |area: f64| (0..count).map(|i| if i == here { area } else { 0.0 }).collect::<Vec<f64>>();
            add(f.role.label(), &f.id, &f.loads, tops(area - attic), vec![0.0; count]);
            if attic > 0.0 {
                add(
                    f.role.label(),
                    &f.id,
                    &SurfaceLoads { live: None, ..f.loads.clone() },
                    tops(attic),
                    vec![0.0; count],
                );
            }
        }
    }
    for (l, space) in b.lofts.iter().zip(&found.lofts) {
        if let Some(here) = storey_of(&space.storeys) {
            let mut tops = vec![0.0; count];
            tops[here] = area(&l.floor.outline).0;
            add(l.floor.role.label(), &l.floor.id, &l.floor.loads, tops, vec![0.0; count]);
        }
    }
    out
}

/// 面積あたりの重さ。名前は入力の検査で確かめてある。選んだ積載に、使う値がなければ None
fn weight(
    loads: &ActualLoads,
    of: &SurfaceLoads,
    value: fn(&LiveLoad) -> Option<KnPerM2>,
) -> Option<KnPerM2> {
    let dead = of.dead.iter().filter_map(|c| loads.dead.iter().find(|d| d.id == c.id)).map(|d| d.weight);
    let live = of.live.iter().filter_map(|c| loads.live.iter().find(|l| l.id == c.id)).map(value);
    dead.map(Some).chain(live).sum()
}

/// 位を指定して切り上げる。計算機の丸めで生じた端数では繰り上げない。
pub(crate) fn round_up(v: f64, unit: f64) -> f64 {
    let n = v / unit;
    (n - n.abs().max(1.0) * TOLERANCE).ceil() * unit
}

/// 層せん断力分布係数 Ai
pub(crate) fn ai(alpha: f64, t: f64) -> f64 {
    1.0 + (1.0 / alpha.sqrt() - alpha) * 2.0 * t / (1.0 + 3.0 * t)
}

/// 階が地震時に負担する重さの段の題名
const LOADED: &str = "地震時に負担する重さ Σwi";

/// 長方形と仮定するときの、床面積あたりの重さ kN/m²
#[derive(Debug, Clone, Copy)]
pub(crate) struct FloorWeights {
    /// 屋根 gr
    pub roof: f64,
    /// 1階、2階の壁 gi
    pub walls: [f64; 2],
    /// 壁 gi のうち内壁の分 gni
    pub inner_walls: [f64; 2],
}

/// 床面積に対する屋根面の面積の比。軒の出と勾配から求めるときは、平面の長方形を軒の出だけ四方へ広げ、勾配で割り増す
fn roof_area_ratio(roof: RoofArea, steps: &mut Vec<Step>) -> f64 {
    let (eaves, slope) = match roof {
        RoofArea::Ratio { roof_area_ratio } => return roof_area_ratio,
        RoofArea::Shape { eaves, roof_slope } => (eaves.0 / 1000.0, roof_slope),
    };
    let [x, y] = PLAN;
    let ratio = (x + 2.0 * eaves) * (y + 2.0 * eaves) / (x * y) * slope.hypot(1.0);
    steps.push(step(
        "roof-ratio",
        "床面積に対する屋根面の面積の比",
        &format!("({x}+2e)·({y}+2e)/({x}×{y})·√(1+s²)、e = 軒の出 [m]、s = 屋根の勾配"),
        format!("({x}+2×{e})×({y}+2×{e})/({x}×{y})×√(1+{}²)", number(slope), e = number(eaves)),
        ratio,
        format!("{ratio:.4}"),
        TOOL,
    ));
    ratio
}

/// 屋根と壁の、床面積あたりの重さ。長方形と仮定するとき
pub(crate) fn weights_per_floor_area(
    whole: &RectangleWeights,
    storeys: [Storey; 2],
    steps: &mut Vec<Step>,
) -> FloorWeights {
    let l = whole;
    let ratio = roof_area_ratio(l.roof_area, steps);
    let ratio_text = match l.roof_area {
        RoofArea::Ratio { .. } => ratio.to_string(),
        RoofArea::Shape { .. } => format!("{ratio:.4}"),
    };
    let roof = (l.roof.0 + l.solar.0) * ratio + l.ceiling_insulation.0;
    steps.push(step(
        "roof",
        "屋根の床面積あたりの重さ gr",
        "(屋根 G1 + 太陽光 D2)·屋根面の面積の比 + 天井断熱材 D1",
        format!("({} + {})×{ratio_text} + {}", l.roof.0, l.solar.0, l.ceiling_insulation.0),
        roof,
        format!("{} [kN/m²]", ceil_text(roof, 3)),
        TOOL,
    ));
    let [x, y] = PLAN;
    let up = |v: f64| round_up(v, WALL_UNIT);
    let sums = [0, 1].map(|i| {
        let (n, s) = (i + 1, storeys[i]);
        let (perimeter, area) = (2.0 * (x + y), x * y);
        let ratio = perimeter * s.height / area;
        steps.push(
            step(
                "wall-area",
                "床面積あたりの外周の壁の面積 ri",
                &format!("外周の長さ·階高/床面積、平面を {x} m × {y} m の長方形と仮定"),
                format!("{perimeter:.3}×{:.3}/{area:.3}", s.height),
                ratio,
                format!("{ratio:.4} [m²/m²]"),
                TOOL,
            )
            .on(n),
        );
        let mut part = |id, title, formula: &str, substitution, value: f64| {
            let result = format!("{} [kN/m²]", ceil_text(value, 4));
            steps.push(step(id, title, formula, substitution, value, result, TOOL).on(n));
            value
        };
        let (open, solid) = (l.opening_ratio, 1.0 - l.opening_ratio);
        let rounded = |v: f64, share: f64| (format!("{v}×{ratio:.4}×{share}"), up(v * ratio * share));
        let (text, v) = rounded(l.outer_wall.0, solid);
        let formula = format!("G2·ri·(1−w)、w = 開口の比 {open}。0.01 kN/m² 単位に切り上げ");
        let outer = part("outer", "外壁の床面積あたりの重さ goi", &formula, text, v);
        let (text, v) = rounded(l.wall_insulation.0, solid);
        let formula = "D3·ri·(1−w)。0.01 kN/m² 単位に切り上げ";
        let insulation = part("insulation", "外壁断熱材の床面積あたりの重さ gdi", formula, text, v);
        let (text, v) = rounded(l.window.0, open);
        let formula = "D4·ri·w。0.01 kN/m² 単位に切り上げ";
        let window = part("window", "窓の床面積あたりの重さ gwi", formula, text, v);
        let inner = part(
            "inner",
            "内壁の床面積あたりの重さ gni",
            &format!("G3·階高/{INNER_WALL_HEIGHT}"),
            format!("{}×{:.3}/{INNER_WALL_HEIGHT}", whole.inner_wall.0, s.height),
            whole.inner_wall.0 * s.height / INNER_WALL_HEIGHT,
        );
        let sum = outer + insulation + window + inner;
        steps.push(
            step(
                "wall",
                "壁の床面積あたりの重さ gi",
                "goi + gdi + gwi + gni",
                format!("{outer:.4} + {insulation:.4} + {window:.4} + {inner:.4}"),
                sum,
                format!("{} [kN/m²]", ceil_text(sum, 3)),
                TOOL,
            )
            .on(n),
        );
        [sum, inner]
    });
    FloorWeights { roof, walls: sums.map(|[v, _]| v), inner_walls: sums.map(|[_, v]| v) }
}

/// 1階、2階が地震時に負担する重さ。床面積に、床面積あたりの重さを掛ける。長方形と仮定するとき
fn weights_by_floor(whole: &RectangleWeights, storeys: [Storey; 2], steps: &mut Vec<Step>) -> [f64; 2] {
    let FloorWeights { roof, walls, .. } = weights_per_floor_area(whole, storeys, steps);
    let [a1, a2] = storeys.map(|s| s.area);
    let floor = whole.floor.0 + whole.live.0;
    let formula = "gr·(i階から上の階の Af の最大) + 上の階の (g + 床 G4 + 積載 P1)·Af + 0.5·gi·Afi。最上階では、上の階の分は 0";
    let w2 = (roof + 0.5 * walls[1]) * a2;
    steps.push(
        step(
            "weight",
            LOADED,
            formula,
            format!("({roof:.3} + 0.5×{:.3})×{a2:.3}", walls[1]),
            w2,
            format!("{} [kN]", ceil_text(w2, 2)),
            TOOL,
        )
        .on(2),
    );
    let w1 = roof * a1.max(a2) + (walls[1] + floor) * a2 + 0.5 * walls[0] * a1;
    steps.push(
        step(
            "weight",
            LOADED,
            formula,
            format!(
                "{roof:.3}×{:.3} + ({:.3}+{}+{})×{a2:.3} + 0.5×{:.3}×{a1:.3}",
                a1.max(a2),
                walls[1],
                whole.floor.0,
                whole.live.0,
                walls[0]
            ),
            w1,
            format!("{} [kN]", ceil_text(w1, 2)),
            TOOL,
        )
        .on(1),
    );
    [w1, w2]
}

/// 面の重さを階ごとに集計する目的
pub(crate) struct Purpose {
    /// 階が負担する重さの段の題名
    pub title: &'static str,
    pub formula: &'static str,
    pub source: Source,
    /// 使う面積あたりの重さ
    pub weight: fn(&SurfaceLoad) -> KnPerM2,
}

const SEISMIC: Purpose = Purpose {
    title: LOADED,
    formula: "Wti + 0.5·Wwi + 上の階の (Σw + 0.5·Ww)。最上階では、上の階の分は 0",
    source: Source { unverified: FACES, ..WEIGHT },
    weight: |l| l.weight,
};

/// 1階からの、階が負担する重さ。面の面積に、面積あたりの重さを掛ける
pub(crate) fn weights_by_surfaces(
    loads: &[SurfaceLoad],
    count: usize,
    purpose: &Purpose,
    steps: &mut Vec<Step>,
) -> Vec<f64> {
    let Purpose { title: loaded, formula: total, source, weight: g } = *purpose;
    let mut weight = |id, n, title, formula, substitution, value: f64| {
        let result = format!("{} [kN]", ceil_text(value, 2));
        steps.push(step(id, title, formula, substitution, value, result, source).on(n));
        value
    };
    let mut sum = |id, i: usize, title, formula, area: fn(&SurfaceLoad) -> &[SquareMeter]| {
        let parts: Vec<(KnPerM2, SquareMeter)> =
            loads.iter().map(|l| (g(l), area(l)[i])).filter(|(_, a)| a.0 > 0.0).collect();
        let text: Vec<String> = parts.iter().map(|(w, a)| format!("{}×{:.3}", number(w.0), a.0)).collect();
        let text = if text.is_empty() { "0".into() } else { text.join(" + ") };
        weight(id, i + 1, title, formula, text, parts.iter().map(|&(w, a)| (w * a).0).sum())
    };
    let tops: Vec<f64> = (0..count)
        .map(|i| {
            let formula = "Σ g·(「階の上」の面積)。屋根、小屋裏の壁、上の階の床、小屋梁面、屋外床など";
            sum("top", i, "階の上の層に入る重さ Wti", formula, |l| &l.tops)
        })
        .collect();
    let walls: Vec<f64> = (0..count)
        .map(|i| {
            let formula = "Σ g·(「階の壁」の面積)。部屋を囲む外壁と、部屋の内壁と間仕切壁";
            sum("walls", i, "階の壁の重さ Wwi", formula, |l| &l.rooms)
        })
        .collect();
    let mut out: Vec<f64> = Vec::new();
    for i in (0..count).rev() {
        let mut value = tops[i] + 0.5 * walls[i];
        let mut text = format!("{:.3} + 0.5×{:.3}", tops[i], walls[i]);
        if let Some(above) = out.first() {
            value += above + 0.5 * walls[i + 1];
            text += &format!(" + ({above:.3} + 0.5×{:.3})", walls[i + 1]);
        }
        weight("weight", i + 1, loaded, total, text, value);
        out.insert(0, value);
    }
    out
}

/// 上に2階のない側端部分に、平屋の値を使う根拠
const ONE_STOREY: &str = "国の確認申請・審査マニュアル(2024年11月 第3版)99頁(下屋は平屋として計算)";

/// 平屋として求めるときの、実荷重の拾い方。告示の Σwi と Afi は「当該階」の値なので、側端部分の範囲には限らない
const ONE_STOREY_FACES: Source = Source {
    title: ONE_STOREY,
    checked_on: "2026-12-29",
    unverified: "上の階の床と壁の重さを除き、上の屋根などの重さを1階に載せることは、この資料に記載が見つからず、独自の解釈",
};

const ONE_STOREY_TOOL: Source = Source {
    title: "同ツールの平屋建て用と、国の確認申請・審査マニュアル(2024年11月 第3版)99頁",
    checked_on: "2026-12-27",
    unverified: "",
};

/// 2階建て以上とみなすときの、重さと Ai の求め方
const LOWER_SIDE: Source = Source {
    title: "昭56建告1100号 第四(側端部分の単位面積当たりの必要壁量)",
    checked_on: "2026-12-29",
    unverified: "上にある階だけの建物とみなすことは、国のマニュアルの、2階建ての下屋の扱いを3階建てに当てはめた、独自の解釈。上の階の床と壁の重さを除き、上の屋根などの重さを下の階に載せることと、固有周期に建物全体の値を使うことも、告示と国のマニュアルに記載が見つからず、独自の解釈",
};

/// 階数の呼び方。「平屋建ての部分」のように続ける
pub fn storeys_name(storeys: usize) -> String {
    if storeys == 1 { "平屋建て".into() } else { format!("{storeys}階建て") }
}

/// 長方形と仮定するときの、平屋の必要壁量。屋根と1階の壁の重さは、2階建ての集計と同じ値になる
fn one_storey_rectangle(co: f64, whole: &[Step]) -> Step {
    let value = |id: &str| whole.iter().filter(|s| s.id == id).map(|s| s.value).sum::<f64>();
    let (roof, wall) = (value("roof"), value("wall-1"));
    let exact = co * (roof + 0.5 * wall) / KN_PER_WALL_CM;
    let lw = round_up(exact, 1.0);
    step(
        "lw",
        "単位面積あたりの必要壁量 Lwi",
        "Ai·Co·(gr + 0.5·g1)/0.0196 を整数に切り上げ。平屋なので Ai = 1",
        format!("1×{co}×({roof:.3} + 0.5×{wall:.3})/0.0196 = {exact:.3}"),
        lw,
        format!("{lw} [cm/m²]"),
        ONE_STOREY_TOOL,
    )
    .on_lower(1, 1)
}

/// 建物より階数の少ない側端部分に使う、`storeys` 階建てとみなした、階ごとの単位面積あたりの必要壁量。
/// 告示の Σwi と Afi は「当該階」の値なので、側端部分の範囲には限らない。`whole` は建物全体の段
pub(crate) fn as_lower(b: &Building, storeys: usize, whole: &[Step]) -> (Vec<f64>, Vec<Step>) {
    let co = b.standard_shear_coefficient;
    // 長方形と仮定するのは2階建てだけなので、階数の少ない側端部分は平屋になる
    let (Weights::Actual(loads), Some(found)) = (&b.loads.weights, &b.enclosure) else {
        let lw = one_storey_rectangle(co, whole);
        return (vec![lw.value], vec![lw]);
    };
    let value = |id: &str| whole.iter().find(|s| s.id == id).map_or(0.0, |s| s.value);
    let kn = |v: f64| format!("{} [kN]", ceil_text(v, 2));
    let source = if storeys == 1 { ONE_STOREY_FACES } else { LOWER_SIDE };
    let mut steps = Vec::new();
    let mut add = |id: &str, n: usize, title: &str, formula: &str, substitution, value: f64, result| {
        let step = step(id, title, formula, substitution, value, result, source);
        steps.push(step.on_lower(storeys, n));
        value
    };
    // 屋根などの重さを、残した階のうちいちばん上の階に載せる
    let mut top = value(&format!("top-{storeys}"));
    let (mut formula, mut substitution) = (format!("Wt{storeys}"), format!("{top:.3}"));
    for n in storeys + 1..=b.storeys.len() {
        let layer = b.storeys[n - 2].upper_layer;
        // 下屋の小屋梁面と、床面積に入れない屋外床は、上の階がなくても残る
        let is_counted = |id: &str| b.counted_outdoor(n - 1).any(|f| f.id == id);
        let floors: Vec<(f64, f64)> = (b.floors.iter().zip(&found.floors))
            .filter(|(f, _)| b.layer_of(f.height) == Some(layer))
            .map(|(f, s)| {
                let outdoor = s.area(FloorUse::Terrace).0 + s.area(FloorUse::Outdoor).0;
                let area = s.area(FloorUse::Floor).0 + if is_counted(&f.id) { outdoor } else { 0.0 };
                (weight(loads, &f.loads, |l| Some(l.seismic)).unwrap_or_default().0, area)
            })
            .filter(|(_, a)| *a > 0.0)
            .collect();
        let text: Vec<String> = floors.iter().map(|(w, a)| format!("{}×{a:.3}", number(*w))).collect();
        let text = if text.is_empty() { "0".into() } else { text.join(" + ") };
        let floor = floors.iter().map(|(w, a)| w * a).sum();
        let title = format!("{n}階の床の重さ Wf{n}");
        add(
            "floor",
            n,
            &title,
            &format!("Σ g·({n}階の部屋の床と、床面積に入れた屋外床の面積)"),
            text,
            floor,
            kn(floor),
        );
        let above = value(&format!("top-{n}"));
        top += above - floor;
        formula += &format!(" − Wf{n} + Wt{n}");
        substitution += &format!(" − {floor:.3} + {above:.3}");
    }
    let formula = if storeys == 1 {
        format!("{formula}。右辺の Wt は建物全体の値")
    } else {
        format!("{storeys}階では {formula}。右辺の Wt は建物全体の値。1階の値は建物全体と同じ")
    };
    add("top", storeys, "階の上の層に入る重さ Wti", &formula, substitution, top, kn(top));
    // 上の階から順に、負担する重さを求める
    let mut loaded = vec![0.0; storeys];
    let mut above = [0.0; 2];
    for n in (1..=storeys).rev() {
        let top = if n == storeys { top } else { value(&format!("top-{n}")) };
        let walls = value(&format!("walls-{n}"));
        let [weight, upper] = above;
        let (sum, formula, text) = if n == storeys {
            (top + 0.5 * walls, "Wti + 0.5·Wwi", format!("{top:.3} + 0.5×{walls:.3}"))
        } else {
            (
                top + 0.5 * walls + weight + 0.5 * upper,
                "Wti + 0.5·Wwi + 上の階の (Σw + 0.5·Ww)",
                format!("{top:.3} + 0.5×{walls:.3} + ({weight:.3} + 0.5×{upper:.3})"),
            )
        };
        add("weight", n, LOADED, formula, text, sum, kn(sum));
        loaded[n - 1] = sum;
        above = [sum, walls];
    }
    let period = value("period");
    let mut per_area = Vec::new();
    for (n, w) in (1..).zip(&loaded) {
        let first = loaded[0];
        let alpha = if first > 0.0 { w / first } else { 1.0 };
        let text = format!("{w:.3}/{first:.3}");
        add("alpha", n, "重さの比 αi", "Σwi/Σw1", text, alpha, format!("{alpha:.4}"));
        let ai = ai(alpha, period);
        let text = format!("1 + (1/√{alpha:.4} − {alpha:.4})×2×{period:.3}/(1+3×{period:.3})");
        let formula = "1 + (1/√αi − αi)·2T/(1+3T)";
        add("ai", n, "層せん断力分布係数 Ai", formula, text, ai, ceil_text(ai, 3));
        // 屋根と同じに、上の階の小屋裏の重さも残すので、小屋裏面積を加えた床面積で割る
        let loft = value(&format!("loft-{n}"));
        let area = value(&format!("area-{n}")) + loft;
        let lw = ai * co * w / (KN_PER_WALL_CM * area);
        let text = format!("{ai:.4}×{co}×{w:.3}/(0.0196×{area:.3})");
        let title = "単位面積あたりの必要壁量 Lwi";
        add(
            "lw",
            n,
            title,
            if loft > 0.0 { LW_WITH_LOFT } else { LW_FORMULA },
            text,
            lw,
            format!("{} [cm/m²]", ceil_text(lw, 2)),
        );
        per_area.push(lw);
    }
    (per_area, steps)
}

/// 告示の式。Afi は、小屋裏があれば、小屋裏面積を加えた床面積
const LW_FORMULA: &str = "Ai·Co·Σwi/(0.0196·Afi)";
const LW_WITH_LOFT: &str = "Ai·Co·Σwi/(0.0196·(Afi + a))";

/// 面積あたりの重さ。計算機の丸めの端数を除き、小数第4位までで書く
pub fn number(v: f64) -> String {
    ((v * 1e4).round() / 1e4).to_string()
}

pub(crate) fn has_void(s: &Storey) -> bool {
    // 升の面積の和なので、計算機の丸めの分は数えない
    s.void > 1e-4
}

/// 固有周期に使う高さ m
#[derive(Debug, Clone, Copy)]
enum Height {
    /// 建築物の高さ
    Whole(f64),
    /// 長方形と仮定するとき。最下階の下の層から最上階の上の層までと、その上の最高の高さまで
    Parts { storeys: f64, roof: f64 },
}

/// 1階からの階ごとの必要壁量と、そこまでの段
fn calculate(
    weights: &Weights,
    areas: &[String],
    lofts: &[String],
    loads: &[SurfaceLoad],
    co: f64,
    storeys: &[Storey],
    height: Height,
) -> (Vec<Step>, Vec<f64>) {
    let rectangle = matches!(weights, Weights::Rectangle(_));
    let mut steps = Vec::new();
    for (i, s) in storeys.iter().enumerate() {
        let n = i + 1;
        steps.push(
            step(
                "area",
                "床面積 Afi",
                "床のうち、外皮で囲まれた屋内の部分",
                areas[i].clone(),
                s.area,
                format!("{:.2} [m²]", s.area),
                FLOOR_AREA,
            )
            .on(n),
        );
    }
    // 小屋裏がなければ空
    for (i, (s, text)) in storeys.iter().zip(lofts).enumerate() {
        let formula = "Σ h/2.1·A。この階と上の階の小屋裏について足す。h は内法高さの平均(同じ階に2つ以上あれば最大)[m]、A は水平投影面積。A の合計が、小屋裏のある階の床面積の 1/8 以下なら 0";
        let result = format!("{:.2} [m²]", s.loft);
        let title = "小屋裏面積 a";
        steps.push(step("loft", title, formula, text.clone(), s.loft, result, LOFT_AREA).on(i + 1));
    }
    let has_loft = storeys.iter().any(|s| s.loft > 0.0);
    let loaded = match weights {
        Weights::Actual(_) => weights_by_surfaces(loads, storeys.len(), &SEISMIC, &mut steps),
        // 2階建てのほかは、先に止めてある
        Weights::Rectangle(l) => {
            let lowest = [0, 1].map(|i| storeys.get(i).copied().unwrap_or_default());
            weights_by_floor(l, lowest, &mut steps).to_vec()
        }
    };

    let (t, formula, substitution) = match height {
        Height::Parts { storeys, roof } => (
            0.03 * (BASE_HEIGHT + storeys + roof / 2.0),
            "0.03·h、h = 土台と基礎 0.5 m + 最下階の下の層から最上階の上の層まで + (最高の高さ − 最上階の上の層の高さ)/2",
            format!("0.03×({BASE_HEIGHT}+{storeys:.3}+{roof:.3}/2)"),
        ),
        Height::Whole(height) => {
            (0.03 * height, "h·(0.02+0.01α) = 0.03·h", format!("0.03×{}", number(ceil_to(height, 3))))
        }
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

    let w1 = loaded.first().copied().unwrap_or_default();
    let mut required = Vec::new();
    for (i, (s, w)) in storeys.iter().zip(loaded).enumerate() {
        let (n, a) = (i + 1, s.area);
        let alpha = if w1 > 0.0 { w / w1 } else { 1.0 };
        steps.push(
            step(
                "alpha",
                "重さの比 αi",
                "Σwi/Σw1",
                format!("{w:.3}/{w1:.3}"),
                alpha,
                format!("{alpha:.4}"),
                AI,
            )
            .on(n),
        );
        let ai = ai(alpha, t);
        steps.push(
            step(
                "ai",
                "層せん断力分布係数 Ai",
                "1 + (1/√αi − αi)·2T/(1+3T)",
                format!("1 + (1/√{alpha:.4} − {alpha:.4})×2×{t:.3}/(1+3×{t:.3})"),
                ai,
                ceil_text(ai, 3),
                AI,
            )
            .on(n),
        );
        // 表計算ツールには、小屋裏を除いた床面積を入れる(国の質疑応答集 81頁 No.34)
        let divided = if rectangle { a } else { a + s.loft };
        let exact = ai * co * w / (KN_PER_WALL_CM * divided);
        let substitution = format!("{ai:.4}×{co}×{w:.3}/(0.0196×{divided:.3})");
        let (lw, formula, substitution, result) = if rectangle {
            let lw = round_up(exact, 1.0);
            let formula = "Ai·Co·Σwi/(0.0196·Afi) を整数に切り上げ";
            (lw, formula, format!("{substitution} = {exact:.3}"), lw.to_string())
        } else {
            (exact, if has_loft { LW_WITH_LOFT } else { LW_FORMULA }, substitution, ceil_text(exact, 2))
        };
        steps.push(
            step(
                "lw",
                "単位面積あたりの必要壁量 Lwi",
                formula,
                substitution,
                lw,
                format!("{result} [cm/m²]"),
                if rectangle { TOOL } else { LW },
            )
            .on(n),
        );
        let parts = [
            (rectangle && has_void(s), " + 吹抜けの面積", s.void),
            (s.loft > 0.0, " + 小屋裏面積 a", s.loft),
        ];
        let added: Vec<_> = parts.iter().filter(|p| p.0).collect();
        let counted = !added.is_empty();
        let multiplied = added.iter().fold(a, |sum, p| sum + p.2);
        if counted {
            steps.push(
                step(
                    "multiplied",
                    "掛ける床面積",
                    &added.iter().fold("床面積 Afi".to_string(), |t, p| t + p.1),
                    added.iter().fold(format!("{a:.3}"), |t, p| t + &format!(" + {:.3}", p.2)),
                    multiplied,
                    format!("{multiplied:.2} [m²]"),
                    match (parts[0].0, parts[1].0) {
                        (true, true) => AREA_WITH_BOTH,
                        (false, true) => AREA_WITH_LOFT,
                        _ => AREA_WITH_VOID,
                    },
                )
                .on(n),
            );
        }
        let quantity = lw * multiplied;
        steps.push(
            step(
                "seismic",
                "地震力に対する必要壁量",
                if counted { "Lwi·掛ける床面積" } else { "Lwi·Afi" },
                if rectangle {
                    format!("{lw}×{multiplied:.3}")
                } else {
                    format!("{lw:.3}×{multiplied:.3}")
                },
                quantity,
                format!("{} [cm]", ceil_text(quantity, 1)),
                LW,
            )
            .on(n),
        );
        required.push(quantity);
    }
    (steps, required)
}

/// 床面積を長方形・台形・三角形に分けて求める式。吹抜けは含まない
fn area_text(a: &FloorArea) -> String {
    let floors = a.parts.iter().enumerate().filter(|(i, _)| !a.is_void(*i));
    let mut parts: Vec<String> = floors.map(|(_, r)| part_formula(r)).collect();
    if a.has_rest() {
        parts.push(format!("({:.4})", a.rest.0));
    }
    parts.join(" + ")
}

/// 階ごとの、小屋裏面積を求める式。小屋裏がなければ空
fn loft_text(lofts: &[StoreyLofts], areas: &[FloorArea]) -> Vec<String> {
    if lofts.is_empty() {
        return Vec::new();
    }
    let one = |(i, a): (usize, &FloorArea)| {
        let none = lofts.iter().filter(|l| l.storey > i && !l.is_counted).map(|l| {
            format!("0({}階の A = {:.3} は、床面積 {:.3} の 1/8 以下)", l.storey, l.plan.0, l.floor.0)
        });
        let parts: Vec<String> = a.lofts.iter().map(LoftPart::formula).chain(none).collect();
        if parts.is_empty() { "0".into() } else { parts.join(" + ") }
    };
    areas.iter().enumerate().map(one).collect()
}

/// 重さを集計する階の寸法
pub(crate) fn sizes(b: &Building) -> Vec<Storey> {
    let found = b.enclosure.iter().flat_map(|e| &e.storeys).enumerate();
    found
        .map(|(i, s)| Storey {
            area: s.floor.0,
            void: s.void.0,
            loft: 0.0,
            height: b.storey_height(i).0 / 1000.0,
        })
        .collect()
}

/// 地震力に対する必要壁量。結果は1階からの順。
pub(crate) fn required(
    b: &Building,
    areas: &[FloorArea],
    lofts: &[StoreyLofts],
    loads: &[SurfaceLoad],
) -> (Vec<Step>, Vec<WallCm>) {
    let with_loft = |(s, a): (Storey, &FloorArea)| Storey { loft: lofts::total(&a.lofts), ..s };
    let storeys: Vec<Storey> = sizes(b).into_iter().zip(areas).map(with_loft).collect();
    let height = match b.loads.aggregation {
        Aggregation::Actual => Height::Whole(b.height.0),
        Aggregation::Rectangle => Height::Parts {
            storeys: b.stack_height().0 / 1000.0,
            roof: b.height.0 - b.stack_top().0 / 1000.0,
        },
    };
    let (steps, required) = calculate(
        &b.loads.weights,
        &areas.iter().map(area_text).collect::<Vec<_>>(),
        &loft_text(lofts, areas),
        loads,
        b.standard_shear_coefficient,
        &storeys,
        height,
    );
    (steps, required.into_iter().map(WallCm).collect())
}

/// 建築物の高さ、軒の出、勾配の表示。値と単位
pub fn height_text(m: f64) -> String {
    format!("{} [m]", number(ceil_to(m, 3)))
}

pub fn eaves_text(mm: f64) -> String {
    format!("{} [mm]", number(ceil_to(mm, 1)))
}

pub fn slope_text(slope: f64) -> String {
    format!("{}/10", number(slope * 10.0))
}

/// 小数第 `digits` 位まで残して切り上げる
fn ceil_to(v: f64, digits: i32) -> f64 {
    round_up(v, 0.1_f64.powi(digits))
}

/// 高さ、軒の出、勾配を、面の形からどう求めたか。入力した値なら、形から求めた値との違い
fn shape_assumptions(b: &Building) -> Vec<String> {
    type Row<'a> = (&'a str, bool, f64, &'a Option<Found>, fn(f64) -> String, &'a str);
    let (found, auto) = (&b.roof_shape, b.auto);
    let mut rows: Vec<Row> = vec![(
        "建築物の高さ",
        auto.height,
        b.height.0,
        &found.height,
        height_text,
        "外壁、屋根、屋外床の仕上げ面のいちばん高い所までの、設計GLからの高さです。棟の納まりや煙突など、面に書いていない部分は入っていません。",
    )];
    if let Weights::Rectangle(RectangleWeights { roof_area: RoofArea::Shape { eaves, roof_slope }, .. }) =
        &b.loads.weights
    {
        rows.push((
            "軒の出",
            auto.eaves,
            eaves.0,
            &found.eaves,
            eaves_text,
            "屋根の面の角から、その屋根がかかる階の、いちばん近い外壁の線か柱の芯までの水平距離のうち、いちばん大きい値です。けらばの出も含みます。外壁がへこんだ所に屋根がかかるときは、へこみの奥の外壁からは測っていません。この測り方は独自の解釈です。",
        ));
        rows.push((
            "屋根の勾配",
            auto.slope,
            *roof_slope,
            &found.slope,
            slope_text,
            "屋根の面のうち、いちばん急な面の勾配です。",
        ));
    }
    let text = |(name, is_auto, used, found, text, how): Row| {
        let found = found.as_ref()?;
        if is_auto {
            return Some(format!("{name} {} は、面 {} の形から求めています。{how}", text(used), found.face));
        }
        // 表示が同じなら、違いとしない
        let [given, shaped] = [used, found.value].map(text);
        let is_smaller = if used < found.value {
            "入力値の方が小さいので、必要壁量は、形から求めた値を使うときより小さいか同じになります。"
        } else {
            ""
        };
        (given != shaped).then(|| {
            format!(
                "{name}は入力値の {given} です。面の形から求めると {shaped}(面 {})です。{is_smaller}",
                found.face
            )
        })
    };
    rows.into_iter().filter_map(text).collect()
}

/// 重さと集計の前提
pub(crate) fn assumptions(b: &Building) -> Vec<String> {
    let mut v =
        vec!["荷重の値は入力値です。仕様や形に合う値かどうかは設計者が確かめてください。".to_string()];
    v.push(match b.loads.aggregation {
        Aggregation::Actual => {
            "重さは、surfaces に書いた面ごとに、選んだ固定荷重と地震用の積載の合計に、勾配なりの面積を掛けて求めています。開口は除かず、面の全体に掛けています。階の部屋を囲む外壁と、部屋に向いた内壁の重さは上下の階に半分ずつ、妻壁など小屋梁面の高さより上の外壁の重さは、その小屋裏を支える階にすべて入れています。1階の床の重さは入れていません。役割が屋根の面は、部屋を囲んでいても、すべて上の層に入れています。".into()
        }
        Aggregation::Rectangle => {
            let [x, y] = PLAN;
            let roof = match &b.loads.weights {
                Weights::Rectangle(RectangleWeights { roof_area: RoofArea::Shape { .. }, .. }) => {
                    "屋根面の面積は、屋根の面の面積でなく、1つの軒の出と勾配から、長方形の平面の四方に同じ軒の出があるとして求めています。"
                }
                _ => "屋根面の面積の比(roof_area_ratio)が形に合う値かどうかは、設計者が確かめてください。",
            };
            format!("地震力に対する必要壁量は、平面を {x} m × {y} m の長方形と仮定する、表計算ツールの方法で重さを集計しています。重さは建物全体で部位ごとに1つの値を使い、面ごとに選んだ固定荷重と積載は使っていません。外皮から使うのは床面積と吹抜けの面積だけで、外壁、屋根、間仕切壁の面の面積は使っていません。{roof}開口の比(opening_ratio)が形に合う値かどうかは、設計者が確かめてください。固有周期に使う高さは、建築物の高さから、最上階の上の層より上の高さの半分を除き、土台と基礎を {BASE_HEIGHT} m と仮定したものです。")
        }
    });
    v.extend(shape_assumptions(b));
    let last = b.storeys.len() - 1;
    let top = &b.layers[b.storeys[last].upper_layer].name;
    v.push(match b.loads.aggregation {
        Aggregation::Actual => format!("層 {top} の面のうち、屋根の下にある所は小屋梁面とみなし、面に選んだ固定荷重だけを見込んでいます。物置などに使う小屋裏の床と積載は、役割が小屋裏の面で加えます。"),
        Aggregation::Rectangle => format!("層 {top} の面は小屋梁面とみなし、屋根と天井断熱材の重さだけを見込んでいます。物置などに使う小屋裏は、役割が小屋裏の面から、掛ける床面積に小屋裏面積を加えます(国の質疑応答集 81頁 No.34、No.35)。"),
    });
    let Some(found) = &b.enclosure else { return v };
    if b.loads.aggregation == Aggregation::Actual {
        v.push("間仕切壁の重さは、surfaces に役割を間仕切壁か内壁として書いた面だけから求め、外壁と同じ分け方で階に入れています。耐力壁(walls)の面材や筋かいの重さは、別には加えていないので、間仕切壁や外壁の固定荷重に含めてください。外壁の室内側の仕上げは、内壁の面として書いていなければ、外壁の固定荷重に含めてください。".into());
        // 書き忘れと、間仕切壁のない階を区別できない
        let none: Vec<&str> =
            found.storeys.iter().filter(|s| !s.has_partition).map(|s| s.name.as_str()).collect();
        if !none.is_empty() {
            v.insert(0, format!("{} には間仕切壁が書かれていないので、その重さは 0 です。書き忘れなら、必要壁量が小さく出ています。surfaces に、役割が間仕切壁か、両面の内壁の面を書いてください。", none.join("、")));
        }
    }
    if b.loads.aggregation == Aggregation::Actual {
        // 勾配天井なら面がなくてよく、小屋梁面の書き忘れと区別できない
        let rooms = (0..b.storeys.len()).map(|i| {
            // 真上の階の部屋か、階の上の層の面があれば除く。間が屋外なら、もっと上の階があっても天井にはならない
            let above = b.layer_region(b.storeys[i].upper_layer);
            let above = if i < last { above.joined(b.indoor(i + 1)) } else { above };
            Area::of([&b.indoor(i), &above], |[here, above]| here && !above)
        });
        for (s, open) in b.storeys.iter().zip(rooms).filter(|(_, a)| a.area().0 >= 0.005) {
            v.insert(0, format!("{} の屋内のうち {:.2} m² は、上に小屋梁面が書かれていないので、天井の重さを加えていません。勾配天井なら、天井の重さを屋根の固定荷重に含めてください。小屋梁面の書き忘れなら、必要壁量が小さく出ています。", s.name, open.area().0));
        }
    }
    // 面のうち、指定した使われ方の部分があるものの id と、面積の合計
    let parts = |layer: usize, of: FloorUse| {
        let here = found.floors.iter().zip(&b.floors).filter(|(_, f)| b.layer_of(f.height) == Some(layer));
        let some: Vec<_> =
            here.map(|(f, _)| (f.id.as_str(), f.area(of).0)).filter(|(_, a)| *a > 1e-4).collect();
        let ids: Vec<&str> = some.iter().map(|(id, _)| *id).collect();
        (!some.is_empty()).then(|| (ids.join("、"), some.iter().map(|(_, a)| a).sum::<f64>()))
    };
    for (n, s) in (2..).zip(b.storeys.iter().skip(1)) {
        let Some((ids, area)) = parts(s.lower_layer, FloorUse::UnderAttic) else { continue };
        let weight = match b.loads.aggregation {
            Aggregation::Actual => {
                format!(
                    "{n}階の床面積に入れず、面に選んだ固定荷重だけを加えています。{n}階の床と1枚で書いた面でも、この部分には積載を加えていません。ここが勾配天井の{n}階の部屋なら、床面積と積載が抜けて必要壁量が小さく出ているので、上に小屋梁面を書いてください。"
                )
            }
            Aggregation::Rectangle => format!("{n}階の床面積に入れず、床と積載の重さも加えていません。"),
        };
        v.push(format!("{n}階の床の層の面 {ids} のうち、{n}階の部屋とつながっていない {area:.2} m² は、下屋の小屋梁面とみなしています。{weight}"));
    }
    // 長方形と仮定するときは、床面積に入れる屋外床だけが残る
    let is_actual = b.loads.aggregation == Aggregation::Actual;
    let counted: Vec<&str> =
        (0..b.storeys.len()).flat_map(|s| b.counted_outdoor(s)).map(|f| f.id.as_str()).collect();
    for (n, layer) in (1..).zip(b.storeys.iter().map(|s| s.upper_layer)) {
        for (of, name) in [
            (Some(FloorUse::Terrace), "屋上とみなしています。床面積には入れず"),
            (Some(FloorUse::Outdoor), "張り出したバルコニーとみなしています。床面積には入れず"),
            (None, "床面積に入れ"),
        ] {
            let area = |s: &FloorSpace| match of {
                Some(of) => s.area(of).0,
                None => s.area(FloorUse::Terrace).0 + s.area(FloorUse::Outdoor).0,
            };
            let here: Vec<_> = (found.floors.iter().zip(&b.floors))
                .filter(|(s, f)| {
                    b.layer_of(f.height) == Some(layer)
                        && area(s) > 1e-4
                        && counted.contains(&f.id.as_str()) == of.is_none()
                })
                .collect();
            if here.is_empty() {
                continue;
            }
            let join = |ids: Vec<&str>| ids.join("、");
            let ids = join(here.iter().map(|(_, f)| f.id.as_str()).collect());
            let total: f64 = here.iter().map(|(s, _)| area(s)).sum();
            let bare: Vec<&str> =
                here.iter().filter(|(_, f)| f.loads.live.is_none()).map(|(_, f)| f.id.as_str()).collect();
            let weight = if is_actual {
                format!("面に選んだ荷重を {n}階の上の層の重さに加えています。")
            } else {
                "床と積載の重さは、屋内の床と同じ値で見込んでいます。".into()
            };
            let live = if bare.is_empty() || !is_actual {
                String::new()
            } else {
                format!("面 {} には積載が書かれていないので、固定荷重だけを見込んでいます。", join(bare))
            };
            let figure = if of.is_some() {
                "図の床の範囲と IFC の床には入れていません。"
            } else {
                ""
            };
            let text = format!(
                "屋外床 {ids} の {total:.2} m² は、{name}、{weight}{live}支える部材は確かめていません。{figure}"
            );
            // 床面積に入れない屋外床は、屋根や外壁の書き忘れかもしれないので、先に書く
            if of.is_some() { v.insert(0, text) } else { v.push(text) }
        }
    }
    let ground = sizes(b).first().map_or(0.0, |s| s.area);
    for (n, s) in (1..).zip(sizes(b)).skip(1).filter(|(_, s)| has_void(s)) {
        let area = s.void;
        let weights = match b.loads.aggregation {
            Aggregation::Actual => {
                format!("{n}階の床面積に入れず、まわりの外壁と、上の屋根や小屋梁面の重さは加えています。")
            }
            Aggregation::Rectangle => {
                // 屋根は、1階と2階の大きい方の床面積に載るとして集計する
                let missing = if s.area + s.void > ground + 0.005 {
                    "まわりの外壁の重さと、1階と2階の大きい方の床面積を超える分の屋根の重さ"
                } else {
                    "まわりの外壁の重さ"
                };
                format!(
                    "重さの集計と単位面積あたりの必要壁量には、表計算ツールの入れ方と同じに、吹抜けを除いた床面積を使い、それに掛ける{n}階の床面積に、吹抜けを含めています(国の質疑応答集 81頁 No.34、No.35)。四分割法の側端部分の床面積も同じです。側端部分の扱いを直接定めた資料は見つからず、独自の解釈です。1階の必要壁量には、2階の吹抜けの{missing}が入らず、その分は小さく出ます。"
                )
            }
        };
        v.push(format!("入力で役割を吹抜けとした面が、{n}階に {area:.2} m² あります。{weights}吹抜けのまわりの床が力を伝えられるかと、2階分の高さの柱と壁は確かめていません。"));
    }
    let courtyard = |i| !Area::of([&b.indoor(i)], |[inside]| inside).holes().is_empty();
    if b.loads.aggregation == Aggregation::Rectangle && (0..b.storeys.len()).any(courtyard) {
        v.push("中庭など、屋内の範囲に囲まれた屋外があります。長方形と仮定する集計なので、それに面する外壁の重さは、別には加えていません。".into());
    }
    if b.has_representative_heights() {
        let walls = match b.loads.aggregation {
            Aggregation::Actual => "壁の重さは、階高でなく、書いた面の面積から求めています。",
            Aggregation::Rectangle => "壁の重さを小さく見積もらないかは、設計者が確かめてください。",
        };
        v.push(format!("階高は、場所ごとの横架材の高さでなく、設計者が決めた層の代表の高さ(beam_level)の間としています。{walls}"));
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

    /// 実物の表計算ツール(在来軸組工法用 ver1.2)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn rectangle_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let weights = Weights::Rectangle(RectangleWeights {
                // ツールの屋根と太陽光の重さは、割増を済ませた床面積あたりの値
                opening_ratio: 0.09,
                roof: kn(5),
                solar: kn(6),
                ceiling_insulation: kn(7),
                outer_wall: kn(8),
                wall_insulation: kn(9),
                window: KnPerM2(0.4),
                roof_area: RoofArea::Ratio { roof_area_ratio: 1.0 },
                inner_wall: KnPerM2(0.2),
                floor: KnPerM2(0.61),
                live: KnPerM2(0.6),
                frame_live: None,
            });
            let storey = |area, height| Storey { area, void: 0.0, loft: 0.0, height };
            let (steps, _) = calculate(
                &weights,
                &[String::new(), String::new()],
                &[],
                &[],
                c[2],
                &[storey(c[3], c[0]), storey(c[4], c[1])],
                // このツールは、屋根部分の高さの半分を 0.9 m に固定している
                Height::Parts { storeys: c[0] + c[1], roof: 1.8 },
            );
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

    /// 表計算ツール(多機能版 ver1.2.1)の行の、屋根・太陽光・天井断熱材・外壁・外壁断熱材の重さ N/m² と、軒の出 m、勾配 [寸]、積載 N/m²
    fn with_roof_shape([eaves, pitch, live]: [f64; 3], parts: &[f64]) -> RectangleWeights {
        let kn = |v: f64| KnPerM2(v / 1000.0);
        RectangleWeights {
            roof_area: RoofArea::Shape {
                eaves: bd_model::units::Mm(eaves * 1000.0),
                roof_slope: pitch / 10.0,
            },
            opening_ratio: 0.09,
            roof: kn(parts[0]),
            solar: kn(parts[1]),
            ceiling_insulation: kn(parts[2]),
            outer_wall: kn(parts[3]),
            wall_insulation: kn(parts[4]),
            window: KnPerM2(0.4),
            inner_wall: KnPerM2(0.2),
            floor: KnPerM2(0.61),
            live: kn(live),
            frame_live: None,
        }
    }

    /// 軒の出、勾配、屋根部分の高さを入れる、多機能版と比べる
    #[test]
    fn a_roof_shape_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet-roof.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let weights = Weights::Rectangle(with_roof_shape([c[6], c[7], c[13]], &c[8..13]));
            let storey = |area, height| Storey { area, void: 0.0, loft: 0.0, height };
            let storeys = [storey(c[4], c[0]), storey(c[5], c[1])];
            let height = Height::Parts { storeys: c[0] + c[1], roof: c[2] };
            let (steps, _) =
                calculate(&weights, &[String::new(), String::new()], &[], &[], c[3], &storeys, height);
            let value = |id: &str| steps.iter().find(|s| s.id == id).unwrap().value;
            // ツールの重さは1階の床面積あたり
            for (found, expected) in [
                (value("roof-ratio"), c[14]),
                (value("period"), 0.03 * c[15]),
                (value("weight-1") / c[4], c[16]),
                (value("weight-2") / c[4], c[17]),
            ] {
                assert!((found - expected).abs() < 1e-9, "{line}: {found} {expected}");
            }
            assert_eq!([value("lw-1"), value("lw-2")], [c[18], c[19]], "{line}");
            count += 1;
        }
        assert_eq!(count, 60);
    }

    /// 多機能版の平屋建て用と比べる
    #[test]
    fn a_roof_shape_of_one_storey_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet-roof-one-storey.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let weights = Weights::Rectangle(with_roof_shape([c[2], c[3], 600.0], &c[4..9]));
            // 2階の大きさと高さは、平屋の値に影響しない
            let storeys = [(60.0, c[0]), (30.0, 2.7)].map(|(area, height)| Storey {
                area,
                void: 0.0,
                loft: 0.0,
                height,
            });
            let height = Height::Parts { storeys: c[0] + 2.7, roof: 1.0 };
            let (steps, _) =
                calculate(&weights, &[String::new(), String::new()], &[], &[], c[1], &storeys, height);
            let value = |id: &str| steps.iter().find(|s| s.id == id).unwrap().value;
            assert!((value("roof") + 0.5 * value("wall-1") - c[9]).abs() < 1e-9, "{line}");
            assert_eq!(one_storey_rectangle(c[1], &steps).value, c[10], "{line}");
            count += 1;
        }
        assert_eq!(count, 60);
    }

    /// 平屋建て用の表計算ツール(在来軸組工法用 ver1.2)に同じ値を入れて得た結果と比べる
    #[test]
    fn one_storey_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet-one-storey.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let weights = Weights::Rectangle(RectangleWeights {
                opening_ratio: 0.09,
                roof: kn(2),
                solar: kn(3),
                ceiling_insulation: kn(4),
                outer_wall: kn(5),
                wall_insulation: kn(6),
                window: KnPerM2(0.4),
                roof_area: RoofArea::Ratio { roof_area_ratio: 1.0 },
                inner_wall: KnPerM2(0.2),
                floor: KnPerM2(0.61),
                live: KnPerM2(0.6),
                frame_live: None,
            });
            // 2階の大きさは、平屋の値に影響しない
            let storey = |area, height| Storey { area, void: 0.0, loft: 0.0, height };
            let storeys = [storey(60.0, c[0]), storey(30.0, 2.7)];
            let (steps, _) = calculate(
                &weights,
                &[String::new(), String::new()],
                &[],
                &[],
                c[1],
                &storeys,
                Height::Whole(8.0),
            );
            let value = |id: &str| steps.iter().find(|s| s.id == id).unwrap().value;
            assert!((value("roof") + 0.5 * value("wall-1") - c[7]).abs() < 1e-9, "{line}");
            assert_eq!(one_storey_rectangle(c[1], &steps).value, c[8], "{line}");
            count += 1;
        }
        assert_eq!(count, 30);
    }

    #[test]
    fn the_floor_area_says_what_is_not_confirmed() {
        assert!(FLOOR_AREA.unverified.starts_with(bd_model::LATER_AMENDMENT));
        assert!(FLOOR_AREA.unverified.contains("天井の低い部分"));
    }

    #[test]
    fn the_floor_area_is_written_as_a_sum() {
        let point = bd_model::Point::new;
        let area = FloorArea {
            area: SquareMeter(1.8323),
            counts_voids: false,
            parts: vec![bd_model::Rectangle { low: point(0.0, 0.0), high: point(1000.0, 1820.25) }.into()],
            lofts: Vec::new(),
            rest: SquareMeter(0.0121),
            boundary: Vec::new(),
            voids: Vec::new(),
            void_boundary: Vec::new(),
        };
        // 1 mm 未満の端数があれば、桁を増やす
        assert_eq!(area_text(&area), "1.000×1.82025 + (0.0121)");
    }

    #[test]
    fn rounding_noise_does_not_carry() {
        assert!((round_up(0.7 + 1e-13, 0.01) - 0.7).abs() < 1e-12);
        assert!((round_up(0.7001, 0.01) - 0.71).abs() < 1e-12);
        assert_eq!(round_up(0.0, 0.01), 0.0);
    }
}

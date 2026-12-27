//! 地震力に対する必要壁量。部位の面積あたりの重さを階ごとに集計して求める。
//!
//! 集計の仕方は2つ。実荷重を拾うときは、外壁、屋根、間仕切壁の重さを面の面積から求め、途中の値を丸めない。
//! 長方形と仮定するときは、床面積だけを使い、表計算ツールと同じ段で切り上げる。

use crate::floor_area::{FloorArea, meters};
use crate::{AI, KN_PER_WALL_CM, LW, PERIOD, Step, TOLERANCE, WEIGHT, ceil_text, step};
use bd_model::envelope::FloorUse;
use bd_model::seismic::{ActualWeights, Aggregation, INNER_WALL_HEIGHT, RectangleWeights, Weights};
use bd_model::units::{KnPerM2, SquareMeter, WallCm};
use bd_model::{Area, Building, Source};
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

/// 床面積。告示の後の改正([`bd_model::LATER_AMENDMENT`] と同じ文)と、天井の低い部分の扱いを確かめていない
const FLOOR_AREA: Source = Source {
    unverified: "令和6年告示第447号までの条文で確認。令和7年告示第976号による改正の内容は未確認。また、傾いた外壁の下など、天井の低い部分を床面積に入れる扱いは、法令や取扱基準で確かめていない",
    ..LW
};

/// 面の面積による集計について、根拠の資料で確かめられていない点
const FACES: &str = "内壁の重さを間仕切壁の面積から求めることと、外壁、屋根、間仕切壁の面積を階に分ける方法は、この資料に記載が見つからず、独自の解釈";

/// 長方形と仮定するとき。屋根と外壁の重さに、吹抜けの分は入らない
const VOID_BY_FLOOR: &str = "吹抜けのある階に床面積だけを使ってよいかは、この資料に記載が見つからない";

/// 床の仕様や積載が2種類以上あるとき。資料の式は1種類の (G4+P1)·Af2
const MIXED: &str =
    "仕様と積載の違う床の重さを、面積を掛けて合計することは、この資料に記載が見つからず、独自の解釈";

/// 1つの階の寸法。m と m²
#[derive(Debug, Clone, Copy, Default)]
struct Storey {
    /// 床面積
    area: f64,
    /// 階の床の高さでの、吹抜けの面積
    void: f64,
    height: f64,
    /// 階の部屋を囲む外壁の面積
    wall: f64,
    /// 階の上の小屋裏を囲む外壁(妻壁など)の面積
    gable: f64,
    /// 階の部屋か、その上の小屋裏を覆う屋根の面積
    roof: f64,
    /// 階の部屋の中にある間仕切壁の面積
    partition: f64,
    /// 小屋裏など、階の上の層より高い所にある間仕切壁の面積
    attic_partition: f64,
    /// 真上に上の階の部屋がなく、天井の上が小屋裏か屋根になる面積
    ceiling: f64,
}

/// 仕様と積載の組が同じ床の集まり
#[derive(Debug, Clone, Serialize)]
pub struct FloorLoad {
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

/// 1枚の面のうち、床として数える部分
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

/// 2階の床を、仕様と積載の組ごとにまとめる。順は、組が初めて現れた順。長方形と仮定するときは使わないので、空
pub(crate) fn floor_loads(b: &Building) -> Vec<FloorLoad> {
    let mut out: Vec<FloorLoad> = Vec::new();
    if b.loads.aggregation == Aggregation::Rectangle {
        return out;
    }
    let Some(found) = &b.enclosure else { return out };
    let layer = Some(b.storeys[1].lower_layer);
    for (space, f) in found.floors.iter().zip(&b.floors).filter(|(_, f)| b.layer_of(f.height) == layer) {
        // 下屋の小屋梁面には仕様も積載もない。床になる面で書かれていなければ、先に止めてある
        let spec = f.spec.as_ref().and_then(|c| b.floor_spec(&c.id));
        let live_load = f.live_load.as_ref().and_then(|c| b.live_load(&c.id));
        let (Some(spec), Some(live)) = (spec, live_load) else { continue };
        let part = FloorPart { id: f.id.clone(), area: space.area(FloorUse::Floor) };
        match out.iter_mut().find(|l| l.spec == spec.id && l.live_load == live.id) {
            Some(l) => l.floors.push(part),
            None => out.push(FloorLoad {
                spec: spec.id.clone(),
                live_load: live.id.clone(),
                weight: spec.weight,
                seismic: live.seismic,
                floors: vec![part],
            }),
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

/// 1階、2階が地震時に負担する重さの段の題名
const LOADED: &str = "地震時に負担する重さ Σwi";

/// 2階の床と積載の重さ
fn floor_weight(floors: &[FloorLoad], source: Source, steps: &mut Vec<Step>) -> f64 {
    let weight = floors.iter().map(|f| ((f.weight + f.seismic) * f.area()).0).sum::<f64>();
    let parts = floors.iter().map(|f| format!("({}+{})×{:.3}", f.weight.0, f.seismic.0, f.area().0));
    steps.push(
        step(
            "floor",
            "床と積載の重さ Wfi",
            "Σ(床 G4 + 積載 P1)·面積、仕様と積載の組ごと",
            parts.collect::<Vec<_>>().join(" + "),
            weight,
            format!("{} [kN]", ceil_text(weight, 2)),
            if floors.len() > 1 { Source { unverified: MIXED, ..source } } else { source },
        )
        .on(2),
    );
    weight
}

/// 1階、2階が地震時に負担する重さ。床面積に、床面積あたりの重さを掛ける。長方形と仮定するとき
fn weights_by_floor(whole: &RectangleWeights, storeys: [Storey; 2], steps: &mut Vec<Step>) -> [f64; 2] {
    let l = &whole.parts;
    let roof = (l.roof.0 + l.solar.0) * whole.roof_area_ratio + l.ceiling_insulation.0;
    steps.push(step(
        "roof",
        "屋根の床面積あたりの重さ gr",
        "(屋根 G1 + 太陽光 D2)·屋根面の面積の比 + 天井断熱材 D1",
        format!("({} + {})×{} + {}", l.roof.0, l.solar.0, whole.roof_area_ratio, l.ceiling_insulation.0),
        roof,
        format!("{} [kN/m²]", ceil_text(roof, 3)),
        TOOL,
    ));
    let [x, y] = PLAN;
    let up = |v: f64| round_up(v, WALL_UNIT);
    let walls = [0, 1].map(|i| {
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
        sum
    });

    // 2階の床面積を使う重さの集計だけが、吹抜けの扱いによる
    let source = if has_void(&storeys[1]) { Source { unverified: VOID_BY_FLOOR, ..TOOL } } else { TOOL };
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
            source,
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
            source,
        )
        .on(1),
    );
    [w1, w2]
}

/// 1階、2階が地震時に負担する重さ。外壁、屋根、間仕切壁は、面の面積に、面積あたりの重さを掛ける
fn weights_by_surfaces(
    whole: &ActualWeights,
    floors: &[FloorLoad],
    storeys: [Storey; 2],
    steps: &mut Vec<Step>,
) -> [f64; 2] {
    let source = Source { unverified: FACES, ..WEIGHT };
    let (l, partition) = (&whole.parts, whole.partition_wall.0);
    let roof = l.roof.0 + l.solar.0;
    let face =
        (l.outer_wall.0 + l.wall_insulation.0) * (1.0 - l.opening_ratio) + l.window.0 * l.opening_ratio;
    steps.push(step(
        "wall-unit",
        "外壁の面積あたりの重さ gw",
        &format!("(外壁 G2 + 断熱材 D3)·(1−w) + 窓 D4·w、w = 開口の比 {}", l.opening_ratio),
        format!(
            "({} + {})×(1−{}) + {}×{}",
            l.outer_wall.0, l.wall_insulation.0, l.opening_ratio, l.window.0, l.opening_ratio
        ),
        face,
        format!("{} [kN/m²]", ceil_text(face, 4)),
        WEIGHT,
    ));
    let mut area = |id, n, title, formula, value: f64| {
        let shown = format!("{value:.3}");
        steps.push(step(id, title, formula, shown, value, format!("{value:.2} [m²]"), source).on(n));
    };
    // 高い所から順に示す
    for (i, s) in storeys.iter().enumerate().rev() {
        let n = i + 1;
        area(
            "roof-area",
            n,
            "階の上の屋根の面積 Sri",
            "真上に階のない部屋か、その上の小屋裏を覆う屋根の面の面積。勾配なりの面積で、軒とけらばの出を含む",
            s.roof,
        );
        area(
            "ceiling",
            n,
            "上に部屋のない天井の面積 Sci",
            "屋内の範囲(吹抜けを含む)のうち、真上に上の階の屋内がない所の面積",
            s.ceiling,
        );
        area(
            "gable-area",
            n,
            "階の上の小屋裏を囲む外壁の面積 Sgi",
            "妻壁など、階の上の層より高い所の外壁。開口を除かない面積",
            s.gable,
        );
        area(
            "attic-partition-area",
            n,
            "階の上の小屋裏にある間仕切壁の面積 Sqi",
            "階の上の層より高い所の間仕切壁。開口を除かない面積",
            s.attic_partition,
        );
        area(
            "wall-area",
            n,
            "階を囲む外壁の面積 Swi",
            "階の部屋を囲む外壁の面の面積。開口を除かない面積",
            s.wall,
        );
        area(
            "partition-area",
            n,
            "階の間仕切壁の面積 Spi",
            "階の部屋の中にある間仕切壁の面の面積(片側から見た面積)。開口を除かない面積",
            s.partition,
        );
    }
    let mut weight = |id, i: usize, title, formula, substitution, value: f64| {
        let result = format!("{} [kN]", ceil_text(value, 2));
        steps.push(step(id, title, formula, substitution, value, result, source).on(i + 1));
        value
    };
    let insulation = l.ceiling_insulation.0;
    let [over1, over2] = [0, 1].map(|i| {
        let s = &storeys[i];
        weight(
            "over",
            i,
            "階の上の屋根と小屋裏の重さ Wri",
            "(G1 + D2)·Sri + D1·Sci + gw·Sgi + gp·Sqi、gp = 間仕切壁の面積あたりの重さ",
            format!(
                "{roof}×{:.3} + {insulation}×{:.3} + {face:.4}×{:.3} + {partition}×{:.3}",
                s.roof, s.ceiling, s.gable, s.attic_partition
            ),
            roof * s.roof + insulation * s.ceiling + face * s.gable + partition * s.attic_partition,
        )
    });
    let [walls1, walls2] = [0, 1].map(|i| {
        let s = &storeys[i];
        weight(
            "walls",
            i,
            "階の外壁と間仕切壁の重さ Wwi",
            "gw·Swi + gp·Spi",
            format!("{face:.4}×{:.3} + {partition}×{:.3}", s.wall, s.partition),
            face * s.wall + partition * s.partition,
        )
    });
    let floor = floor_weight(floors, WEIGHT, steps);
    let formula = "Wri + 0.5·Wwi + 上の階の (Σw + Wf + 0.5·Ww)。最上階では、上の階の分は 0";
    let mut loaded = |n, substitution, value: f64| {
        let result = format!("{} [kN]", ceil_text(value, 2));
        steps.push(step("weight", LOADED, formula, substitution, value, result, source).on(n));
        value
    };
    let w2 = loaded(2, format!("{over2:.3} + 0.5×{walls2:.3}"), over2 + 0.5 * walls2);
    let w1 = loaded(
        1,
        format!("{over1:.3} + 0.5×{walls1:.3} + ({w2:.3} + {floor:.3} + 0.5×{walls2:.3})"),
        over1 + 0.5 * walls1 + (w2 + floor + 0.5 * walls2),
    );
    [w1, w2]
}

fn has_void(s: &Storey) -> bool {
    // 升の面積の和なので、計算機の丸めの分は数えない
    s.void > 1e-4
}

/// 1階、2階の必要壁量と、そこまでの段。`height` は建築物の高さ m で、長方形と仮定するときは階の部分だけの高さ
fn calculate(
    weights: &Weights,
    areas: &[String; 2],
    floors: &[FloorLoad],
    co: f64,
    storeys: [Storey; 2],
    height: f64,
) -> (Vec<Step>, [f64; 2]) {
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
    let [w1, w2] = match weights {
        Weights::Actual(l) => weights_by_surfaces(l, floors, storeys, &mut steps),
        Weights::Rectangle(l) => weights_by_floor(l, storeys, &mut steps),
    };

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
        let exact = ai * co * w / (KN_PER_WALL_CM * a);
        let substitution = format!("{ai:.4}×{co}×{w:.3}/(0.0196×{a:.3})");
        let (lw, formula, substitution, result) = if rectangle {
            let lw = round_up(exact, 1.0);
            let formula = "Ai·Co·Σwi/(0.0196·Afi) を整数に切り上げ";
            (lw, formula, format!("{substitution} = {exact:.3}"), lw.to_string())
        } else {
            (exact, "Ai·Co·Σwi/(0.0196·Afi)", substitution, ceil_text(exact, 2))
        };
        steps.push(
            step(
                "lw",
                "床面積あたりの必要壁量 Lwi",
                formula,
                substitution,
                lw,
                format!("{result} [cm/m²]"),
                if rectangle { TOOL } else { LW },
            )
            .on(n),
        );
        let quantity = lw * a;
        steps.push(
            step(
                "seismic",
                "地震力に対する必要壁量",
                "Lwi·Afi",
                if rectangle { format!("{lw}×{a:.3}") } else { format!("{lw:.3}×{a:.3}") },
                quantity,
                format!("{} [cm]", ceil_text(quantity, 1)),
                LW,
            )
            .on(n),
        );
        quantity
    });
    (steps, required)
}

/// 床面積を長方形に分けて求める式
fn area_text(a: &FloorArea) -> String {
    let mut parts: Vec<String> = (a.parts.iter())
        .map(|r| {
            let [x, y] = r.size().map(meters);
            format!("{x}×{y}")
        })
        .collect();
    if a.has_rest() {
        parts.push(format!("({:.4})", a.rest.0));
    }
    parts.join(" + ")
}

/// 重さを集計する階の寸法
fn sizes(b: &Building) -> [Storey; 2] {
    let Some(found) = &b.enclosure else { return Default::default() };
    [0, 1].map(|i| {
        let s = &found.storeys[i];
        let ceiling = if i == 1 {
            s.floor.0 + s.void.0
        } else {
            Area::of([&b.indoor(0), &b.indoor(1)], |[here, above]| here && !above).area().0
        };
        Storey {
            area: s.floor.0,
            void: s.void.0,
            height: b.storey_height(i).0 / 1000.0,
            wall: s.wall.0,
            gable: s.gable.0,
            roof: s.roof.0,
            partition: s.partition.0,
            attic_partition: s.attic_partition.0,
            ceiling,
        }
    })
}

/// 地震力に対する必要壁量。結果は1階、2階の順。
pub(crate) fn required(
    b: &Building,
    areas: &[FloorArea; 2],
    floors: &[FloorLoad],
) -> (Vec<Step>, [WallCm; 2]) {
    let storeys = sizes(b);
    let height = match b.loads.aggregation {
        Aggregation::Actual => b.height.0,
        Aggregation::Rectangle => b.stack_height().0 / 1000.0,
    };
    let (steps, required) = calculate(
        &b.loads.weights,
        &areas.each_ref().map(area_text),
        floors,
        b.standard_shear_coefficient,
        storeys,
        height,
    );
    (steps, required.map(WallCm))
}

/// 重さと集計の前提
pub(crate) fn assumptions(b: &Building) -> Vec<String> {
    let mut v =
        vec!["荷重と開口の比は入力値です。仕様や形に合う値かどうかは設計者が確かめてください。".to_string()];
    v.push(match b.loads.aggregation {
        Aggregation::Actual => {
            "外壁と屋根の重さは、surfaces に書いた面の、勾配なりの面積から求めています。階の部屋を囲む外壁の重さは上下の階に半分ずつ、妻壁など小屋梁面の高さより上の外壁の重さは、その小屋裏を支える階にすべて入れています。外壁か屋根かの役割は、重さの違いにだけ使っています。".into()
        }
        Aggregation::Rectangle => {
            let [x, y] = PLAN;
            format!("地震力に対する必要壁量は、平面を {x} m × {y} m の長方形と仮定する、表計算ツールの方法で重さを集計しています。床と積載の重さは建物全体で1つの値を使い、床ごとに選んだ仕様と積載は使っていません。外皮から使うのは床面積だけで、外壁、屋根、間仕切壁の面の面積と、建築物の高さの入力値は使っていません。屋根面の面積の比(roof_area_ratio)が形に合う値かどうかは、設計者が確かめてください。固有周期に使う高さは、屋根の勾配によらず、屋根部分の高さの半分を {HALF_ROOF_HEIGHT} m と仮定しています。")
        }
    });
    let top = &b.layers[b.storeys[1].upper_layer].name;
    v.push(format!("層 {top} の面は小屋梁面とみなし、屋根と天井断熱材の重さだけを見込んでいます。小屋裏収納など、床や積載の重さがかかる使い方なら、必要壁量が小さく出るので使えません。"));
    let Some(found) = &b.enclosure else { return v };
    if b.loads.aggregation == Aggregation::Actual {
        v.push("間仕切壁の重さは、surfaces に役割を間仕切壁として書いた面だけから求め、外壁と同じ分け方で階に入れています。開口は除いていません。耐力壁(walls)の面材や筋かいの重さは、別には加えていないので、間仕切壁や外壁の重さの値に含めてください。外壁の室内側の仕上げは、外壁の重さに含めてください。".into());
        // 書き忘れと、間仕切壁のない階を区別できない
        let none: Vec<&str> =
            found.storeys.iter().filter(|s| !s.has_partition).map(|s| s.name.as_str()).collect();
        if !none.is_empty() {
            v.insert(0, format!("{} には間仕切壁が書かれていないので、その重さは 0 です。書き忘れなら、必要壁量が小さく出ています。surfaces に、役割が間仕切壁の面を書いてください。", none.join("、")));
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
    if let Some((ids, area)) = parts(b.storeys[1].lower_layer, FloorUse::UnderAttic) {
        v.push(format!("2階の床の層の面 {ids} のうち、2階の部屋とつながっていない {area:.2} m² は、下屋の小屋梁面とみなしています。2階の床面積に入れず、床と積載の重さも加えていません。"));
    }
    if has_void(&sizes(b)[1]) {
        let area = found.storeys[1].void.0;
        let weights = match b.loads.aggregation {
            Aggregation::Actual => "2階の床面積に入れず、まわりの外壁と上の屋根の重さは加えています。",
            Aggregation::Rectangle => {
                "2階の屋根と外壁の重さを床面積だけから求める、表計算ツールと同じ式なので、吹抜けの分の外壁と屋根の重さが抜けて、必要壁量が小さく出ます。加えて求めるときは、実荷重を拾う方法(actual)を使ってください。"
            }
        };
        v.push(format!("2階の屋内に、床のない所(吹抜け)が {area:.2} m² あります。{weights}吹抜けのまわりの床が力を伝えられるかと、2階分の高さの柱と壁は確かめていません。"));
    }
    let courtyard = |i| !Area::of([&b.indoor(i)], |[inside]| inside).holes().is_empty();
    if b.loads.aggregation == Aggregation::Rectangle && [0, 1].into_iter().any(courtyard) {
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
    use bd_model::seismic::PartWeights;

    /// 実物の表計算ツール(ver1.2)に同じ値を入れて得た結果と比べる。作り方は docs/verification.md
    #[test]
    fn rectangle_matches_the_published_tool() {
        let mut count = 0;
        for line in include_str!("../tests/spreadsheet.csv").lines().skip(1) {
            let c: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
            let kn = |i: usize| KnPerM2(c[i] / 1000.0);
            let parts = PartWeights {
                // ツールの屋根と太陽光の重さは、割増を済ませた床面積あたりの値
                opening_ratio: 0.09,
                roof: kn(5),
                solar: kn(6),
                ceiling_insulation: kn(7),
                outer_wall: kn(8),
                wall_insulation: kn(9),
                window: KnPerM2(0.4),
            };
            let weights = Weights::Rectangle(RectangleWeights {
                parts,
                roof_area_ratio: 1.0,
                inner_wall: KnPerM2(0.2),
                floor: KnPerM2(0.61),
                live: KnPerM2(0.6),
            });
            // 面の面積は使わない
            let none = f64::NAN;
            let storey = |area, height| Storey {
                area,
                void: 0.0,
                height,
                wall: none,
                gable: none,
                roof: none,
                partition: none,
                attic_partition: none,
                ceiling: none,
            };
            let (steps, _) = calculate(
                &weights,
                &Default::default(),
                &[],
                c[2],
                [storey(c[3], c[0]), storey(c[4], c[1])],
                c[0] + c[1],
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
            parts: vec![bd_model::Rectangle { low: point(0.0, 0.0), high: point(1000.0, 1820.25) }],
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

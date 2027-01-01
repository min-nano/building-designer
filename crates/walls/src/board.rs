//! 面材1面。材料ごとに1つの種類とし、張り方、厚さ、くぎかねじ、その間隔から、告示の表で倍率を決める。
//! 表の行は、1つの行に並ぶ材料をまとめたまま、告示の順に書く

use crate::infill::clear_bays;
use bd_model::wall::{Clause, Layer, Paper, Placement, Role, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{LATER_AMENDMENT, LineWidth, Source};
use std::sync::Arc;

pub const PLYWOOD: WallType = WallType { key: "plywood", read: |t| read(t, Material::Plywood) };
pub const STRUCTURAL_PANEL: WallType =
    WallType { key: "structural-panel", read: |t| read(t, Material::StructuralPanel) };
pub const STRUCTURAL_PARTICLEBOARD: WallType =
    WallType { key: "structural-particleboard", read: |t| read(t, Material::StructuralParticleboard) };
pub const STRUCTURAL_MDF: WallType =
    WallType { key: "structural-mdf", read: |t| read(t, Material::StructuralMdf) };
pub const PARTICLEBOARD: WallType =
    WallType { key: "particleboard", read: |t| read(t, Material::Particleboard) };
pub const HARDBOARD: WallType = WallType { key: "hardboard", read: |t| read(t, Material::Hardboard) };
pub const WOOD_CEMENT_BOARD: WallType =
    WallType { key: "wood-cement-board", read: |t| read(t, Material::WoodCementBoard) };
pub const MAGNESIUM_CARBONATE_BOARD: WallType =
    WallType { key: "magnesium-carbonate-board", read: |t| read(t, Material::MagnesiumCarbonateBoard) };
pub const PULP_CEMENT_BOARD: WallType =
    WallType { key: "pulp-cement-board", read: |t| read(t, Material::PulpCementBoard) };
pub const STRUCTURAL_GYPSUM_BOARD_A: WallType =
    WallType { key: "structural-gypsum-board-a", read: |t| read(t, Material::StructuralGypsumBoardA) };
pub const STRUCTURAL_GYPSUM_BOARD_B: WallType =
    WallType { key: "structural-gypsum-board-b", read: |t| read(t, Material::StructuralGypsumBoardB) };
pub const GYPSUM_BOARD: WallType = WallType { key: "gypsum-board", read: |t| read(t, Material::GypsumBoard) };
pub const REINFORCED_GYPSUM_BOARD: WallType =
    WallType { key: "reinforced-gypsum-board", read: |t| read(t, Material::ReinforcedGypsumBoard) };
pub const GYPSUM_LATH_BOARD: WallType =
    WallType { key: "gypsum-lath-board", read: |t| read(t, Material::GypsumLathBoard) };
pub const SHEATHING_BOARD: WallType =
    WallType { key: "sheathing-board", read: |t| read(t, Material::SheathingBoard) };
pub const LATH_SHEET: WallType = WallType { key: "lath-sheet", read: |t| read(t, Material::LathSheet) };

/// 告示の材料。規格の番号と年は docs/wall-types.md にある
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Material {
    Plywood,
    StructuralPanel,
    StructuralParticleboard,
    StructuralMdf,
    Particleboard,
    Hardboard,
    WoodCementBoard,
    MagnesiumCarbonateBoard,
    PulpCementBoard,
    StructuralGypsumBoardA,
    StructuralGypsumBoardB,
    GypsumBoard,
    ReinforcedGypsumBoard,
    GypsumLathBoard,
    SheathingBoard,
    LathSheet,
}
use Material::*;

impl Material {
    fn label(self) -> &'static str {
        match self {
            Plywood => "構造用合板",
            StructuralPanel => "構造用パネル",
            StructuralParticleboard => "構造用パーティクルボード",
            StructuralMdf => "構造用MDF",
            Particleboard => "パーティクルボード",
            Hardboard => "ハードボード",
            WoodCementBoard => "硬質木片セメント板",
            MagnesiumCarbonateBoard => "炭酸マグネシウム板",
            PulpCementBoard => "パルプセメント板",
            StructuralGypsumBoardA => "構造用せっこうボードA種",
            StructuralGypsumBoardB => "構造用せっこうボードB種",
            GypsumBoard => "せっこうボード",
            ReinforcedGypsumBoard => "強化せっこうボード",
            GypsumLathBoard => "せっこうラスボード",
            SheathingBoard => "シージングボード",
            LathSheet => "ラスシート",
        }
    }

    /// 入力では確かめられない、倍率の条件。計算書に必ず書く。
    /// 合板は、大壁で厚さが 7.5 mm に満たないときだけ、屋外に面する壁と湿潤になる壁に使えない
    fn condition(self, thickness: f64) -> Option<&'static str> {
        match self {
            Plywood if thickness < OUTDOOR_PLYWOOD => {
                Some("屋外・湿潤の壁では表面単板のフェノール樹脂加工などの耐候措置が必要")
            }
            StructuralGypsumBoardA | StructuralGypsumBoardB | GypsumBoard | ReinforcedGypsumBoard => {
                Some("屋外・湿潤の壁には使用不可")
            }
            GypsumLathBoard => Some("せっこうプラスター厚15以上塗り"),
            LathSheet => Some("角波亜鉛鉄板厚0.4以上・メタルラス厚0.6以上"),
            _ => None,
        }
    }
}

/// 屋外に面する壁や湿潤になる壁に、耐候措置なしで使える合板の厚さ(以上)mm
const OUTDOOR_PLYWOOD: f64 = 7.5;

/// 面材の納まり
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mount {
    /// 大壁。柱と横架材の外面に張る
    Outset,
    /// 大壁の胴縁仕様。柱と横架材に打った胴縁に張る
    OutsetFurring,
    /// 床勝ちの大壁。下端は、床下地材の上に打った受材に留める
    OutsetOnFloor,
    /// 真壁。柱と横架材に打った受材に張り、軸組の内側に納める
    Inset,
    /// 真壁の貫仕様。柱の間に通した貫に張る
    InsetNuki,
}

impl Mount {
    const ALL: [(&'static str, Mount, &'static str); 5] = [
        ("outset", Mount::Outset, "大壁"),
        ("outset-furring", Mount::OutsetFurring, "胴縁仕様の大壁"),
        ("outset-on-floor", Mount::OutsetOnFloor, "床勝ちの大壁"),
        ("inset", Mount::Inset, "真壁"),
        ("inset-nuki", Mount::InsetNuki, "貫仕様の真壁"),
    ];
    fn label(self) -> &'static str {
        Self::ALL.iter().find(|x| x.1 == self).map_or("", |x| x.2)
    }
    fn is_inset(self) -> bool {
        matches!(self, Mount::Inset | Mount::InsetNuki)
    }
}

/// 告示の表の1行。`spacing`(外周、その他)は以下 mm
struct Row {
    mount: Mount,
    /// 材料と、その厚さ(以上)mm。厚さの決まりがなければ 0
    materials: &'static [(Material, f64)],
    fasteners: &'static [&'static str],
    spacing: [f64; 2],
    multiplier: f64,
    /// 受材、胴縁、貫の条件。入力では確かめられないので、計算書に必ず書く
    backing: &'static str,
    title: &'static str,
}

const N50: &[&str] = &["N50", "NZ50"];
const CN50: &[&str] = &["CN50", "CNZ50"];
const GNF40: &[&str] = &["GNF40", "GNC40"];
const GNF40_SCREW: &[&str] = &["GNF40", "GNC40", "WSN", "DTSN"];
const GNF32_SCREW: &[&str] = &["GNF32", "GNC32", "WSN", "DTSN"];
/// 1枚の壁材の外周 75 mm、その他 150 mm
const DENSE: [f64; 2] = [75.0, 150.0];
const EVEN: [f64; 2] = [150.0, 150.0];

const BATTEN_120: &str = "受材 30×40以上 N75@120以下";
const BATTEN_200: &str = "受材 30×40以上 N75@200以下";
const BATTEN_300: &str = "受材 30×40以上 N75@300以下";
const WIDE_BATTEN_120: &str = "受材 30×60以上 N75@120以下";
const NUKI: &str = "貫 15×90以上@610以下 5本以上";
const FURRING: &str = "胴縁 15×45以上@310以下 N50";

/// 別表第二(い)欄の材料と厚さ。胴縁仕様(第一第三号)でも同じ材料を使う
const OUTSET_MATERIALS: &[(Material, f64)] = &[
    (StructuralParticleboard, 0.0),
    (StructuralMdf, 0.0),
    (Plywood, 5.0),
    (StructuralPanel, 0.0),
    (Particleboard, 12.0),
    (Hardboard, 5.0),
    (WoodCementBoard, 12.0),
    (MagnesiumCarbonateBoard, 12.0),
    (PulpCementBoard, 8.0),
    (StructuralGypsumBoardA, 12.0),
    (StructuralGypsumBoardB, 12.0),
    (GypsumBoard, 12.0),
    (ReinforcedGypsumBoard, 12.0),
    (SheathingBoard, 12.0),
    (LathSheet, 0.0),
];

#[rustfmt::skip]
const ROWS: &[Row] = &[
    Row { mount: Mount::Outset, materials: &[(StructuralParticleboard, 0.0), (StructuralMdf, 0.0)], fasteners: N50, spacing: DENSE, multiplier: 4.3,
          backing: "", title: "昭56建告1100号 別表第二(一)項" },
    Row { mount: Mount::Outset, materials: &[(Plywood, 9.0)], fasteners: CN50, spacing: DENSE, multiplier: 3.7,
          backing: "", title: "昭56建告1100号 別表第二(二)項" },
    Row { mount: Mount::Outset, materials: &[(StructuralPanel, 9.0)], fasteners: N50, spacing: DENSE, multiplier: 3.7,
          backing: "", title: "昭56建告1100号 別表第二(三)項" },
    Row { mount: Mount::Outset, materials: &[(Plywood, 5.0)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: "", title: "昭56建告1100号 別表第二(四)項" },
    Row { mount: Mount::Outset, materials: &[(Particleboard, 12.0), (StructuralParticleboard, 0.0), (StructuralMdf, 0.0), (StructuralPanel, 0.0)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: "", title: "昭56建告1100号 別表第二(五)項" },
    Row { mount: Mount::Outset, materials: &[(Hardboard, 5.0)], fasteners: N50, spacing: EVEN, multiplier: 2.0,
          backing: "", title: "昭56建告1100号 別表第二(六)項" },
    Row { mount: Mount::Outset, materials: &[(WoodCementBoard, 12.0)], fasteners: N50, spacing: EVEN, multiplier: 2.0,
          backing: "", title: "昭56建告1100号 別表第二(七)項" },
    Row { mount: Mount::Outset, materials: &[(MagnesiumCarbonateBoard, 12.0)], fasteners: GNF40, spacing: EVEN, multiplier: 2.0,
          backing: "", title: "昭56建告1100号 別表第二(八)項" },
    Row { mount: Mount::Outset, materials: &[(PulpCementBoard, 8.0)], fasteners: GNF40, spacing: EVEN, multiplier: 1.5,
          backing: "", title: "昭56建告1100号 別表第二(九)項" },
    Row { mount: Mount::Outset, materials: &[(StructuralGypsumBoardA, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.7,
          backing: "", title: "昭56建告1100号 別表第二(十)項" },
    Row { mount: Mount::Outset, materials: &[(StructuralGypsumBoardB, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.2,
          backing: "", title: "昭56建告1100号 別表第二(十一)項" },
    Row { mount: Mount::Outset, materials: &[(GypsumBoard, 12.0), (ReinforcedGypsumBoard, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 0.9,
          backing: "", title: "昭56建告1100号 別表第二(十二)項" },
    Row { mount: Mount::Outset, materials: &[(SheathingBoard, 12.0)], fasteners: &["SN40"], spacing: [100.0, 200.0], multiplier: 1.0,
          backing: "", title: "昭56建告1100号 別表第二(十三)項" },
    Row { mount: Mount::Outset, materials: &[(LathSheet, 0.0)], fasteners: &["N38", "NZ38"], spacing: EVEN, multiplier: 1.0,
          backing: "", title: "昭56建告1100号 別表第二(十四)項" },
    Row { mount: Mount::Inset, materials: &[(StructuralParticleboard, 0.0), (StructuralMdf, 0.0)], fasteners: N50, spacing: DENSE, multiplier: 4.0,
          backing: BATTEN_120, title: "昭56建告1100号 第一第四号、別表第三(一)項" },
    Row { mount: Mount::Inset, materials: &[(Plywood, 9.0)], fasteners: CN50, spacing: DENSE, multiplier: 3.3,
          backing: BATTEN_200, title: "昭56建告1100号 第一第四号、別表第三(二)項" },
    Row { mount: Mount::Inset, materials: &[(StructuralPanel, 9.0)], fasteners: N50, spacing: DENSE, multiplier: 3.3,
          backing: BATTEN_200, title: "昭56建告1100号 第一第四号、別表第三(三)項" },
    Row { mount: Mount::Inset, materials: &[(Plywood, 7.5)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(四)項" },
    Row { mount: Mount::Inset, materials: &[(Particleboard, 12.0), (StructuralPanel, 0.0)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(五)項" },
    Row { mount: Mount::Inset, materials: &[(StructuralParticleboard, 0.0), (StructuralMdf, 0.0)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(六)項" },
    Row { mount: Mount::Inset, materials: &[(GypsumLathBoard, 9.0)], fasteners: GNF32_SCREW, spacing: EVEN, multiplier: 1.5,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(七)項" },
    Row { mount: Mount::Inset, materials: &[(StructuralGypsumBoardA, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.5,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(八)項" },
    Row { mount: Mount::Inset, materials: &[(StructuralGypsumBoardB, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.3,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(九)項" },
    Row { mount: Mount::Inset, materials: &[(GypsumBoard, 12.0), (ReinforcedGypsumBoard, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.0,
          backing: BATTEN_300, title: "昭56建告1100号 第一第四号、別表第三(十)項" },
    Row { mount: Mount::InsetNuki, materials: &[(Plywood, 7.5)], fasteners: N50, spacing: EVEN, multiplier: 1.5,
          backing: NUKI, title: "昭56建告1100号 第一第五号、別表第三(四)項" },
    Row { mount: Mount::InsetNuki, materials: &[(Particleboard, 12.0), (StructuralPanel, 0.0)], fasteners: N50, spacing: EVEN, multiplier: 1.5,
          backing: NUKI, title: "昭56建告1100号 第一第五号、別表第三(五)項" },
    Row { mount: Mount::InsetNuki, materials: &[(GypsumLathBoard, 9.0)], fasteners: GNF32_SCREW, spacing: EVEN, multiplier: 1.0,
          backing: NUKI, title: "昭56建告1100号 第一第五号、別表第三(七)項" },
    Row { mount: Mount::InsetNuki, materials: &[(StructuralGypsumBoardA, 12.0)], fasteners: GNF32_SCREW, spacing: EVEN, multiplier: 0.8,
          backing: NUKI, title: "昭56建告1100号 第一第五号、別表第三(八)項" },
    Row { mount: Mount::InsetNuki, materials: &[(StructuralGypsumBoardB, 12.0)], fasteners: GNF32_SCREW, spacing: EVEN, multiplier: 0.7,
          backing: NUKI, title: "昭56建告1100号 第一第五号、別表第三(九)項" },
    Row { mount: Mount::InsetNuki, materials: &[(GypsumBoard, 12.0), (ReinforcedGypsumBoard, 12.0)], fasteners: GNF32_SCREW, spacing: EVEN, multiplier: 0.5,
          backing: NUKI, title: "昭56建告1100号 第一第五号、別表第三(十)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(StructuralParticleboard, 0.0), (StructuralMdf, 0.0)], fasteners: N50, spacing: DENSE, multiplier: 4.3,
          backing: WIDE_BATTEN_120, title: "昭56建告1100号 第一第六号、別表第四(一)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(Plywood, 9.0)], fasteners: CN50, spacing: DENSE, multiplier: 3.7,
          backing: WIDE_BATTEN_120, title: "昭56建告1100号 第一第六号、別表第四(二)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(StructuralPanel, 9.0)], fasteners: N50, spacing: DENSE, multiplier: 3.7,
          backing: WIDE_BATTEN_120, title: "昭56建告1100号 第一第六号、別表第四(三)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(Plywood, 5.0)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: BATTEN_200, title: "昭56建告1100号 第一第六号、別表第四(四)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(Particleboard, 12.0), (StructuralParticleboard, 0.0), (StructuralMdf, 0.0), (StructuralPanel, 0.0)], fasteners: N50, spacing: EVEN, multiplier: 2.5,
          backing: BATTEN_200, title: "昭56建告1100号 第一第六号、別表第四(五)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(StructuralGypsumBoardA, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.6,
          backing: BATTEN_300, title: "昭56建告1100号 第一第六号、別表第四(六)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(StructuralGypsumBoardB, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 1.0,
          backing: BATTEN_300, title: "昭56建告1100号 第一第六号、別表第四(七)項" },
    Row { mount: Mount::OutsetOnFloor, materials: &[(GypsumBoard, 12.0), (ReinforcedGypsumBoard, 12.0)], fasteners: GNF40_SCREW, spacing: EVEN, multiplier: 0.9,
          backing: BATTEN_300, title: "昭56建告1100号 第一第六号、別表第四(八)項" },
    Row { mount: Mount::OutsetFurring, materials: OUTSET_MATERIALS, fasteners: &["N32", "NZ32"], spacing: EVEN, multiplier: 0.5,
          backing: FURRING, title: "昭56建告1100号 第一第三号、第二第三号" },
];

/// 立体と図に描く、胴縁と貫の厚さ mm(告示の下限)
const FURRING_THICKNESS: f64 = 15.0;
const NUKI_THICKNESS: f64 = 15.0;

/// 大壁の輪郭の線。太いと中の空きが見えなくなる
const OUTLINE: LineWidth = LineWidth::Fine;

/// 真壁の内側に並べる点の、壁に沿う幅と間隔の目安 mm(紙の上)
const DOT: f64 = 0.2;
const DOT_PITCH: f64 = 1.6;

/// 帯の片側に、小さい点を等間隔に付けた形。両端は間隔の半分だけ空ける。
/// `levels` は、平らな側、点の付け根、点の先
fn dotted([a, b]: [f64; 2], [dot, pitch]: [f64; 2], [flat, base, tip]: [f64; 3]) -> Shape {
    let count = ((b - a) / pitch).round().max(1.0) as usize;
    let dots = (0..count).flat_map(|i| {
        let center = a + (b - a) * (i as f64 + 0.5) / count as f64;
        let (low, high) = (center - dot / 2.0, center + dot / 2.0);
        [[low, base], [low, tip], [high, tip], [high, base]]
    });
    Shape::Fill([[b, base], [b, flat], [a, flat], [a, base]].into_iter().chain(dots).collect())
}

struct Board {
    material: Material,
    thickness: f64,
    fastener: String,
    /// くぎかねじの間隔 mm(外周、その他)
    spacing: [f64; 2],
    row: &'static Row,
}

fn read(t: &SpecInput, material: Material) -> Option<Arc<dyn WallElement>> {
    // 足りない項目を一度に知らせるため、先にすべて読む
    let mount = t.string("mount").and_then(|m| {
        let found = Mount::ALL.iter().find(|x| x.0 == m).map(|x| x.1);
        if found.is_none() {
            let known = Mount::ALL.map(|(key, _, label)| format!("\"{key}\"({label})")).join("、");
            t.error("mount", &format!("{known} のどれかで書いてください"));
        }
        found
    });
    let (thickness, fastener) = (t.number("thickness", 1.0..=100.0), t.string("nail"));
    let spacing = t.size("spacing", 10.0..=1_000.0);
    let (mount, thickness, fastener, spacing) = (mount?, thickness?, fastener?, spacing?);
    let Some(row) = find(material, mount, thickness, &fastener, spacing) else {
        t.error("type", &not_found(material, mount));
        return None;
    };
    Some(Arc::new(Board { material, thickness, fastener, spacing, row }))
}

/// 条件に合う行のうち、倍率がいちばん大きいもの(別表第二〜第四の備考による)
fn find(
    material: Material,
    mount: Mount,
    thickness: f64,
    fastener: &str,
    spacing: [f64; 2],
) -> Option<&'static Row> {
    let fits = |r: &&Row| {
        r.mount == mount
            && r.materials.iter().any(|(m, least)| *m == material && thickness >= *least)
            && r.fasteners.contains(&fastener)
            && spacing[0] <= r.spacing[0]
            && spacing[1] <= r.spacing[1]
    };
    ROWS.iter().filter(fits).max_by(|a, b| a.multiplier.total_cmp(&b.multiplier))
}

/// 表にある組み合わせを並べた、誤りの文
fn not_found(material: Material, mount: Mount) -> String {
    let (name, how) = (material.label(), mount.label());
    let rows = ROWS.iter().filter(|r| r.mount == mount);
    let options: Vec<String> = rows
        .filter_map(|r| {
            let (_, least) = r.materials.iter().find(|(m, _)| *m == material)?;
            let thickness = if *least > 0.0 { format!("厚さ {least} mm 以上、") } else { String::new() };
            let [edge, inner] = r.spacing;
            let nails = r.fasteners.join("・");
            Some(format!("{nails} は{thickness}間隔が外周 {edge}・その他 {inner} mm 以下"))
        })
        .collect();
    if options.is_empty() {
        format!("告示の表に、{name}の{how}はありません。mount を確かめてください")
    } else {
        format!(
            "告示の表に、この厚さ、くぎ、間隔の{name}({how})はありません。{}にしてください",
            options.join("、")
        )
    }
}

impl std::fmt::Debug for Board {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

impl WallElement for Board {
    fn name(&self) -> String {
        let [edge, inner] = self.spacing;
        let spacing = if edge == inner { format!("{edge}") } else { format!("外周{edge}・他{inner}") };
        let mut notes = vec![self.row.mount.label().to_string(), format!("{}@{spacing}", self.fastener)];
        notes.extend((!self.row.backing.is_empty()).then(|| self.row.backing.to_string()));
        notes.extend(self.material.condition(self.thickness).map(str::to_string));
        format!("{} {}mm({})", self.material.label(), self.thickness, notes.join("、"))
    }
    fn multiplier(&self) -> Option<f64> {
        Some(self.row.multiplier)
    }
    fn source(&self) -> Source {
        Source { title: self.row.title, checked_on: "2027-01-01", unverified: LATER_AMENDMENT }
    }
    fn layer(&self) -> Layer {
        Layer::Face
    }
    fn clause(&self) -> Option<Clause> {
        Some(match self.row.mount {
            Mount::Outset | Mount::OutsetFurring => Clause::Sheathing,
            Mount::OutsetOnFloor | Mount::Inset | Mount::InsetNuki => Clause::BattenedSheathing,
        })
    }
    fn restrains_columns(&self) -> bool {
        true
    }
    /// 大壁は柱の外側に通し、中を塗らない四角で描く。柱の側は線の外側を柱の面に合わせ、
    /// 線と線の間の空きを実際の厚さにする。胴縁仕様は、柱との間に胴縁の厚さの空きを取る。
    /// 真壁は柱の間に納め、実際の厚さで塗る。表を柱の面にそろえ、受材か貫のある内側に、
    /// 小さい点を並べて凹凸を付ける
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        let (face, thickness) = (paper.column(at.column_width) / 2.0, paper.thickness(self.thickness));
        if !self.row.mount.is_inset() {
            let line = paper.line(OUTLINE);
            let end = line / 2.0 / paper.length(at.length);
            let gap = if self.row.mount == Mount::OutsetFurring {
                paper.thickness(FURRING_THICKNESS) + line
            } else {
                0.0
            };
            let (low, high) = (face + gap + line / 2.0, face + gap + line * 1.5 + thickness);
            let corners = vec![[end, low], [1.0 - end, low], [1.0 - end, high], [end, high]];
            return vec![Shape::Polygon(OUTLINE, corners)];
        }
        let sizes = [DOT, DOT_PITCH].map(|v| v / paper.length(1.0) / at.length);
        let base = face - thickness;
        let tip = base - thickness;
        clear_bays(at, paper).into_iter().map(|ends| dotted(ends, sizes, [face, base, tip])).collect()
    }
    /// 大壁は上下の横架材の天端から天端まで、真壁は横架材の内法に入れる。床勝ちの大壁も、
    /// 床下地材の厚さが入力にないので、下の横架材の天端からとする
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let board = |[s0, s1]: [f64; 2], [z0, z1]: [f64; 2], offset| {
            let z = (z0 + z1) / 2.0;
            Solid {
                role: Role::Panel,
                from: [s0, z],
                to: [s1, z],
                thickness: self.thickness,
                depth: z1 - z0,
                offset,
            }
        };
        let gap = match self.row.mount {
            Mount::OutsetFurring => FURRING_THICKNESS,
            _ => 0.0,
        };
        let offset = match self.row.mount {
            // 表は柱の面にそろえる
            Mount::Inset => (at.column_width - self.thickness) / 2.0,
            // 貫は柱の芯に通し、その面に張る
            Mount::InsetNuki => (NUKI_THICKNESS + self.thickness) / 2.0,
            _ => (at.column_width + self.thickness) / 2.0 + gap,
        };
        if self.row.mount.is_inset() {
            at.bays.iter().map(|bay| board(*bay, at.clear, offset)).collect()
        } else {
            vec![board([0.0, at.length], at.beam_tops, offset)]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plywood(mount: Mount, thickness: f64) -> Board {
        let row = find(Plywood, mount, thickness, "N50", EVEN).unwrap();
        Board { material: Plywood, thickness, fastener: "N50".into(), spacing: EVEN, row }
    }

    /// 告示の倍率の欄を、材料、張り方ごとに書き写した表。コードの表とは別に書いた。
    /// 数字は、厚さの下限、最大の間隔(外周、その他)のときの倍率。なければ 0
    #[test]
    fn every_material_follows_the_tables() {
        let mounts = [Mount::Outset, Mount::OutsetOnFloor, Mount::Inset, Mount::InsetNuki];
        for (material, least, nails, spacing, expected) in [
            (StructuralParticleboard, 1.0, ["N50"; 4], DENSE, [4.3, 4.3, 4.0, 0.0]),
            (StructuralMdf, 1.0, ["NZ50"; 4], DENSE, [4.3, 4.3, 4.0, 0.0]),
            (StructuralParticleboard, 1.0, ["N50"; 4], EVEN, [2.5, 2.5, 2.5, 0.0]),
            (StructuralMdf, 1.0, ["N50"; 4], EVEN, [2.5, 2.5, 2.5, 0.0]),
            (Plywood, 9.0, ["CN50"; 4], DENSE, [3.7, 3.7, 3.3, 0.0]),
            (StructuralPanel, 9.0, ["N50"; 4], DENSE, [3.7, 3.7, 3.3, 1.5]),
            (StructuralPanel, 1.0, ["N50"; 4], DENSE, [2.5, 2.5, 2.5, 1.5]),
            (Plywood, 7.5, ["N50"; 4], EVEN, [2.5, 2.5, 2.5, 1.5]),
            (Plywood, 5.0, ["N50"; 4], EVEN, [2.5, 2.5, 0.0, 0.0]),
            (Particleboard, 12.0, ["N50"; 4], EVEN, [2.5, 2.5, 2.5, 1.5]),
            (Hardboard, 5.0, ["N50"; 4], EVEN, [2.0, 0.0, 0.0, 0.0]),
            (WoodCementBoard, 12.0, ["N50"; 4], EVEN, [2.0, 0.0, 0.0, 0.0]),
            (MagnesiumCarbonateBoard, 12.0, ["GNF40"; 4], EVEN, [2.0, 0.0, 0.0, 0.0]),
            (PulpCementBoard, 8.0, ["GNC40"; 4], EVEN, [1.5, 0.0, 0.0, 0.0]),
            (StructuralGypsumBoardA, 12.0, ["GNF40", "WSN", "GNC40", "GNF32"], EVEN, [1.7, 1.6, 1.5, 0.8]),
            (StructuralGypsumBoardB, 12.0, ["GNF40", "WSN", "DTSN", "GNC32"], EVEN, [1.2, 1.0, 1.3, 0.7]),
            (GypsumBoard, 12.0, ["GNF40", "WSN", "GNC40", "WSN"], EVEN, [0.9, 0.9, 1.0, 0.5]),
            (ReinforcedGypsumBoard, 12.0, ["DTSN"; 4], EVEN, [0.9, 0.9, 1.0, 0.5]),
            (GypsumLathBoard, 9.0, ["GNF32"; 4], EVEN, [0.0, 0.0, 1.5, 1.0]),
            (SheathingBoard, 12.0, ["SN40"; 4], [100.0, 200.0], [1.0, 0.0, 0.0, 0.0]),
            (LathSheet, 1.0, ["N38"; 4], EVEN, [1.0, 0.0, 0.0, 0.0]),
        ] {
            let of = |mount, nail, thickness, spacing| {
                find(material, mount, thickness, nail, spacing).map_or(0.0, |r| r.multiplier)
            };
            for ((mount, nail), expected) in mounts.into_iter().zip(nails).zip(expected) {
                let wide = [spacing[0], spacing[1] + 1.0];
                assert_eq!(of(mount, nail, least, spacing), expected, "{material:?} {mount:?}");
                assert_eq!(of(mount, nail, least, wide), 0.0, "{material:?} {mount:?}");
            }
            // 胴縁仕様は、別表第二の材料ならどれも 0.5
            let furring = if material == GypsumLathBoard { 0.0 } else { 0.5 };
            assert_eq!(of(Mount::OutsetFurring, "N32", least, EVEN), furring, "{material:?}");
            if least > 1.0 && ![Plywood, StructuralPanel].contains(&material) {
                assert!(mounts.iter().zip(nails).all(|(m, n)| of(*m, n, least - 0.1, spacing) == 0.0));
            }
        }
        // 貫に張るせっこうボードには、GNF40 は使えない
        assert!(find(GypsumBoard, Mount::InsetNuki, 12.0, "GNF40", EVEN).is_none());
    }

    #[test]
    fn says_what_the_input_cannot_show() {
        let name = |material, mount, thickness, nail: &str| {
            let row = find(material, mount, thickness, nail, EVEN).unwrap();
            Board { material, thickness, fastener: nail.into(), spacing: EVEN, row }.name()
        };
        assert!(name(Plywood, Mount::Outset, 5.5, "N50").contains("耐候措置"));
        assert!(!name(Plywood, Mount::Outset, 7.5, "N50").contains("耐候措置"));
        assert!(name(GypsumBoard, Mount::Outset, 12.5, "GNF40").contains("屋外・湿潤の壁には使用不可"));
        assert!(name(GypsumLathBoard, Mount::InsetNuki, 9.0, "WSN").contains("貫 15×90以上"));
        assert!(not_found(GypsumLathBoard, Mount::Outset).contains("せっこうラスボードの大壁はありません"));
    }

    #[test]
    fn follows_the_table() {
        let of = |t, nail, spacing| find(Plywood, Mount::Outset, t, nail, spacing).map(|r| r.multiplier);
        assert_eq!(of(9.0, "CN50", [75.0, 150.0]), Some(3.7));
        assert_eq!(of(12.0, "CNZ50", [75.0, 100.0]), Some(3.7));
        assert_eq!(of(9.0, "N50", [150.0, 150.0]), Some(2.5));
        // 間隔を詰めても、N50 の行は 2.5 だけ
        assert_eq!(of(9.0, "N50", [75.0, 150.0]), Some(2.5));
        assert_eq!(of(7.5, "NZ50", [150.0, 150.0]), Some(2.5));
        // 表にない組み合わせを、近い行で代わりにしない
        assert_eq!(of(9.0, "CN50", [150.0, 150.0]), None);
        assert_eq!(of(7.5, "CN50", [75.0, 150.0]), None);
        assert_eq!(of(9.0, "N50", [150.0, 200.0]), None);
        assert_eq!(of(5.0, "N50", [150.0, 150.0]), Some(2.5));
        assert_eq!(of(4.9, "N50", [150.0, 150.0]), None);
        assert_eq!(of(9.0, "N38", [150.0, 150.0]), None);
        let of = |t, nail, spacing| {
            find(Plywood, Mount::Inset, t, nail, spacing).map(|r| (r.multiplier, r.backing))
        };
        assert_eq!(of(9.0, "CN50", [75.0, 150.0]), Some((3.3, BATTEN_200)));
        assert_eq!(of(7.5, "N50", [150.0, 150.0]), Some((2.5, BATTEN_300)));
        assert_eq!(of(9.0, "CN50", [150.0, 150.0]), None);
    }

    #[test]
    fn boards_are_drawn_to_scale_but_never_thinner_than_a_fine_line() {
        let range = |mount, thickness, scale: f64| {
            let board = plywood(mount, thickness);
            board.symbol(&Placement::sample(), &Paper::new(1.0 / scale, 1.0))[0].extent()
        };
        let near = |[a, b]: [f64; 2], low: f64, high: f64| {
            assert!((a - low).abs() < 1e-9 && (b - high).abs() < 1e-9, "{a} {b}");
        };
        // 大壁は、厚さの両側に 0.18 mm の線が付く。105 mm 角の柱の面は 1/50 で 1.05 mm、1/100 で 0.525 mm
        near(range(Mount::Outset, 9.0, 50.0), 1.05, 1.59);
        near(range(Mount::Outset, 12.0, 50.0), 1.05, 1.65);
        near(range(Mount::Inset, 12.0, 50.0), 0.57, 1.05);
        near(range(Mount::Outset, 9.0, 100.0), 0.525, 1.065);
        near(range(Mount::Outset, 12.0, 100.0), 0.525, 1.065);
        // 柱を下限の 1 mm で描く縮尺では、面材もその面に合わせる
        near(range(Mount::Inset, 9.0, 200.0), 0.14, 0.5);
    }

    #[test]
    fn the_inner_side_of_an_inset_board_is_dotted() {
        let points = |length| match dotted([0.0, length], [0.5, 1.0], [3.0, 2.0, 1.0]) {
            Shape::Fill(points) => points,
            _ => unreachable!(),
        };
        // 点3つ。両端は間隔の半分だけ空く
        let p = points(3.0);
        assert_eq!(p.len(), 4 + 4 * 3);
        assert_eq!(p[4..8], [[0.25, 2.0], [0.25, 1.0], [0.75, 1.0], [0.75, 2.0]]);
        assert_eq!(p[15], [2.75, 2.0]);
        // 短い壁でも点は1つ付く
        assert_eq!(points(0.4).len(), 8);
    }

    #[test]
    fn an_inset_board_stops_at_every_column() {
        let board = plywood(Mount::Inset, 9.0);
        let at = Placement {
            length: 1_820.0,
            inner: [52.5, 1_767.5],
            bays: vec![[52.5, 857.5], [962.5, 1_767.5]],
            ..Placement::sample()
        };
        let solids = board.solids(&at);
        assert_eq!(board.symbol(&at, &Paper::new(0.02, 1.0)).len(), 2);
        assert_eq!((solids.len(), solids[1].from[0], solids[1].offset), (2, 962.5, 48.0));
        assert_eq!(
            [solids[0].from[1] - solids[0].depth / 2.0, solids[0].from[1] + solids[0].depth / 2.0],
            at.clear
        );
    }
}

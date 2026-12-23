//! 構造用合板1面(大壁)

use bd_model::wall::{Layer, Placement, Role, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{LATER_AMENDMENT, LineWidth, Source};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "plywood", read };

const fn source(title: &'static str) -> Source {
    Source { title, checked_on: "2026-12-23", unverified: LATER_AMENDMENT }
}

/// 告示の表の1行。`thickness` は以上、`spacing`(外周、その他)は以下 mm
struct Row {
    nails: [&'static str; 2],
    thickness: f64,
    spacing: [f64; 2],
    multiplier: f64,
    source: Source,
}

/// 昭56建告1100号 別表第二の構造用合板。倍率の大きい順。
/// (四)項は 5 mm 以上だが、屋外に面する壁などでは 7.5 mm 以上がいる。
/// 屋外かどうかは入力にないので、どちらでも使える 7.5 mm 以上だけを扱う
const ROWS: [Row; 2] = [
    Row {
        nails: ["CN50", "CNZ50"],
        thickness: 9.0,
        spacing: [75.0, 150.0],
        multiplier: 3.7,
        source: source("昭56建告1100号 別表第二(二)項"),
    },
    Row {
        nails: ["N50", "NZ50"],
        thickness: 7.5,
        spacing: [150.0, 150.0],
        multiplier: 2.5,
        source: source("昭56建告1100号 別表第二(四)項"),
    },
];

struct Plywood {
    thickness: f64,
    nail: String,
    /// くぎの間隔 mm(外周、その他)
    spacing: [f64; 2],
    row: &'static Row,
}

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    // 足りない項目を一度に知らせるため、先にすべて読む
    let (thickness, nail) = (t.number("thickness", 1.0..=100.0), t.string("nail"));
    let spacing = t.size("spacing", 10.0..=1_000.0);
    let (thickness, nail, spacing) = (thickness?, nail?, spacing?);
    let Some(row) = find(thickness, &nail, spacing) else {
        t.error(
            "type",
            "告示の表に、この厚さとくぎの構造用合板はありません。\
             CN50・CNZ50 は 9 mm 以上で間隔が外周 75・その他 150 mm 以下、\
             N50・NZ50 は 7.5 mm 以上で 150 mm 以下にしてください",
        );
        return None;
    };
    Some(Arc::new(Plywood { thickness, nail, spacing, row }))
}

fn find(thickness: f64, nail: &str, spacing: [f64; 2]) -> Option<&'static Row> {
    ROWS.iter().find(|r| {
        r.nails.contains(&nail)
            && thickness >= r.thickness
            && spacing[0] <= r.spacing[0]
            && spacing[1] <= r.spacing[1]
    })
}

impl std::fmt::Debug for Plywood {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

impl WallElement for Plywood {
    fn name(&self) -> String {
        let [edge, inner] = self.spacing;
        let spacing = if edge == inner { format!("{edge}") } else { format!("外周{edge}・他{inner}") };
        format!("構造用合板 {}mm(大壁、{}@{spacing})", self.thickness, self.nail)
    }
    fn multiplier(&self) -> f64 {
        self.row.multiplier
    }
    fn source(&self) -> Source {
        self.row.source
    }
    fn layer(&self) -> Layer {
        Layer::Face
    }
    fn combines_by_notification(&self) -> bool {
        true
    }
    /// 張る側に寄せた線
    fn symbol(&self, _: &Placement, _: f64) -> Vec<Shape> {
        vec![Shape::Line(LineWidth::ExtraThick, vec![[0.0, 0.6], [1.0, 0.6]])]
    }
    /// 上下の横架材の天端から天端まで、柱の外面に張る
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let [z0, z1] = at.beam_tops;
        let z = (z0 + z1) / 2.0;
        vec![Solid {
            role: Role::Panel,
            from: [0.0, z],
            to: [at.length, z],
            thickness: self.thickness,
            depth: z1 - z0,
            offset: (at.column_width + self.thickness) / 2.0,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_table() {
        let of = |t, nail, spacing| find(t, nail, spacing).map(|r| r.multiplier);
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
        assert_eq!(of(5.5, "N50", [150.0, 150.0]), None);
        assert_eq!(of(9.0, "N38", [150.0, 150.0]), None);
    }
}

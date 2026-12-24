//! 構造用合板1面。柱の外面に張る大壁と、柱の間に納める真壁(受材)がある

use bd_model::wall::{Layer, Paper, Placement, Role, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{LATER_AMENDMENT, Source};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "plywood", read };

const fn source(title: &'static str) -> Source {
    Source { title, checked_on: "2026-12-24", unverified: LATER_AMENDMENT }
}

/// 面材の納まり
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mount {
    /// 大壁。柱と横架材の外面に張る
    Outset,
    /// 真壁。柱と横架材に打った受材に張り、軸組の内側に納める
    Inset,
}

/// 告示の表の1行。`thickness` は以上、`spacing`(外周、その他)は以下 mm
struct Row {
    mount: Mount,
    nails: [&'static str; 2],
    thickness: f64,
    spacing: [f64; 2],
    multiplier: f64,
    /// 受材を留めるくぎ(N75・NZ75)の間隔の上限 mm。真壁だけにある
    batten: Option<u32>,
    source: Source,
}

/// 昭56建告1100号 別表第二(大壁)と別表第三(真壁の受材仕様)の構造用合板。
/// (四)項は 5 mm 以上だが、屋外に面する壁などでは 7.5 mm 以上がいる。
/// 屋外かどうかは入力にないので、どちらでも使える 7.5 mm 以上だけを扱う。
/// 真壁の貫仕様(第一第五号)と、床下地材の上から打つ受け材の仕様(同第六号)は扱わない
const ROWS: [Row; 4] = [
    Row {
        mount: Mount::Outset,
        nails: ["CN50", "CNZ50"],
        thickness: 9.0,
        spacing: [75.0, 150.0],
        multiplier: 3.7,
        batten: None,
        source: source("昭56建告1100号 別表第二(二)項"),
    },
    Row {
        mount: Mount::Outset,
        nails: ["N50", "NZ50"],
        thickness: 7.5,
        spacing: [150.0, 150.0],
        multiplier: 2.5,
        batten: None,
        source: source("昭56建告1100号 別表第二(四)項"),
    },
    Row {
        mount: Mount::Inset,
        nails: ["CN50", "CNZ50"],
        thickness: 9.0,
        spacing: [75.0, 150.0],
        multiplier: 3.3,
        batten: Some(200),
        source: source("昭56建告1100号 第一第四号、別表第三(二)項"),
    },
    Row {
        mount: Mount::Inset,
        nails: ["N50", "NZ50"],
        thickness: 7.5,
        spacing: [150.0, 150.0],
        multiplier: 2.5,
        batten: Some(300),
        source: source("昭56建告1100号 第一第四号、別表第三(四)項"),
    },
];

/// 真壁の内側の凹凸の、山と谷それぞれの幅の目安 mm(紙の上)
const NOTCH: f64 = 1.0;

/// 帯の片側に、同じ幅の山と谷を並べた形。両端は山にし、谷の幅は `notch` に近い値で割り切る。
/// `levels` は、平らな側、谷の底、山の先
fn comb([a, b]: [f64; 2], notch: f64, [flat, valley, peak]: [f64; 3]) -> Shape {
    let peaks = (((b - a) / notch + 1.0) / 2.0).round().max(1.0) as usize;
    let steps = 2 * peaks - 1;
    let along = |i: usize| a + (b - a) * i as f64 / steps as f64;
    let teeth = (0..steps).flat_map(|i| {
        let level = if i % 2 == 0 { peak } else { valley };
        [[along(i), level], [along(i + 1), level]]
    });
    Shape::Fill([[b, flat], [a, flat]].into_iter().chain(teeth).collect())
}

struct Plywood {
    thickness: f64,
    nail: String,
    /// くぎの間隔 mm(外周、その他)
    spacing: [f64; 2],
    row: &'static Row,
}

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    // 足りない項目を一度に知らせるため、先にすべて読む
    let mount = t.string("mount").and_then(|m| match m.as_str() {
        "outset" => Some(Mount::Outset),
        "inset" => Some(Mount::Inset),
        _ => {
            t.error("mount", "\"outset\"(大壁)か \"inset\"(真壁)で書いてください");
            None
        }
    });
    let (thickness, nail) = (t.number("thickness", 1.0..=100.0), t.string("nail"));
    let spacing = t.size("spacing", 10.0..=1_000.0);
    let (mount, thickness, nail, spacing) = (mount?, thickness?, nail?, spacing?);
    let Some(row) = find(mount, thickness, &nail, spacing) else {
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

fn find(mount: Mount, thickness: f64, nail: &str, spacing: [f64; 2]) -> Option<&'static Row> {
    ROWS.iter().find(|r| {
        r.mount == mount
            && r.nails.contains(&nail)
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
        let (mount, batten) = match self.row.batten {
            None => ("大壁", String::new()),
            // 倍率の条件なので、計算書に必ず書く
            Some(max) => ("真壁", format!("、受材 30×40以上 N75@{max}以下")),
        };
        format!("構造用合板 {}mm({mount}、{}@{spacing}{batten})", self.thickness, self.nail)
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
    /// 実際の厚さの塗りつぶし。大壁は柱の外側に通し、真壁は柱の間に納める。
    /// 真壁は表を柱の面にそろえ、受材のある内側に、同じ太さの点線を重ねて凹凸を付ける
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        let (face, thickness) = (paper.column(at.column_width) / 2.0, paper.thickness(self.thickness));
        let strip = |[s0, s1]: [f64; 2], [low, high]: [f64; 2]| {
            let (a, b) = (s0 / at.length, s1 / at.length);
            Shape::Fill(vec![[a, low], [b, low], [b, high], [a, high]])
        };
        match self.row.mount {
            Mount::Outset => vec![strip([0.0, at.length], [face, face + thickness])],
            Mount::Inset => {
                // 下限の大きさで描く柱に重ならないように、太った分だけ端を縮める
                let width = at.column_width;
                let grown = (paper.column(width) - paper.length(width)) / 2.0 / paper.length(1.0);
                let clear = |[a, b]: [f64; 2]| [a + grown, b - grown];
                let notch = NOTCH / paper.length(1.0);
                at.bays
                    .iter()
                    .map(|bay| {
                        let ends = clear(*bay).map(|s| s / at.length);
                        comb(ends, notch / at.length, [face, face - thickness, face - 2.0 * thickness])
                    })
                    .collect()
            }
        }
    }
    /// 大壁は上下の横架材の天端から天端まで、真壁は横架材の内法に入れる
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
        match self.row.mount {
            Mount::Outset => {
                vec![board([0.0, at.length], at.beam_tops, (at.column_width + self.thickness) / 2.0)]
            }
            // 表は柱の面にそろえる
            Mount::Inset => {
                let offset = (at.column_width - self.thickness) / 2.0;
                at.bays.iter().map(|bay| board(*bay, at.clear, offset)).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_table() {
        let of = |t, nail, spacing| find(Mount::Outset, t, nail, spacing).map(|r| r.multiplier);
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
        let of = |t, nail, spacing| find(Mount::Inset, t, nail, spacing).map(|r| (r.multiplier, r.batten));
        assert_eq!(of(9.0, "CN50", [75.0, 150.0]), Some((3.3, Some(200))));
        assert_eq!(of(7.5, "N50", [150.0, 150.0]), Some((2.5, Some(300))));
        assert_eq!(of(9.0, "CN50", [150.0, 150.0]), None);
    }

    #[test]
    fn boards_are_drawn_to_scale_but_never_thinner_than_a_fine_line() {
        let range = |mount, thickness, scale: f64| {
            let row = ROWS.iter().find(|r| r.mount == mount).unwrap();
            let board = Plywood { thickness, nail: "CN50".into(), spacing: [75.0, 150.0], row };
            board.symbol(&Placement::sample(), &Paper::new(1.0 / scale, 1.0))[0].extent()
        };
        let near = |[a, b]: [f64; 2], low: f64, high: f64| {
            assert!((a - low).abs() < 1e-9 && (b - high).abs() < 1e-9, "{a} {b}");
        };
        // 105 mm 角の柱の面は 1/50 で 1.05 mm、1/100 で 0.525 mm
        near(range(Mount::Outset, 9.0, 50.0), 1.05, 1.23);
        near(range(Mount::Outset, 12.0, 50.0), 1.05, 1.29);
        near(range(Mount::Inset, 12.0, 50.0), 0.57, 1.05);
        near(range(Mount::Outset, 9.0, 100.0), 0.525, 0.705);
        near(range(Mount::Outset, 12.0, 100.0), 0.525, 0.705);
        // 柱を下限の 1 mm で描く縮尺では、面材もその面に合わせる
        near(range(Mount::Inset, 9.0, 200.0), 0.14, 0.5);
    }

    #[test]
    fn the_inner_side_of_an_inset_board_is_notched() {
        let points = |length, notch| match comb([0.0, length], notch, [3.0, 2.0, 1.0]) {
            Shape::Fill(points) => points,
            _ => unreachable!(),
        };
        // 山3つと谷2つ。両端は山
        let p = points(5.0, 1.0);
        assert_eq!(p.len(), 2 + 2 * 5);
        assert_eq!((p[2], p[3], p[4]), ([0.0, 1.0], [1.0, 1.0], [1.0, 2.0]));
        assert_eq!((p[10], p[11]), ([4.0, 1.0], [5.0, 1.0]));
        // 短い壁では山1つだけになる
        assert_eq!(points(0.4, 1.0).len(), 4);
    }

    #[test]
    fn an_inset_board_stops_at_every_column() {
        let row = &ROWS[3];
        let board = Plywood { thickness: 9.0, nail: "N50".into(), spacing: [150.0, 150.0], row };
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

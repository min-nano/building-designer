//! 構造用合板1面。柱の外面に張る大壁と、柱の間に納める真壁(受材)がある

use bd_model::wall::{Layer, Paper, Placement, Role, Shape, Solid, SpecInput, WallElement, WallType};
use bd_model::{LATER_AMENDMENT, LineWidth, Source};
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

/// 大壁の輪郭の線。太いと中の空きが見えなくなる
const OUTLINE: LineWidth = LineWidth::ExtraFine;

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
    /// 大壁は柱の外側に通し、中を塗らない四角で描く。柱の側は線の外側を柱の面に合わせ、
    /// 線と線の間の空きを実際の厚さにする。真壁は柱の間に納め、実際の厚さで塗る。
    /// 真壁は表を柱の面にそろえ、受材のある内側に、小さい点を並べて凹凸を付ける
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        let (face, thickness) = (paper.column(at.column_width) / 2.0, paper.thickness(self.thickness));
        match self.row.mount {
            Mount::Outset => {
                let line = paper.line(OUTLINE);
                let end = line / 2.0 / paper.length(at.length);
                let (low, high) = (face + line / 2.0, face + line * 1.5 + thickness);
                let corners = vec![[end, low], [1.0 - end, low], [1.0 - end, high], [end, high]];
                vec![Shape::Polygon(OUTLINE, corners)]
            }
            Mount::Inset => {
                // 下限の大きさで描く柱に重ならないように、太った分だけ端を縮める
                let width = at.column_width;
                let grown = (paper.column(width) - paper.length(width)) / 2.0 / paper.length(1.0);
                let clear = |[a, b]: [f64; 2]| [a + grown, b - grown];
                let sizes = [DOT, DOT_PITCH].map(|v| v / paper.length(1.0) / at.length);
                let base = face - thickness;
                let tip = base - thickness;
                at.bays
                    .iter()
                    .map(|bay| {
                        let ends = clear(*bay).map(|s| s / at.length);
                        dotted(ends, sizes, [face, base, tip])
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
        // 大壁は、厚さの両側に 0.13 mm の線が付く。105 mm 角の柱の面は 1/50 で 1.05 mm、1/100 で 0.525 mm
        near(range(Mount::Outset, 9.0, 50.0), 1.05, 1.49);
        near(range(Mount::Outset, 12.0, 50.0), 1.05, 1.55);
        near(range(Mount::Inset, 12.0, 50.0), 0.57, 1.05);
        near(range(Mount::Outset, 9.0, 100.0), 0.525, 0.965);
        near(range(Mount::Outset, 12.0, 100.0), 0.525, 0.965);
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

//! 壁の種類のプラグイン。種類(表や形が同じものはまとめて)ごとに1ファイルに書き、[`TYPES`] に並べる。
//!
//! 本体([`bd_model`] から先)は、ここにある名前や値を知らない。足し方は docs/wall-types.md にある。

mod board;
mod brace;
mod drop_in_boards;
mod example_damper;
mod infill;
mod lattice_wall;
mod mud_wall;
mod wood_lath;

use bd_model::wall::WallType;

/// 使える種類。ここに足すと、入力・計算・計算書・3D・IFC のすべてで使える
pub const TYPES: &[WallType] = &[
    board::PLYWOOD,
    brace::TIMBER,
    board::STRUCTURAL_PANEL,
    board::STRUCTURAL_PARTICLEBOARD,
    board::STRUCTURAL_MDF,
    board::PARTICLEBOARD,
    board::HARDBOARD,
    board::WOOD_CEMENT_BOARD,
    board::MAGNESIUM_CARBONATE_BOARD,
    board::PULP_CEMENT_BOARD,
    board::STRUCTURAL_GYPSUM_BOARD_A,
    board::STRUCTURAL_GYPSUM_BOARD_B,
    board::GYPSUM_BOARD,
    board::REINFORCED_GYPSUM_BOARD,
    board::GYPSUM_LATH_BOARD,
    board::SHEATHING_BOARD,
    board::LATH_SHEET,
    wood_lath::TYPE,
    brace::STEEL_ROD,
    mud_wall::WALL,
    mud_wall::HANGING,
    mud_wall::HANGING_AND_WAIST,
    lattice_wall::TYPE,
    drop_in_boards::TYPE,
    example_damper::TYPE,
];

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::BraceFoot;
    use bd_model::wall::{Paper, Placement};

    #[test]
    fn keys_are_unique() {
        for (i, t) in TYPES.iter().enumerate() {
            assert!(!TYPES[..i].iter().any(|o| o.key == t.key), "{}", t.key);
        }
    }

    /// 種類を足したときに、本体との取り決めを守っているかを確かめる。
    /// 入力がいる種類は、ここに見本の仕様を足す
    #[test]
    fn every_type_keeps_the_agreement() {
        for t in TYPES {
            let samples: &[&str] = match t.key {
                "plywood" => &[
                    ", mount = \"outset\", thickness = 9, nail = \"N50\", spacing = [150, 150]",
                    ", mount = \"inset\", thickness = 9, nail = \"N50\", spacing = [150, 150]",
                ],
                "timber-brace" => &[
                    ", arrangement = \"single\", size = [45, 90]",
                    ", arrangement = \"crossed\", size = [45, 90]",
                ],
                "structural-panel" | "structural-particleboard" | "structural-mdf" => &[
                    ", mount = \"outset\", thickness = 9, nail = \"N50\", spacing = [75, 150]",
                    ", mount = \"outset-furring\", thickness = 9, nail = \"N32\", spacing = [150, 150]",
                    ", mount = \"outset-on-floor\", thickness = 9, nail = \"N50\", spacing = [75, 150]",
                ],
                "particleboard" => {
                    &[", mount = \"inset-nuki\", thickness = 12, nail = \"N50\", spacing = [150, 150]"]
                }
                "hardboard" | "wood-cement-board" => {
                    &[", mount = \"outset\", thickness = 12, nail = \"N50\", spacing = [150, 150]"]
                }
                "sheathing-board" => {
                    &[", mount = \"outset\", thickness = 12, nail = \"SN40\", spacing = [100, 200]"]
                }
                "lath-sheet" => {
                    &[", mount = \"outset\", thickness = 9, nail = \"N38\", spacing = [150, 150]"]
                }
                "gypsum-lath-board" => {
                    &[", mount = \"inset\", thickness = 9, nail = \"GNF32\", spacing = [150, 150]"]
                }
                key if key.ends_with("-board") || key.contains("gypsum") => {
                    &[", mount = \"outset\", thickness = 12.5, nail = \"GNF40\", spacing = [150, 150]"]
                }
                "steel-rod-brace" => {
                    &[", arrangement = \"single\", diameter = 9", ", arrangement = \"crossed\", diameter = 9"]
                }
                "wood-lath" => &[", thickness = 12"],
                "mud-wall" => {
                    &[", coating = \"plain\", thickness = 55", ", coating = \"both-sides\", thickness = 70"]
                }
                "mud-hanging-wall" => &[", coating = \"both-sides\", thickness = 70, hanging_height = 800"],
                "mud-hanging-and-waist-wall" => {
                    &[", coating = \"one-side\", thickness = 55, hanging_height = 800, waist_height = 800"]
                }
                "lattice-wall" => &[", size = [90, 45], pitch = 120"],
                "drop-in-boards" => &[
                    ", size = [27, 200], joint = \"wood-dowel\", joint_size = 15, joint_spacing = 450, fixing = \"nailed-groove\"",
                ],
                "example-damper" => &[""],
                other => panic!("{other} の見本を足してください"),
            };
            for rest in samples {
                let spec = bd_model::wall::read_spec(TYPES, &format!("S = {{ type = \"{}\"{rest} }}", t.key));
                let element = spec.unwrap_or_else(|e| panic!("{}: {e:?}", t.key)).element;
                assert!(!element.name().is_empty() && !element.source().title.is_empty());
                // 向きのある要素は、N値計算の補正が要る
                assert!(!element.needs_foot() || element.brace().is_some_and(|b| !b.is_crossed));
                let tall = Placement { storey_height: 3_600.0, least_column: 150.0, ..Placement::sample() };
                let placed = element.placed(&tall).unwrap_or_else(|e| panic!("{}: {e}", t.key));
                assert!((0.1..=7.0).contains(&placed.value));
                // 告示の壁は、併用の表での区分を持つ
                assert_eq!(element.clause().is_none(), t.key == "example-damper");
                for foot in [BraceFoot::From, BraceFoot::To] {
                    let at = Placement { foot: element.needs_foot().then_some(foot), ..tall.clone() };
                    if let Some(r) = element.reduction(&at) {
                        assert!(r.factor > 0.0 && r.factor <= 1.0 && !r.reason.is_empty());
                    }
                    assert!(!element.symbol(&at, &Paper::new(0.025, 1.0)).is_empty());
                    for shape in element.symbol(&at, &Paper::new(0.025, 1.0)) {
                        let [low, high] = shape.extent();
                        assert!(low >= -5.0 && high <= 5.0, "{}: 図の形が大きすぎます", t.key);
                    }
                    for s in element.solids(&at) {
                        assert!(s.thickness > 0.0 && s.depth > 0.0 && s.from != s.to);
                        for [along, z] in [s.from, s.to] {
                            assert!((0.0..=at.length).contains(&along), "{}", t.key);
                            assert!((at.beam_tops[0]..=at.beam_tops[1]).contains(&z), "{}", t.key);
                        }
                    }
                }
            }
        }
    }
}

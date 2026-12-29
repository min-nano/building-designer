//! 壁の種類のプラグイン。種類1つを1ファイルに書き、[`TYPES`] に並べる。
//!
//! 本体([`bd_model`] から先)は、ここにある名前や値を知らない。足し方は docs/wall-types.md にある。

mod example_damper;
mod plywood;
mod timber_brace;

use bd_model::wall::WallType;

/// 使える種類。ここに足すと、入力・計算・計算書・3D・IFC のすべてで使える
pub const TYPES: &[WallType] = &[plywood::TYPE, timber_brace::TYPE, example_damper::TYPE];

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
                _ => &[""],
            };
            for rest in samples {
                let spec = bd_model::wall::read_spec(TYPES, &format!("S = {{ type = \"{}\"{rest} }}", t.key));
                let element = spec.unwrap_or_else(|e| panic!("{}: {e:?}", t.key)).element;
                assert!(!element.name().is_empty() && !element.source().title.is_empty());
                assert!((0.1..=7.0).contains(&element.multiplier()));
                // 向きのある要素は、N値計算の補正が要る
                assert!(!element.needs_foot() || element.brace().is_some_and(|b| !b.is_crossed));
                let tall = Placement { storey_height: 3_600.0, ..Placement::sample() };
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

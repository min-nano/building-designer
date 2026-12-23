//! 壁の種類のプラグイン。種類1つを1ファイルに書き、[`TYPES`] に並べる。
//!
//! 本体([`bd_model`] から先)は、ここにある名前や値を知らない。足し方は docs/wall-types.md にある。

mod brace;
mod example_damper;
mod other;
mod panel;

use bd_model::wall::{SpecInput, WallType};

/// 使える種類。ここに足すと、入力・計算・計算書・3D・IFC のすべてで使える
pub const TYPES: &[WallType] = &[panel::TYPE, brace::SINGLE, brace::CROSS, other::TYPE, example_damper::TYPE];

/// 名前と倍率を入力から受け取る種類に共通の項目
#[derive(Debug, Clone)]
struct Basics {
    name: String,
    multiplier: f64,
    /// 大臣認定の番号。なければ告示の仕様として扱う
    approval: Option<String>,
}

impl Basics {
    fn read(t: &SpecInput) -> Option<Self> {
        let (name, multiplier) = (t.string("name"), t.number("multiplier", 0.1..=7.0));
        let approval = t.optional_string("approval");
        Some(Self { name: name?, multiplier: multiplier?, approval })
    }

    fn full_name(&self) -> String {
        match &self.approval {
            Some(number) => format!("{}(大臣認定 {number})", self.name),
            None => self.name.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::BraceFoot;
    use bd_model::wall::Placement;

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
        let basics = "name = \"例\", multiplier = 2.0";
        for t in TYPES {
            let rest = match t.key {
                "panel" => format!(", {basics}, thickness = 9"),
                "brace" | "cross-brace" => format!(", {basics}, size = [45, 90]"),
                "other" => format!(", {basics}"),
                _ => String::new(),
            };
            let spec = bd_model::wall::read_spec(TYPES, &format!("S = {{ type = \"{}\"{rest} }}", t.key));
            let element = spec.unwrap_or_else(|e| panic!("{}: {e:?}", t.key)).element;
            assert!(!element.name().is_empty());
            assert!((0.1..=7.0).contains(&element.multiplier()));
            let tall = Placement { storey_height: 3_600.0, ..Placement::sample() };
            for foot in [BraceFoot::From, BraceFoot::To] {
                let at = Placement { foot: element.needs_foot().then_some(foot), ..tall };
                if let Some(r) = element.reduction(&at) {
                    assert!(r.factor > 0.0 && r.factor <= 1.0 && !r.reason.is_empty());
                }
                assert!(!element.symbol(&at).is_empty());
                for shape in element.symbol(&at) {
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

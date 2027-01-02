//! 土塗壁。柱の間の全面に塗る壁と、垂れ壁だけの軸組、垂れ壁と腰壁のある軸組

use crate::infill::{self, Inside};
use bd_model::wall::{
    Clause, Condition, Formula, Layer, Paper, Placed, Placement, Shape, Solid, SpecInput, WallElement,
    WallType,
};
use bd_model::{Source, round_off};
use std::sync::Arc;

pub const WALL: WallType = WallType {
    key: "mud-wall",
    read: |t| {
        let mud = read_mud(t)?;
        Some(Arc::new(MudWall(mud)))
    },
};
pub const HANGING: WallType = WallType { key: "mud-hanging-wall", read: |t| read_partial(t, false) };
pub const HANGING_AND_WAIST: WallType =
    WallType { key: "mud-hanging-and-waist-wall", read: |t| read_partial(t, true) };

const fn source(title: &'static str) -> Source {
    Source { title, checked_on: "2027-01-01", unverified: "" }
}

/// 土塗壁の作り方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coating {
    /// 別表第一(一)項。下地や塗り方の決まりがない
    Plain,
    /// 第一第七号(貫、間渡し竹、小舞竹の下地)の、中塗り土の片面塗り
    OneSide,
    /// 同じく、中塗り土の両面塗り
    BothSides,
}

impl Coating {
    const ALL: [(&'static str, Coating, &'static str); 3] = [
        ("plain", Coating::Plain, "下地と塗り方の決まりなし"),
        ("one-side", Coating::OneSide, "小舞竹下地、荒壁土両面、中塗り土片面"),
        ("both-sides", Coating::BothSides, "小舞竹下地、荒壁土両面、中塗り土両面"),
    ];
    fn label(self) -> &'static str {
        Self::ALL.iter().find(|x| x.1 == self).map_or("", |x| x.2)
    }
}

#[derive(Debug, Clone, Copy)]
struct Mud {
    coating: Coating,
    /// 塗り厚 mm(柱の外側の部分を除く)
    thickness: f64,
    multiplier: f64,
}

/// 全面に塗った壁の倍率。別表第一(一)項と、別表第五
fn multiplier(coating: Coating, thickness: f64) -> Option<f64> {
    match coating {
        Coating::Plain => Some(0.5),
        Coating::BothSides if thickness >= 70.0 => Some(1.5),
        Coating::OneSide | Coating::BothSides if thickness >= 55.0 => Some(1.0),
        _ => None,
    }
}

fn read_mud(t: &SpecInput) -> Option<Mud> {
    let coating = t.string("coating").and_then(|c| {
        let found = Coating::ALL.iter().find(|x| x.0 == c).map(|x| x.1);
        if found.is_none() {
            let known = Coating::ALL.map(|(key, _, label)| format!("\"{key}\"({label})")).join("、");
            t.error("coating", &format!("{known} のどれかで書いてください"));
        }
        found
    });
    let thickness = t.number("thickness", 5.0..=300.0);
    let (coating, thickness) = (coating?, thickness?);
    let Some(multiplier) = multiplier(coating, thickness) else {
        t.error(
            "thickness",
            "小舞竹下地の土塗壁の塗り厚は、55 mm 以上です(柱の外側の部分を除く)。両面塗りは 70 mm 以上で倍率が上がります",
        );
        return None;
    };
    Some(Mud { coating, thickness, multiplier })
}

#[derive(Debug)]
struct MudWall(Mud);

impl WallElement for MudWall {
    fn name(&self) -> String {
        format!("土塗壁 塗り厚{}mm({})", self.0.thickness, self.0.coating.label())
    }
    fn multiplier(&self) -> Option<f64> {
        Some(self.0.multiplier)
    }
    fn source(&self) -> Source {
        match self.0.coating {
            Coating::Plain => source("昭56建告1100号 別表第一(一)項"),
            _ => source("昭56建告1100号 第一第七号、別表第五"),
        }
    }
    fn layer(&self) -> Layer {
        Layer::Frame
    }
    fn clause(&self) -> Option<Clause> {
        Some(match self.0.coating {
            Coating::Plain => Clause::PlainMudWall,
            _ => Clause::MudWall,
        })
    }
    /// 輪郭の中に斜めの線を引く
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        infill::outline(self.0.thickness, Inside::Hatch, at, paper)
    }
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        infill::solids("土塗壁", self.0.thickness, at.clear, at).collect()
    }
}

/// 垂れ壁の上下の横架材の中心間距離と、腰壁の高さ(以上)mm
const LEAST_HANGING: f64 = 750.0;
const LEAST_WAIST: f64 = 800.0;

/// 垂れ壁のある軸組。柱が曲げで抵抗するので、倍率は柱の太さと間隔で決まる
#[derive(Debug)]
struct PartialWall {
    mud: Mud,
    /// 垂れ壁の上下の横架材の中心間距離 mm
    hanging: f64,
    /// 腰壁の高さ mm。垂れ壁だけなら None
    waist: Option<f64>,
}

fn read_partial(t: &SpecInput, has_waist: bool) -> Option<Arc<dyn WallElement>> {
    let mud = read_mud(t);
    let at_least = |key: &str, least: f64| {
        let value = t.number(key, 1.0..=10_000.0)?;
        if value < least {
            t.error(key, &format!("告示では {least} mm 以上です"));
            return None;
        }
        Some(value)
    };
    let hanging = at_least("hanging_height", LEAST_HANGING);
    let waist = if has_waist { Some(at_least("waist_height", LEAST_WAIST)) } else { None };
    // 腰壁のある種類では、腰壁の高さが読めなければ止める
    let waist = match waist {
        Some(height) => Some(height?),
        None => None,
    };
    Some(Arc::new(PartialWall { mud: mud?, hanging: hanging?, waist }))
}

/// 柱の中心間距離で割って倍率にする値 m と、当たる条件。別表第六、第七。`column` は両端の柱の小径の小さい方 mm
fn coefficient(wall: f64, has_waist: bool, column: f64, length: f64) -> Result<(f64, Condition), String> {
    let eps = round_off([length]);
    if length < 450.0 - eps {
        return Err(format!("告示では、両端の柱の中心間距離は 450 mm 以上です(今は {length} mm)"));
    }
    let is_thick = column >= 150.0;
    let is_short = length < 1_500.0 - eps;
    // 全面に塗った壁の倍率の区分。0.5以上1.0未満、1.0以上1.5未満、1.5以上2.0未満
    let by_wall = |values: [f64; 3]| {
        if wall >= 1.5 {
            values[2]
        } else if wall >= 1.0 {
            values[1]
        } else {
            values[0]
        }
    };
    if has_waist {
        if column < 130.0 {
            return Err(format!(
                "告示では、垂れ壁と腰壁のある軸組の柱の小径は 130 mm 以上です(今は {column} mm)"
            ));
        }
        if !is_thick && !is_short {
            return Err(format!(
                "告示では、柱の小径が 150 mm 未満のとき、両端の柱の中心間距離は 1500 mm 未満です(今は小径 {column} mm、距離 {length} mm)"
            ));
        }
        let condition = if is_thick {
            Condition { order: 1, text: "柱の小径150mm以上、柱間長さ450mm以上" }
        } else {
            Condition {
                order: 0, text: "柱の小径130mm以上150mm未満、柱間長さ450mm以上1500mm未満"
            }
        };
        return Ok((by_wall([0.2, 0.5, 0.8]), condition));
    }
    Ok(match (is_thick, is_short) {
        (true, _) => {
            (by_wall([0.1, 0.2, 0.3]), Condition { order: 2, text: "柱の小径150mm以上、柱間長さ450mm以上" })
        }
        (false, true) => (
            by_wall([0.1, 0.2, 0.3]),
            Condition { order: 0, text: "柱の小径150mm未満、柱間長さ450mm以上1500mm未満" },
        ),
        (false, false) => (0.1, Condition { order: 1, text: "柱の小径150mm未満、柱間長さ1500mm以上" }),
    })
}

impl WallElement for PartialWall {
    fn name(&self) -> String {
        let Mud { coating, thickness, .. } = self.mud;
        let waist = self.waist.map_or(String::new(), |height| format!("、腰壁の高さ{height}"));
        format!(
            "{} 塗り厚{thickness}mm({}、垂れ壁の横架材の中心間{}{waist}、横架材と柱はほぞ差し込み栓打ち)",
            self.title(),
            coating.label(),
            self.hanging
        )
    }
    fn title(&self) -> String {
        if self.waist.is_some() { "土塗りの垂れ壁と腰壁" } else { "土塗りの垂れ壁" }.into()
    }
    /// 柱の太さと間隔で変わる
    fn multiplier(&self) -> Option<f64> {
        None
    }
    fn placed(&self, at: &Placement) -> Result<Placed, String> {
        if at.bays.len() != 1 {
            return Err("垂れ壁のある軸組は、柱と柱の間ごとに分けて書いてください".into());
        }
        // 垂れ壁の下は、下の横架材か腰壁の上端まで開いていなければならない
        let ranges = self.ranges(at);
        let floor = ranges.get(1).map_or(at.clear[0], |waist| waist[1]);
        if ranges.first().is_some_and(|hanging| hanging[0] <= floor) {
            return Err(if self.waist.is_some() {
                "垂れ壁と腰壁の間が開いていません。hanging_height と waist_height を確かめてください"
            } else {
                "垂れ壁が下の横架材に届きます。hanging_height を確かめてください"
            }
            .into());
        }
        let (k, condition) =
            coefficient(self.mud.multiplier, self.waist.is_some(), at.least_column, at.length)?;
        let span = at.length / 1_000.0;
        // 斜めの壁の長さなどの端数は、0.1 mm までで書く
        let formula = Formula {
            condition,
            general: format!("{k}÷柱間長さ"),
            substitution: format!("{k}/{}", (span * 10_000.0).round() / 10_000.0),
        };
        Ok(Placed { value: k / span, formula: Some(formula) })
    }
    fn source(&self) -> Source {
        if self.waist.is_some() {
            source("昭56建告1100号 第一第九号、別表第七")
        } else {
            source("昭56建告1100号 第一第八号、別表第六")
        }
    }
    fn layer(&self) -> Layer {
        Layer::Frame
    }
    fn clause(&self) -> Option<Clause> {
        Some(Clause::Alone)
    }
    /// 途中が開いているので、線を切れ切れに描く
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        infill::broken_outline(self.mud.thickness, at, paper)
    }
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        let ranges = self.ranges(at);
        ranges.into_iter().flat_map(|z| infill::solids("土塗壁", self.mud.thickness, z, at)).collect()
    }
}

impl PartialWall {
    /// 垂れ壁と腰壁の、下端と上端の高さ。垂れ壁の下の横架材のせいは入力にないので、その中心までとする
    fn ranges(&self, at: &Placement) -> Vec<[f64; 2]> {
        let [low, high] = at.clear;
        let center = (high + at.beam_tops[1]) / 2.0;
        let waist = self.waist.map(|height| [low, low + height]);
        [Some([center - self.hanging, high]), waist].into_iter().flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_table() {
        for (coating, thickness, expected) in [
            (Coating::Plain, 30.0, Some(0.5)),
            (Coating::BothSides, 70.0, Some(1.5)),
            (Coating::BothSides, 69.0, Some(1.0)),
            (Coating::BothSides, 55.0, Some(1.0)),
            (Coating::BothSides, 54.0, None),
            (Coating::OneSide, 70.0, Some(1.0)),
            (Coating::OneSide, 55.0, Some(1.0)),
            (Coating::OneSide, 54.0, None),
        ] {
            assert_eq!(multiplier(coating, thickness), expected, "{coating:?} {thickness}");
        }
    }

    #[test]
    fn columns_decide_the_multiplier_of_a_hanging_wall() {
        // 柱の小径、中心間距離、全面に塗った壁の倍率 0.5、1.0、1.5 のときの値。別表第六
        for (column, length, expected) in [
            (105.0, 450.0, [0.1, 0.2, 0.3]),
            (149.0, 1_499.0, [0.1, 0.2, 0.3]),
            (149.0, 1_500.0, [0.1, 0.1, 0.1]),
            (150.0, 1_500.0, [0.1, 0.2, 0.3]),
            (150.0, 3_640.0, [0.1, 0.2, 0.3]),
        ] {
            let got = [0.5, 1.0, 1.5].map(|m| coefficient(m, false, column, length).unwrap().0);
            assert_eq!(got, expected, "{column} {length}");
        }
        // 別表第七
        for (column, length) in [(130.0, 450.0), (149.0, 1_499.0), (150.0, 1_500.0), (180.0, 2_730.0)] {
            let got = [0.5, 1.0, 1.5].map(|m| coefficient(m, true, column, length).unwrap().0);
            assert_eq!(got, [0.2, 0.5, 0.8], "{column} {length}");
        }
        for (waist, column, length) in
            [(false, 150.0, 449.0), (true, 150.0, 449.0), (true, 129.0, 910.0), (true, 149.0, 1_500.0)]
        {
            assert!(coefficient(1.5, waist, column, length).is_err(), "{waist} {column} {length}");
        }
    }

    #[test]
    fn a_partial_wall_is_open_in_the_middle() {
        let mud = Mud { coating: Coating::BothSides, thickness: 70.0, multiplier: 1.5 };
        let wall = |hanging, waist| PartialWall { mud, hanging, waist };
        let at = Placement { length: 1_820.0, least_column: 150.0, ..Placement::sample() };
        // 横架材の天端 3300、下端 3120、中心 3210
        let solids = wall(900.0, Some(800.0)).solids(&at);
        let range = |s: &Solid| [s.from[1] - s.depth / 2.0, s.from[1] + s.depth / 2.0];
        assert_eq!([range(&solids[0]), range(&solids[1])], [[2_310.0, 3_120.0], [500.0, 1_300.0]]);
        let placed = wall(900.0, Some(800.0)).placed(&at).unwrap();
        assert!((placed.value - 0.8 / 1.82).abs() < 1e-12);
        let formula = placed.formula.unwrap();
        assert_eq!((&*formula.general, &*formula.substitution), ("0.8÷柱間長さ", "0.8/1.82"));
        assert!(wall(1_950.0, Some(800.0)).placed(&at).unwrap_err().contains("開いていません"));
        assert!(wall(1_950.0, None).placed(&at).is_ok());
        let split = Placement { bays: vec![[52.5, 857.5], [962.5, 1_767.5]], ..at };
        assert!(wall(900.0, None).placed(&split).is_err());
    }
}

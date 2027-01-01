//! 柱の溝に木材を落とし込んで積み上げた壁(落とし込み板壁)

use crate::infill;
use bd_model::wall::{
    Clause, Layer, Paper, Placed, Placement, Shape, Solid, SpecInput, WallElement, WallType,
};
use bd_model::{LATER_AMENDMENT, Source, round_off};
use std::sync::Arc;

pub const TYPE: WallType = WallType { key: "drop-in-boards", read };

/// 板の厚さ(以上)mm
const THICKNESS: f64 = 27.0;

/// 板どうしをつなぐもの
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joint {
    WoodDowel,
    SteelDowel,
    /// 吸付き桟
    Batten,
}

impl Joint {
    const ALL: [(&'static str, Joint, &'static str); 3] = [
        ("wood-dowel", Joint::WoodDowel, "木のだぼ"),
        ("steel-dowel", Joint::SteelDowel, "鋼のだぼ"),
        ("batten", Joint::Batten, "吸付き桟"),
    ];
    /// 径か小径(以上)mm
    fn least_size(self) -> f64 {
        match self {
            Joint::WoodDowel => 15.0,
            Joint::SteelDowel => 9.0,
            Joint::Batten => 24.0,
        }
    }
}

/// 昭56建告1100号 別表第九の1行。寸法は mm
#[derive(Debug)]
struct Row {
    /// 板の幅(以上)
    width: f64,
    is_batten: bool,
    /// だぼか桟の間隔(以下)
    spacing: f64,
    /// 板を、柱だけでなく横架材の溝にも入れ、くぎで留めるか
    is_nailed: bool,
    /// 柱の間隔(以上、以下)
    span: [f64; 2],
    multiplier: f64,
    /// 入力では確かめられない条件。計算書に必ず書く
    condition: &'static str,
    source: Source,
}

const fn source(title: &'static str) -> Source {
    Source { title, checked_on: "2027-01-01", unverified: LATER_AMENDMENT }
}

const ROWS: [Row; 3] = [
    Row {
        width: 130.0,
        is_batten: false,
        spacing: 620.0,
        is_nailed: false,
        span: [1_800.0, 2_300.0],
        multiplier: 0.6,
        condition: "1枚に3箇所以上、柱の溝に落とし込み",
        source: source("昭56建告1100号 第一第十一号、別表第九(一)項"),
    },
    Row {
        width: 200.0,
        is_batten: false,
        spacing: 500.0,
        is_nailed: true,
        span: [900.0, 2_300.0],
        multiplier: 2.5,
        condition: "900につき2箇所以上、柱と横架材の溝に入れCN75@150以下",
        source: source("昭56建告1100号 第一第十一号、別表第九(二)項"),
    },
    Row {
        width: 200.0,
        is_batten: true,
        spacing: 300.0,
        is_nailed: true,
        span: [900.0, 2_300.0],
        multiplier: 3.0,
        condition: "片面に900につき3箇所以上、柱と横架材の溝に入れCN75@150以下",
        source: source("昭56建告1100号 第一第十一号、別表第九(三)項"),
    },
];

#[derive(Debug)]
struct DropInBoards {
    /// 板の厚さ、幅 mm
    size: [f64; 2],
    joint: Joint,
    joint_size: f64,
    joint_spacing: f64,
    row: &'static Row,
}

fn read(t: &SpecInput) -> Option<Arc<dyn WallElement>> {
    let size = t.size("size", 5.0..=1_000.0);
    let joint = t.string("joint").and_then(|j| {
        let found = Joint::ALL.iter().find(|x| x.0 == j).map(|x| x.1);
        if found.is_none() {
            let known = Joint::ALL.map(|(key, _, label)| format!("\"{key}\"({label})")).join("、");
            t.error("joint", &format!("{known} のどれかで書いてください"));
        }
        found
    });
    let joint_size = t.number("joint_size", 1.0..=100.0);
    let joint_spacing = t.number("joint_spacing", 10.0..=2_000.0);
    let is_nailed = t.string("fixing").and_then(|f| match f.as_str() {
        "column-groove" => Some(false),
        "nailed-groove" => Some(true),
        _ => {
            t.error(
                "fixing",
                "\"column-groove\"(柱の溝に入れる)か \"nailed-groove\"(柱と横架材の溝に入れてくぎで留める)で書いてください",
            );
            None
        }
    });
    let (size, joint, joint_size) = (size?, joint?, joint_size?);
    let (joint_spacing, is_nailed) = (joint_spacing?, is_nailed?);
    let Some(row) = find(size, joint, joint_size, joint_spacing, is_nailed) else {
        t.error(
            "type",
            "告示の表に、この落とし込み板の壁はありません。size は [厚さ, 幅] の順で、厚さは 27 mm 以上です。\
             柱の溝に入れる壁は幅 130 mm 以上でだぼの間隔 620 mm 以下、\
             くぎで留める壁は幅 200 mm 以上で、だぼの間隔 500 mm 以下か吸付き桟の間隔 300 mm 以下です。\
             木のだぼは小径 15 mm、鋼のだぼは径 9 mm、吸付き桟は小径 24 mm 以上にしてください",
        );
        return None;
    };
    Some(Arc::new(DropInBoards { size, joint, joint_size, joint_spacing, row }))
}

/// 条件に合う行のうち、倍率がいちばん大きいもの。くぎで留める壁が(一)項の条件だけに合うときは、
/// (一)項の倍率になる
fn find(
    [thickness, width]: [f64; 2],
    joint: Joint,
    joint_size: f64,
    joint_spacing: f64,
    is_nailed: bool,
) -> Option<&'static Row> {
    if thickness < THICKNESS || joint_size < joint.least_size() {
        return None;
    }
    let fits = |r: &&Row| {
        width >= r.width
            && (joint == Joint::Batten) == r.is_batten
            && joint_spacing <= r.spacing
            && (is_nailed || !r.is_nailed)
    };
    ROWS.iter().filter(fits).max_by(|a, b| a.multiplier.total_cmp(&b.multiplier))
}

impl WallElement for DropInBoards {
    fn name(&self) -> String {
        let [thickness, width] = self.size;
        let joint = Joint::ALL.iter().find(|x| x.1 == self.joint).map_or("", |x| x.2);
        format!(
            "落とし込み板 {thickness}×{width}({joint}{}@{}、{}、継手なし、含水率15%以下)",
            self.joint_size, self.joint_spacing, self.row.condition
        )
    }
    fn multiplier(&self) -> Option<f64> {
        Some(self.row.multiplier)
    }
    fn placed(&self, at: &Placement) -> Result<Placed, String> {
        let [low, high] = self.row.span;
        let eps = round_off([at.length]);
        if at.bays.len() != 1 {
            return Err("落とし込み板の壁は、柱と柱の間ごとに分けて書いてください".into());
        }
        if at.length < low - eps || at.length > high + eps {
            return Err(format!(
                "この落とし込み板の壁は、柱の間隔が {low}〜{high} mm の所にだけ使えます(今は {} mm)",
                at.length
            ));
        }
        Ok(Placed { value: self.row.multiplier, formula: None })
    }
    fn source(&self) -> Source {
        self.row.source
    }
    fn layer(&self) -> Layer {
        Layer::Frame
    }
    fn clause(&self) -> Option<Clause> {
        Some(Clause::DropInBoards)
    }
    /// 板の厚さの輪郭だけを描く
    fn symbol(&self, at: &Placement, paper: &Paper) -> Vec<Shape> {
        infill::outline(self.size[0], None, at, paper)
    }
    fn solids(&self, at: &Placement) -> Vec<Solid> {
        infill::solids("落とし込み板", self.size[0], at.clear, at).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Joint::*;
    use super::*;

    #[test]
    fn follows_the_table() {
        for (size, joint, joint_size, spacing, nailed, expected) in [
            ([27.0, 130.0], WoodDowel, 15.0, 620.0, false, Some(0.6)),
            ([27.0, 130.0], SteelDowel, 9.0, 620.0, false, Some(0.6)),
            ([27.0, 200.0], WoodDowel, 15.0, 500.0, true, Some(2.5)),
            ([27.0, 200.0], SteelDowel, 9.0, 500.0, true, Some(2.5)),
            ([27.0, 200.0], Batten, 24.0, 300.0, true, Some(3.0)),
            // くぎで留めても、間隔か幅が足りなければ(一)項
            ([27.0, 200.0], WoodDowel, 15.0, 501.0, true, Some(0.6)),
            ([27.0, 199.0], WoodDowel, 15.0, 500.0, true, Some(0.6)),
            ([27.0, 200.0], WoodDowel, 15.0, 500.0, false, Some(0.6)),
            ([26.0, 200.0], WoodDowel, 15.0, 500.0, true, None),
            ([27.0, 129.0], WoodDowel, 15.0, 500.0, false, None),
            ([27.0, 130.0], WoodDowel, 14.0, 620.0, false, None),
            ([27.0, 130.0], SteelDowel, 8.0, 620.0, false, None),
            ([27.0, 130.0], WoodDowel, 15.0, 621.0, false, None),
            ([27.0, 200.0], Batten, 23.0, 300.0, true, None),
            ([27.0, 200.0], Batten, 24.0, 301.0, true, None),
            ([27.0, 200.0], Batten, 24.0, 300.0, false, None),
        ] {
            let found = find(size, joint, joint_size, spacing, nailed).map(|r| r.multiplier);
            assert_eq!(found, expected, "{size:?} {joint:?} {joint_size} {spacing} {nailed}");
        }
    }

    #[test]
    fn the_columns_must_stand_at_the_right_distance() {
        let wall = |row| DropInBoards {
            size: [27.0, 200.0],
            joint: WoodDowel,
            joint_size: 15.0,
            joint_spacing: 450.0,
            row,
        };
        let value = |w: &DropInBoards, length| {
            w.placed(&Placement { length, ..Placement::sample() }).ok().map(|p| p.value)
        };
        for (length, groove, nailed) in [
            (899.0, None, None),
            (900.0, None, Some(2.5)),
            (1_799.0, None, Some(2.5)),
            (1_800.0, Some(0.6), Some(2.5)),
            (2_300.0, Some(0.6), Some(2.5)),
            (2_301.0, None, None),
        ] {
            assert_eq!((value(&wall(&ROWS[0]), length), value(&wall(&ROWS[1]), length)), (groove, nailed));
        }
    }
}

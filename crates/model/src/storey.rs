//! 階の読み取りと検査。階は2つのレベルの間で、名前と見付面積を持つ。

use crate::doc::Table;
use crate::parse::Places;
use crate::position::Frame;
use crate::units::SquareMeter;
use crate::{EPS_MM, Storey, WindArea};

/// 横架材の天端どうしの距離として受け付ける範囲 mm
const HEIGHTS: std::ops::RangeInclusive<f64> = 2_000.0..=6_000.0;

/// 床の基準の高さと、横架材の天端の差の上限 mm。レベルの指し間違いを見つけるため
const MAX_FLOOR_DEPTH: f64 = 600.0;

/// 1つでも読めない階があれば None
pub(crate) fn read(t: &Table, frame: &Frame, places: &mut Places) -> Option<Vec<Storey>> {
    places.insert("storeys".into(), t.place());
    let mut below: Option<(String, usize)> = None;
    let storeys = t.rows(places, |name, s| {
        let storey = read_storey(name, s, frame);
        if let Some(storey) = &storey {
            check(s, storey, below.as_ref(), frame);
        }
        // 読めなかった階とは比べない
        below = storey.as_ref().map(|s| (s.name.clone(), s.top));
        Some(storey)
    });
    if storeys.is_empty() && !frame.is_incomplete() && !t.is_broken() {
        t.error_here("階が1つ以上必要です");
    }
    storeys.into_iter().collect::<Option<Vec<_>>>().filter(|s| !s.is_empty())
}

fn read_storey(name: &str, s: &Table, frame: &Frame) -> Option<Storey> {
    let [floor_level, bottom, top] = ["floor_level", "bottom", "top"].map(|key| s.level(key, frame));
    let wind_area = s.table("wind_area").and_then(|w| {
        let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
        w.finish();
        Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) })
    });
    Some(Storey {
        name: name.to_string(),
        floor_level: floor_level?,
        bottom: bottom?,
        top: top?,
        wind_area: wind_area?,
    })
}

fn check(t: &Table, s: &Storey, below: Option<&(String, usize)>, frame: &Frame) {
    let z = |level: usize| frame.z(level).map(|z| z.0);
    let (Some(floor), Some(bottom), Some(top)) = (z(s.floor_level), z(s.bottom), z(s.top)) else { return };
    let height = top - bottom;
    if !HEIGHTS.contains(&height) {
        t.error(
            "top",
            format!("{} の階高(bottom から top まで)が {height} mm になります(2000〜6000 mm)", s.name),
        );
    }
    if (floor - bottom).abs() > MAX_FLOOR_DEPTH {
        t.error("floor_level", format!("bottom との差が {MAX_FLOOR_DEPTH} mm を超えています"));
    }
    if let Some((name, z)) = below.and_then(|(name, top)| Some((name, z(*top)?)))
        && (z - bottom).abs() > EPS_MM
    {
        t.error(
            "bottom",
            format!("下の階 {name} の top とそろっていません。storeys は低い順に書いてください"),
        );
    }
}

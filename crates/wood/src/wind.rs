//! 見付面積。外側の面の、角を書いた面から仕上げ面までの立体を、X方向とY方向から鉛直な面に投影して求める。
//!
//! 投影した多角形の重なりは1回だけ数える。すべての辺の端と交点で縦の帯に切ると、帯の中では辺の上下の順が変わらず、
//! 塞がれている高さが位置に比例して変わる。帯の中央での高さに幅を掛ければ、面積が正しく求まる。

use bd_model::finish::{Finished, finished};
use bd_model::units::{Mm, SquareMeter};
use bd_model::{Building, Direction, WindArea, round_off};
use serde::Serialize;

/// 見付面積から除く、階の床からの高さ mm
pub const EXCLUDED_HEIGHT: f64 = 1_350.0;

/// 投影の、横の位置と高さ mm
type Point = [f64; 2];

/// 1方向の風を受ける、建物の投影
#[derive(Debug, Clone, Serialize)]
pub struct Projection {
    /// 風に抵抗する壁の向き。この方向から見た形
    pub direction: Direction,
    /// 投影した面。重なりがある。横の位置は通りの座標のまま
    #[serde(skip)]
    pub polygons: Vec<Vec<Point>>,
    /// 外側の面の、角を書いた位置
    #[serde(skip)]
    pub faces: Vec<ProjectedFace>,
    /// 1階、2階の、数える部分のいちばん低い高さ
    pub bottoms: Vec<Mm>,
    /// 1階、2階の見付面積
    pub areas: Vec<SquareMeter>,
    /// 位置に含まれる計算機の端数 mm
    #[serde(skip)]
    pub gap: f64,
}

/// 角を書いた面の投影
#[derive(Debug, Clone)]
pub struct ProjectedFace {
    pub base: Vec<Point>,
    /// 真横から見えて線になる面の、線から仕上げ面までの向きと厚み
    pub offset: Option<Point>,
}

/// 面の形から求めた見付面積。X方向、Y方向の順
pub(crate) fn projections(b: &Building) -> [Projection; 2] {
    let solids: Vec<Finished> = finished(b).into_iter().filter(|f| f.is_outer).collect();
    // 階の床面は、層の床の代表の高さとする。階の床になる層には必ず書かれている
    let bottoms: Vec<f64> = (b.storeys.iter())
        .map(|s| &b.layers[s.lower_layer])
        .map(|l| l.floor_level.unwrap_or(l.beam_level).z.0 + EXCLUDED_HEIGHT)
        .collect();
    [Direction::X, Direction::Y].map(|direction| {
        // X方向の風は、Y方向の長さと高さで受ける
        let across = if direction == Direction::X { 1 } else { 0 };
        let flat = |p: [f64; 3]| [p[across], p[2]];
        let polygons: Vec<Vec<Point>> = solids.iter().flat_map(|s| shadow(s, flat)).collect();
        let faces = solids.iter().map(|s| face(s, flat, 1 - across)).collect();
        let areas = bottoms.iter().map(|z| SquareMeter(union_above(&polygons, *z) / 1e6)).collect();
        let bottoms = bottoms.iter().map(|z| Mm(*z)).collect();
        Projection { direction, polygons, faces, bottoms, areas, gap: b.gap() }
    })
}

/// 使う見付面積。入力があればその値
pub(crate) fn area_of(given: Option<WindArea>, found: &Projection, storey: usize) -> SquareMeter {
    given.map_or(found.areas[storey], |a| match found.direction {
        Direction::X => a.x,
        Direction::Y => a.y,
    })
}

/// `depth` は見る方向の軸
fn face(s: &Finished, flat: impl Fn([f64; 3]) -> Point, depth: usize) -> ProjectedFace {
    let offset = flat(s.offset);
    let size = offset[0].hypot(offset[1]);
    // 計算機の端数によるわずかな傾きは、真横とみなす
    let is_edge_on = size > 0.0 && s.offset[depth].abs() < size * 1e-9;
    ProjectedFace { base: s.base.iter().map(|p| flat(*p)).collect(), offset: is_edge_on.then_some(offset) }
}

/// 立体を囲む面の投影。線にしか見えないものは除く
fn shadow(s: &Finished, flat: impl Fn([f64; 3]) -> Point) -> Vec<Vec<Point>> {
    let n = s.base.len();
    // 縁の四角形は平らとは限らないので、三角形に分ける
    let rim = (0..n).flat_map(|i| {
        let j = (i + 1) % n;
        let [a, b, c, d] = [s.base[i], s.base[j], s.surface[j], s.surface[i]];
        [vec![a, b, c], vec![a, c, d]]
    });
    let all = [s.base.clone(), s.surface.clone()].into_iter().chain(rim);
    all.map(|p| p.into_iter().map(&flat).collect::<Vec<_>>()).filter(|p| size(p) > 1.0).collect()
}

/// 多角形の面積 mm²
fn size(p: &[Point]) -> f64 {
    let next = |i: usize| p[(i + 1) % p.len()];
    ((0..p.len()).map(|i| p[i][0] * next(i)[1] - next(i)[0] * p[i][1]).sum::<f64>() / 2.0).abs()
}

/// 端の位置が小さい順の線分と、その多角形の番号
struct Edge {
    polygon: usize,
    ends: [Point; 2],
}

impl Edge {
    fn at(&self, s: f64) -> f64 {
        let [[s0, z0], [s1, z1]] = self.ends;
        z0 + (z1 - z0) * (s - s0) / (s1 - s0)
    }
}

/// 多角形を合わせた範囲のうち、高さ `bottom` より上の面積 mm²
fn union_above(polygons: &[Vec<Point>], bottom: f64) -> f64 {
    let mut edges = Vec::new();
    let mut cuts = Vec::new();
    for (polygon, p) in polygons.iter().enumerate() {
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            cuts.push(a[0]);
            if a[0] != b[0] {
                edges.push(Edge { polygon, ends: if a[0] < b[0] { [a, b] } else { [b, a] } });
            }
        }
    }
    for (i, e) in edges.iter().enumerate() {
        let slope = |e: &Edge| (e.ends[1][1] - e.ends[0][1]) / (e.ends[1][0] - e.ends[0][0]);
        let mut cut = |s: f64, low: f64, high: f64| {
            if low < s && s < high {
                cuts.push(s);
            }
        };
        let k = slope(e);
        let [low, high] = [e.ends[0][0], e.ends[1][0]];
        if k != 0.0 {
            cut(low + (bottom - e.ends[0][1]) / k, low, high);
        }
        for o in &edges[..i] {
            let (low, high) = (low.max(o.ends[0][0]), high.min(o.ends[1][0]));
            let turn = k - slope(o);
            if low < high && turn != 0.0 {
                cut(low + (o.at(low) - e.at(low)) / turn, low, high);
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    let eps = round_off(cuts.iter().copied());
    cuts.dedup_by(|a, b| (*a - *b).abs() <= eps);
    edges.sort_by(|a, b| a.ends[0][0].total_cmp(&b.ends[0][0]));
    let mut covered = Vec::new();
    let mut total = 0.0;
    for w in cuts.windows(2) {
        let s = (w[0] + w[1]) / 2.0;
        let mut here: Vec<(usize, f64)> = edges
            .iter()
            .take_while(|e| e.ends[0][0] < s)
            .filter(|e| s < e.ends[1][0])
            .map(|e| (e.polygon, e.at(s)))
            .collect();
        here.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        covered.clear();
        covered.extend(here.chunks_exact(2).map(|c| [c[0].1.max(bottom), c[1].1]));
        covered.sort_by(|a: &[f64; 2], b| a[0].total_cmp(&b[0]));
        let mut at = bottom;
        let mut height = 0.0;
        for [low, high] in &covered {
            height += (high - low.max(at)).max(0.0);
            at = at.max(*high);
        }
        total += height * (w[1] - w[0]);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64, z: f64, size: f64) -> Vec<Point> {
        vec![[s, z], [s + size, z], [s + size, z + size], [s, z + size]]
    }

    #[test]
    fn overlaps_are_counted_once() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} と {b}");
        near(union_above(&[square(0., 0., 10.), square(5., 5., 10.)], 0.), 175.);
        near(union_above(&[square(0., 0., 10.), square(5., 5., 10.)], 8.), 20. + 70. - 10.);
        near(union_above(&[square(0., 0., 10.), square(20., 0., 10.), square(2., 2., 3.)], 0.), 200.);
        // 頂点が上と下の三角形。高さ 5 で交わり、重なりは底辺 10、高さ 5 が2つ
        let (up, down) = (vec![[0., 0.], [20., 0.], [10., 10.]], vec![[0., 10.], [20., 10.], [10., 0.]]);
        near(union_above(&[up.clone(), down], 0.), 150.);
        // 斜めの辺を、数える高さで切る
        near(union_above(&[up], 5.), 25.);
        near(union_above(&[], 0.), 0.);
    }
}

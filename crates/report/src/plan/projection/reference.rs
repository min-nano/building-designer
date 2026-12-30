//! 投影図に重ねる、外形の基準線と、そこから仕上げ面までの厚みを書く位置。

use super::{At, Label, without};
use bd_wood::{ProjectedFace, Projection};

type Point = [f64; 2];
type Segment = [Point; 2];
/// 線に沿う位置の範囲
type Range = [f64; 2];

/// 同じ線とみなす離れ mm。面と面の間に許すすき間([`bd_model::envelope::GAP`])は、外形とみなさない
const NEAR: f64 = bd_model::envelope::GAP;
/// 線のすぐ外を調べる位置 mm
const BESIDE: f64 = NEAR + 1.0;
/// 厚みを書く位置の候補の数
const SPOTS: usize = 24;

fn add([x, y]: Point, [u, v]: Point, t: f64) -> Point {
    [x + u * t, y + v * t]
}

/// 線分の長さと向き
fn along([a, b]: Segment) -> (f64, Point) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    (length, d.map(|v| v / length))
}

/// 線分のうち、どの多角形にも隠れない範囲。始まりからの距離で表す
fn exposed(segment: Segment, polygons: &[&[Point]]) -> Vec<Range> {
    let (length, u) = along(segment);
    let from = segment[0];
    let mut covered = Vec::new();
    for p in polygons {
        // 線分を延ばした直線からの離れ(左が正)と、直線に沿う位置
        let place = |q: &Point| {
            let d = [q[0] - from[0], q[1] - from[1]];
            (u[0] * d[1] - u[1] * d[0], u[0] * d[0] + u[1] * d[1])
        };
        let mut cuts: Vec<f64> = (0..p.len())
            .map(|i| (place(&p[i]), place(&p[(i + 1) % p.len()])))
            .filter(|((a, _), (b, _))| (*a > 0.0) != (*b > 0.0))
            .map(|((a, s), (b, t))| s + (t - s) * a / (a - b))
            .collect();
        cuts.sort_by(f64::total_cmp);
        covered.extend(cuts.chunks_exact(2).map(|c| [c[0], c[1]]));
    }
    covered.sort_by(|a, b| a[0].total_cmp(&b[0]));
    without(0.0, length, &covered)
}

/// 同じ直線の上の線分をまとめ、重なりとつなぎ目をなくす。直線ごとの組を返す
fn merged(mut segments: Vec<Segment>) -> Vec<Vec<Segment>> {
    // 長い線分の向きを、直線の向きとする
    segments.sort_by(|a, b| along(*b).0.total_cmp(&along(*a).0));
    let mut lines: Vec<(Point, Point, Vec<Range>)> = Vec::new();
    for s in segments {
        let place = |from: Point, u: Point| {
            s.map(|q| [q[0] - from[0], q[1] - from[1]])
                .map(|d| (u[0] * d[1] - u[1] * d[0], u[0] * d[0] + u[1] * d[1]))
        };
        let same = lines.iter_mut().find(|l| place(l.0, l.1).iter().all(|(off, _)| off.abs() <= NEAR));
        if let Some((from, u, runs)) = same {
            let [(_, a), (_, b)] = place(*from, *u);
            runs.push([a.min(b), a.max(b)]);
        } else {
            let (length, u) = along(s);
            lines.push((s[0], u, vec![[0.0, length]]));
        }
    }
    let join = |(from, u, mut runs): (Point, Point, Vec<Range>)| {
        runs.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut joined: Vec<Range> = Vec::new();
        for [a, b] in runs {
            match joined.last_mut() {
                Some(last) if a <= last[1] + NEAR => last[1] = last[1].max(b),
                _ => joined.push([a, b]),
            }
        }
        joined.into_iter().map(|r| r.map(|t| add(from, u, t))).collect()
    };
    lines.into_iter().map(join).collect()
}

/// 投影した面の辺。点にしか見えないものは除く
fn edges(face: &ProjectedFace) -> impl Iterator<Item = Segment> + '_ {
    let p = &face.base;
    (0..p.len()).map(|i| [p[i], p[(i + 1) % p.len()]]).filter(|s| along(*s).0 > 1.0)
}

/// 線分のうち、`offset` だけ離れた所が多角形に隠れない部分
fn exposed_at(s: Segment, offset: Point, polygons: &[&[Point]]) -> impl Iterator<Item = Segment> {
    let (_, u) = along(s);
    exposed(s.map(|q| add(q, offset, 1.0)), polygons).into_iter().map(move |r| r.map(|t| add(s[0], u, t)))
}

/// 線分の左右へ `distance` だけ離れる向き
fn sides(s: Segment, distance: f64) -> [Point; 2] {
    let (_, [x, y]) = along(s);
    [[-y * distance, x * distance], [y * distance, -x * distance]]
}

/// 角を書いた面の投影を合わせた、外形の線。軒の出のように、線にしか見えない面も含む。
/// けらばのように仕上げ面の輪郭と同じ所は、輪郭の線が読めるように除く
pub fn outline(p: &Projection) -> Vec<Segment> {
    let bases: Vec<&[Point]> = p.faces.iter().map(|f| &f.base[..]).collect();
    let finished: Vec<&[Point]> = p.polygons.iter().map(|q| &q[..]).collect();
    let parts = p.faces.iter().flat_map(edges).flat_map(|s| sides(s, BESIDE).map(|side| (s, side)));
    let lines = merged(parts.flat_map(|(s, side)| exposed_at(s, side, &bases)).collect()).concat();
    let inside = |s: Segment| {
        let (length, u) = along(s);
        let mut edge: Vec<Range> =
            sides(s, 1.0).iter().flat_map(|d| exposed(s.map(|q| add(q, *d, 1.0)), &finished)).collect();
        edge.sort_by(|a, b| a[0].total_cmp(&b[0]));
        without(0.0, length, &edge).into_iter().map(move |r| r.map(|t| add(s[0], u, t)))
    };
    lines.into_iter().flat_map(inside).collect()
}

/// 厚みを1度書く線
pub struct Offset {
    /// 基準線から仕上げ面までの向きと厚み
    pub offset: Point,
    /// 書く位置の候補。基準線の上の点で、線の中央に近い順
    pub spots: Vec<Point>,
}

/// 真横から見える面のうち、仕上げ面が投影の外形になるもの。同じ線の上で厚みが同じ面はまとめる
pub fn offsets(p: &Projection) -> Vec<Offset> {
    let polygons: Vec<&[Point]> = p.polygons.iter().map(|q| &q[..]).collect();
    // 同じ厚みの面の組
    let mut groups: Vec<(Point, Vec<Segment>)> = Vec::new();
    for face in &p.faces {
        let Some(offset) = face.offset else { continue };
        let probe = add(offset, offset, BESIDE / offset[0].hypot(offset[1]));
        let parts = edges(face).flat_map(|s| exposed_at(s, probe, &polygons));
        match groups.iter_mut().find(|(o, _)| (o[0] - offset[0]).hypot(o[1] - offset[1]) < 0.5) {
            Some((_, segments)) => segments.extend(parts),
            None => groups.push((offset, parts.collect())),
        }
    }
    let lines = groups.into_iter().flat_map(|(o, s)| merged(s).into_iter().map(move |runs| (o, runs)));
    lines.map(|(offset, runs)| Offset { offset, spots: spots(&runs) }).collect()
}

/// いちばん長い線分を先に、中央から両端へ向かう点の並び
fn spots(runs: &[Segment]) -> Vec<Point> {
    let mut runs = runs.to_vec();
    runs.sort_by(|a, b| along(*b).0.total_cmp(&along(*a).0));
    let ratio = |i: usize| {
        let away = i.div_ceil(2) as f64 / SPOTS as f64;
        if i.is_multiple_of(2) { 0.5 + away } else { 0.5 - away }
    };
    let on =
        |s: Segment| (0..SPOTS).map(move |i| add(s[0], [s[1][0] - s[0][0], s[1][1] - s[0][1]], ratio(i)));
    runs.into_iter().flat_map(on).collect()
}

/// 寸法線の始まりと文字の中心の候補のうち、文字がほかの文字とも図形とも重ならない、最初のもの。
/// なければ重なりのいちばん少ないもの
pub fn clear_spot(
    spots: impl Iterator<Item = (At, At)>,
    [w, h]: [f64; 2],
    shape: &[Vec<At>],
    taken: &[Label],
) -> (At, At) {
    let polygons: Vec<Vec<Point>> = shape.iter().map(|q| q.iter().map(|v| [v.0, v.1]).collect()).collect();
    let polygons: Vec<&[Point]> = polygons.iter().map(|q| &q[..]).collect();
    let overlap = |(x, y): At| {
        let texts = taken.iter().filter(|((tx, ty), [tw, th], _)| {
            (x - tx).abs() < (w + tw) / 2.0 && (y - ty).abs() < (h + th) / 2.0
        });
        // 枠の上端、中央、下端の線が、図形に隠れる長さ
        let hidden = [-0.5, 0.0, 0.5].map(|t| {
            let row = [[x - w / 2.0, y + h * t], [x + w / 2.0, y + h * t]];
            w - exposed(row, &polygons).iter().map(|[a, b]| b - a).sum::<f64>()
        });
        texts.count() as f64 * w + hidden.iter().sum::<f64>()
    };
    let costs = spots.map(|s| (s, overlap(s.1)));
    costs.reduce(|best, s| if s.1 < best.1 - 1e-6 { s } else { best }).map_or_else(Default::default, |b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 左下の角と大きさで決まる長方形
    fn rect(x: f64, z: f64, w: f64, h: f64) -> Vec<Point> {
        vec![[x, z], [x + w, z], [x + w, z + h], [x, z + h]]
    }
    fn face(base: Vec<Point>, offset: Option<Point>) -> ProjectedFace {
        ProjectedFace { base, offset }
    }
    fn projection(polygons: Vec<Vec<Point>>, faces: Vec<ProjectedFace>) -> Projection {
        let direction = bd_model::Direction::X;
        Projection { direction, polygons, faces, bottoms: Vec::new(), areas: Vec::new() }
    }
    /// 端の座標を整数に丸め、向きと順をそろえる
    fn rounded(segments: Vec<Segment>) -> Vec<[[i64; 2]; 2]> {
        let mut out: Vec<_> = segments.iter().map(|s| s.map(|p| p.map(|v| v.round() as i64))).collect();
        for s in &mut out {
            s.sort();
        }
        out.sort();
        out
    }

    #[test]
    fn seams_between_faces_are_not_part_of_the_outline() {
        // 上下の階の壁。間に、数値の端数とみなすすき間がある。線にしか見えない屋根が、壁の外へ 500 出る
        let roof = vec![[-500., 6000.], [4500., 6000.], [4500., 6000.], [-500., 6000.]];
        let faces = [rect(0., 0., 4000., 3000.), rect(0., 3000.0005, 4000., 2999.9995), roof]
            .map(|base| face(base, None));
        // 仕上げ面は、右の壁だけが基準線と同じ位置にある
        let p =
            projection(vec![rect(-600., -100., 4600., 6200.), rect(3900., 5900., 700., 200.)], faces.into());
        let expected = [
            [[-500, 6000], [4500, 6000]],
            [[0, 0], [0, 6000]],
            [[0, 0], [4000, 0]],
            [[4000, 5900], [4000, 6000]],
        ];
        assert_eq!(rounded(outline(&p)), expected);
    }

    #[test]
    fn thickness_is_written_once_for_each_line_on_the_outside() {
        let line = |x: f64, low: f64, high: f64| vec![[x, low], [x, low], [x, high], [x, high]];
        let faces = vec![
            face(line(0., 0., 3000.), Some([-100., 0.])),
            face(line(0., 3000., 6000.), Some([-100., 0.])),
            // 下の階だけ外へ出た壁と、その奥に隠れる壁
            face(line(5000., 0., 3000.), Some([150., 0.])),
            face(line(4000., 0., 2900.), Some([150., 0.])),
            face(rect(0., 0., 5000., 3000.), None),
        ];
        let polygons = vec![rect(-100., 0., 5250., 3000.), rect(-100., 3000., 4100., 3000.)];
        let p = projection(polygons, faces);
        let found: Vec<(Point, Point)> = offsets(&p).iter().map(|o| (o.offset, o.spots[0])).collect();
        assert_eq!(found, [([-100., 0.], [0., 3000.]), ([150., 0.], [5000., 1500.])]);
    }

    #[test]
    fn a_label_moves_to_a_clear_spot() {
        let shape = [vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]];
        let taken = [((8.0, 2.0), [2.0, 2.0], String::new())];
        let found = |xs: &[f64]| {
            let spots = xs.iter().map(|x| ((*x, 0.0), (*x, 2.0)));
            clear_spot(spots, [2.0, 1.0], &shape, &taken).1.0
        };
        assert_eq!(found(&[2.0, 8.0, 12.0, 13.0]), 12.0);
        // どこも重なるなら、重なりの少ない所
        assert_eq!(found(&[2.0, 4.5]), 4.5);
    }
}

//! 層と階の読み取りと検査。層は横架材の天端のレベルの集まりで、階は隣り合う層の間。
//!
//! 1つの層に高さの違うレベルを入れられるので、段差のある床や、建物の部分で階の範囲が違う場合も、
//! 床や壁に階を書かずに、使ったレベルから階が決まる。

use crate::doc::Table;
use crate::parse::Places;
use crate::position::Frame;
use crate::units::{Mm, SquareMeter};
use crate::{
    Building, Direction, EPS_MM, End, Floor, FloorLayer, Height, Member, Point, Storey, Wall, WindArea,
};

/// 横架材の天端どうしの距離(階高)として受け付ける範囲 mm
pub const STOREY_HEIGHTS: std::ops::RangeInclusive<f64> = 2_000.0..=6_000.0;

/// 床の基準の高さと、横架材の天端の差の上限 mm。レベルの指し間違いを見つけるため
const MAX_FLOOR_DEPTH: f64 = 600.0;

/// 1つでも読めない層があれば None
pub(crate) fn read_layers(t: &Table, frame: &Frame, places: &mut Places) -> Option<Vec<FloorLayer>> {
    places.insert("layers".into(), t.place());
    let mut layers: Vec<Option<FloorLayer>> = Vec::new();
    for name in t.keys() {
        let levels = read_layer(t, name, frame).filter(|levels| {
            let mut used = layers.iter().flatten().flat_map(|l| l.levels.iter().map(move |i| (i, l)));
            let Some((&level, other)) = used.find(|(i, _)| levels.contains(i)) else { return true };
            t.error(name, format!("\"{}\" は層 {} にも入っています", frame.level_name(level), other.name));
            false
        });
        places.insert(format!("layers.{name}"), t.place_of(name));
        layers.push(levels.map(|levels| FloorLayer { name: name.to_string(), levels }));
    }
    if layers.len() < 2 && !frame.is_incomplete() && !t.is_broken() {
        t.error_here("層が2つ以上必要です。階は、層と層の間です");
    }
    layers.into_iter().collect::<Option<Vec<_>>>().filter(|l| l.len() >= 2)
}

fn read_layer(t: &Table, name: &str, frame: &Frame) -> Option<Vec<usize>> {
    let names = t.required(name)?.as_array().filter(|a| !a.is_empty());
    let names: Option<Vec<&str>> = names.and_then(|a| a.iter().map(|v| v.as_str()).collect());
    let Some(names) = names else {
        t.error(name, "[\"2F梁\", \"2F段差\"] のように、レベルの名前を1つ以上並べてください");
        return None;
    };
    let mut levels = Vec::new();
    for level in names {
        let level = t.found(name, frame.level(level))?;
        if levels.contains(&level) {
            t.error(name, format!("\"{}\" が2回書かれています", frame.level_name(level)));
        }
        levels.push(level);
    }
    Some(levels)
}

/// 1つでも読めない階があるか、層の数と合わなければ None
pub(crate) fn read(
    t: &Table,
    layers: Option<&[FloorLayer]>,
    frame: &Frame,
    places: &mut Places,
) -> Option<Vec<Storey>> {
    places.insert("storeys".into(), t.place());
    let mut count = 0;
    let mut below: Option<Mm> = None;
    let storeys = t.rows(places, |name, s| {
        let storey = read_storey(name, s, frame);
        let between = layers.and_then(|l| Some([l.get(count)?, l.get(count + 1)?]));
        if let (Some(storey), Some(between)) = (&storey, between) {
            check(s, storey, between, below, frame);
        }
        below = storey.as_ref().and_then(|s| frame.z(s.floor_level));
        count += 1;
        Some(storey)
    });
    if let Some(layers) = layers
        && storeys.len() + 1 != layers.len()
    {
        // 読み込めないファイルがあれば、数の誤りとは言えない
        if !t.is_broken() {
            t.error_here(format!(
                "階が{}つ、層が{}つあります。階は層と層の間なので、層より1つ少なくしてください",
                storeys.len(),
                layers.len()
            ));
        }
        return None;
    }
    storeys.into_iter().collect()
}

fn read_storey(name: &str, s: &Table, frame: &Frame) -> Option<Storey> {
    let floor_level = s.level("floor_level", frame);
    let wind_area = s.table("wind_area").and_then(|w| {
        let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
        w.finish();
        Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) })
    });
    Some(Storey { name: name.to_string(), floor_level: floor_level?, wind_area: wind_area? })
}

/// `below` は1つ下の階の床の基準の高さ
fn check(t: &Table, s: &Storey, [lower, upper]: [&FloorLayer; 2], below: Option<Mm>, frame: &Frame) {
    // 高さの分からないレベルは、レベルの側で知らせてある
    let heights = |l: &FloorLayer| {
        l.levels.iter().map(|&i| Some((i, frame.z(i)?.0))).collect::<Option<Vec<(usize, f64)>>>()
    };
    let (Some(lower), Some(upper)) = (heights(lower), heights(upper)) else { return };
    // どのレベルにも、相手の層に、階高になる距離のレベルが要る
    let fits = |low: f64, high: f64| STOREY_HEIGHTS.contains(&(high - low));
    let odd = (upper.iter().find(|(_, z)| !lower.iter().any(|(_, low)| fits(*low, *z))))
        .or_else(|| lower.iter().find(|(_, z)| !upper.iter().any(|(_, high)| fits(*z, *high))));
    if let Some(&(level, _)) = odd {
        let distances = lower.iter().flat_map(|(_, low)| upper.iter().map(move |(_, high)| high - low));
        let message = match (lower.len(), upper.len()) {
            (1, 1) => format!(
                "{} の階高(下の層から上の層まで)が {} mm になります(2000〜6000 mm)。層は低い順に書いてください",
                s.name,
                distances.sum::<f64>()
            ),
            _ => format!(
                "{} の階高が 2000〜6000 mm になる相手のレベルが、レベル \"{}\" にはありません。層の分け方を確かめてください",
                s.name,
                frame.level_name(level)
            ),
        };
        t.error_here(message);
    }
    let Some(floor) = frame.z(s.floor_level) else { return };
    if !lower.iter().any(|(_, z)| (floor.0 - z).abs() <= MAX_FLOOR_DEPTH) {
        t.error(
            "floor_level",
            format!(
                "下の層のどのレベルとも、差が {MAX_FLOOR_DEPTH} mm を超えています。階は低い順に書いてください"
            ),
        );
    } else if below.is_some_and(|below| floor.0 - below.0 < EPS_MM) {
        t.error("floor_level", "1つ下の階の floor_level より高くしてください");
    }
}

/// 階の床を、上下の高さが変わらない範囲に分けた1つ
#[derive(Debug, Clone, Copy)]
pub struct Piece {
    pub area: SquareMeter,
    /// 階の床の外周になっている辺の長さ
    pub outer: Mm,
    /// 階高
    pub height: Mm,
    /// 階高が仮定か。上の層に高さの違うレベルがあり、真上に床がなければ、
    /// `height` を、階高の範囲([`STOREY_HEIGHTS`])でいちばん高いレベルまでの距離とみなす
    pub assumed: bool,
}

impl Building {
    /// 高さが属する層。レベルの名前で決め、レベルからずれていれば、同じ高さのレベルのある層。
    /// なければ、階の途中の高さ
    pub fn layer_of(&self, height: Height) -> Option<usize> {
        if height.same(self.levels[height.level].z) {
            return self.layers.iter().position(|l| l.levels.contains(&height.level));
        }
        let mut found = (0..self.layers.len()).filter(|&i| self.layer_has(i, height));
        // 2つの層に同じ高さのレベルがあれば、どちらとも決めない
        found.next().filter(|_| found.next().is_none())
    }

    /// 上下端が階の上下の層にある壁が、壁に沿うどこでも、その場所の床から上の床までにそろうか。
    /// 段差の境界では、どちらかの側で、上下端の両方がそろえばよい。
    /// 段差のある層に、下屋の上のように床がなく高さの分からない所があれば、決められないので None
    pub fn fits(&self, wall: &Wall, storey: usize) -> Option<bool> {
        let layers = [storey, storey + 1];
        if !layers.iter().any(|&l| self.is_stepped(l)) {
            return Some(true);
        }
        let ([start, end], line) = wall.span();
        let along_x = wall.direction == Direction::X;
        let floors = (storey.saturating_sub(1)..=storey + 1).flat_map(|l| self.storey_floors(l));
        let corners = floors.flat_map(|f| &f.outline);
        let mut cuts: Vec<f64> = corners.map(|p| if along_x { p.x.0 } else { p.y.0 }).collect();
        cuts.retain(|v| start < *v && *v < end);
        cuts.extend([start, end]);
        cuts.sort_by(f64::total_cmp);
        let mut known = true;
        for (a, b) in cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| *b - *a > EPS_MM) {
            let middle = (a + b) / 2.0;
            // 線の両側をわずかに外れた点で調べる
            let sides = [-2.0, 2.0].map(|v| {
                let side = line + v * EPS_MM;
                if along_x { [middle, side] } else { [side, middle] }
            });
            let mut bottom = self.ends_at(storey, wall.bottom, sides);
            // 壁は床の上に立つので、片側に床があれば、下端はその床にそろえる
            if bottom.iter().any(Option::is_some) {
                bottom = bottom.map(|side| side.or(Some(false)));
            }
            let top = self.ends_at(storey + 1, wall.top, sides);
            let sides = [0, 1].map(|i| match (bottom[i], top[i]) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            });
            if sides.contains(&Some(true)) {
                continue;
            }
            if sides == [Some(false); 2] {
                return Some(false);
            }
            known = false;
        }
        known.then_some(true)
    }

    /// 線の両側の、それぞれの層の高さが `z` か。床がなく、決められなければ None
    fn ends_at(&self, layer: usize, z: Height, sides: [[f64; 2]; 2]) -> [Option<bool>; 2] {
        if !self.is_stepped(layer) {
            return [Some(true); 2];
        }
        let floors = sides.map(|[x, y]| self.storey_floors(layer).find(|f| f.region().contains_point(x, y)));
        let nowhere = floors.iter().all(Option::is_none);
        // 下の階の床があるのに、この層の床がない側は、下屋か吹抜け
        let open = |[x, y]: [f64; 2]| {
            layer.checked_sub(1).is_some_and(|below| self.storey_region(below).contains_point(x, y))
        };
        [0, 1].map(|i| match floors[i] {
            Some(f) => Some(f.height.same(z.z)),
            None if nowhere || open(sides[i]) => None,
            None => Some(false),
        })
    }

    /// 部材の端 `end` に近い、層の高さ。段差があれば、その位置の床(境界では両側)の低い方と高い方。
    /// 床がなければ、端の基準のレベル。それも層になければ、層全体の範囲
    pub(crate) fn layer_near(&self, layer: usize, end: End) -> [Mm; 2] {
        if !self.is_stepped(layer) {
            return self.layer_range(layer);
        }
        let heights = self.floors_near(layer, end.at);
        let base = end.height.level;
        if heights.is_empty() && self.layers[layer].levels.contains(&base) {
            return [self.levels[base].z; 2];
        }
        let low = heights.iter().copied().reduce(f64::min);
        let high = heights.iter().copied().reduce(f64::max);
        low.zip(high).map_or_else(|| self.layer_range(layer), |(low, high)| [Mm(low), Mm(high)])
    }

    /// 平面の位置にある、層の床の高さ。境界では両側
    fn floors_near(&self, layer: usize, at: Point) -> Vec<f64> {
        let around = [-2.0, 2.0].map(|v| v * EPS_MM);
        let corners = around.map(|dx| around.map(|dy| [at.x.0 + dx, at.y.0 + dy]));
        let near = |f: &&Floor| corners.iter().flatten().any(|[x, y]| f.region().contains_point(*x, *y));
        self.storey_floors(layer).filter(near).map(|f| f.height.z.0).collect()
    }

    /// 傾いた部材が、階に入るいちばん低い高さ。入らなければ None。
    /// 段差をまたげば床と天井の高さが途中で変わるので、変わりうる高さで区切って、それぞれの中央で調べる
    pub(crate) fn lowest_inside(&self, m: &Member, storey: usize) -> Option<Mm> {
        let [low, high] = m.low_high();
        let (bottom, top) = (low.height.z.0, high.height.z.0);
        let layers = [storey, storey + 1];
        let levels = layers.iter().flat_map(|&l| &self.layers[l].levels).map(|&i| self.levels[i].z.0);
        let corners = layers.iter().flat_map(|&l| self.storey_floors(l)).flat_map(|f| &f.outline);
        let crossings = corners.flat_map(|p| {
            let at =
                |from: Mm, to: Mm, line: Mm| bottom + (top - bottom) * (line.0 - from.0) / (to.0 - from.0);
            [at(low.at.x, high.at.x, p.x), at(low.at.y, high.at.y, p.y)]
        });
        // 傾きに直交する向きの辺は、割り算が有限にならず、ここで除かれる
        let mut cuts: Vec<f64> = levels.chain(crossings).filter(|z| bottom < *z && *z < top).collect();
        cuts.extend([bottom, top]);
        cuts.sort_by(f64::total_cmp);
        let inside = |z: f64| {
            let at = m.at_height(Mm(z));
            let [floor, _] = self.layer_near(storey, End { at, ..low });
            let [_, ceiling] = self.layer_near(storey + 1, End { at, ..high });
            floor.0 < z && z < ceiling.0
        };
        let mut parts = cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| *b - *a > EPS_MM);
        parts.find(|(a, b)| inside((*a + *b) / 2.0)).map(|(a, _)| Mm(*a))
    }

    fn layer_has(&self, layer: usize, height: Height) -> bool {
        self.layers[layer].levels.iter().any(|&i| height.same(self.levels[i].z))
    }

    /// 層の、いちばん低いレベルといちばん高いレベルの高さ
    pub fn layer_range(&self, layer: usize) -> [Mm; 2] {
        let z = self.layers[layer].levels.iter().map(|&i| self.levels[i].z.0);
        let (low, high) =
            z.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), z| (low.min(z), high.max(z)));
        [Mm(low), Mm(high)]
    }

    /// 層に高さの違うレベルがあるか
    pub fn is_stepped(&self, layer: usize) -> bool {
        let [low, high] = self.layer_range(layer);
        high.0 - low.0 > EPS_MM
    }

    /// 階の床を、階高の変わらない範囲に分ける
    pub fn storey_pieces(&self, storey: usize) -> Vec<Piece> {
        let (here, above) = (self.storey_region(storey), self.storey_region(storey + 1));
        let height_at = |layer: usize, [x, y]: [f64; 2]| {
            self.storey_floors(layer).find(|f| f.region().contains_point(x, y)).map(|f| f.height.z)
        };
        // 階高の範囲にある、いちばん高いレベル。どのレベルにも範囲に入る相手があることは、入力の検査で確かめてある
        let highest = |bottom: Mm| {
            let levels = self.layers[storey + 1].levels.iter().map(|&i| self.levels[i].z);
            let fits = levels.filter(|z| STOREY_HEIGHTS.contains(&(z.0 - bottom.0))).map(|z| z.0);
            fits.reduce(f64::max).map_or(self.layer_range(storey + 1)[1], Mm)
        };
        let stepped = self.is_stepped(storey + 1);
        let mut pieces = Vec::new();
        for (center, area, outer) in here.pieces(&above) {
            let Some(bottom) = height_at(storey, center) else { continue };
            let top = height_at(storey + 1, center);
            pieces.push(Piece {
                area,
                outer,
                height: top.unwrap_or_else(|| highest(bottom)) - bottom,
                assumed: top.is_none() && stepped,
            });
        }
        pieces
    }

    /// 階高の最小と最大。床がなければ None
    pub fn storey_heights(&self, storey: usize) -> Option<[Mm; 2]> {
        self.storey_pieces(storey).iter().map(|p| p.height.0).fold(None, |range: Option<[Mm; 2]>, h| {
            let [low, high] = range.unwrap_or([Mm(h); 2]);
            Some([Mm(low.0.min(h)), Mm(high.0.max(h))])
        })
    }
}

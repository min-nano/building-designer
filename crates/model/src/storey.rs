//! 層と階の読み取りと検査。層は代表の横架材の天端と、そこからずれた天端のレベルを持ち、階は下の層と上の層の組。
//!
//! 1つの層に高さの違うレベルを入れられるので、段差のある床や、建物の部分で階の範囲が違う場合も、
//! 床や壁に階を書かずに、使ったレベルから階が決まる。上の階が棟に分かれていれば、層も階も棟ごとに分ける。

use crate::doc::Table;
use crate::parse::Places;
use crate::position::Frame;
use crate::units::{Mm, SquareMeter};
use crate::{
    Building, Direction, EPS_MM, End, Floor, FloorLayer, Height, Member, Point, Region, Storey, Wall,
    WindArea,
};

/// 横架材の天端どうしの距離(階高)として受け付ける範囲 mm
pub const STOREY_HEIGHTS: std::ops::RangeInclusive<f64> = 2_000.0..=6_000.0;

/// 床の基準の高さと、横架材の天端の差の上限 mm。レベルの指し間違いを見つけるため
const MAX_FLOOR_DEPTH: f64 = 600.0;

const OFFSETS: &str = "offset_beam_levels";

/// 1つでも読めない層か、読み込めないファイルがあれば None
pub(crate) fn read_layers(t: &Table, frame: &Frame, places: &mut Places) -> Option<Vec<FloorLayer>> {
    places.insert("layers".into(), t.place());
    let mut layers: Vec<Option<FloorLayer>> = Vec::new();
    for name in t.keys() {
        places.insert(format!("layers.{name}"), t.place_of(name));
        let layer = t.optional_table(name).and_then(|l| {
            let layer = read_layer(name, &l, &layers, frame);
            l.finish();
            layer
        });
        layers.push(layer);
    }
    if layers.len() < 2 && !frame.is_incomplete() && !t.is_broken() {
        t.error_here("層が2つ以上必要です。階は、層と層の間です");
    }
    // 読み込めないファイルがあれば、階に書かれた層がないとは言えないので、階の検査へ進まない
    layers.into_iter().collect::<Option<Vec<_>>>().filter(|l| l.len() >= 2 && !t.is_broken())
}

fn read_layer(name: &str, t: &Table, before: &[Option<FloorLayer>], frame: &Frame) -> Option<FloorLayer> {
    let beam_level = t.level("beam_level", frame);
    let offsets = if t.has(OFFSETS) { read_offsets(t, frame) } else { Some(Vec::new()) };
    let levels: Option<Vec<usize>> = beam_level.zip(offsets).map(|(l, o)| [vec![l], o].concat());
    let levels = levels.filter(|levels| {
        if levels[1..].contains(&levels[0]) {
            t.error(OFFSETS, "代表の高さ(beam_level)と同じレベルは書けません");
            return false;
        }
        true
    });
    let levels = levels.filter(|levels| {
        let mut used = before.iter().flatten().flat_map(|l| l.levels.iter().map(move |i| (i, l)));
        let Some((&level, other)) = used.find(|(i, _)| levels.contains(i)) else { return true };
        let message = format!("\"{}\" は層 {} にも入っています", frame.level_name(level), other.name);
        t.error(if level == levels[0] { "beam_level" } else { OFFSETS }, message);
        false
    });
    let floor_level = if t.has("floor_level") { Some(t.level("floor_level", frame)) } else { None };
    let levels = levels?;
    // 高さの分からないレベルは、レベルの側で知らせてある
    if let Some((floor, beam)) = floor_level.flatten().and_then(|l| frame.z(l)).zip(frame.z(levels[0]))
        && (floor.0 - beam.0).abs() > MAX_FLOOR_DEPTH
    {
        t.error("floor_level", format!("beam_level との差が {MAX_FLOOR_DEPTH} mm を超えています"));
        return None;
    }
    let floor_level = match floor_level {
        Some(level) => Some(level?),
        None => None,
    };
    Some(FloorLayer { name: name.to_string(), levels, floor_level })
}

/// 代表の高さからずれた、横架材の天端のレベル
fn read_offsets(t: &Table, frame: &Frame) -> Option<Vec<usize>> {
    let key = OFFSETS;
    let names = t.required(key)?.as_array().filter(|a| !a.is_empty());
    let names: Option<Vec<&str>> = names.and_then(|a| a.iter().map(|v| v.as_str()).collect());
    let Some(names) = names else {
        t.error(key, "[\"2F段差\"] のように、レベルの名前を1つ以上並べてください");
        return None;
    };
    let mut levels = Vec::new();
    for level in names {
        let level = t.found(key, frame.level(level))?;
        if levels.contains(&level) {
            t.error(key, format!("\"{}\" が2回書かれています", frame.level_name(level)));
            return None;
        }
        levels.push(level);
    }
    Some(levels)
}

/// 1つでも読めない階があれば None。`layers` は、読めない層があれば None
pub(crate) fn read(
    t: &Table,
    layers: Option<&[FloorLayer]>,
    frame: &Frame,
    places: &mut Places,
) -> Option<Vec<Storey>> {
    places.insert("storeys".into(), t.place());
    let mut read: Vec<Storey> = Vec::new();
    let rows = t.rows(places, |name, s| {
        let storey = read_storey(name, s, layers);
        if let (Some(storey), Some(layers)) = (&storey, layers) {
            if !check_order(s, storey, &read, layers) {
                return Some(None);
            }
            let lower = &layers[storey.lower_layer];
            if lower.floor_level.is_none() {
                let message = format!(
                    "層 {} に floor_level(床の基準のレベル)を書いてください。階の床になる層に要ります",
                    lower.name
                );
                s.error("lower_layer", message);
            }
            read.push(storey.clone());
        }
        Some(storey)
    });
    let storeys = rows.into_iter().collect::<Option<Vec<Storey>>>()?;
    let layers = layers?;
    for storey in &storeys {
        check_heights(t, storey, &storeys, layers, frame);
    }
    let unused = layers.iter().enumerate().find(|(i, _)| !storeys.iter().any(|s| s.layers().contains(i)));
    // 読み込めないファイルがあれば、使っていないとは言えない
    if let Some((_, layer)) = unused
        && !t.is_broken()
    {
        t.error_here(format!("層 {} を、下か上の層とする階がありません", layer.name));
    }
    (!storeys.is_empty()).then_some(storeys)
}

fn read_storey(name: &str, s: &Table, layers: Option<&[FloorLayer]>) -> Option<Storey> {
    let [lower_layer, upper_layer] = ["lower_layer", "upper_layer"].map(|key| {
        let (name, layers) = (s.string(key)?, layers?);
        let found = layers.iter().position(|l| l.name == name);
        if found.is_none() {
            let known: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
            s.error(key, format!("layers に \"{name}\" がありません({} のどれか)", known.join("、")));
        }
        found
    });
    let wind_area = s.table("wind_area").and_then(|w| {
        let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
        w.finish();
        Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) })
    });
    Some(Storey {
        name: name.to_string(),
        lower_layer: lower_layer?,
        upper_layer: upper_layer?,
        wind_area: wind_area?,
    })
}

/// 上下の層のつながりを、先に書かれた階と比べる。正しければ true
fn check_order(t: &Table, s: &Storey, before: &[Storey], layers: &[FloorLayer]) -> bool {
    let name = |layer: usize| &layers[layer].name;
    if s.lower_layer == s.upper_layer {
        t.error("upper_layer", "下の層(lower_layer)と同じです");
    } else if let Some(same) = before.iter().find(|o| o.layers() == s.layers()) {
        t.error_here(format!("上下の層が、階 {} と同じです", same.name));
    } else if let Some(upper) = before.iter().find(|o| o.lower_layer == s.upper_layer) {
        let message = format!(
            "層 {} を下の層とする階 {} より先に書いてください。階は低い順に書きます",
            name(s.upper_layer),
            upper.name
        );
        t.error("upper_layer", message);
    } else {
        return true;
    }
    false
}

/// 階高。代表の高さの間の距離のほか、ずれた高さも確かめる。
/// ずれた高さは、下の層か上の層を共有する階があれば、どれかの階で階高になればよい(棟に分かれた階が、段差のある床に載る場合など)
fn check_heights(t: &Table, s: &Storey, storeys: &[Storey], layers: &[FloorLayer], frame: &Frame) {
    // 高さの分からないレベルは、レベルの側で知らせてある
    let heights = |layer: usize| layers[layer].levels.iter().map(|&i| Some((i, frame.z(i)?.0))).collect();
    let all = |of: Vec<usize>| -> Option<Vec<(usize, f64)>> {
        Some(of.into_iter().map(heights).collect::<Option<Vec<Vec<_>>>>()?.concat())
    };
    let uppers = storeys.iter().filter(|o| o.lower_layer == s.lower_layer).map(|o| o.upper_layer);
    let lowers = storeys.iter().filter(|o| o.upper_layer == s.upper_layer).map(|o| o.lower_layer);
    let [low, high] = s.layers().map(|i| frame.z(layers[i].levels[0]));
    if let Some((low, high)) = low.zip(high)
        && !STOREY_HEIGHTS.contains(&(high.0 - low.0))
    {
        let height = high.0 - low.0;
        let message =
            format!("{} の階高(上下の層の beam_level の間)が {height} mm になります(2000〜6000 mm)", s.name);
        return t.error(&s.name, message);
    }
    let (Some(lower), Some(upper)): (Option<Vec<_>>, Option<Vec<_>>) =
        (heights(s.lower_layer), heights(s.upper_layer))
    else {
        return;
    };
    let (Some(lowers), Some(uppers)) = (all(lowers.collect()), all(uppers.collect())) else { return };
    // どのレベルにも、相手の層に、階高になる距離のレベルが要る
    let fits = |low: f64, high: f64| STOREY_HEIGHTS.contains(&(high - low));
    let odd = (upper.iter().find(|(_, z)| !lowers.iter().any(|(_, low)| fits(*low, *z))))
        .or_else(|| lower.iter().find(|(_, z)| !uppers.iter().any(|(_, high)| fits(*z, *high))));
    let Some(&(level, _)) = odd else { return };
    let message = format!(
        "{} の階高が 2000〜6000 mm になる相手のレベルが、レベル \"{}\" にはありません。層の分け方を確かめてください",
        s.name,
        frame.level_name(level)
    );
    t.error(&s.name, message);
}

impl FloorLayer {
    /// 横架材の天端か床の高さとして、このレベルを書いているか
    fn names(&self, level: usize) -> bool {
        self.levels.contains(&level) || self.floor_level == Some(level)
    }

    /// 層を代表するレベル。床の基準のレベルで、なければ(小屋)横架材の天端の代表のレベル
    pub(crate) fn reference(&self) -> usize {
        self.floor_level.unwrap_or(self.levels[0])
    }
}

/// 層を代表するレベルの番号(重複なし)。階の下の層を低い階から並べ、上に階のない層を続ける
pub(crate) fn reference_levels(layers: &[FloorLayer], storeys: &[Storey]) -> Vec<usize> {
    let tops = (0..layers.len()).filter(|i| !storeys.iter().any(|s| s.lower_layer == *i));
    let ordered = storeys.iter().map(|s| s.lower_layer).chain(tops);
    ordered.map(|i| layers[i].reference()).fold(Vec::new(), |mut found, level| {
        if !found.contains(&level) {
            found.push(level);
        }
        found
    })
}

impl Storey {
    /// 下の層と上の層
    pub fn layers(&self) -> [usize; 2] {
        [self.lower_layer, self.upper_layer]
    }
}

impl Building {
    /// 高さが属する層。基準のレベルを書いた層に、同じ高さの横架材の天端があれば、その層。
    /// なければ、レベルからずれた高さは、同じ高さの横架材の天端のある層。それもなければ、階の途中の高さ
    pub fn layer_of(&self, height: Height) -> Option<usize> {
        let all = || 0..self.layers.len();
        let has = |i: &usize| self.layer_has(*i, height);
        // 棟が違う層に同じ高さのレベルがあっても、基準のレベルの層を選ぶ
        let own = all().filter(|&i| self.layers[i].names(height.level)).find(has);
        // 層に書いていないレベルそのものは、高さが同じでも層とみなさない
        if own.is_some() || height.same(self.levels[height.level].z) {
            return own;
        }
        let mut found = all().filter(has);
        // 2つの層に同じ高さのレベルがあれば、どちらとも決めない
        found.next().filter(|_| found.next().is_none())
    }

    /// 上下端が階の上下の層にある壁が、壁に沿うどこでも、その場所の床から上の床までにそろうか。
    /// 段差の境界では、どちらかの側で、上下端の両方がそろえばよい。
    /// 段差のある層に、下屋の上のように床がなく高さの分からない所があれば、決められないので None
    pub fn fits(&self, wall: &Wall, storey: usize) -> Option<bool> {
        let layers = self.storeys[storey].layers();
        let [lower, upper] = layers;
        if !layers.iter().any(|&l| self.is_stepped(l)) {
            return Some(true);
        }
        let ([start, end], line) = wall.span();
        let along_x = wall.direction == Direction::X;
        let floors = self.layers_under(lower).chain(layers).flat_map(|l| self.layer_floors(l));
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
            let mut bottom = self.ends_at(lower, wall.bottom, sides);
            // 壁は床の上に立つので、片側に床があれば、下端はその床にそろえる
            if bottom.iter().any(Option::is_some) {
                bottom = bottom.map(|side| side.or(Some(false)));
            }
            let top = self.ends_at(upper, wall.top, sides);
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
        let floors = sides.map(|[x, y]| self.layer_floors(layer).find(|f| f.region().contains_point(x, y)));
        let nowhere = floors.iter().all(Option::is_none);
        // 下の階の床があるのに、この層の床がない側は、下屋か吹抜け
        let open = |[x, y]: [f64; 2]| {
            self.layers_under(layer).any(|below| self.layer_region(below).contains_point(x, y))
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
        let l = &self.layers[layer];
        if heights.is_empty() && l.names(base) {
            // 床の高さを基準にしていれば、横架材の天端の代表の高さ
            let level = if l.levels.contains(&base) { base } else { l.levels[0] };
            return [self.levels[level].z; 2];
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
        self.layer_floors(layer).filter(near).map(|f| f.height.z.0).collect()
    }

    /// 傾いた部材が、階に入るいちばん低い高さ。入らなければ None。
    /// 段差をまたげば床と天井の高さが途中で変わるので、変わりうる高さで区切って、それぞれの中央で調べる
    pub(crate) fn lowest_inside(&self, m: &Member, storey: usize) -> Option<Mm> {
        let [low, high] = m.low_high();
        let (bottom, top) = (low.height.z.0, high.height.z.0);
        let layers = self.storeys[storey].layers();
        // 端が層にあれば、床のない所でも、その層より先の階には入らない
        if self.layer_of(low.height).is_some_and(|l| !self.leads(l, layers[0]))
            || self.layer_of(high.height).is_some_and(|l| !self.leads(layers[1], l))
        {
            return None;
        }
        let levels = layers.iter().flat_map(|&l| &self.layers[l].levels).map(|&i| self.levels[i].z.0);
        let corners = layers.iter().flat_map(|&l| self.layer_floors(l)).flat_map(|f| &f.outline);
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
            // 床のない所では、その層のレベルを基準にした端の高さによる
            let near = |layer: usize, ends: [End; 2]| {
                let named = |e: &End| self.layers[layer].names(e.height.level);
                self.layer_near(layer, End { at, ..ends.into_iter().find(named).unwrap_or(low) })
            };
            let [floor, _] = near(layers[0], [low, high]);
            let [_, ceiling] = near(layers[1], [high, low]);
            floor.0 < z && z < ceiling.0
        };
        let mut parts = cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| *b - *a > EPS_MM);
        parts.find(|(a, b)| inside((*a + *b) / 2.0)).map(|(a, _)| Mm(*a))
    }

    /// 高さが属する層の床の範囲。床がなければ、つながる下の層の床。別の棟の床は見ない。
    /// 高さが層になければ、属する階の床の層から探す
    pub(crate) fn region_at_or_below(&self, height: Height) -> Region<'_> {
        let levels = reference_levels(&self.layers, &self.storeys);
        let mut layers = self.layer_of(height).map_or_else(
            || {
                let level = levels[self.storey_of(height)];
                (0..self.layers.len()).filter(|&l| self.layers[l].reference() == level).collect()
            },
            |layer| vec![layer],
        );
        while !layers.is_empty() {
            // 層にない高さの床は、基準のレベルを書いた層の床。どの層にも書いていないレベルなら、属する階の床
            let here = |f: &&Floor| {
                let level = f.height.level;
                if let Some(layer) = self.layer_of(f.height) {
                    return layers.contains(&layer);
                }
                let named = self.layers.iter().any(|l| l.names(level));
                let level = if named { level } else { levels[self.storey_of(f.height)] };
                layers.iter().any(|&l| self.layers[l].names(level))
            };
            let floors = self.floors.iter().filter(here);
            let region: Region = floors.map(|f| f.outline.as_slice()).collect();
            if !region.is_empty() {
                return region;
            }
            layers = layers.iter().flat_map(|&l| self.layers_under(l)).collect();
        }
        Region::default()
    }

    /// その層を上の層とする階の、下の層
    fn layers_under(&self, layer: usize) -> impl Iterator<Item = usize> {
        self.storeys.iter().filter(move |s| s.upper_layer == layer).map(|s| s.lower_layer)
    }

    /// 層 `from` から階を上がって層 `to` に着くか。同じ層も含む。別の棟の層なら false
    pub(crate) fn leads(&self, from: usize, to: usize) -> bool {
        // 階は低い順なので、1回たどれば足りる
        let mut reached = vec![from];
        for s in &self.storeys {
            if reached.contains(&s.lower_layer) {
                reached.push(s.upper_layer);
            }
        }
        reached.contains(&to)
    }

    /// 階が枝分かれせず、下から順に積み重なっているか。棟に分かれていれば false
    pub fn is_single_stack(&self) -> bool {
        self.storeys.windows(2).all(|s| s[1].lower_layer == s[0].upper_layer)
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

    /// 階高。上下の層の、横架材の天端の代表の高さの間の距離。段差のある所の高さは、設計者が代表の高さの決め方で考える
    pub fn storey_height(&self, storey: usize) -> Mm {
        let [bottom, top] = self.storeys[storey].layers().map(|i| self.levels[self.layers[i].levels[0]].z);
        top - bottom
    }
}

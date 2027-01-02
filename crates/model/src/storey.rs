//! 層と階の読み取りと検査。層は横架材の天端の代表の高さと、実際の天端のレベルを持ち、階は下の層と上の層の組。
//!
//! 1つの層に高さの違うレベルを入れられるので、段差のある床や、建物の部分で階の範囲が違う場合も、
//! 床や壁に階を書かずに、使ったレベルから階が決まる。上の階が棟に分かれていれば、層も階も棟ごとに分ける。

use crate::doc::Table;
use crate::parse::Places;
use crate::position::Frame;
use crate::units::{Mm, SquareMeter};
use crate::{
    Alignment, Bearing, Building, End, Floor, FloorLayer, Height, Member, MemberRole, Point, Region, Storey,
    Wall, WindArea, round_off,
};

/// 横架材の天端どうしの距離(階高)として受け付ける範囲 mm
pub const STOREY_HEIGHTS: std::ops::RangeInclusive<f64> = 2_000.0..=6_000.0;

/// 床の基準の高さと、横架材の天端の差の上限 mm。レベルの指し間違いを見つけるため
pub(crate) const MAX_FLOOR_DEPTH: f64 = 600.0;

const OTHERS: &str = "other_beam_levels";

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
    let beam_level = t.height("beam_level", frame);
    let others = if t.has(OTHERS) { read_others(t, frame) } else { Some(Vec::new()) };
    let levels: Option<Vec<usize>> = beam_level.zip(others).map(|(l, o)| [vec![l.level], o].concat());
    let levels = levels.filter(|levels| {
        if levels[1..].contains(&levels[0]) {
            t.error(OTHERS, "beam_level に書いたレベルは、重ねて書けません");
            return false;
        }
        true
    });
    let levels = levels.filter(|levels| {
        let mut used = before.iter().flatten().flat_map(|l| l.levels.iter().map(move |i| (i, l)));
        let Some((&level, other)) = used.find(|(i, _)| levels.contains(i)) else { return true };
        let message = format!("\"{}\" は層 {} にも入っています", frame.level_name(level), other.name);
        t.error(if level == levels[0] { "beam_level" } else { OTHERS }, message);
        false
    });
    let floor_level = if t.has("floor_level") { Some(t.height("floor_level", frame)) } else { None };
    let (levels, beam_level) = (levels?, beam_level?);
    let floor_level = match floor_level {
        Some(floor) => Some(floor?),
        None => None,
    };
    if let Some(floor) = floor_level {
        // 代表の高さをレベルからずらしていれば、レベルの方に近くてもよい
        let far = |z: Mm| (floor.z.0 - z.0).abs() > MAX_FLOOR_DEPTH;
        if far(beam_level.z) && frame.z(beam_level.level).is_none_or(far) {
            t.error("floor_level", format!("beam_level との差が {MAX_FLOOR_DEPTH} mm を超えています"));
            return None;
        }
    }
    Some(FloorLayer { name: name.to_string(), beam_level, levels, floor_level })
}

/// `beam_level` のレベルのほかの、横架材の天端のレベル
fn read_others(t: &Table, frame: &Frame) -> Option<Vec<usize>> {
    let key = OTHERS;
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
            check_floor_level(s, storey, layers);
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
    // "auto" は、面の形から求める。省いたときに黙って求めず、どちらかを必ず書いてもらう
    let wind_area = if s.optional("wind_area").is_some_and(|w| w.as_str() == Some("auto")) {
        Some(None)
    } else {
        s.table("wind_area").and_then(|w| {
            let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
            w.finish();
            Some(Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) }))
        })
    };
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

/// 階の床になる層に床の代表の高さがあり、上の層がそれより高いか
fn check_floor_level(t: &Table, s: &Storey, layers: &[FloorLayer]) {
    let [lower, upper] = s.layers().map(|i| &layers[i]);
    let Some(floor) = lower.floor_level else {
        let message = format!(
            "層 {} に floor_level(床の代表の高さ)を書いてください。階の床になる層に要ります",
            lower.name
        );
        return t.error("lower_layer", message);
    };
    if upper.reference().z.0 - floor.z.0 <= round_off([upper.reference().z.0, floor.z.0]) {
        let message = format!(
            "層 {} の高さ(floor_level。なければ beam_level)が、階の床(層 {} の floor_level)より高くありません",
            upper.name, lower.name
        );
        t.error("upper_layer", message);
    }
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
    let [low, high] = s.layers().map(|i| layers[i].beam_level.z.0);
    let height = high - low;
    if !STOREY_HEIGHTS.contains(&height) {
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
    /// 層を代表する高さ。床の代表の高さで、なければ(小屋)横架材の天端の代表の高さ
    pub(crate) fn reference(&self) -> Height {
        self.floor_level.unwrap_or(self.beam_level)
    }
}

/// 層を代表する高さ(重複なし)。階の下の層を低い階から並べ、上に階のない層を続ける
pub(crate) fn reference_heights(layers: &[FloorLayer], storeys: &[Storey]) -> Vec<Height> {
    let eps = round_off(layers.iter().map(|l| l.reference().z.0));
    let tops = (0..layers.len()).filter(|i| !storeys.iter().any(|s| s.lower_layer == *i));
    let ordered = storeys.iter().map(|s| s.lower_layer).chain(tops);
    ordered.map(|i| layers[i].reference()).fold(Vec::new(), |mut found: Vec<Height>, height| {
        if !found.iter().any(|f| f.is(height, eps)) {
            found.push(height);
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

impl Member {
    /// 柱の芯から `bearing` の向きに、柱の面で止めた横架材とつながるとみなす距離 mm。
    /// 斜めの向きでは、柱の面の位置を丸めて書いても届くように、いちばん遠い角までとする
    pub fn reach(&self, bearing: Bearing) -> f64 {
        let [x, y] = self.size().map(|v| v.0);
        let is_slanted = bearing.axis().is_none();
        if is_slanted { x.hypot(y) / 2.0 } else { bearing.extent(self.section.shape)[0] / 2.0 }
    }
}

/// 高さ `end` が、横架材の下端から天端までの間にあるか
pub fn is_within([bottom, top]: [f64; 2], end: f64, eps: f64) -> bool {
    bottom < end + eps && top > end - eps
}

impl Building {
    /// 高さが属する層。基準のレベルを書いた層に、同じ高さの横架材の天端があれば、その層。
    /// なければ、レベルからずれた高さは、同じ高さの横架材の天端のある層。それもなければ、階の途中の高さ
    pub fn layer_of(&self, height: Height) -> Option<usize> {
        let all = || 0..self.layers.len();
        let has = |i: &usize| self.layer_has(*i, height);
        // 棟が違う層に同じ高さのレベルがあっても、基準のレベルの層を選ぶ
        let beam = all().filter(|&i| self.layers[i].levels.contains(&height.level)).find(has);
        if beam.is_some() {
            return beam;
        }
        // あてはまる層が2つあれば、どちらとも決めない
        let only = |found: &mut dyn Iterator<Item = usize>| found.next().filter(|_| found.next().is_none());
        let mut own = all().filter(|&i| self.names(i, height.level)).filter(has).peekable();
        // 層に書いていないレベルそのものは、高さが同じでも層とみなさない
        if own.peek().is_some() || height.same(self.levels[height.level].z, self.eps) {
            return only(&mut own);
        }
        only(&mut all().filter(has))
    }

    /// 層の横架材と、その天端の高さ mm
    pub fn layer_beams(&self, layer: usize) -> impl Iterator<Item = (&Member, f64)> {
        let [low, high] = self.layer_range(layer);
        let beams =
            self.members.iter().filter(|m| matches!(m.role, MemberRole::Beam(_)) && m.is_horizontal());
        beams
            .map(|m| {
                let rise = if m.alignment == Alignment::Center { m.size()[1].0 / 2.0 } else { 0.0 };
                (m, m.from.height.z.0 + rise)
            })
            .filter(move |(_, top)| low.0 - self.eps < *top && *top < high.0 + self.eps)
    }

    /// 線の上にあるとみなす離れ。斜めの線の向きは座標から求めるので、外皮の交点と同じだけ端数が増える
    pub fn on_line(&self, bearing: Bearing) -> f64 {
        if bearing.axis().is_some() { self.eps } else { self.gap() }
    }

    /// 向きが `bearing` で、直交する位置が `line` の線に沿う横架材の、線に沿う範囲。
    /// 斜めの線の途中の位置は丸めて書くので、線がどこでも横架材の幅の中を通ればよい
    pub fn along(&self, beam: &Member, bearing: Bearing, line: f64) -> Option<[f64; 2]> {
        let [[s, p], [t, q]] = [beam.from.at, beam.to.at].map(|at| bearing.split(at));
        let half = beam.size()[0].0 / 2.0;
        let is_parallel = bearing.axis().is_none() || (p - q).abs() <= self.eps;
        // 線を横切る短い材は除く
        let is_on =
            is_parallel && (p - q).abs() < (s - t).abs() && [p, q].iter().all(|v| (v - line).abs() < half);
        is_on.then_some([s.min(t), s.max(t)])
    }

    /// 壁の線が幅の中を通る、層の横架材の、壁に沿う範囲と、下端と天端の高さ
    fn beams_along(&self, wall: &Wall, layer: usize) -> impl Iterator<Item = ([f64; 2], [f64; 2])> {
        let (bearing, (_, line)) = (wall.bearing, wall.span());
        self.layer_beams(layer).filter_map(move |(m, top)| {
            // 柱の外の面にそろえて、芯をずらして書いた横架材も入れる
            self.along(m, bearing, line).map(|ends| (ends, [top - m.size()[1].0, top]))
        })
    }

    /// 壁の上端か下端の高さ `z` に、層 `layer` の横架材が、壁の端から端まで切れ目なく続くか。
    /// 横架材どうしの間は、柱の幅までなら空いていてもよい(柱の面で止めて書いた横架材)
    pub fn has_beam_along(&self, wall: &Wall, layer: usize, z: Mm) -> bool {
        let (eps, ([start, end], line)) = (self.eps, wall.span());
        let beams = self.beams_along(wall, layer);
        let beams = beams.filter(|(_, [bottom, top])| is_within([*bottom, *top], z.0, eps));
        let beams: Vec<[f64; 2]> = beams.map(|(ends, _)| ends).collect();
        // 途中の高さで終わる柱は、横架材の間を埋めない
        let is_reaching = |c: &&Member| c.range()[0].0 < z.0 + eps && c.range()[1].0 > z.0 - eps;
        let columns = self.columns_between([wall.bottom.z, wall.top.z]).filter(is_reaching);
        let columns = columns.filter_map(|c| {
            let [at, across] = wall.bearing.split(c.from.at);
            let half = c.reach(wall.bearing);
            let [x, y] = c.size().map(|v| v.0);
            let near = if wall.bearing.axis().is_none() { x.min(y) / 2.0 } else { eps };
            ((across - line).abs() <= near).then_some([at - half, at + half])
        });
        let mut parts: Vec<[f64; 2]> = columns.chain(beams.iter().copied()).collect();
        parts.sort_by(|p, q| p[0].total_cmp(&q[0]));
        let reach = parts
            .iter()
            .fold(start, |reach, [from, to]| if *from < reach + eps { reach.max(*to) } else { reach });
        // 柱だけで埋まる短い壁でも、横架材は要る
        reach > end - eps && beams.iter().any(|[from, to]| *from < end - eps && *to > start + eps)
    }

    /// 階の上下の層の横架材が、壁の途中の高さを横切るか
    pub fn is_crossed(&self, wall: &Wall, layers: [usize; 2]) -> bool {
        let ([start, end], _) = wall.span();
        let is_between = |(ends, [_, top]): ([f64; 2], [f64; 2])| {
            let is_over = ends[0] < end - self.eps && ends[1] > start + self.eps;
            is_over && top > wall.bottom.z.0 + self.eps && top < wall.top.z.0 - self.eps
        };
        layers.iter().any(|&l| self.beams_along(wall, l).any(is_between))
    }

    /// 壁の高さが階高の範囲にあり、上下端に横架材が続き、その間を横切る横架材がないか
    fn is_framed(&self, wall: &Wall, layers: [usize; 2]) -> bool {
        STOREY_HEIGHTS.contains(&(wall.top.z.0 - wall.bottom.z.0))
            && self.has_beam_along(wall, layers[0], wall.bottom.z)
            && self.has_beam_along(wall, layers[1], wall.top.z)
            && !self.is_crossed(wall, layers)
    }

    /// 上下端が階の上下の層にある壁が、1つの階の壁か。上下の横架材に囲まれていれば、床の高さは問わない。
    /// 横架材を書いていなければ、壁に沿うどこでも、その場所の床から上の床までにそろうか。
    /// 段差の境界では、どちらかの側で、上下端の両方がそろえばよい。
    /// 段差のある層に、下屋の上のように床がなく高さの分からない所があれば、決められないので None
    pub fn fits(&self, wall: &Wall, storey: usize) -> Option<bool> {
        let layers = self.storeys[storey].layers();
        let [lower, upper] = layers;
        if !layers.iter().any(|&l| self.is_stepped(l)) {
            return Some(true);
        }
        if self.is_framed(wall, layers) {
            return Some(true);
        }
        let floors = self.layers_under(lower).chain(layers).flat_map(|l| self.layer_floors(l));
        let floors: Region = floors.map(|f| f.outline.as_slice()).collect();
        let ([start, _], line) = wall.span();
        let ends = if wall.bearing.split(wall.from)[0] == start {
            [wall.from, wall.to]
        } else {
            [wall.to, wall.from]
        };
        let above = self.covered(lower);
        let mut known = true;
        for [a, b] in floors.cuts(ends[0], ends[1], self.eps) {
            let middle = start + (a + b) / 2.0;
            // 線の両側をわずかに外れた点で調べる
            let sides = [-2.0, 2.0].map(|v| {
                let p = wall.bearing.point([middle, line + v * self.eps]);
                [p.x.0, p.y.0]
            });
            let mut bottom = self.ends_at(lower, wall.bottom, sides);
            // 下屋の小屋梁面は、同じ層にあっても床ではない
            if self.is_stepped(lower) && !above.is_empty() {
                bottom = [0, 1].map(|i| bottom[i].filter(|_| above.contains_point(sides[i][0], sides[i][1])));
            }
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
            Some(f) => Some(f.height.same(z.z, self.eps)),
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
        if heights.is_empty() && self.names(layer, base) {
            // 床の高さを基準にしていれば、beam_level に書いた横架材の天端
            let level = if l.levels.contains(&base) { base } else { l.levels[0] };
            return [self.levels[level].z; 2];
        }
        let low = heights.iter().copied().reduce(f64::min);
        let high = heights.iter().copied().reduce(f64::max);
        low.zip(high).map_or_else(|| self.layer_range(layer), |(low, high)| [Mm(low), Mm(high)])
    }

    /// 平面の位置にある、層の床の高さ。境界では両側
    fn floors_near(&self, layer: usize, at: Point) -> Vec<f64> {
        let around = [-2.0, 2.0].map(|v| v * self.eps);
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
                let named = |e: &End| self.names(layer, e.height.level);
                self.layer_near(layer, End { at, ..ends.into_iter().find(named).unwrap_or(low) })
            };
            let [floor, _] = near(layers[0], [low, high]);
            let [_, ceiling] = near(layers[1], [high, low]);
            floor.0 < z && z < ceiling.0
        };
        let mut parts = cuts.iter().zip(cuts.iter().skip(1)).filter(|(a, b)| *b - *a > self.eps);
        parts.find(|(a, b)| inside((*a + *b) / 2.0)).map(|(a, _)| Mm(*a))
    }

    /// 高さが属する層の床の範囲。床がなければ、つながる下の層の床。別の棟の床は見ない。
    /// 高さが層になければ、属する階の床の層から探す
    pub(crate) fn region_at_or_below(&self, height: Height) -> Region<'_> {
        let heights = reference_heights(&self.layers, &self.storeys);
        let of_storey =
            |layer: usize, h: Height| self.layers[layer].reference().is(heights[self.storey_of(h)], self.eps);
        let mut layers = self.layer_of(height).map_or_else(
            || (0..self.layers.len()).filter(|&l| of_storey(l, height)).collect(),
            |layer| vec![layer],
        );
        while !layers.is_empty() {
            // 層にない高さの床は、基準のレベルを書いた層の床。どの層にも書いていないレベルなら、属する階の床
            let here = |f: &&Floor| {
                let level = f.height.level;
                if let Some(layer) = self.layer_of(f.height) {
                    return layers.contains(&layer);
                }
                let named = (0..self.layers.len()).any(|l| self.names(l, level));
                let belongs = |l: usize| {
                    if named { self.names(l, level) } else { of_storey(l, f.height) }
                };
                layers.iter().any(|&l| belongs(l))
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

    /// 層が、横架材の天端か床の高さとして、このレベルを書いているか。
    /// 床の高さを、離れたレベルやほかの層のレベルからずらして書いていれば、そのレベルはこの層のものではない
    fn names(&self, layer: usize, level: usize) -> bool {
        let floor = |l: &FloorLayer, within: f64| {
            let away = |f: Height| (f.z.0 - self.levels[level].z.0).abs();
            l.floor_level.is_some_and(|f| f.level == level && away(f) <= within)
        };
        let owns = |l: &FloorLayer| floor(l, self.eps) || l.levels.contains(&level);
        let l = &self.layers[layer];
        owns(l) || floor(l, MAX_FLOOR_DEPTH) && !self.layers.iter().any(owns)
    }

    /// 段差のある1つの層の中で、低い天端から高い天端まで立つ部材を、描く階か。床の下なので下の階に描く。
    /// いちばん下の層なら、その上の階。両端が1つの層になければ None
    pub(crate) fn holds_step(&self, m: &Member, storey: usize) -> Option<bool> {
        let [low, high] = m.low_high().map(|e| self.layer_of(e.height));
        let layer = low.filter(|_| low == high)?;
        let [lower, upper] = self.storeys[storey].layers();
        Some(upper == layer || lower == layer && self.layers_under(layer).next().is_none())
    }

    fn layer_has(&self, layer: usize, height: Height) -> bool {
        self.layers[layer].levels.iter().any(|&i| height.same(self.levels[i].z, self.eps))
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
        high.0 - low.0 > self.eps
    }

    /// 階高。上下の層の、横架材の天端の代表の高さの間の距離。段差のある所の高さは、設計者が代表の高さの決め方で考える
    pub fn storey_height(&self, storey: usize) -> Mm {
        let [bottom, top] = self.storeys[storey].layers().map(|i| self.layers[i].beam_level.z);
        top - bottom
    }

    /// いちばん低い階の下の層から、いちばん高い階の上の層までの、代表の高さの間の距離。
    /// 階が重なったり棟に分かれたりしていなければ、階高の合計
    pub fn stack_height(&self) -> Mm {
        let of = |layer: usize| self.layers[layer].beam_level.z.0;
        let bottom = self.storeys.iter().map(|s| of(s.lower_layer)).fold(f64::INFINITY, f64::min);
        Mm(self.stack_top().0 - bottom)
    }

    /// いちばん高い階の上の層の、代表の高さ。設計GLから
    pub fn stack_top(&self) -> Mm {
        let of = |s: &Storey| self.layers[s.upper_layer].beam_level.z.0;
        Mm(self.storeys.iter().map(of).fold(f64::NEG_INFINITY, f64::max))
    }
}

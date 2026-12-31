//! 基礎断面図。下限の寸法で描き、寸法と鉄筋に「以上」「以下」を付けて書く。
//!
//! 鉄筋の位置は、かぶり厚さを空けて置いた、見せるための配置。図の右を建物の内側とする。

use super::*;
use bd_wood::FoundationSection;
use std::f64::consts::FRAC_1_SQRT_2;

/// 縮尺の分母
const SCALE: u32 = 20;
/// コンクリート、捨てコン、砕石の色と、輪郭、鉄筋、地面、地業の線
const CONCRETE: &str = "#efefef";
const LEAN: &str = "white";
const EDGE: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
const BAR: Pen = Pen(LineWidth::Medium, "#000000", Dash::Solid);
/// 主筋(D13)の断面の×
const MAIN: Pen = Pen(LineWidth::Fine, "#000000", Dash::Solid);
const GROUND: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
const BED: Pen = Pen(LineWidth::Fine, "#000000", Dash::Solid);
/// 図を途中で切る破断線
const BREAK: Pen = Pen(LineWidth::Fine, "#777777", Dash::Solid);
const HATCH: Pen = Pen(LineWidth::ExtraFine, "#777777", Dash::Solid);

// 描く範囲。実際の寸法 mm
/// べた基礎の底盤を、立上り部分の中心から描く長さ。底盤の補強筋が3本見える所で切る
const SLAB: f64 = 690.0;
/// べた基礎の底盤の上端の、地面からの高さ。雨水が入らないよう地面より高くする例で、図に寸法は書かない
const SLAB_TOP: f64 = 50.0;
/// べた基礎の地中梁部分から底盤へ、45 度で上げる高さ
const HAUNCH: f64 = 50.0;
/// 捨てコンの厚さ、捨てコンを含めた砕石の厚さ、基礎の外へ出す長さ。層を見せるだけで、図に寸法は書かない
const LEAN_THICKNESS: f64 = 30.0;
const BED_THICKNESS: f64 = 100.0;
const OVERHANG: f64 = 50.0;

// 紙の上の寸法 mm
/// 立上り部分の上端の、図の上端からの位置
const HEAD: f64 = 12.0;
/// 寸法線の、図の左端からの位置と、内側の寸法線からコンクリートまで
const OUTER: f64 = 12.0;
const INNER: f64 = 22.0;
const BESIDE: f64 = 13.0;
/// 地面の線の左端の、図の左端からの位置。寸法線より左へ出す
const GROUND_START: f64 = 4.0;
/// 地面の線を、布基礎の底盤の右端より右へ出す長さ
const GROUND_OUT: f64 = 2.0;
/// 鉄筋の断面の印。D13 の×の幅は、縦筋の折り返しから先が突き出る大きさで、D10 の黒丸の約 1.6 倍
const MAIN_MARK: f64 = 1.6;
const TIE_MARK: f64 = 1.0;
/// べた基礎の底盤の厚さの寸法線の、底盤の右端からの位置
const BEYOND: f64 = 6.0;
/// 引き出し線の、折れてから文字の手前までの最小の長さと、文字との空き
const LEVEL: f64 = 1.0;
const TEXT_GAP: f64 = 1.0;
/// 平行な引き出し線を離す、横の間隔(実際の寸法)
const NOTE_GAP: f64 = 25.0;
/// 引き出して書く文字の行の間隔
const ROW: f64 = 4.0;

// 引き出して書く文字の、いちばん下の行の高さ(実際の寸法)と、その上に続く行の数
const STRIP_ROWS: (f64, i32) = (-120.0, 3);
const MAT_ROWS: (f64, i32) = (100.0, 3);
/// 布基礎の、底盤を指す文字の行を決めたときの根入れ
const STRIP_EMBEDMENT: f64 = 240.0;
/// 布基礎の底盤主筋の文字の行の、砕石の下端からの下がり
const BELOW: f64 = 30.0;
/// べた基礎の立上り下端主筋がこの高さより低ければ、文字を右の空きに、この高さだけ上げて書く
const ASIDE: f64 = -300.0;
const ASIDE_RISE: f64 = 60.0;

/// 引き出して書く文字。引き出し線は、指す所から右へ 45 度で上げるか下げ、文字の高さで水平に折る
struct Note {
    point: [f64; 2],
    /// 文字の高さ(実際の寸法)
    z: f64,
    text: String,
}

impl Note {
    fn new(point: [f64; 2], z: f64, text: String) -> Self {
        Self { point, z, text }
    }
    /// 引き出し線の折れる所
    fn turn(&self) -> [f64; 2] {
        [self.point[0] + (self.z - self.point[1]).abs(), self.z]
    }
}

/// 鉄筋の芯の線と位置。実際の寸法で、X は立上り部分の中心から、Z は地面から
struct Bars {
    /// 縦筋。上端は主筋に掛けて内側へ折り返し、下端は底盤の中で曲げる
    upright: Vec<[f64; 2]>,
    /// 底盤の、断面に沿う補強筋。先端は、べた基礎では 90 度、布基礎では 180 度に曲げる
    cross: Vec<[f64; 2]>,
    top_main: [f64; 2],
    bottom_main: [f64; 2],
    /// 底盤の、断面に直交する鉄筋。立上り部分に近い順(布基礎では両端部の鉄筋)
    along: Vec<[f64; 2]>,
}

/// D10 の折曲げ内法直径(3d)と、180 度と 90 度に曲げた先の余長(4d、8d)。d は呼び名の 10 mm
const BEND: f64 = 30.0;
const HOOK_TAIL: f64 = 40.0;
const FOOT: f64 = 80.0;
/// 縦筋のフックを斜めに倒したときに見える幅の半分(芯まで)。立上り部分の両面にかぶりを取り、
/// べた基礎では底盤補強筋の先端が縦筋の外側を通るだけ空けた幅を、どちらの基礎にも使う
const HOOK_ACROSS: f64 = 12.0;

/// 紙の上の幅の半分を、実際の寸法で
fn half_of(mark: f64) -> f64 {
    mark / 2.0 * f64::from(SCALE)
}

impl Bars {
    /// 縦筋のまっすぐな所の芯の位置
    fn web(&self) -> f64 {
        self.upright.iter().map(|p| p[0]).fold(f64::MAX, f64::min)
    }

    fn new(f: &FoundationSection) -> Self {
        let (tie, half) = (f.tie_diameter.0, f.stem_thickness.0 / 2.0);
        // 曲げの半径(芯まで)と、触れ合う主筋と補強筋の芯の間
        let bend = (BEND + tie) / 2.0;
        let touching = (f.main_diameter.0 + tie) / 2.0;
        let inset = f.base_cover.0 + tie / 2.0;
        // 底盤でいちばん下の鉄筋の芯
        let lowest = base_bottom(f) + inset;
        // フックは断面に対して斜めに倒すので、縦長の楕円に見える
        let tail = half - f.stem_cover.0 - tie / 2.0;
        let across = HOOK_ACROSS;
        let x = tail - 2.0 * across;
        let hook = [tail - across, f.stem_height.0 - f.stem_cover.0 - tie / 2.0 - bend];
        let top_main = [hook[0], hook[1] + seat([across, bend], touching)];
        let mut upright = vec![[tail, hook[1] - HOOK_TAIL]];
        upright.extend(arc(hook, [across, bend], 0.0, 180.0));
        // 縦筋の下端の曲げ
        let foot = |z: f64| arc([x + bend, z + bend], [bend; 2], 180.0, 270.0);
        if let Some(width) = f.base_width {
            let end = width.0 / 2.0 - inset;
            // 縦筋は、底盤主筋の下まで通してから内側へ曲げる
            upright.extend(foot(lowest));
            upright.push([(x + bend + FOOT).min(end), lowest]);
            let cross_z = lowest + tie;
            // 底盤端部配力筋は、底盤主筋の両端の折り返しで囲む。フックは斜めに倒すので、横長の楕円に見える。
            // 底盤が狭くて両端の曲げが並ばないときは、詰めて描く
            let reach = bend.min(end / 2.0);
            let on_cross = cross_z + tie;
            let along = [[reach - end, on_cross], [end - reach, on_cross]];
            // 折り返した先は、底盤の幅が狭ければ、立上り下端主筋に当たらない所まで
            let [near, far] = along;
            let back = HOOK_TAIL.min(far[0] - half_of(MAIN_MARK)).max(0.0);
            // 底盤端部配力筋に重なるほど底盤が狭ければ、主筋は折り返した先の上に載せる
            let on_hooks = far[0] < half_of(MAIN_MARK + TIE_MARK);
            let main_z = if on_hooks { on_cross + tie } else { cross_z } + touching;
            let mut cross = vec![[near[0] + back, on_cross + tie]];
            cross.extend(arc(near, [reach, tie], 90.0, 270.0));
            cross.extend(arc(far, [reach, tie], -90.0, 90.0));
            cross.push([far[0] - back, on_cross + tie]);
            Self { upright, cross, top_main, bottom_main: [x + touching, main_z], along: along.into() }
        } else {
            // 縦筋は地中梁部分の下端で曲げ、斜めの底と平行に上げて、底盤補強筋に重ねる
            let foot_z = -f.embedment.0 + inset;
            let cross_z = lowest;
            let lap_z = cross_z + tie;
            let turn = half - inset * SLOPE_SHIFT;
            let rise = turn + lap_z - foot_z;
            // 立上り下端主筋は、縦筋の曲げの内側に沿わせる
            let bottom_main = if is_deep(f) {
                // 深い地中梁では底盤まで斜めに上げられないので、上端と同じ形のフックで主筋を囲む
                upright.extend(arc([hook[0], foot_z + bend], [across, bend], 180.0, 360.0));
                upright.push([tail, foot_z + bend + HOOK_TAIL]);
                [hook[0], foot_z + bend - seat([across, bend], touching)]
            } else {
                upright.extend(foot(foot_z));
                // 斜めの部分の両端も、同じ半径で曲げる
                let tangent = bend * SLOPE_SHIFT;
                upright.extend(arc([turn - tangent, foot_z + bend], [bend; 2], 270.0, 315.0));
                upright.extend(arc([rise + tangent, lap_z - bend], [bend; 2], 135.0, 90.0));
                upright.push([rise + FOOT, lap_z]);
                let nestle = bend - (bend - touching) * FRAC_1_SQRT_2;
                [x + nestle, foot_z + nestle]
            };
            // 底盤補強筋の先端は、縦筋を越えてから、地中梁部分の中へ下げる。立上り部分のかぶりは取る。
            // 曲げと余長が地中梁部分に収まるまで斜めに倒すので、下がりは短く見える
            let leg = (x - tie).max(-tail);
            let drop = (cross_z - foot_z).min(bend + FOOT);
            let fall = bend * drop / (bend + FOOT);
            let mut cross = vec![[leg, cross_z - drop]];
            cross.extend(arc([leg + bend, cross_z - fall], [bend, fall], 180.0, 90.0));
            cross.push([SLAB, cross_z]);
            // 1本目は、底盤補強筋の曲げの内側に置く
            let along = (0..3).map(|i| {
                let z = if i == 0 { cross_z - tie } else { lap_z };
                [leg + bend + f64::from(i) * f.spacing.0, z]
            });
            Self { upright, cross, top_main, bottom_main, along: along.collect() }
        }
    }
}

/// 横と縦の半径が `a`、`b` の縦長の楕円に見えるフックの中で、芯の間を `gap` 以上空けて、
/// 鉄筋をいちばん上に寄せた位置。楕円の中心からの高さ
fn seat([a, b]: [f64; 2], gap: f64) -> f64 {
    // 頂部の曲がりが緩ければ頂部に触れ、きつければ両脇に触れて止まる
    if a * a / b >= gap { b - gap } else { ((b * b - a * a) * (1.0 - (gap / a).powi(2))).max(0.0).sqrt() }
}

/// 45 度に折れる線を平行にずらすとき、折れ点が横へ動く割合(22.5 度の正接)
const SLOPE_SHIFT: f64 = std::f64::consts::SQRT_2 - 1.0;

/// 地中梁部分が、底盤へ 45 度で上げる分より深いか。深い分は、内側の面を鉛直に下げる
fn is_deep(f: &FoundationSection) -> bool {
    f.base_width.is_none() && f.embedment.0 > HAUNCH - base_bottom(f)
}

/// 底盤の下端の高さ。べた基礎では、外周の地中梁部分より浅い
fn base_bottom(f: &FoundationSection) -> f64 {
    if f.base_width.is_some() { -f.embedment.0 } else { SLAB_TOP - f.base_thickness.0 }
}

/// 鉄筋の芯の円弧。斜めに倒した曲げは楕円に見えるので、横と縦の半径を分ける。中心のまわりを、`from` 度から `to` 度まで回る
fn arc([x, z]: [f64; 2], [rx, rz]: [f64; 2], from: f64, to: f64) -> Vec<[f64; 2]> {
    let point = |i: usize| {
        let a = (from + (to - from) * i as f64 / 12.0).to_radians();
        [x + rx * a.cos(), z + rz * a.sin()]
    };
    (0..=12).map(point).collect()
}

/// 点 `p` から向き `d` へ進み、折れ線に最初に当たる所
fn hit(line: &[[f64; 2]], p: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let along = |w: &[[f64; 2]]| {
        let (to, side) = ([w[0][0] - p[0], w[0][1] - p[1]], [w[1][0] - w[0][0], w[1][1] - w[0][1]]);
        let area = cross(d, side);
        let (t, u) = (cross(to, side) / area, cross(to, d) / area);
        (area != 0.0 && t > 0.0 && (0.0..=1.0).contains(&u)).then_some(t)
    };
    let t = line.windows(2).filter_map(along).min_by(f64::total_cmp)?;
    Some([p[0] + t * d[0], p[1] + t * d[1]])
}

/// 砕石と捨てコンの形。どちらも左から右への折れ線で、実際の寸法
struct Bed {
    lean: [[f64; 2]; 4],
    /// 砕石の上端(捨てコンの下を含む)と下端
    top: Vec<[f64; 2]>,
    bottom: Vec<[f64; 2]>,
}

impl Bed {
    /// `left` は基礎の底の左端。捨てコンは、布基礎では底盤の全幅、べた基礎では地中梁部分の平らな底だけに敷く
    fn new(f: &FoundationSection, left: f64) -> Self {
        let z = -f.embedment.0;
        let slab = base_bottom(f);
        let start = left - OVERHANG;
        let end = if f.base_width.is_some() { -start } else { f.stem_thickness.0 / 2.0 };
        let under = z - LEAN_THICKNESS;
        let lean = [[start, z], [end, z], [end, under], [start, under]];
        let mut top = vec![[start, under], [end, under]];
        let mut bottom = vec![[start, z - BED_THICKNESS]];
        if f.base_width.is_some() {
            bottom.push([end, z - BED_THICKNESS]);
        } else {
            top.extend([[end, slab - HAUNCH], [end + HAUNCH, slab], [SLAB, slab]]);
            // 下端は、基礎の底から同じ厚さだけ離して平行に引く
            let turn = end + BED_THICKNESS * SLOPE_SHIFT;
            let deep = slab - BED_THICKNESS;
            if is_deep(f) {
                let side = end + BED_THICKNESS;
                bottom.extend([[side, z - BED_THICKNESS], [side, deep], [SLAB, deep]]);
            } else {
                bottom.extend([[turn, z - BED_THICKNESS], [turn + HAUNCH, deep], [SLAB, deep]]);
            }
        }
        Self { lean, top, bottom }
    }

    fn draw(&self, c: &mut Canvas, at: &impl Fn([f64; 2]) -> At) -> Result {
        self.stones(c, at)?;
        c.path(&self.bottom.iter().copied().map(at).collect::<Vec<_>>(), BED)?;
        // 端の縦の線。右へ続くべた基礎では、左の端だけ
        c.line(at(self.top[0]), at(self.bottom[0]), BED)?;
        let end = self.top[self.top.len() - 1][0];
        if end < SLAB {
            c.line(at([end, self.top[0][1]]), at([end, self.bottom[0][1]]), BED)?;
        }
        c.polygon(&self.lean.map(at), LEAN, BED)?;
        // 捨てコンは、2本組の斜線で示す
        const PAIR: f64 = 12.0;
        const STEP: f64 = 100.0;
        let [[left, upper], [right, _], [_, lower], _] = self.lean;
        let run = (upper - lower) / 2.0;
        let mut x = left + PAIR;
        while x + PAIR + run < right {
            for x in [x, x + PAIR] {
                c.line(at([x, lower]), at([x + run, upper]), HATCH)?;
            }
            x += STEP;
        }
        Ok(())
    }

    /// 砕石。大きさの不揃いな円を、大きいものから順に、縁や隣の円に触れそうな大きさで詰める
    fn stones(&self, c: &mut Canvas, at: &impl Fn([f64; 2]) -> At) -> Result {
        for ([x, z], r) in self.pack() {
            c.circle(at([x, z]), r / f64::from(SCALE), HATCH)?;
        }
        Ok(())
    }

    /// 砕石の円の中心と半径。同じ形には、いつも同じ並びを返す
    fn pack(&self) -> Vec<([f64; 2], f64)> {
        /// 円の半径の範囲。大きい円の場所がなくなったら、次の範囲で隙間を埋める
        const SIZES: [(f64, f64); 4] = [(25.0, 32.0), (17.0, 25.0), (12.0, 17.0), (7.0, 12.0)];
        const GAP: f64 = 3.0;
        /// 1つの範囲で試す点の密さ(点1つあたりの面積)
        const AREA_PER_TRIAL: f64 = 60.0;
        let outline: Vec<_> =
            self.top.iter().chain(self.bottom.iter().rev()).chain(&self.top[..1]).copied().collect();
        let (left, right) = (self.top[0][0], self.top[self.top.len() - 1][0]);
        let heights = || outline.iter().map(|p| p[1]);
        let (low, high) = (heights().fold(f64::MAX, f64::min), heights().fold(f64::MIN, f64::max));
        let trials = ((right - left) * (high - low) / AREA_PER_TRIAL) as usize;
        let mut stones: Vec<([f64; 2], f64)> = Vec::new();
        for (pass, (least, most)) in SIZES.into_iter().enumerate() {
            for i in 0..trials {
                // 乱数を使わず、まんべんなく散る点の列(黄金比を2次元に広げた比の倍数の端数)
                let n = (pass * trials + i) as f64;
                let p = [
                    left + (right - left) * (n * 0.754_877_67).fract(),
                    low + (high - low) * (n * 0.569_840_29).fract(),
                ];
                let inside =
                    hit(&self.top, p, [0.0, 1.0]).is_some() && hit(&self.bottom, p, [0.0, -1.0]).is_some();
                if !inside {
                    continue;
                }
                let edges = outline.windows(2).map(|w| distance(p, w));
                let others = stones.iter().map(|(q, r)| (p[0] - q[0]).hypot(p[1] - q[1]) - r);
                let room = edges.chain(others).fold(f64::MAX, f64::min) - GAP;
                if room >= least {
                    stones.push((p, room.min(most)));
                }
            }
        }
        stones
    }
}

/// 点 `p` から線分 `w` までの距離
fn distance(p: [f64; 2], w: &[[f64; 2]]) -> f64 {
    let (side, to) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [p[0] - w[0][0], p[1] - w[0][1]]);
    let t = ((to[0] * side[0] + to[1] * side[1]) / (side[0].powi(2) + side[1].powi(2))).clamp(0.0, 1.0);
    (to[0] - t * side[0]).hypot(to[1] - t * side[1])
}

/// 基礎断面図と、縮尺の分母
pub fn foundation_section(f: &FoundationSection) -> (String, u32) {
    let mut s = String::new();
    // String への書き込みは失敗しない
    let _ = draw(&mut s, f);
    (s, SCALE)
}

fn draw(s: &mut String, f: &FoundationSection) -> Result {
    let k = 1.0 / f64::from(SCALE);
    let (half, top, bottom) = (f.stem_thickness.0 / 2.0, f.stem_height.0, -f.embedment.0);
    let slab_bottom = base_bottom(f);
    let base_top = slab_bottom + f.base_thickness.0;
    let [left, right] = f.base_width.map_or([-half, SLAB], |w| [-w.0 / 2.0, w.0 / 2.0]);
    let is_strip = f.base_width.is_some();
    let bars = Bars::new(f);
    let origin = INNER + BESIDE - left * k;
    let at = |[x, z]: [f64; 2]| (origin + x * k, HEAD + (top - z) * k);
    // 引き出しの文字は、組ごとに左端をそろえる
    let mut groups = notes(f, &bars, right).map(|notes| {
        let turn = notes.iter().map(|n| at(n.turn()).0).fold(0.0, f64::max);
        (turn + LEVEL, notes)
    });
    // 深い地中梁の脇の文字は、砕石より右に書く
    groups[2].0 = groups[2].0.max(at([half + BED_THICKNESS, 0.0]).0 + LEVEL);
    let edge = at([right, 0.0]).0;
    let under = at([0.0, bottom - BED_THICKNESS]).1;
    let ends = groups
        .iter()
        .flat_map(|(x, notes)| notes.iter().map(move |n| x + TEXT_GAP + text_width(TEXT, &n.text)));
    let width = ends.fold(edge + BEYOND + if is_strip { 1.0 } else { 10.0 }, f64::max);
    let height = under + if is_strip { 9.0 } else { 1.0 };
    writeln!(s, "box(width: {width:.3}mm, height: {height:.3}mm, {{")?;
    let mut c = Canvas { s, fit: 1.0 };

    Bed::new(f, left).draw(&mut c, &at)?;
    // コンクリート。べた基礎の右端は、続くので輪郭を引かない
    let outline = if is_strip {
        vec![
            [right, base_top],
            [half, base_top],
            [half, top],
            [-half, top],
            [-half, base_top],
            [left, base_top],
            [left, bottom],
            [right, bottom],
            [right, base_top],
        ]
    } else {
        // 地中梁部分は立上り部分と同じ幅で、底盤へは 45 度で広げる
        vec![
            [right, base_top],
            [half, base_top],
            [half, top],
            [-half, top],
            [-half, bottom],
            [half, bottom],
            [half, slab_bottom - HAUNCH],
            [half + HAUNCH, slab_bottom],
            [right, slab_bottom],
        ]
    };
    let outline: Vec<At> = outline.into_iter().map(at).collect();
    c.fill(&outline, CONCRETE)?;
    // 地面。輪郭に重なる所は、後から引く輪郭が上になる
    let ground = at([0.0, 0.0]).1;
    c.line((GROUND_START, ground), at([-half, 0.0]), GROUND)?;
    if is_strip {
        c.line(at([half, 0.0]), (edge + GROUND_OUT, ground), GROUND)?;
    }
    // コンクリートの中では、地面の高さの補助線を通す
    c.line(at([-half, 0.0]), at([if is_strip { half } else { right }, 0.0]), GRID)?;
    c.path(&outline, EDGE)?;
    if !is_strip {
        // 続くことを示す破断線。砕石の下まで切る
        let (x, y0, y1) = (edge, at([0.0, base_top]).1 - 2.0, at([0.0, slab_bottom - BED_THICKNESS]).1 + 2.0);
        // 折れは、輪郭や鉄筋に重ならない砕石の中に置く
        let m = at([0.0, slab_bottom - BED_THICKNESS / 2.0]).1;
        let points = [(x, y0), (x, m - 1.6), (x + 1.4, m - 0.6), (x - 1.4, m + 0.6), (x, m + 1.6), (x, y1)];
        c.path(&points, BREAK)?;
    }

    reinforcement(&mut c, f, &bars, &at)?;

    // 寸法。左に高さ、上と下に幅。べた基礎の底盤の厚さは、底盤の続く右に書く
    let least = |v: Mm| format!("{}以上", length_text(v.0));
    // 補助線は、寸法線から見てコンクリートの側へ、少し手前まで引く。地面の高さは、地面の線が兼ねる
    let vertical =
        |c: &mut Canvas, x: f64, from: f64, to: f64, ends: [Option<f64>; 2], t: String| -> Result {
            let (y0, y1) = (at([0.0, to]).1, at([0.0, from]).1);
            for (y, end) in [(y0, ends[1]), (y1, ends[0])] {
                if let Some(end) = end {
                    let concrete = at([end, 0.0]).0;
                    c.line((x, y), (concrete + LEADER_GAP.copysign(x - concrete), y), GRID)?;
                }
                c.dot((x, y))?;
            }
            c.line((x, y0), (x, y1), DIMENSION_PEN)?;
            let size = [text_width(SMALL_TEXT, &t), DIMENSION_LINE];
            // 寸法線より長い文字は、縦に書かず、寸法線の外側へ横に書く
            let fits = size[0] < y1 - y0;
            let beside = if fits { DIMENSION_LINE / 2.0 + 0.2 } else { size[0] / 2.0 + 1.0 };
            let x = if x > edge { x + beside } else { x - beside };
            c.cell((x, (y0 + y1) / 2.0), size, "center", fits, &plain(SMALL_TEXT, &t))
        };
    vertical(&mut c, OUTER, 0.0, top, [None, Some(-half)], least(f.stem_height))?;
    vertical(&mut c, OUTER, bottom, 0.0, [Some(left - OVERHANG), None], least(f.embedment))?;
    let (x, ends) = if is_strip { (INNER, [left - OVERHANG, left]) } else { (edge + BEYOND, [right; 2]) };
    vertical(&mut c, x, slab_bottom, base_top, ends.map(Some), least(f.base_thickness))?;
    let horizontal = |c: &mut Canvas, y: f64, reach: f64, [a, b]: [f64; 2], t: String| -> Result {
        let (x0, x1) = (at([a, 0.0]).0, at([b, 0.0]).0);
        for x in [x0, x1] {
            c.line((x, y), (x, reach), GRID)?;
            c.dot((x, y))?;
        }
        c.line((x0, y), (x1, y), DIMENSION_PEN)?;
        let size = [text_width(SMALL_TEXT, &t), DIMENSION_LINE];
        let center = ((x0 + x1) / 2.0, y - DIMENSION_LINE / 2.0 - 0.2);
        c.cell(center, size, "center", false, &plain(SMALL_TEXT, &t))
    };
    horizontal(&mut c, HEAD - 5.0, at([0.0, top]).1 - LEADER_GAP, [-half, half], least(f.stem_thickness))?;
    if let Some(width) = f.base_width {
        horizontal(&mut c, under + 7.0, under + LEADER_GAP, [left, right], least(width))?;
    }
    // 地面の印
    let (y, mark) = (ground, GROUND_START);
    c.fill(&[(mark, y - 1.6), (mark + 1.8, y - 1.6), (mark + 0.9, y)], "#000000")?;
    let size = [text_width(SMALL_TEXT, "GL"), DIMENSION_LINE];
    c.cell((mark + 0.9, y - 1.6 - DIMENSION_LINE / 2.0), size, "center", false, &plain(SMALL_TEXT, "GL"))?;

    for (x, notes) in &groups {
        for n in notes {
            let (turn, y) = at(n.turn());
            c.path(&[at(n.point), (turn, y), (*x, y)], LEADER)?;
            let size = [text_width(TEXT, &n.text), LINE];
            c.cell((x + TEXT_GAP + size[0] / 2.0, y), size, "left", false, &plain(TEXT, &n.text))?;
        }
    }
    write!(c.s, "}})")
}

/// 引き出して書く文字を、左端をそろえる組ごとに返す。組の中では上から順で、
/// 引き出し線どうしは平行なので、下の文字ほど右下の所を指せば重ならない
fn notes(f: &FoundationSection, bars: &Bars, right: f64) -> [Vec<Note>; 3] {
    let [stem_cover, base_cover] = cover_points(f, bars, right);
    let middle = |[[ax, az], [bx, bz]]: [[f64; 2]; 2]| [(ax + bx) / 2.0, (az + bz) / 2.0];
    let cover = |v: Mm| format!("かぶり厚さ: {}以上", length_text(v.0));
    let top = f.stem_height.0;
    // 文字の行。`n` 行目の高さを、いちばん下の行 `low` から数える
    let row = |low: f64, n: i32| low + f64::from(n) * ROW * f64::from(SCALE);
    let (low, first) = if f.base_width.is_some() { STRIP_ROWS } else { MAT_ROWS };
    // 深い地中梁の下端主筋は、上まで引き出すとほかの線と交わるので、砕石の右の空きに書く
    let is_aside = is_deep(f) && bars.bottom_main[1] < ASIDE;
    let first = if is_aside { first - 1 } else { first };
    let web = [bars.web(), top - 150.0];
    let mut stem = vec![
        Note::new(bars.top_main, row(low, first + 2), format!("立上り上端主筋: {}", f.main)),
        Note::new(web, row(low, first + 1), format!("縦筋: {}", f.tie)),
        Note::new(middle(stem_cover), row(low, first), cover(f.stem_cover)),
    ];
    let main = format!("立上り下端主筋: {}", f.main);
    if let (Some(end), Some(at)) = (&f.end, bars.along.last()) {
        let mut base = vec![(bars.bottom_main, main), (*at, format!("底盤端部配力筋: {end}"))];
        let cover_text = (middle(base_cover), cover(f.base_cover));
        // 底盤主筋は、底盤端部配力筋と紛れないように、その手前のまっすぐな所から下へ引き出す
        let cross = [(at[0] - NOTE_GAP).max(cover_text.0[0]), at[1] - f.tie_diameter.0];
        let below = -f.embedment.0 - BED_THICKNESS - BELOW;
        let mut under = vec![Note::new(cross, below, format!("底盤主筋: {}", f.tie))];
        // 底盤が狭くて、かぶり厚さの線を上へ通す空きがなければ、底盤主筋と平行に下へ引き出す
        let ([ax, az], [bx, bz]) = (*at, cover_text.0);
        if bx - bz > ax - az - NOTE_GAP {
            under.push(Note::new(cover_text.0, below - ROW * f64::from(SCALE), cover_text.1));
        } else {
            base.push(cover_text);
        }
        // 根入れが深ければ、底盤を指す文字も一緒に下げる
        let base_low = low + STRIP_EMBEDMENT - f.embedment.0;
        // 底盤の幅で位置の順が変わるので、左上の所を指すものから上に並べる
        base.sort_by(|([ax, az], _), ([bx, bz], _)| (ax - az).total_cmp(&(bx - bz)));
        stem.extend(
            base.into_iter().zip([2, 1, 0]).map(|((p, text), n)| Note::new(p, row(base_low, n), text)),
        );
        stem.extend(under);
        [stem, Vec::new(), Vec::new()]
    } else {
        let mut aside = Vec::new();
        if is_aside {
            aside.push(Note::new(bars.bottom_main, bars.bottom_main[1] + ASIDE_RISE, main));
        } else {
            stem.push(Note::new(bars.bottom_main, row(low, 2), main));
        }
        let cross = [base_cover[0][0] - 50.0, bars.cross[bars.cross.len() - 1][1]];
        let slab = vec![
            Note::new(cross, row(low, 1), format!("底盤補強筋: {}", f.tie)),
            Note::new(middle(base_cover), row(low, 0), cover(f.base_cover)),
        ];
        [stem, slab, aside]
    }
}

/// かぶり厚さを示す短い寸法線の両端。立上り部分は縦筋のまっすぐな所と近い側の面、底盤は下の面からの距離
fn cover_points(f: &FoundationSection, bars: &Bars, right: f64) -> [[[f64; 2]; 2]; 2] {
    let (half, bottom) = (f.stem_thickness.0 / 2.0, base_bottom(f));
    let z = f.stem_height.0 - 225.0;
    // 布基礎では縦筋を曲げた先の下で、引き出し線を底盤端部配力筋の線から離せる所、べた基礎では右端の補強筋の手前
    let x = if f.base_width.is_some() {
        let far = bars.along[bars.along.len() - 1];
        let foot = bars.web() + (BEND + f.tie_diameter.0) / 2.0;
        (far[0] - far[1] + bottom + f.base_cover.0 / 2.0 - 2.0 * NOTE_GAP).max(foot)
    } else {
        right - 130.0
    };
    [[[-half, z], [bars.web() - f.tie_diameter.0 / 2.0, z]], [[x, bottom], [x, bottom + f.base_cover.0]]]
}

fn reinforcement(c: &mut Canvas, f: &FoundationSection, bars: &Bars, at: &impl Fn([f64; 2]) -> At) -> Result {
    for bar in [&bars.upright, &bars.cross] {
        c.path(&bar.iter().copied().map(at).collect::<Vec<_>>(), BAR)?;
    }
    // D13 の断面は×、D10 は黒丸で見分ける
    let r = MAIN_MARK / 2.0;
    for (x, y) in [bars.top_main, bars.bottom_main].map(at) {
        c.line((x - r, y - r), (x + r, y + r), MAIN)?;
        c.line((x - r, y + r), (x + r, y - r), MAIN)?;
    }
    for p in &bars.along {
        c.disc(at(*p), TIE_MARK / 2.0)?;
    }
    // かぶり厚さ
    for [a, b] in cover_points(f, bars, f.base_width.map_or(SLAB, |w| w.0 / 2.0)) {
        c.line(at(a), at(b), DIMENSION_PEN)?;
        c.dot(at(a))?;
        c.dot(at(b))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 木造の平家建てで、底盤の幅がいちばん狭い布基礎。どの鉄筋も、かぶりを取って納まる
    #[test]
    fn bars_of_the_narrowest_strip_stay_inside() {
        let f = FoundationSection {
            stem_height: Mm(300.0),
            stem_thickness: Mm(120.0),
            embedment: Mm(240.0),
            base_thickness: Mm(150.0),
            base_width: Some(Mm(180.0)),
            stem_cover: Mm(40.0),
            base_cover: Mm(60.0),
            main_diameter: Mm(12.7),
            tie_diameter: Mm(9.53),
            spacing: Mm(300.0),
            main: "1-D13以上".into(),
            tie: "D10以上@300以下".into(),
            end: Some("1-D10以上".into()),
        };
        let bars = Bars::new(&f);
        let radius = f.tie_diameter.0 / 2.0;
        let inside = |least: f64, x: f64| x.abs() + radius <= least + 1e-9;
        for [x, z] in bars.cross.iter().chain(&bars.along).chain(&bars.upright) {
            let half = if *z > -90.0 { 20.0 } else { 30.0 };
            assert!(inside(half, *x) && z - radius >= -180.0 - 1e-9, "{x} {z}");
        }
        assert!(foundation_section(&f).0.contains("180以上"));
    }

    #[test]
    fn hatching_stops_at_the_first_edge() {
        let line = [[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [20.0, 15.0]];
        for (from, to) in
            [([1.0, -4.0], Some([3.0, 0.0])), ([8.0, -2.0], Some([9.0, 0.0])), ([30.0, 0.0], None)]
        {
            assert_eq!(hit(&line, from, [1.0, 2.0]), to, "{from:?}");
        }
        // 縦の辺にも当たる
        assert_eq!(hit(&line, [9.0, 1.0], [1.0, 2.0]), Some([10.0, 3.0]));
    }

    #[test]
    fn stones_fill_the_bed_without_overlapping() {
        let bed = Bed {
            lean: [[0.0, 30.0], [300.0, 30.0], [300.0, 0.0], [0.0, 0.0]],
            top: vec![[0.0, 0.0], [300.0, 0.0]],
            bottom: vec![[0.0, -70.0], [300.0, -70.0]],
        };
        let stones = bed.pack();
        for (i, (p, r)) in stones.iter().enumerate() {
            assert!(p[0] - r > 0.0 && p[0] + r < 300.0 && p[1] - r > -70.0 && p[1] + r < 0.0, "{p:?} {r}");
            for (q, other) in &stones[..i] {
                assert!((p[0] - q[0]).hypot(p[1] - q[1]) > r + other, "{p:?} {q:?}");
            }
        }
        // 層の半分より広く円で埋まり、大きさは不揃い
        let area: f64 = stones.iter().map(|(_, r)| std::f64::consts::PI * r * r).sum();
        assert!(area > 0.5 * 300.0 * 70.0, "{area}");
        assert!(stones.iter().any(|(_, r)| *r > 25.0) && stones.iter().any(|(_, r)| *r < 12.0));
    }

    #[test]
    fn a_bar_sits_as_high_as_the_tilted_hook_allows() {
        // 頂部に触れる幅、両脇に触れる幅、ちょうど中心にしか収まらない幅
        for (a, height) in [(16.0, 9.0), (12.0, 6.394), (11.0, 0.0)] {
            assert!((seat([a, 20.0], 11.0) - height).abs() < 1e-3, "{a} {}", seat([a, 20.0], 11.0));
        }
        // 楕円の線のどこからも、決めた間を空ける
        let h = seat([12.0, 20.0], 11.0);
        let gaps = arc([0.0; 2], [12.0, 20.0], 0.0, 180.0);
        assert!(gaps.iter().all(|[x, z]| x.hypot(z - h) > 11.0 - 1e-9));
    }
}

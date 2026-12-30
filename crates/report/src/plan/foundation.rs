//! 基礎断面図。下限の寸法で描き、寸法と鉄筋に「以上」「以下」を付けて書く。
//!
//! 鉄筋の位置は、かぶり厚さを空けて互いに触れるように置いた、見せるための配置。

use super::*;
use bd_wood::FoundationSection;

/// 縮尺の分母
const SCALE: u32 = 10;
/// コンクリートの色と、輪郭、鉄筋、地面、土台の線
const CONCRETE: &str = "#efefef";
const EDGE: Pen = Pen(LineWidth::Thick, "#000000", Dash::Solid);
const BAR: Pen = Pen(LineWidth::ExtraThick, "#000000", Dash::Solid);
const GROUND: Pen = Pen(LineWidth::Medium, "#000000", Dash::Solid);
const SILL: Pen = Pen(LineWidth::Fine, "#777777", Dash::Solid);

// 描く範囲。実際の寸法 mm
/// べた基礎の底盤を、立上り部分の中心から描く長さ
const SLAB: f64 = 430.0;
/// 土台の幅と高さ。基礎との位置の関係だけを示す
const SILL_SIZE: f64 = 105.0;

// 紙の上の寸法 mm
/// 寸法線の、図の左端からの位置と、内側の寸法線からコンクリートまで
const OUTER: f64 = 12.0;
const INNER: f64 = 19.0;
const BESIDE: f64 = 11.0;
/// コンクリートの右端から引き出し線の折れる所までと、文字の始まりまで
const TURN: f64 = 8.0;
const LABEL_START: f64 = 11.0;
/// 引き出し線の文字の行の間隔
const PITCH: f64 = 5.0;

/// 引き出して書く文字。指す所と、文字を置きたい高さ(実際の寸法)
struct Note {
    point: [f64; 2],
    z: f64,
    text: String,
}

/// 鉄筋の芯の位置。実際の寸法で、X は立上り部分の中心から、Z は地面から
struct Bars {
    /// 縦の補強筋の X と、上端の鉤の中心(上端の主筋の位置)
    tie_x: f64,
    top_main: [f64; 2],
    /// 縦の補強筋を底盤で曲げた先の X。曲げる余地がなければ None
    foot: Option<f64>,
    bottom_main: [f64; 2],
    /// 底盤の横の補強筋の高さと、両端の X
    cross_z: f64,
    cross: [f64; 2],
    /// 底盤の、断面に直交する補強筋
    along: Vec<[f64; 2]>,
}

/// 縦の補強筋を底盤で曲げる長さと、曲げを描く最小の長さ
const FOOT: f64 = 100.0;
const SHORTEST_FOOT: f64 = 40.0;

impl Bars {
    fn new(f: &FoundationSection, [left, right]: [f64; 2]) -> Self {
        let (main, tie) = (f.main_diameter.0, f.tie_diameter.0);
        // 触れ合う鉄筋の芯の間
        let touching = (main + tie) / 2.0;
        let cross_z = -f.embedment.0 + f.base_cover.0 + tie / 2.0;
        let tie_x = f.stem_thickness.0 / 2.0 - f.stem_cover.0 - tie / 2.0;
        let top_main = [tie_x - touching, f.stem_height.0 - f.stem_cover.0 - tie / 2.0 - touching];
        let inset = f.base_cover.0 + tie / 2.0;
        if f.base_width.is_some() {
            let cross = [left + inset, right - inset];
            // 両端の鉄筋は、横の補強筋の鉤の中に入れる
            let along = [cross[0] + tie, cross[1] - tie].map(|x| [x, cross_z + tie]);
            let reach = (tie_x + FOOT).min(along[1][0] - 1.5 * tie);
            let foot = (reach - tie_x >= SHORTEST_FOOT).then_some(reach);
            let bottom_main = [tie_x - touching, cross_z + touching];
            Self { tie_x, top_main, foot, bottom_main, cross_z, cross, along: along.into() }
        } else {
            let bottom_main = [tie_x + touching, cross_z + tie + touching];
            let next = [bottom_main[0] + f.spacing.0, cross_z + tie];
            let cross = [left + inset, right];
            Self { tie_x, top_main, foot: Some(tie_x + FOOT), bottom_main, cross_z, cross, along: vec![next] }
        }
    }
}

/// 鉤の、鉄筋の芯の半円。中心 `c` のまわりを、`from` 度から `to` 度まで回る
fn hook([x, z]: [f64; 2], r: f64, from: f64, to: f64) -> Vec<[f64; 2]> {
    let point = |i: usize| {
        let a = (from + (to - from) * i as f64 / 12.0).to_radians();
        [x + r * a.cos(), z + r * a.sin()]
    };
    (0..=12).map(point).collect()
}

/// 行の中心を、指す高さの近くに `PITCH` より詰めずに並べる。`wanted` は上からの順
fn rows(wanted: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for y in wanted {
        out.push(out.last().map_or(*y, |last| y.max(last + PITCH)));
    }
    out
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
    let base_top = bottom + f.base_thickness.0;
    let [left, right] = f.base_width.map_or([-half, SLAB], |w| [-w.0 / 2.0, w.0 / 2.0]);
    let is_strip = f.base_width.is_some();
    let bars = Bars::new(f, [left, right]);
    let notes = notes(f, &bars, right);
    let sill = [SILL_SIZE, top + SILL_SIZE];
    let head = 7.0;
    let origin = INNER + BESIDE - left * k;
    let at = |[x, z]: [f64; 2]| (origin + x * k, head + (sill[1] - z) * k);
    let ys = rows(&notes.iter().map(|n| at([0.0, n.z]).1).collect::<Vec<_>>());
    let edge = at([right, 0.0]).0;
    let widest = notes.iter().map(|n| text_width(TEXT, &n.text)).fold(0.0, f64::max);
    let width = edge + LABEL_START + widest;
    let base = at([0.0, bottom]).1;
    let height = ys.last().map_or(0.0, |y| y + PITCH / 2.0).max(base + 9.0);
    writeln!(s, "box(width: {width:.3}mm, height: {height:.3}mm, {{")?;
    let mut c = Canvas { s, fit: 1.0 };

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
        vec![[right, base_top], [half, base_top], [half, top], [-half, top], [-half, bottom], [right, bottom]]
    };
    let outline: Vec<At> = outline.into_iter().map(at).collect();
    c.fill(&outline, CONCRETE)?;
    // 地面。輪郭に重なる所は、後から引く輪郭が上になる
    let far = at([left, 0.0]).0 - 7.0;
    c.line((far, at([0.0, 0.0]).1), at([-half, 0.0]), GROUND)?;
    if is_strip {
        c.line(at([half, 0.0]), (edge + 5.0, at([0.0, 0.0]).1), GROUND)?;
    }
    c.path(&outline, EDGE)?;
    if !is_strip {
        // 続くことを示す破断線
        let (x, y0, y1) = (edge, at([0.0, base_top]).1 - 2.0, base + 2.0);
        let m = (y0 + y1) / 2.0;
        let points = [(x, y0), (x, m - 1.6), (x + 1.4, m - 0.6), (x - 1.4, m + 0.6), (x, m + 1.6), (x, y1)];
        c.path(&points, SILL)?;
    }
    let [w, h] = [SILL_SIZE * k, SILL_SIZE * k];
    let (x, y) = at([0.0, top + SILL_SIZE / 2.0]);
    c.polygon(
        &[
            (x - w / 2.0, y - h / 2.0),
            (x + w / 2.0, y - h / 2.0),
            (x + w / 2.0, y + h / 2.0),
            (x - w / 2.0, y + h / 2.0),
        ],
        "white",
        SILL,
    )?;
    c.cell((x, y), [w, h], "center", false, &plain(SMALL_TEXT, "土台"))?;

    reinforcement(&mut c, f, &bars, &at)?;

    // 寸法。左に高さ、上と下に幅
    let least = |v: Mm| format!("{}以上", length_text(v.0));
    let vertical = |c: &mut Canvas, x: f64, from: f64, to: f64, ends: [f64; 2], t: String| -> Result {
        let (y0, y1) = (at([0.0, to]).1, at([0.0, from]).1);
        for (y, end) in [(y0, ends[1]), (y1, ends[0])] {
            c.line((x, y), (at([end, 0.0]).0 - LEADER_GAP, y), GRID)?;
            c.dot((x, y))?;
        }
        c.line((x, y0), (x, y1), DIMENSION_PEN)?;
        let size = [text_width(SMALL_TEXT, &t), DIMENSION_LINE];
        c.cell(
            (x - DIMENSION_LINE / 2.0 - 0.2, (y0 + y1) / 2.0),
            size,
            "center",
            true,
            &plain(SMALL_TEXT, &t),
        )
    };
    vertical(&mut c, OUTER, 0.0, top, [left, -half], least(f.stem_height))?;
    vertical(&mut c, OUTER, bottom, 0.0, [left, left], least(f.embedment))?;
    // 根入れと底盤の厚さが同じなら、上端の補助線は地面と重なる
    vertical(&mut c, INNER, bottom, base_top, [left, left], least(f.base_thickness))?;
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
    horizontal(&mut c, 4.0, at([0.0, top]).1 - LEADER_GAP, [-half, half], least(f.stem_thickness))?;
    if let Some(width) = f.base_width {
        horizontal(&mut c, base + 7.0, base + LEADER_GAP, [left, right], least(width))?;
    }
    // 地面の印
    let y = at([0.0, 0.0]).1;
    let mark = far - 0.5;
    c.fill(&[(mark, y - 1.6), (mark + 1.8, y - 1.6), (mark + 0.9, y)], "#000000")?;
    let size = [text_width(SMALL_TEXT, "GL"), DIMENSION_LINE];
    c.cell((mark + 0.9, y - 1.6 - DIMENSION_LINE / 2.0), size, "center", false, &plain(SMALL_TEXT, "GL"))?;

    for (Note { point, text: t, .. }, y) in notes.iter().zip(&ys) {
        let from = at(*point);
        c.path(&[from, (edge + TURN, *y), (edge + LABEL_START - 1.0, *y)], LEADER)?;
        let size = [text_width(TEXT, t), LINE];
        c.cell((edge + LABEL_START + size[0] / 2.0, *y), size, "left", false, &plain(TEXT, t))?;
    }
    write!(c.s, "}})")
}

/// 引き出して書く文字。上から順
fn notes(f: &FoundationSection, bars: &Bars, right: f64) -> Vec<Note> {
    let base_top = f.base_thickness.0 - f.embedment.0;
    let [stem_cover, base_cover] = cover_points(f, right);
    let middle = |[[ax, az], [bx, bz]]: [[f64; 2]; 2]| [(ax + bx) / 2.0, (az + bz) / 2.0];
    let cover = |v: Mm| format!("かぶり厚さ {}以上", length_text(v.0));
    let mut out = Vec::new();
    let mut add = |point: [f64; 2], z: f64, text: String| out.push(Note { point, z, text });
    add(bars.top_main, bars.top_main[1], format!("上端の主筋 {}", f.main));
    let web = f.stem_height.0 * 0.6;
    add([bars.tie_x, web], web, format!("縦の補強筋 {}", f.tie));
    add(middle(stem_cover), stem_cover[0][1], cover(f.stem_cover));
    // 底盤の文字は、底盤の上端から下へ詰めて並べ、引き出し線を底盤の中で重ねない
    let z = if f.base_width.is_some() { base_top + 10.0 } else { base_top - 10.0 };
    add(bars.bottom_main, z, format!("底盤の主筋 {}", f.main));
    if let (Some(end), Some(at)) = (&f.end, bars.along.last()) {
        add(*at, z, format!("底盤の両端部 {end}"));
    }
    let cross = if f.base_width.is_some() { "底盤の補強筋" } else { "底盤の補強筋(縦横)" };
    let x = bars.cross[0] + (bars.cross[1] - bars.cross[0]) * 0.9;
    add([x, bars.cross_z], z, format!("{cross} {}", f.tie));
    add(middle(base_cover), z, cover(f.base_cover));
    out
}

/// かぶり厚さを示す短い寸法線の両端。立上り部分は右の面、底盤は下の面からの距離
fn cover_points(f: &FoundationSection, right: f64) -> [[[f64; 2]; 2]; 2] {
    let (half, bottom) = (f.stem_thickness.0 / 2.0, -f.embedment.0);
    let (z, x) = (f.stem_height.0 * 0.3, right * 0.5);
    [[[half - f.stem_cover.0, z], [half, z]], [[x, bottom], [x, bottom + f.base_cover.0]]]
}

fn reinforcement(c: &mut Canvas, f: &FoundationSection, bars: &Bars, at: &impl Fn([f64; 2]) -> At) -> Result {
    let (main, tie) = (f.main_diameter.0, f.tie_diameter.0);
    let r = (main + tie) / 2.0;
    let path =
        |c: &mut Canvas, points: Vec<[f64; 2]>| c.path(&points.into_iter().map(at).collect::<Vec<_>>(), BAR);
    // 縦の補強筋。上端は主筋に掛け、下端は底盤の中で曲げる
    let mut upright = vec![[bars.top_main[0] - r, bars.top_main[1] - 3.0 * tie]];
    upright.extend(hook(bars.top_main, r, 180.0, 0.0));
    let foot_z = bars.cross_z + tie;
    match bars.foot {
        Some(end) => {
            upright.extend(hook([bars.tie_x + r, foot_z + r], r, 180.0, 270.0));
            upright.push([end, foot_z]);
        }
        None => upright.push([bars.tie_x, foot_z]),
    }
    path(c, upright)?;
    // 底盤の横の補強筋。布基礎では、両端の鉤で両端部の鉄筋を囲む
    let ([x0, x1], z) = (bars.cross, bars.cross_z);
    if f.base_width.is_some() {
        let mut points = vec![[x0 + 3.0 * tie, z + 2.0 * tie]];
        points.extend(hook([x0 + tie, z + tie], tie, 90.0, 270.0));
        points.extend(hook([x1 - tie, z + tie], tie, -90.0, 90.0));
        points.push([x1 - 3.0 * tie, z + 2.0 * tie]);
        path(c, points)?;
    } else {
        path(c, vec![[x0, z], [x1, z]])?;
    }
    let k = 1.0 / f64::from(SCALE);
    for p in [bars.top_main, bars.bottom_main] {
        c.disc(at(p), main / 2.0 * k)?;
    }
    for p in &bars.along {
        c.disc(at(*p), tie / 2.0 * k)?;
    }
    // かぶり厚さ
    for [a, b] in cover_points(f, f.base_width.map_or(SLAB, |w| w.0 / 2.0)) {
        c.line(at(a), at(b), DIMENSION_PEN)?;
        c.dot(at(a))?;
        c.dot(at(b))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_their_pitch_and_order() {
        assert_eq!(rows(&[0.0, 2.0, 30.0, 30.0]), [0.0, 5.0, 30.0, 35.0]);
    }
}

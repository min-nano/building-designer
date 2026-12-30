//! 断面の図。形は [`bd_model::SectionShape`] から描き、囲む長方形の寸法を付ける。

use super::*;

/// 選ぶ縮尺と、紙の上での形の大きさの限度 mm
const SCALES: [u32; 4] = [10, 20, 50, 100];
const MOST: f64 = 30.0;
/// 形から寸法線までと、寸法線から文字の外側までの長さ mm
const TO_LINE: f64 = 1.8;
const TO_EDGE: f64 = DIMENSION_LINE + 0.4;
/// 寸法補助線の、形との空きと、寸法線から出る長さ mm
const OFF: f64 = 0.6;
const BEYOND: f64 = 0.6;
/// 縦の寸法の文字の枠の長さ mm
const UPRIGHT: f64 = 10.0;

/// 並べて描く断面に共通の縮尺の分母。どれも限度に収まる、いちばん大きな縮尺
pub fn section_scale(shapes: impl Iterator<Item = SectionShape>) -> u32 {
    let most = shapes.flat_map(|x| x.bounds()).map(|v| v.0).fold(0.0, f64::max);
    SCALES.into_iter().find(|s| most / f64::from(*s) <= MOST).unwrap_or(SCALES[SCALES.len() - 1])
}

/// 縮尺 1/`scale` の柱の断面。横がX方向、縦がY方向。円には直径だけを書く
pub fn section_figure(shape: SectionShape, scale: u32) -> String {
    let [width, depth] = shape.bounds();
    let [w, h] = [width, depth].map(|v| v.0 / f64::from(scale));
    let margin = TO_LINE + TO_EDGE;
    let (is_round, mark) = match shape {
        SectionShape::Rectangle { .. } => (false, ""),
        SectionShape::Circle { .. } => (true, "φ"),
    };
    // 形を欄の中央に置くため、寸法のない側も同じだけ空ける
    let (left, bottom) = (margin, h);
    let mut s = String::new();
    let mut c = Canvas { s: &mut s, fit: 1.0 };
    // String への書き込みは失敗しない
    let _ = c.column((left + w / 2.0, h / 2.0), shape, [w, h]);
    let y = bottom + TO_LINE;
    let _ = c.dimension([(left, bottom), (left + w, bottom)], [(left, y), (left + w, y)]);
    let below = (left + w / 2.0, y + TO_EDGE / 2.0);
    let wide = w + 2.0 * margin;
    let _ = c.cell(
        below,
        [wide, DIMENSION_LINE],
        "center",
        false,
        &plain(LABEL_TEXT, &format!("{mark}{}", width.0)),
    );
    if !is_round {
        let x = left - TO_LINE;
        let _ = c.dimension([(left, 0.0), (left, bottom)], [(x, 0.0), (x, bottom)]);
        let beside = (x - TO_EDGE / 2.0, h / 2.0);
        let _ = c.cell(
            beside,
            [UPRIGHT, DIMENSION_LINE],
            "center",
            true,
            &plain(LABEL_TEXT, &depth.0.to_string()),
        );
    }
    format!("box(width: {wide:.3}mm, height: {:.3}mm, {{\n{s}}})", h + margin)
}

impl Canvas<'_> {
    /// 端を点で押さえた寸法線 `line` と、押さえる所 `from` からの補助線
    fn dimension(&mut self, from: [At; 2], line: [At; 2]) -> Result {
        for (a, b) in from.into_iter().zip(line) {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length = dx.hypot(dy);
            let at = |far: f64| (a.0 + dx * far / length, a.1 + dy * far / length);
            self.line(at(OFF), at(length + BEYOND), DIMENSION_PEN)?;
        }
        self.line(line[0], line[1], DIMENSION_PEN)?;
        self.dot(line[0])?;
        self.dot(line[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rectangle(width: f64, depth: f64) -> SectionShape {
        SectionShape::Rectangle { width: Mm(width), depth: Mm(depth) }
    }

    #[test]
    fn sections_share_the_largest_scale_that_fits() {
        let scale = |shapes: &[SectionShape]| section_scale(shapes.iter().copied());
        assert_eq!(scale(&[rectangle(120.0, 120.0), rectangle(105.0, 300.0)]), 10);
        assert_eq!(scale(&[rectangle(120.0, 120.0), rectangle(105.0, 330.0)]), 20);
        assert_eq!(scale(&[rectangle(9000.0, 120.0)]), 100);
    }

    #[test]
    fn figures_show_the_shape_with_its_dimensions() {
        let s = section_figure(rectangle(120.0, 180.0), 10);
        assert!(
            s.contains("polygon") && s.contains("\"120\"") && s.contains("\"180\"") && s.contains("rotate")
        );
        let s = section_figure(SectionShape::Circle { diameter: Mm(150.0) }, 10);
        assert!(s.contains("\"φ150\"") && !s.contains("polygon") && !s.contains("rotate"));
    }
}

//! 図と表の線の太さ。太さを決めるのはここだけで、使う側は名前で選ぶ。

/// 線の太さ。値は JIS Z 8312 の寸法の並び(0.13、0.18、0.25、0.35、0.5、0.7、1、1.4、2 mm)から選ぶ。
///
/// 細線、太線、極太線は、同じ規格の比 1:2:4 に合わせる。極細線、中線、中太線は規格に
/// ない呼び名で、同じ並びから足した。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineWidth {
    /// 極細線。柱の対角線、見付面積の図の床の高さと厚み、表の罫線
    ExtraFine,
    /// 細線。基準線、寸法線、引き出し線
    Fine,
    /// 中線。製品の記号、基礎断面図の捨てコンと砕石の輪郭
    Medium,
    /// 太線。床面積の算定範囲の縁、基礎断面図の鉄筋
    Thick,
    /// 中太線。基礎断面図で切った所の輪郭と地面
    Bold,
    /// 極太線。今は使う図がない
    ExtraThick,
}

impl LineWidth {
    /// 紙の上の太さ mm
    pub const fn mm(self) -> f64 {
        match self {
            Self::ExtraFine => 0.13,
            Self::Fine => 0.18,
            Self::Medium => 0.25,
            Self::Thick => 0.35,
            Self::Bold => 0.5,
            Self::ExtraThick => 0.7,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LineWidth::{self, *};

    #[test]
    fn widths_follow_the_standard() {
        const SERIES: [f64; 9] = [0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0];
        let all = [ExtraFine, Fine, Medium, Thick, Bold, ExtraThick];
        assert!(all.iter().all(|w| SERIES.contains(&w.mm())));
        assert!(all.windows(2).all(|w| w[0].mm() < w[1].mm()));
        // 規格の並びは丸めてあるので、比は少しだけずれる
        let ratio = |w: LineWidth| w.mm() / Fine.mm();
        assert!((ratio(Thick) - 2.0).abs() < 0.12 && (ratio(ExtraThick) - 4.0).abs() < 0.12);
    }
}

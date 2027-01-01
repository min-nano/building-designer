//! 壁の符号の文字を、ほかの壁・柱・文字に重ならない所へ置く

type At = (f64, f64);

/// 紙の上の四角。左、上、右、下
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect(pub [f64; 4]);

impl Rect {
    pub fn around((x, y): At, [w, h]: [f64; 2]) -> Self {
        Self([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0])
    }
    /// 2点を角とする四角
    pub fn between(a: At, b: At) -> Self {
        Self([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)])
    }
    /// 重なる面積
    pub fn overlap(&self, other: &Self) -> f64 {
        let (a, b) = (self.0, other.0);
        let side = |low: usize| (a[low + 2].min(b[low + 2]) - a[low].max(b[low])).max(0.0);
        side(0) * side(1)
    }
    pub fn contains(&self, other: &Self) -> bool {
        let (a, b) = (self.0, other.0);
        a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3]
    }
}

/// 文字1つの置き方
#[derive(Debug, Clone, Copy)]
pub struct Request {
    /// 文字を囲む四角の大きさ
    pub size: [f64; 2],
    /// 文字の、読む向きの長さ
    pub long: f64,
    /// 壁の芯の上の、区間の中央
    pub middle: At,
    /// 壁に沿う向きと、壁から離す向きの単位ベクトル。文字は壁に沿わせる
    pub along: At,
    pub normal: At,
    /// 区間の長さ
    pub span: f64,
    /// いつもの側(`normal` の向きなら 1、逆なら -1)と、その側と反対側での、壁の芯からの距離
    pub away: f64,
    pub distance: [f64; 2],
}

/// 動かす幅の刻みと、壁から余分に離す限度 mm
const STEP: f64 = 0.5;
const FARTHER: f64 = 3.0;
/// 反対側へ移すことを、壁に沿って何 mm 動かすことと同じとみなすか
const OPPOSITE: f64 = 2.5;
/// 重なりとみなさない面積 mm²。計算の丸めと、枠が触れるだけの場合を除く
const TOUCH: f64 = 0.01;

impl Request {
    /// 置ける所を、いつもの位置に近い順に並べる。先頭がいつもの位置。動かすときは `plan` の中に限る
    fn candidates(&self, plan: &Rect) -> Vec<At> {
        let along = ((self.span - self.long) / 2.0).max(0.0);
        let count = |limit: f64| (limit / STEP).floor() as i32;
        let mut all = Vec::new();
        for (side, base) in [(self.away, 0.0), (-self.away, OPPOSITE)] {
            let distance = self.distance[usize::from(base > 0.0)];
            for far in 0..=count(FARTHER) {
                for shift in -count(along)..=count(along) {
                    let (far, shift) = (f64::from(far) * STEP, f64::from(shift) * STEP);
                    let away = side * (distance + far);
                    let ((x, y), (ax, ay), (nx, ny)) = (self.middle, self.along, self.normal);
                    let center = (x + ax * shift + nx * away, y + ay * shift + ny * away);
                    // 平面の外は、寸法や集計表のために空けた幅が決まっている
                    if (base == 0.0 && far == 0.0) || plan.contains(&Rect::around(center, self.size)) {
                        // 壁から離すと、どの壁の文字か分かりにくくなるので、沿って動かすより後にする
                        all.push((base + shift.abs() + 3.0 * far, center));
                    }
                }
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|(_, center)| center).collect()
    }

    /// `center` に置いた文字が占める四角。斜めの文字は、小さい四角の並びとみなす
    fn boxes(&self, center: At) -> Vec<Rect> {
        let (ax, ay) = self.along;
        if ax == 0.0 || ay == 0.0 {
            return vec![Rect::around(center, self.size)];
        }
        // 囲む四角から、文字の帯の幅を戻す
        let width = (self.size[0] - self.long * ax.abs()) / ay.abs();
        let ends = [-0.5, 0.5].map(|s| (center.0 + ax * self.long * s, center.1 + ay * self.long * s));
        strip(ends, width)
    }
}

/// 2点を結ぶ、幅 `width` の斜めの帯を、中に収まる小さい四角の並びに置き換えたもの
pub fn strip([a, b]: [At; 2], width: f64) -> Vec<Rect> {
    let side = (width * std::f64::consts::FRAC_1_SQRT_2).max(0.2);
    let count = ((b.0 - a.0).hypot(b.1 - a.1) / side).ceil().max(1.0);
    let at = |i: i32| {
        let t = (f64::from(i) + 0.5) / count;
        Rect::around((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), [side; 2])
    };
    (0..count as i32).map(at).collect()
}

/// 文字の中心を決める。`fixed` は壁と柱。どこに置いても重なるときは、重なりが一番小さい所にする
pub fn arrange(requests: &[Request], fixed: &[Rect], plan: Rect) -> Vec<At> {
    let hidden = |rects: &[Rect], others: &[Rect]| {
        rects.iter().flat_map(|r| others.iter().map(|o| r.overlap(o))).sum::<f64>()
    };
    let candidates: Vec<Vec<At>> = requests.iter().map(|r| r.candidates(&plan)).collect();
    let usual: Vec<Vec<Rect>> = requests.iter().zip(&candidates).map(|(r, c)| r.boxes(c[0])).collect();
    // いつもの位置で重ならない文字を先に決め、動かすのは残りだけにする
    let free = |i: usize| {
        let others: f64 = (0..usual.len()).filter(|j| *j != i).map(|j| hidden(&usual[i], &usual[j])).sum();
        others + hidden(&usual[i], fixed) <= TOUCH
    };
    let (keep, mut rest): (Vec<usize>, Vec<usize>) = (0..requests.len()).partition(|i| free(*i));
    let mut out: Vec<At> = candidates.iter().map(|c| c[0]).collect();
    let mut taken: Vec<Rect> = fixed.to_vec();
    taken.extend(keep.iter().flat_map(|i| &usual[*i]));
    // 動ける所の少ない文字から決める
    rest.sort_by_key(|i| candidates[*i].len());
    for i in rest {
        let mut best = f64::INFINITY;
        for center in &candidates[i] {
            let covered = hidden(&requests[i].boxes(*center), &taken);
            if covered < best - TOUCH {
                (best, out[i]) = (covered, *center);
            }
            if covered <= TOUCH {
                break;
            }
        }
        taken.extend(requests[i].boxes(out[i]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: Rect = Rect([0.0, 0.0, 40.0, 40.0]);

    fn request(middle: At, up: bool, long: f64) -> Request {
        let size = if up { [3.0, long] } else { [long, 3.0] };
        let (along, normal) = if up { ((0.0, 1.0), (1.0, 0.0)) } else { ((1.0, 0.0), (0.0, 1.0)) };
        Request { size, long, middle, along, normal, span: 10.0, away: 1.0, distance: [2.5, 4.0] }
    }

    #[test]
    fn labels_stay_where_nothing_is_in_the_way() {
        let r = [request((10.0, 10.0), false, 4.0), request((30.0, 10.0), true, 4.0)];
        assert_eq!(arrange(&r, &[], PLAN), [(10.0, 12.5), (32.5, 10.0)]);
    }

    #[test]
    fn a_label_moves_off_the_neighbouring_wall() {
        let r = [request((10.0, 10.0), false, 4.0)];
        // 壁に沿ってずらせば足りる
        assert_eq!(arrange(&r, &[Rect([11.5, 11.0, 13.0, 14.0])], PLAN), [(9.5, 12.5)]);
        // すぐ隣に平行な壁があれば、反対側へ移す
        assert_eq!(arrange(&r, &[Rect([0.0, 12.0, 20.0, 14.0])], PLAN), [(10.0, 6.0)]);
    }

    #[test]
    fn crossing_labels_are_separated() {
        let r = [request((10.0, 10.0), false, 6.0), request((9.0, 12.0), true, 6.0)];
        let c = arrange(&r, &[], PLAN);
        assert!(Rect::around(c[0], r[0].size).overlap(&Rect::around(c[1], r[1].size)) <= TOUCH, "{c:?}");
    }

    #[test]
    fn a_label_never_moves_out_of_the_plan() {
        // 左の端の壁。外側にいつもの位置があり、そこがふさがっている
        let r = Request { away: -1.0, ..request((0.0, 10.0), true, 9.5) };
        let c = arrange(&[r], &[Rect([-4.0, 5.0, -1.0, 15.0])], PLAN);
        assert_eq!(c, [(4.0, 10.0)]);
    }

    /// 斜めの壁の文字は、自分の壁に重ならず、壁に沿わせた帯だけで重なりを調べる
    #[test]
    fn a_label_along_a_slanted_wall_stays() {
        let h = std::f64::consts::FRAC_1_SQRT_2;
        let size = [(6.0 + 3.0) * h; 2];
        let r =
            Request { size, long: 6.0, along: (h, -h), normal: (h, h), ..request((20.0, 20.0), false, 6.0) };
        let wall = strip([(10.0, 30.0), (30.0, 10.0)], 0.6);
        let c = arrange(&[r], &wall, PLAN);
        assert!(
            (c[0].0 - (20.0 + 2.5 * h)).abs() < 1e-9 && (c[0].1 - (20.0 + 2.5 * h)).abs() < 1e-9,
            "{c:?}"
        );
    }
}

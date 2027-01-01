//! 柱頭・柱脚の接合部。N値計算法で、必要な接合方法を告示の表から選ぶ。
//!
//! 倍率は、存在壁量で使う上限(7)をかける前の、実際の和を使う。上限をかけると引抜き力を小さく見積もる。

use crate::{Stop, TOLERANCE, WallRow, direction_name, is_round, line_label};
use bd_model::shape::placement;
use bd_model::wall::{Brace, BraceClass};
use bd_model::{
    Area, Bearing, BraceFoot, Building, Direction, Member, Point, Region, Source, Wall, is_within, on_segment,
};
use serde::Serialize;
use std::fmt::Write;

const FORMULA: Source = Source {
    title: "平12建告1460号 第二号、国土交通省 木造一戸建て住宅(軸組構法)等の確認申請・審査マニュアル(2024年11月 第3版)101頁",
    checked_on: "2026-12-27",
    unverified: "式と係数はマニュアルで確認。令和6年の改正の後の告示の本文は未確認",
};
const CORRECTION: Source =
    Source {
        title: "同マニュアル 102頁 表3-14(筋かいの補正値)", checked_on: "2026-12-27", unverified: ""
    };
const CONNECTION: Source = Source {
    title: "平12建告1460号 表三、同マニュアル 55頁(N値の区分)、105頁 表3-16(必要耐力)",
    checked_on: "2026-12-27",
    unverified: "区分と必要耐力はマニュアルで確認。令和6年の改正の後の告示の本文は未確認",
};
const MULTIPLIER: Source = Source {
    title: "国住指第425号(令和7年3月17日)5頁(接合部は実態上の倍率のみで検証)、国土交通省 改正説明資料(令和6年6月27日)38頁(筋かいは αh で低減した倍率)",
    checked_on: "2026-12-27",
    unverified: "筋かいの補正値も αh で低減するかは、記載が見つからない",
};

/// 階高をそのまま使い始める高さと、N値の式の元になる高さ mm
const TALL: f64 = 3_200.0;
const STANDARD_HEIGHT: f64 = 2_700.0;

/// 出隅かどうか、上に2階があるか、外壁に面するかを調べる点の、柱の芯からの距離 mm(X方向とY方向)。
/// 外皮の面を柱の芯からずらして書いても、同じ結果になるように離す。半間より狭い
const PROBE: f64 = 300.0;

/// 斜めの外壁の近くで、角に数えない折れ。180° との差 度。作図のずれで、まっすぐな壁を角とみなさないための独自の値で、前提に印字する
const STRAIGHT: f64 = 3.0;

/// N値 1 に当たる引張力 kN(1.96 kN/m × 2.7 m)
const KN_PER_N: f64 = 1.96 * 2.7;

/// 告示の表三の接合方法1つ
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Method {
    pub symbol: &'static str,
    /// 使えるN値の上限
    pub most: f64,
    /// 必要耐力 kN
    pub strength: f64,
    /// 代表的な金物など。同等以上のものでもよい
    pub name: &'static str,
}

/// 弱い順
pub const METHODS: [Method; 10] = [
    Method { symbol: "い", most: 0.0, strength: 0.0, name: "短ほぞ差し、かすがい打ち" },
    Method {
        symbol: "ろ", most: 0.65, strength: 3.4, name: "長ほぞ差し込み栓打ち、L字型のかど金物"
    },
    Method { symbol: "は", most: 1.0, strength: 5.1, name: "T字型のかど金物、山形プレート" },
    Method {
        symbol: "に", most: 1.4, strength: 7.5, name: "羽子板ボルト、短ざく金物(スクリュー釘なし)"
    },
    Method {
        symbol: "ほ", most: 1.6, strength: 8.5, name: "羽子板ボルト、短ざく金物(スクリュー釘あり)"
    },
    Method { symbol: "へ", most: 1.8, strength: 10.0, name: "引き寄せ金物 10 kN" },
    Method { symbol: "と", most: 2.8, strength: 15.0, name: "引き寄せ金物 15 kN" },
    Method { symbol: "ち", most: 3.7, strength: 20.0, name: "引き寄せ金物 20 kN" },
    Method { symbol: "り", most: 4.7, strength: 25.0, name: "引き寄せ金物 25 kN" },
    Method { symbol: "ぬ", most: 5.6, strength: 30.0, name: "引き寄せ金物 15 kN を2組" },
];

/// 必要な接合方法
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Connection {
    /// 告示の表三の符号。N値が表の範囲を超えれば None
    pub symbol: Option<&'static str>,
    /// 必要耐力 kN。表の範囲を超えれば、N値から求めた引張力
    pub strength: f64,
}

fn connection(n: f64) -> Connection {
    let found = METHODS.iter().find(|m| n <= m.most + TOLERANCE);
    found.map_or(Connection { symbol: None, strength: n * KN_PER_N }, |m| Connection {
        symbol: Some(m.symbol),
        strength: m.strength,
    })
}

/// 筋かいの、柱に取り付く端
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    /// 上端が柱頭に付く
    Top,
    /// 下端が柱脚に付く
    Foot,
    /// たすき掛け
    Both,
}

/// 柱の片側に取り付く耐力壁
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Side {
    /// 倍率の和。上限をかけず、階高による低減はかけた値。検討する向きに対して斜めの壁は、なす角の余弦を掛けた値
    pub multiplier: f64,
    /// 検討する向きに平行な筋かい
    pub brace: Option<(BraceClass, End)>,
    pub walls: Vec<String>,
}

/// N値の式の (A × B) × H/2.7 の項
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Term {
    /// 項を求めた階にある柱の位置の、部材の id
    pub columns: Vec<String>,
    /// 柱の位置。X通りとY通りの名前
    pub at: [String; 2],
    /// 座標の小さい側と大きい側
    pub sides: [Side; 2],
    pub correction: f64,
    /// 倍率の差に補正値を足した値。負になれば 0 とする
    pub a: f64,
    pub is_corner: bool,
    pub b: f64,
    /// 横架材の天端の間の距離 mm。壁が付かなければ None
    pub height: Option<f64>,
    /// H/2.7。3.2 m 以下では 1
    pub height_ratio: f64,
}

impl Term {
    fn value(&self) -> f64 {
        self.a * self.b * self.height_ratio
    }
}

/// 1方向のN値
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    /// 検討する向き。柱に付く耐力壁の向きごとに求める
    #[serde(rename = "direction")]
    pub bearing: Bearing,
    pub term: Term,
    /// 受ける2階の柱の項(A2)。2本以上あれば、すべてを足す
    pub upper: Vec<Term>,
    /// 鉛直荷重による押さえの効果
    pub l: f64,
    pub n: f64,
}

/// 図で探せるように、部材の id に通りの名前を添える
fn named(columns: &[String], at: &[String; 2]) -> String {
    format!("{}({})", columns.join("、"), at.join(" "))
}

/// 柱1本の、1つの階の接合部
#[derive(Debug, Clone, Serialize)]
pub struct ColumnJoint {
    /// 部材の id。上下に継いでいれば、低い順に複数
    pub columns: Vec<String>,
    /// X通りとY通りの名前
    pub at: [String; 2],
    pub position: Point,
    pub is_corner: bool,
    /// 上に2階があるか。2階の柱では false
    pub has_storey_above: bool,
    pub checks: Vec<Check>,
    /// 方向ごとのN値の大きい方
    pub n: f64,
    /// 柱頭と柱脚。上下の階でつながる接合部は、大きい方にそろえる。通し柱の、継ぎ目のない側は None
    pub head: Option<Connection>,
    pub foot: Option<Connection>,
    /// 真下の1階の柱の引抜き力をたどれず、柱脚の接合方法を決められないか。このとき foot は None
    pub is_foot_undecided: bool,
}

/// 接合部を決められない1階の柱の位置
#[derive(Debug, Clone, Serialize)]
pub struct Unresolved {
    pub columns: Vec<String>,
    pub at: [String; 2],
    pub position: Point,
}

/// 接合部を決められない理由
pub type Undecided = Stop;

#[derive(Debug, Clone, Serialize)]
pub struct Joints {
    /// 1階、2階の、耐力壁の付く柱と、耐力壁の付く2階の柱を受ける1階の柱
    pub columns: [Vec<ColumnJoint>; 2],
    pub undecided: Vec<Undecided>,
    /// 計算できない建物なら、その理由。このとき、ほかの欄は空
    pub unsupported: Option<&'static str>,
    /// undecided のために `columns` に入れなかった1階の柱
    pub unresolved: Vec<Unresolved>,
    pub sources: Vec<Source>,
    pub assumptions: Vec<String>,
    /// すべての柱の接合方法が、告示の表三から決まったか
    pub ok: bool,
}

/// 同じ位置に立つ、1つの階の柱
struct Post<'a> {
    position: Point,
    /// X通りとY通りの名前
    at: [String; 2],
    members: Vec<&'a Member>,
    /// 1階の下から2階の上の横架材まで、継がずに通るか
    is_through: bool,
    /// 1階の下から切れ目なく続く柱の、上端の高さ mm。
    /// 1階の下から立つ柱がなければ None。2階の柱の下端が梁の中まで入っていても、1階の柱とはみなさない
    risen: Option<f64>,
    is_corner: bool,
    /// 近くに斜めの外壁があり、出隅かを外壁の角の角度で決めたか
    is_by_angle: bool,
}

impl Post<'_> {
    fn ids(&self) -> Vec<String> {
        self.members.iter().map(|m| m.id.clone()).collect()
    }
    /// 下端の高さ mm
    fn foot(&self) -> f64 {
        self.members.iter().map(|m| m.range()[0].0).fold(f64::INFINITY, f64::min)
    }
    fn name(&self) -> String {
        named(&self.ids(), &self.at)
    }
}

/// 柱のまわりが範囲に入るかを調べる位置。左下、右下、左上、右上の4か所で、斜めの縁が近くにあれば、まわりを1周する72か所
pub(crate) fn probes(regions: &[&Region], p: Point) -> Vec<Point> {
    let to = |x: f64, y: f64| Point::new(p.x.0 + x * PROBE, p.y.0 + y * PROBE);
    if regions.iter().any(|r| r.is_slanted_near(p, PROBE * std::f64::consts::SQRT_2)) {
        let turn = |i: i32| (f64::from(i) * 5.0 + 2.5).to_radians();
        return (0..72).map(turn).map(|t| to(t.cos(), t.sin())).collect();
    }
    [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, y)| to(x, y)).to_vec()
}

/// [`probes`] の位置が範囲に入るか
pub(crate) fn around(region: &Region, p: Point) -> Vec<bool> {
    probes(&[region], p).into_iter().map(|q| region.contains_point(q.x.0, q.y.0)).collect()
}

/// 1か所だけが屋内か、角どうしが触れるように向かい合う2か所だけが屋内なら出隅。
/// 斜めの縁が近くにあれば、近くの外壁の角がどれも外へ突き出しているなら出隅
fn is_corner(region: &Region, p: Point) -> bool {
    if let [a, b, c, d] = around(region, p)[..] {
        let inside = [a, b, c, d];
        let count = inside.iter().filter(|v| **v).count();
        return count == 1 || inside == [true, false, false, true] || inside == [false, true, true, false];
    }
    let near = |q: &Point| (q.x.0 - p.x.0).abs() < PROBE && (q.y.0 - p.y.0).abs() < PROBE;
    let corners = Area::of([region], |[inside]| inside).corners();
    let mut here = corners.iter().filter(|(q, angle)| near(q) && (angle - 180.0).abs() > STRAIGHT).peekable();
    here.peek().is_some() && here.all(|(_, angle)| *angle < 180.0)
}

/// 上端が `head` の高さ mm にある柱の上の横架材が、同じ向きのまま、柱の両側へ続くか。屋外の柱が出隅でないことを、これで決める。
/// 芯から [`PROBE`] より先まで延びるものを続くとみなし、直交する梁の面や木鼻までの短い延びは数えない。
/// 天端の高さが違う梁は、つながっていないとみなす。柱の面で止めて書いた横架材は、つながっているとみなす
fn is_passed(b: &Building, storey: usize, column: &Member, head: f64) -> bool {
    let layer = b.storeys[storey].upper_layer;
    let bearings = b.layer_beams(layer).filter_map(|(m, _)| Bearing::between(m.from.at, m.to.at, b.eps));
    bearings.into_iter().any(|bearing| {
        let (along, across) = split(bearing, column.from.at);
        let half = bearing.extent(column.section.shape)[0] / 2.0;
        // 両端の位置と天端の高さ
        let on_line = b.layer_beams(layer).filter_map(|(m, top)| {
            let ((s, p), (t, q)) = (split(bearing, m.from.at), split(bearing, m.to.at));
            let is_on = (p - q).abs() <= b.on_line(bearing) && (p - across).abs() < m.size()[0].0 / 2.0;
            let is_reached = top - m.size()[1].0 < head + b.eps;
            (is_on && is_reached).then_some(([s.min(t), s.max(t)], top))
        });
        let mut on_line: Vec<([f64; 2], f64)> = on_line.collect();
        on_line.sort_by(|p, q| p.0[0].total_cmp(&q.0[0]));
        on_line.iter().any(|(_, top)| {
            // 柱の幅から始めて、接する梁(継いだ梁)をつなぐ
            let level = || on_line.iter().filter(|(_, other)| (other - top).abs() <= b.eps).map(|(x, _)| x);
            let start = [along - half, along + half];
            let high =
                level().fold(
                    start[1],
                    |r, [p, q]| if *p < r + b.eps && *q > start[0] - b.eps { r.max(*q) } else { r },
                );
            let mut back: Vec<&[f64; 2]> = level().collect();
            back.sort_by(|p, q| q[1].total_cmp(&p[1]));
            let low = back.iter().fold(start[0], |r, [p, q]| {
                if *q > r - b.eps && *p < start[1] + b.eps { r.min(*p) } else { r }
            });
            low < along - PROBE && high > along + PROBE
        })
    })
}

/// 位置 `p` を通る、層の横架材の下端と天端の高さ mm
fn beams_at(b: &Building, layer: usize, p: Point) -> impl Iterator<Item = [f64; 2]> {
    let is_on = move |m: &Member| on_segment(p, m.from.at, m.to.at, b.eps);
    b.layer_beams(layer).filter(move |(m, _)| is_on(m)).map(|(m, top)| [top - m.size()[1].0, top])
}

/// `p` に立つ柱の上端 `top` が、層の横架材まで届くか。天端のほか、横架材の下端で止めた柱も届くとみなす
fn reaches(b: &Building, layer: usize, p: Point, top: f64) -> bool {
    top > b.layer_range(layer)[0].0 - b.eps || beams_at(b, layer, p).any(|[bottom, _]| bottom < top + b.eps)
}

/// 2階の床の高さが、梁の天端より高い分 mm。床の高さから書いた柱も、その下の梁に載るとみなす幅
fn floor_rise(b: &Building) -> f64 {
    let layer = &b.layers[b.storeys[0].upper_layer];
    let Some(floor) = &layer.floor_level else { return 0.0 };
    // 代表の高さ beam_level は設計者がずらせるので、実際の天端のうち、床のすぐ下のものから測る
    let tops = layer.levels.iter().map(|i| b.levels[*i].z.0).filter(|top| *top < floor.z.0 + b.eps);
    tops.reduce(f64::max).map_or(0.0, |top| (floor.z.0 - top).max(0.0))
}

/// 2階の柱の下端の高さ mm。床の高さから書いた柱では、すぐ下の梁の天端とする
fn seat(b: &Building, upper: &Post) -> f64 {
    let foot = upper.foot();
    let beams: Vec<[f64; 2]> = beams_at(b, b.storeys[0].upper_layer, upper.position).collect();
    if beams.iter().any(|beam| is_within(*beam, foot, b.eps)) {
        return foot;
    }
    let below = beams.iter().map(|[_, top]| *top);
    let below = below.filter(|top| *top < foot && foot - top < floor_rise(b) + b.eps);
    below.reduce(f64::max).unwrap_or(foot)
}

/// 1階の柱 `lower` が、真上の2階の柱 `upper` を支えるか。2階の柱の下端か、それが載る梁まで届くものに限る。
/// 途中で終わる束や、段差の低い側の高さで終わる柱は、支えない
fn carries(b: &Building, lower: &Post, upper: &Post) -> bool {
    let foot = seat(b, upper);
    let reach = upper.foot() - floor_rise(b) - b.eps;
    let mut under =
        beams_at(b, b.storeys[0].upper_layer, upper.position).filter(|beam| is_within(*beam, foot, b.eps));
    lower.position.same(upper.position, b.eps)
        && lower.risen.is_some_and(|top| top > reach || under.any(|[bottom, _]| bottom < top + b.eps))
}

fn posts(b: &Building, storey: usize) -> Vec<Post<'_>> {
    let (indoor, above) = (b.indoor(storey), b.indoor(1));
    let other: Vec<&str> = b.storey_columns(1 - storey).map(|m| m.id.as_str()).collect();
    // 1階の下から、上下に切れ目なく続く柱をたどる
    let risen = |p: Point| {
        let mut here: Vec<[f64; 2]> = b
            .storey_columns(0)
            .filter(|m| m.from.at.same(p, b.eps))
            .map(|m| m.range().map(|z| z.0))
            .collect();
        here.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // 床の上や高い基礎から立つ柱も数える。階の半分より上から始まるものは、2階の柱の下端とみなす
        let [ground, beam] =
            [b.layer_range(b.storeys[0].lower_layer)[1], b.layer_range(b.storeys[0].upper_layer)[0]];
        let ground = (ground.0 + beam.0) / 2.0;
        here.iter().fold(None, |high: Option<f64>, [foot, top]| {
            let is_joined = *foot < high.unwrap_or(ground) + b.eps;
            if is_joined { Some(high.map_or(*top, |v| v.max(*top))) } else { high }
        })
    };
    // 2階の梁の中から立ち上がる柱は、1階にわたっていても、通し柱ではない
    let starts_above = |m: &Member| {
        beams_at(b, b.storeys[0].upper_layer, m.from.at).any(|x| is_within(x, m.range()[0].0, b.eps))
    };
    let mut out: Vec<Post> = Vec::new();
    // 下端が梁の中に入った2階の柱を、1階の柱に数えない
    for m in b.storey_columns(storey).filter(|m| storey == 1 || risen(m.from.at).is_some()) {
        let i = out.iter().position(|p| p.position.same(m.from.at, b.eps)).unwrap_or_else(|| {
            // 2階の張り出しを支える屋外の柱は、まわりに1階の屋内がないので、支える2階で決める。
            // それもなければ、上の横架材の続き方で決める
            let near = [&indoor, &above].into_iter().find(|r| around(r, m.from.at).contains(&true));
            // 上下に継いだ柱は、いちばん上の柱の上端まで届く。1階では、2階の柱を除いて切れ目なく続く所まで
            let head = || {
                let here = b.storey_columns(storey).filter(|o| o.from.at.same(m.from.at, b.eps));
                let top = here.map(|o| o.range()[1].0).fold(f64::NEG_INFINITY, f64::max);
                if storey == 0 { risen(m.from.at).unwrap_or(top) } else { top }
            };
            let is_corner =
                near.map_or_else(|| !is_passed(b, storey, m, head()), |r| is_corner(r, m.from.at));
            out.push(Post {
                position: m.from.at,
                at: [line_label(&b.grid_x, m.from.at.x, b.eps), line_label(&b.grid_y, m.from.at.y, b.eps)],
                members: Vec::new(),
                is_through: false,
                risen: risen(m.from.at),
                is_corner,
                is_by_angle: near.is_some_and(|r| around(r, m.from.at).len() != 4),
            });
            out.len() - 1
        });
        out[i].members.push(m);
        // 上の階の途中で終わる柱は、通し柱にしない
        out[i].is_through |= other.contains(&m.id.as_str())
            && out[i].risen.is_some_and(|top| top > m.range()[1].0 - b.eps)
            && !starts_above(m)
            && reaches(b, b.storeys[1].upper_layer, m.from.at, m.range()[1].0);
    }
    for p in &mut out {
        p.members.sort_by(|a, b| a.range()[0].0.total_cmp(&b.range()[0].0));
    }
    // 計算書では、図の左上から順に並べる
    out.sort_by(|a, b| {
        b.position.y.0.total_cmp(&a.position.y.0).then(a.position.x.0.total_cmp(&b.position.x.0))
    });
    out
}

/// 鉛直荷重による押さえの効果 L。出隅かどうかは、その階の柱の位置による
fn hold_down(has_storey_above: bool, is_corner: bool) -> f64 {
    match (has_storey_above, is_corner) {
        (true, true) => 1.0,
        (true, false) => 1.6,
        (false, true) => 0.4,
        (false, false) => 0.6,
    }
}

/// 壁に沿う位置と、直交する位置
fn split(bearing: Bearing, p: Point) -> (f64, f64) {
    let [along, across] = bearing.split(p);
    (along, across)
}

/// 壁が、線の上の位置 `p` のどちら側に付くか。壁に沿う座標の小さい側と大きい側
fn beside(b: &Building, w: &Wall, p: Point) -> [bool; 2] {
    let (along, across) = split(w.bearing, p);
    let ([start, end], line) = w.span();
    if (line - across).abs() > b.on_line(w.bearing) {
        return [false; 2];
    }
    // 途中の柱では、同じ壁が両側に付く
    [start < along - b.eps && along < end + b.eps, start < along + b.eps && along < end - b.eps]
}

/// 柱に付く壁の向き。X、Y、斜めの順
fn bearings(b: &Building, walls: &[(&Wall, &WallRow)], post: &Post) -> Vec<Bearing> {
    let mut out: Vec<Bearing> = vec![Direction::X.into(), Direction::Y.into()];
    let here = walls.iter().filter(|(w, _)| beside(b, w, post.position).contains(&true));
    for (w, _) in here.clone() {
        if !out.iter().any(|o| o.is_parallel(w.bearing)) {
            out.push(w.bearing);
        }
    }
    out.retain(|o| here.clone().any(|(w, _)| w.bearing.is_parallel(*o)));
    out
}

/// `bearing` の向きに力を受けるときの項。斜めに付く壁の引抜き力は、なす角の余弦を掛けて加える
fn term(b: &Building, walls: &[(&Wall, &WallRow)], post: &Post, bearing: Bearing) -> Term {
    let mut sides = [Side::default(), Side::default()];
    let mut height: Option<f64> = None;
    let mut slanted = 0.0;
    for (w, row) in walls {
        let share = bearing.cos(w.bearing);
        let mut is_beside = beside(b, w, post.position);
        if share == 0.0 || is_beside == [false; 2] {
            continue;
        }
        let ([ax, ay], [bx, by]) = (bearing.vector(), w.bearing.vector());
        if ax * bx + ay * by < 0.0 {
            is_beside.reverse();
        }
        let brace = b.wall_spec(&w.spec).and_then(|s| s.element.brace());
        let brace = brace.map(|x| (x.class, brace_end(x, w, post.position, b.eps)));
        for (side, _) in sides.iter_mut().zip(is_beside).filter(|(_, is)| *is) {
            side.multiplier += row.multiplier * share;
            side.walls.push(w.id.clone());
            if share == 1.0 {
                side.brace = brace.or(side.brace);
            } else {
                // 補正値の表は、一直線に並ぶ筋かいのもの。斜めに付く筋かいは、押さえに働く負の値を見込まない
                slanted += correction(brace, None).max(0.0) * share;
            }
            // 段差のある所で両側の高さが違えば、高い方による
            let h = placement(b, w).storey_height;
            height = Some(height.map_or(h, |v| v.max(h)));
        }
    }
    let correction = correction(sides[0].brace, sides[1].brace) + slanted;
    // 負の値で押さえの効果を増やさない
    let a = ((sides[0].multiplier - sides[1].multiplier).abs() + correction).max(0.0);
    let height_ratio = height.filter(|h| *h > TALL + b.eps).map_or(1.0, |h| h / STANDARD_HEIGHT);
    let b = if post.is_corner { 0.8 } else { 0.5 };
    Term {
        columns: post.ids(),
        at: post.at.clone(),
        sides,
        correction,
        a,
        is_corner: post.is_corner,
        b,
        height,
        height_ratio,
    }
}

fn brace_end(brace: Brace, w: &Wall, at: Point, eps: f64) -> End {
    let foot = match w.foot {
        Some(BraceFoot::From) if !brace.is_crossed => w.from,
        Some(BraceFoot::To) if !brace.is_crossed => w.to,
        _ => return End::Both,
    };
    if foot.same(at, eps) { End::Foot } else { End::Top }
}

/// 筋かいの補正値(表3-14)。左右を入れ替えても同じ
fn correction(left: Option<(BraceClass, End)>, right: Option<(BraceClass, End)>) -> f64 {
    let index = |class| match class {
        BraceClass::Timber15 => 0,
        BraceClass::Timber30 => 1,
        BraceClass::Timber45 => 2,
        BraceClass::Timber90 => 3,
    };
    // 上端が柱に付く片筋かい1つの値。下端が付くときは、符号が逆になる
    const SINGLE: [f64; 4] = [0.0, 0.5, 0.5, 2.0];
    // 両側とも上端が柱に付くとき
    const TOPS: [[f64; 4]; 4] =
        [[0.0, 0.5, 0.5, 2.0], [0.5, 1.0, 1.0, 2.5], [0.5, 1.0, 1.0, 2.5], [2.0, 2.5, 2.5, 4.0]];
    // 両側が同じ向きに傾くとき。行は上端が柱に付く筋かい、欄は下端が柱に付く筋かい
    const PARALLEL: [[f64; 4]; 4] =
        [[0.0, -0.5, -0.5, 2.0], [0.5, 0.5, 0.0, 1.5], [0.5, 0.5, 0.5, 1.5], [2.0, 1.5, 1.5, 2.0]];
    match (left, right) {
        (None, None) => 0.0,
        (Some((class, end)), None) | (None, Some((class, end))) => match end {
            End::Top => SINGLE[index(class)],
            End::Foot => 0.0 - SINGLE[index(class)],
            End::Both => 0.0,
        },
        (Some((l, End::Top)), Some((r, End::Top))) => TOPS[index(l)][index(r)],
        (Some((top, End::Top)), Some((foot, End::Foot)))
        | (Some((foot, End::Foot)), Some((top, End::Top))) => PARALLEL[index(top)][index(foot)],
        (Some((class, End::Top)), Some((_, End::Both))) | (Some((_, End::Both)), Some((class, End::Top))) => {
            SINGLE[index(class)]
        }
        // 両側とも下端か、下端とたすき掛けか、両側ともたすき掛け
        (Some(_), Some(_)) => 0.0,
    }
}

/// 2階の柱 `upper` を載せる、`bearing` の向きの梁をたどって最初に着く、両側の1階の柱の番号。
/// 天端の高さが違う梁は、つながっていないとみなす
fn supports(b: &Building, posts: &[Post], upper: &Post, bearing: Bearing) -> [Option<usize>; 2] {
    let (along, across) = split(bearing, upper.position);
    let eps = b.on_line(bearing);
    // 梁の両端の位置と、下端と天端の高さ
    let on_line: Vec<([f64; 2], [f64; 2])> = b
        .layer_beams(b.storeys[0].upper_layer)
        .filter_map(|(m, top)| {
            let ((a, p), (b, q)) = (split(bearing, m.from.at), split(bearing, m.to.at));
            let is_on = (p - across).abs() <= eps && (q - across).abs() <= eps;
            is_on.then_some(([a.min(b), a.max(b)], [top - m.size()[1].0, top]))
        })
        .collect();
    // 柱の下端が載る梁の天端
    let foot = seat(b, upper);
    let holds = |([a, b], beam): &&([f64; 2], [f64; 2])| {
        *a < along + eps && *b > along - eps && is_within(*beam, foot, eps)
    };
    let tops = on_line.iter().filter(holds).map(|(_, [_, top])| *top);
    let Some(level) = tops.min_by(|a, b| (a - foot).abs().total_cmp(&(b - foot).abs())) else {
        return [None, None];
    };
    let level: Vec<_> = on_line.into_iter().filter(|(_, [_, top])| (top - level).abs() <= b.eps).collect();
    let beams: Vec<[f64; 2]> = level.iter().map(|(ends, _)| *ends).collect();
    // 梁が切れ目なく届く範囲
    let mut reach = [along, along];
    loop {
        let touching = beams.iter().filter(|[a, b]| *a < reach[1] + eps && *b > reach[0] - eps);
        let next = touching.fold(reach, |[low, high], [a, b]| [low.min(*a), high.max(*b)]);
        if next == reach {
            break;
        }
        reach = next;
    }
    // たどる梁の下端まで届く柱だけが、梁を支える
    let on_line = posts.iter().enumerate().filter_map(|(i, p)| {
        let (s, t) = split(bearing, p.position);
        let mut here = level.iter().filter(|([a, b], _)| *a < s + eps && *b > s - eps);
        let is_under = (t - across).abs() <= eps
            && here.any(|(_, [bottom, _])| p.risen.is_some_and(|top| top > bottom - b.eps));
        is_under.then_some((i, s))
    });
    nearest(on_line.filter(|(_, s)| reach[0] - b.eps < *s && *s < reach[1] + b.eps), along)
}

/// 位置 `p` を通る、2階の床の高さの梁の向き。X方向と Y方向は、梁がなくても入れる
fn bearings_of_beams(b: &Building, p: Point) -> Vec<Bearing> {
    let mut out: Vec<Bearing> = [Direction::X, Direction::Y].map(Bearing::from).into();
    for (m, _) in b.layer_beams(b.storeys[0].upper_layer) {
        let (from, to) = (m.from.at, m.to.at);
        if on_segment(p, from, to, b.eps)
            && let Some(bearing) = Bearing::between(from, to, b.eps)
            && !out.iter().any(|o| o.is_parallel(bearing))
        {
            out.push(bearing);
        }
    }
    out
}

/// 線の上の位置 `along` の両側で、それぞれ一番近い柱の番号
fn nearest(on_line: impl Iterator<Item = (usize, f64)>, along: f64) -> [Option<usize>; 2] {
    let on_line: Vec<(usize, f64)> = on_line.collect();
    let before = on_line.iter().filter(|(_, s)| *s < along).max_by(|a, b| a.1.total_cmp(&b.1));
    let after = on_line.iter().filter(|(_, s)| *s > along).min_by(|a, b| a.1.total_cmp(&b.1));
    [before, after].map(|p| p.map(|(i, _)| *i))
}

/// 梁をたどれないときに、2階の柱 `upper` の引抜き力を受けうる、真下と、同じ線の上の両側の1階の柱の番号
fn suspects(
    b: &Building,
    posts: &[Post],
    upper: &Post,
    bearing: Bearing,
) -> (Option<usize>, [Option<usize>; 2]) {
    let (along, across) = split(bearing, upper.position);
    let on_line = posts.iter().enumerate().filter_map(|(i, p)| {
        let (s, t) = split(bearing, p.position);
        let is_full = p.risen.is_some_and(|top| reaches(b, b.storeys[0].upper_layer, p.position, top));
        ((t - across).abs() <= b.on_line(bearing) && is_full).then_some((i, s))
    });
    let on_line: Vec<(usize, f64)> = on_line.collect();
    let under = on_line.iter().find(|(_, s)| (s - along).abs() <= b.eps).map(|(i, _)| *i);
    (under, nearest(on_line.into_iter(), along))
}

/// 2階建てのほかで、N値を求めない理由
const TWO_STOREYS_ONLY: &str = "この版のN値計算法は2階建てだけに対応しているので、柱頭・柱脚の接合部は計算していません。3階建てでは、構造計算で求めた引抜き力で、別に検討してください。";

pub(crate) fn joints(b: &Building, rows: &[Vec<WallRow>]) -> Joints {
    if b.storeys.len() != 2 {
        return Joints {
            columns: Default::default(),
            undecided: Vec::new(),
            unsupported: Some(TWO_STOREYS_ONLY),
            unresolved: Vec::new(),
            sources: Vec::new(),
            assumptions: Vec::new(),
            ok: false,
        };
    }
    let walls = [0, 1].map(|i| b.storey_walls(i).zip(&rows[i]).collect::<Vec<_>>());
    let posts = [0, 1].map(|i| posts(b, i));
    let mut undecided = Vec::new();
    let mut stop = |member: &str, message: String| {
        let item = format!("members.{member}");
        let at = b.place(&item);
        undecided.push(Stop { file: at.file, line: at.line, item, message });
    };

    // 2階の柱。1階の柱の接合部にも使う
    let mut upper: Vec<Option<ColumnJoint>> = Vec::new();
    for p in &posts[1] {
        let l = hold_down(false, p.is_corner);
        let checks = bearings(b, &walls[1], p).into_iter().map(|bearing| {
            let term = term(b, &walls[1], p, bearing);
            let n = term.value() - l;
            Check { bearing, term, upper: Vec::new(), l, n }
        });
        upper.push(joint(p, false, checks.collect()));
    }

    // 1階の柱ごとの、引抜き力を受ける2階の柱(方向と番号)
    let mut loads: Vec<Vec<(Bearing, usize)>> = vec![Vec::new(); posts[0].len()];
    // 引抜き力の一部しかたどれず、接合部を決められない1階の柱
    let mut is_blocked = vec![false; posts[0].len()];
    for (u, (post, joint)) in posts[1].iter().zip(&upper).enumerate() {
        let Some(joint) = joint else { continue };
        if let Some(i) = posts[0].iter().position(|p| carries(b, p, post)) {
            loads[i].extend(joint.checks.iter().map(|c| (c.bearing, u)));
            continue;
        }
        for c in joint.checks.iter().filter(|c| c.term.a > TOLERANCE) {
            let found = supports(b, &posts[0], post, c.bearing);
            if let [Some(before), Some(after)] = found {
                loads[before].push((c.bearing, u));
                loads[after].push((c.bearing, u));
            } else {
                // たどれない側でも、受けるかもしれない柱の結果は出さない
                let (under, suspects) = suspects(b, &posts[0], post, c.bearing);
                let mut to = String::new();
                let along = found.into_iter().zip(suspects).filter_map(|(found, near)| found.or(near));
                // ほかの向きの梁に載っていれば、その両側の柱も受けうる
                let others = bearings_of_beams(b, post.position);
                let others = others.into_iter().filter(|o| !o.is_parallel(c.bearing));
                let across = others.flat_map(|o| supports(b, &posts[0], post, o)).flatten();
                let mut near: Vec<usize> = along.chain(under).chain(across).collect();
                near.sort_unstable();
                for i in near {
                    is_blocked[i] = true;
                    write!(to, " {}", posts[0][i].name()).unwrap_or_default();
                }
                let to = if to.is_empty() {
                    "引抜き力を受ける1階の柱が分からないので、まわりの1階の柱の接合部も含めて".into()
                } else {
                    format!(
                        "引抜き力を受ける1階の柱{to} の接合部(真上に柱があれば、その柱脚も)を決められないので、ほかの梁を介して受ける1階の柱も含めて"
                    )
                };
                stop(
                    &post.members[0].id,
                    format!(
                        "2階の柱 {} の真下に1階の柱がなく、{}方向の耐力壁に沿う同じ高さの梁をたどっても、両側の1階の柱に届きません。{to}、別に検討してください",
                        post.name(),
                        direction_name(c.bearing)
                    ),
                );
            }
        }
    }

    let above = b.indoor(1);
    let mut lower: Vec<Option<ColumnJoint>> = Vec::new();
    // 受ける2階の柱に合わせたあとの、接合方法を選ぶN値。決められなければ None
    let mut raised = Vec::new();
    for ((p, loads), is_blocked) in posts[0].iter().zip(&loads).zip(is_blocked) {
        let most = loads.iter().filter_map(|(_, u)| upper[*u].as_ref()).map(|j| j.n);
        let most = most.fold(f64::NEG_INFINITY, f64::max);
        if is_blocked {
            lower.push(None);
            raised.push(None);
            continue;
        }
        let has_storey_above = around(&above, p.position).contains(&true);
        if !has_storey_above && let Some((_, u)) = loads.first() {
            stop(
                &p.members[0].id,
                format!(
                    "上に2階のない柱 {} が、2階の柱 {} の引抜き力を受けます。鉛直荷重による押さえの効果 L を決められないので、この柱の接合部(真上に柱があれば、その柱脚も)は、別に検討してください",
                    p.name(),
                    posts[1][*u].name()
                ),
            );
            lower.push(None);
            raised.push(None);
            continue;
        }
        let l = hold_down(has_storey_above, p.is_corner);
        let mut directions = bearings(b, &walls[0], p);
        for (load, _) in loads {
            if !directions.iter().any(|d| d.is_parallel(*load)) {
                directions.push(*load);
            }
        }
        // X、Y、斜めの順
        directions.sort_by_key(|d| d.axis().map_or(2, |d| usize::from(d == Direction::Y)));
        let check = |bearing: Bearing| {
            let term = term(b, &walls[0], p, bearing);
            // 2階の柱に斜めの壁が付くときは、この向きに働く分で求め直す
            let mut from: Vec<usize> = Vec::new();
            for (_, u) in loads.iter().filter(|(d, _)| d.cos(bearing) > 0.0) {
                if !from.contains(u) {
                    from.push(*u);
                }
            }
            let upper: Vec<Term> =
                from.iter().map(|u| self::term(b, &walls[1], &posts[1][*u], bearing)).collect();
            let n = term.value() + upper.iter().map(Term::value).sum::<f64>() - l;
            Check { bearing, term, upper, l, n }
        };
        let checks = directions.into_iter().map(check).collect();
        let mut found = joint(p, has_storey_above, checks);
        if let Some(found) = &mut found {
            // 1階の柱は、受ける2階の柱と同じかそれより強い接合部にする
            let connection = connection(most.max(found.n));
            found.head = (!p.is_through).then_some(connection);
            found.foot = Some(connection);
        }
        raised.push(Some(found.as_ref().map_or(most, |j| most.max(j.n))));
        lower.push(found);
    }
    // 2階の柱脚は、真下の1階の柱頭とつながるので、同じかそれより強くする
    for (p, joint) in posts[1].iter().zip(&mut upper) {
        let Some(joint) = joint else { continue };
        let below = posts[0].iter().position(|o| carries(b, o, p));
        // 届かずに止まる1階の柱が真下にあり、その柱を決められないなら、柱脚も決めない
        let mut stopped = posts[0].iter().zip(&raised).filter(|(o, _)| o.position.same(p.position, b.eps));
        let below = match below {
            Some(i) => raised[i],
            None if stopped.any(|(_, n)| n.is_none()) => None,
            None => Some(joint.n),
        };
        joint.foot = below.filter(|_| !p.is_through).map(|n| connection(n.max(joint.n)));
        joint.is_foot_undecided = below.is_none() && !p.is_through;
    }

    let unresolved = posts[0].iter().zip(&raised).filter(|(_, n)| n.is_none()).map(|(p, _)| Unresolved {
        columns: p.ids(),
        at: p.at.clone(),
        position: p.position,
    });
    let unresolved = unresolved.collect();
    let columns = [lower, upper].map(|v| v.into_iter().flatten().collect::<Vec<_>>());
    let ends = columns.iter().flatten().flat_map(|c| [c.head, c.foot]).flatten();
    let ok = undecided.is_empty() && ends.into_iter().all(|c| c.symbol.is_some());
    let is_used = |f: fn(&Term) -> bool| {
        let checks = columns.iter().flatten().flat_map(|c| &c.checks);
        checks.flat_map(|c| std::iter::once(&c.term).chain(&c.upper)).any(f)
    };
    let mut sources = vec![FORMULA, MULTIPLIER];
    if is_used(|t| t.sides.iter().any(|s| s.brace.is_some())) {
        sources.push(CORRECTION);
    }
    sources.push(CONNECTION);
    Joints {
        assumptions: assumptions(b, &columns, &posts),
        columns,
        undecided,
        unsupported: None,
        unresolved,
        sources,
        ok,
    }
}

/// 壁の付かない柱なら None。柱頭と柱脚は、この階だけで決めた値にしておく
fn joint(p: &Post, has_storey_above: bool, checks: Vec<Check>) -> Option<ColumnJoint> {
    let n = checks.iter().map(|c| c.n).reduce(f64::max)?;
    Some(ColumnJoint {
        columns: p.ids(),
        at: p.at.clone(),
        position: p.position,
        is_corner: p.is_corner,
        has_storey_above,
        checks,
        n,
        head: Some(connection(n)),
        foot: Some(connection(n)),
        is_foot_undecided: false,
    })
}

/// 重複を除いた名前。通し柱は両方の階に現れる
fn distinct(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for name in names {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn assumptions(b: &Building, columns: &[Vec<ColumnJoint>; 2], posts: &[Vec<Post>; 2]) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "N値計算の対象は、存在壁量に入れた耐力壁の付く柱と、その2階の柱を受ける1階の柱だけです。ほかの柱の接合方法は決めていません。準耐力壁等と、存在壁量に入れていない壁は、N値に入れていません。".into(),
        "柱のまわりの4か所のうち、屋内が1か所だけの柱を出隅とみなしています。まわりに1階の屋内がない1階の柱(ポーチの柱など)は、2階の屋内で同じように決めています。まわりにどちらの屋内もない柱は、上の横架材がX方向にもY方向にも柱の両側へは続かなければ(300 mm を超えて延びるものを続くとみなします)、出隅とみなしています(明文が見つからない、独自の解釈です)。その柱にも、屋根などの鉛直荷重がかかるとみなし、押さえの効果 L を屋内の柱と同じ値で見込んでいます。屋根のかからない柱では、設計者が確かめてください。1階の柱のまわりのどこかが2階の屋内(吹抜けを含む)の下なら、上に2階があるとみなしています。".into(),
        "選んだ接合方法は必要な最低の仕様です。実際に使う金物の耐力、樹種、取付けの条件と、基礎のアンカーボルトは確かめていません。".into(),
    ];
    // 壁が付かず、上の階の引抜き力を受けるだけの柱も含める
    let is_joined = |m: &&Member| columns.iter().flatten().any(|c| c.columns.contains(&m.id));
    let round = b.members.iter().filter(|m| is_round(m)).filter(is_joined);
    let round: Vec<&str> = round.map(|m| m.id.as_str()).collect();
    if !round.is_empty() {
        v.push(format!(
            "柱 {} は、断面が円です。接合方法は四角い柱のときと同じように選んでいます。丸い柱に、柱頭・柱脚の金物を留め付けられるかは確かめていません。",
            round.join("、")
        ));
    }
    // 平行でない壁が1つの柱に付くか、斜めの壁が付く柱
    let slanted = columns.iter().flatten().filter(|c| c.checks.iter().any(|x| x.bearing.axis().is_none()));
    let slanted = distinct(slanted.map(|c| named(&c.columns, &c.at)));
    if !slanted.is_empty() {
        v.push(format!(
            "斜めの耐力壁が付く柱 {} は、付く壁の向きごとにN値を求め、いちばん大きい値を使っています。検討する向きに対して斜めの壁の倍率と筋かいの補正値(正のものだけ)には、なす角の余弦を掛けて加えています。国の資料に記載は見つからず、独自の解釈です。",
            slanted.join("、")
        ));
    }
    let by_angle = posts.iter().flatten().filter(|p| p.is_by_angle && p.members.iter().any(is_joined));
    let by_angle = distinct(by_angle.map(Post::name));
    if !by_angle.is_empty() {
        v.push(format!(
            "柱 {} は、近くに斜めの外壁があるので、まわりの4か所でなく、外壁の角の角度で出隅かを決めています。柱の芯から X方向と Y方向に {PROBE} mm 以内にある角が、どれも内側の角度が 180° より小さければ出隅です。180° との差が {STRAIGHT}° 以下の角は、作図のずれとみなして数えません。国の資料に記載は見つからず、独自の解釈です。",
            by_angle.join("、")
        ));
    }
    let is_offset = |id: &String| {
        !posts[0].iter().any(|p| posts[1].iter().any(|u| u.ids().contains(id) && carries(b, p, u)))
    };
    let mut offset: Vec<String> = Vec::new();
    for t in columns[0].iter().flat_map(|c| &c.checks).flat_map(|c| &c.upper) {
        let name = named(&t.columns, &t.at);
        if t.columns.first().is_some_and(is_offset) && !offset.contains(&name) {
            offset.push(name);
        }
    }
    if !offset.is_empty() {
        v.push(format!(
            "2階の柱 {} の真下には1階の柱がないので、梁でつながる両側の1階の柱のそれぞれに、2階の柱の項(A2×B2)を減らさずに加えています。国の資料の記入例にならった扱いで、明文の規定は見つかっていません。",
            offset.join("、")
        ));
    }
    let terms = || {
        let checks = columns.iter().flatten().flat_map(|c| &c.checks);
        checks.flat_map(|c| std::iter::once(&c.term).chain(&c.upper))
    };
    if columns[0].iter().flat_map(|c| &c.checks).any(|c| c.upper.len() > 1) {
        v.push("1階の柱が2本以上の2階の柱の引抜き力を受ける所では、2階の柱の項(A2×B2)をすべて足しています。同時に働くとは限らないので、大きめの値です。国の資料に記載は見つかっていません。".into());
    }
    if terms().any(|t| (t.sides[0].multiplier - t.sides[1].multiplier).abs() + t.correction < -TOLERANCE) {
        v.push("倍率の差に筋かいの補正値を足した値(A)が負になる所では、0 としています。国の資料に記載は見つかっていません。".into());
    }
    if (0..2).any(|i| b.is_stepped(b.storeys[i].lower_layer)) || b.is_stepped(b.storeys[1].upper_layer) {
        v.push("段差のある階で、柱の両側の壁の高さが違うときは、N値の H に高い方を使っています。".into());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use bd_model::units::Mm;

    #[test]
    fn connections_follow_the_table() {
        let of = |n| connection(n).symbol;
        for (n, symbol) in [
            (-0.35, "い"),
            (0.0, "い"),
            (0.01, "ろ"),
            (0.65, "ろ"),
            (0.66, "は"),
            (1.4, "に"),
            (1.6, "ほ"),
            (1.61, "へ"),
            // 4.0×0.8 − 0.4 は、計算機では 2.8 をわずかに超える
            (4.0 * 0.8 - 0.4, "と"),
            (3.7, "ち"),
            (4.7, "り"),
            (5.6, "ぬ"),
        ] {
            assert_eq!(of(n), Some(symbol), "{n}");
        }
        let over = connection(5.61);
        assert!(over.symbol.is_none() && (over.strength - 5.61 * 5.292).abs() < 1e-9);
    }

    /// 出隅の2階の柱を平部の1階の柱が受けるときの L は、1階の柱の位置で決まる。
    /// 上下とも同じ壁を片側に置き、告示の表二(審査マニュアル 104頁 表3-15)の接合方法になることで確かめる
    #[test]
    fn hold_down_of_a_corner_above_an_inner_column_matches_the_table() {
        for (multiplier, both_corners, corner_above, none) in
            [(2.5, "ち", "へ", "は"), (3.0, "り", "と", "に"), (4.0, "ぬ", "ち", "と")]
        {
            let of = |lower: f64, upper: f64, l| connection(multiplier * (lower + upper) - l).symbol;
            assert_eq!(of(0.8, 0.8, 1.0), Some(both_corners));
            assert_eq!(of(0.5, 0.8, hold_down(true, false)), Some(corner_above));
            assert_eq!(of(0.5, 0.5, hold_down(true, false)), Some(none));
        }
    }

    #[test]
    fn corrections_follow_the_table() {
        use BraceClass::{Timber15 as A, Timber30 as B, Timber45 as C, Timber90 as D};
        use End::{Both, Foot, Top};
        let of = |l, r| {
            let v = correction(l, r);
            assert_eq!(v, correction(r, l), "左右を入れ替えた値");
            v
        };
        for (class, v) in [(A, 0.0), (B, 0.5), (C, 0.5), (D, 2.0)] {
            assert_eq!(of(None, Some((class, Top))), v);
            assert_eq!(of(None, Some((class, Foot))), -v);
            assert_eq!(of(None, Some((class, Both))), 0.0);
            for crossed in [A, B, C, D] {
                assert_eq!(of(Some((crossed, Both)), Some((class, Top))), v);
                assert_eq!(of(Some((crossed, Both)), Some((class, Foot))), 0.0);
                assert_eq!(of(Some((crossed, Both)), Some((class, Both))), 0.0);
                assert_eq!(of(Some((crossed, Foot)), Some((class, Foot))), 0.0);
            }
        }
        assert_eq!(of(Some((C, Top)), Some((C, Top))), 1.0);
        assert_eq!(of(Some((B, Top)), Some((D, Top))), 2.5);
        assert_eq!(of(Some((D, Top)), Some((D, Top))), 4.0);
        // 同じ向きに傾く2つは、どちらの上端が柱に付くかで値が変わる
        assert_eq!(of(Some((B, Top)), Some((C, Foot))), 0.0);
        assert_eq!(of(Some((C, Top)), Some((B, Foot))), 0.5);
        assert_eq!(of(Some((A, Top)), Some((C, Foot))), -0.5);
        assert_eq!(of(Some((A, Top)), Some((D, Foot))), 2.0);
        assert_eq!(of(None, None), 0.0);
    }

    #[test]
    fn a_corner_has_one_indoor_quarter() {
        let point = |x: f64, y: f64| Point { x: Mm(x), y: Mm(y) };
        // L形。外皮は柱の芯より 100 mm 外側に書いてある
        let l = [(0., 0.), (6000., 0.), (6000., 3000.), (3000., 3000.), (3000., 6000.), (0., 6000.)]
            .map(|(x, y): (f64, f64)| point(x, y));
        let region = Region::from_iter([l.as_slice()]);
        for (at, corner) in [
            (point(100., 100.), true),
            (point(5900., 2900.), true),
            (point(2900., 5900.), true),
            (point(3000., 100.), false),
            // 入隅と、部屋の中
            (point(2900., 2900.), false),
            (point(1500., 1500.), false),
        ] {
            assert_eq!(is_corner(&region, at), corner, "{at:?}");
        }
    }

    #[test]
    fn a_bent_wall_has_corners() {
        // 右上の角を 45° に落とした平面。柱は外皮の 100 mm 内側
        let outline = [(0., 0.), (6000., 0.), (6000., 4000.), (4000., 6000.), (0., 6000.)]
            .map(|(x, y): (f64, f64)| Point::new(x, y));
        let region = Region::from_iter([outline.as_slice()]);
        for (at, corner) in [
            ((5900., 3950.), true),
            ((3950., 5900.), true),
            // 斜めの壁の途中と、離れた角
            ((4900., 4900.), false),
            ((100., 5900.), true),
            ((3000., 5900.), false),
        ] {
            assert_eq!(is_corner(&region, Point::new(at.0, at.1)), corner, "{at:?}");
        }
        // 180° との差が 3° 以下の折れは、角に数えない。100 mm と 200 mm 下がる辺は、約 1.9° と約 3.8° 傾く
        for (fall, corner) in [(100., false), (200., true)] {
            let outline = [(0., 0.), (6000., 0.), (6000., 6000. - fall), (3000., 6000.), (0., 6000.)]
                .map(|(x, y): (f64, f64)| Point::new(x, y));
            let region = Region::from_iter([outline.as_slice()]);
            assert_eq!(is_corner(&region, Point::new(3000., 5900.)), corner, "{fall}");
        }
        // 内側へ折れる角
        let bent = [(0., 0.), (6000., 0.), (6000., 6000.), (3000., 3000.), (0., 3000.)]
            .map(|(x, y): (f64, f64)| Point::new(x, y));
        let region = Region::from_iter([bent.as_slice()]);
        assert!(!is_corner(&region, Point::new(3000., 2900.)));
        assert!(is_corner(&region, Point::new(5900., 5750.)));
        // 角どうしが触れるように向かい合う2つの部分。それぞれの角は 90° と 63.4°
        let square = [(0., 0.), (3000., 0.), (3000., 3000.), (0., 3000.)];
        let other = [(3000., 3000.), (6000., 3000.), (6000., 6000.), (4500., 6000.)];
        let parts = [square, other].map(|p| p.map(|(x, y): (f64, f64)| Point::new(x, y)));
        let region = Region::from_iter(parts.iter().map(<[Point; 4]>::as_slice));
        assert!(is_corner(&region, Point::new(3000., 3000.)));
        let corners = Area::of([&region], |[inside]| inside).corners();
        let touching = corners.iter().filter(|(p, _)| (p.x.0, p.y.0) == (3000., 3000.));
        let mut angles: Vec<f64> = touching.map(|(_, angle)| *angle).collect();
        angles.sort_by(f64::total_cmp);
        assert!((angles[0] - 2f64.atan().to_degrees()).abs() < 1e-9 && (angles[1] - 90.0).abs() < 1e-9);
        assert_eq!((angles.len(), corners.len()), (2, 8));
    }
}

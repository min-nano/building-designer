//! 線材の勝ち負け。端を書いた位置だけで、切る端と切らない端が決まることを確かめる。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Analysis, Files, Timestamp, analyze, ifc};
use bd_model::shape::Bar;
use common::sample;
use std::fmt::Write;

/// 見本のほかの横架材に当たらない高さ(設計GLから)
const Z: f64 = 1522.0;
const X: f64 = 1820.0;
const Y: f64 = 1820.0;

/// (X3, Y3) から測った位置と、その高さから測った上下で、線材を1本書く
fn row(id: &str, alignment: &str, section: &str, from: [f64; 3], to: [f64; 3]) -> String {
    let end = |[x, y, z]: [f64; 3]| {
        format!(r#"{{ at = ["X3", "Y3", "1F土台"], offset = [{x:?}, {y:?}, {:?}] }}"#, z + 1000.0)
    };
    let alignment =
        if alignment.is_empty() { String::new() } else { format!(r#"alignment = "{alignment}", "#) };
    let role = if alignment.is_empty() { "柱" } else { "床小梁" };
    format!(
        "{id} = {{ role = \"{role}\", from = {}, to = {}, {alignment}section = \"{section}\" }}\n",
        end(from),
        end(to)
    )
}

fn beam(id: &str, section: &str, from: [f64; 2], to: [f64; 2]) -> String {
    row(id, "top", section, [from[0], from[1], 0.0], [to[0], to[1], 0.0])
}

fn column(id: &str, from: f64, to: f64) -> String {
    row(id, "", "120x120", [0.0, 0.0, from], [0.0, 0.0, to])
}

fn files(rows: &str) -> Files {
    let mut f = sample();
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("[members]\n", &format!("[members]\n{rows}"));
    f
}

fn drawn(rows: &str) -> Analysis {
    let a = analyze(&files(rows));
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    a
}

fn bar<'a>(a: &'a Analysis, id: &str) -> &'a Bar {
    a.bars.iter().find(|b| b.id == id).unwrap()
}

/// 警告のない入力で、線材の両端の位置を (X3, Y3, 高さ) から測って確かめる
fn check(rows: &str, expected: &[(&str, [f64; 3], [f64; 3])]) {
    let a = drawn(rows);
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    for (id, from, to) in expected {
        let b = bar(&a, id);
        for (got, want) in [(b.start, from), (b.end, to)] {
            let got = [got[0] - X, got[1] - Y, got[2] - Z];
            assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-6), "{id}: {got:?} {want:?}");
        }
        assert!(b.cuts.iter().all(Vec::is_empty), "{id}: {:?}", b.cuts);
    }
}

/// 警告の出た部材と文
fn warned(rows: &str) -> Vec<(String, String)> {
    let a = drawn(rows);
    assert!(a.warnings.iter().all(|w| w.file == "floor-1.toml" && w.line > 0), "{:?}", a.warnings);
    a.warnings.into_iter().map(|w| (w.item, w.message)).collect()
}

const S: &str = "120x120";

#[test]
fn the_sample_has_no_open_joint() {
    let a = analyze(&sample());
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
}

/// 隅では、相手の芯を越えて書いた梁が勝つ。書く順にはよらない
#[test]
fn the_beam_written_past_the_other_wins_a_corner() {
    let a = beam("A", S, [-60.0, 0.0], [700.0, 0.0]);
    let b = beam("B", S, [0.0, 0.0], [0.0, 700.0]);
    let expected =
        [("A", [-60.0, 0.0, -60.0], [700.0, 0.0, -60.0]), ("B", [0.0, 60.0, -60.0], [0.0, 700.0, -60.0])];
    check(&format!("{a}{b}"), &expected);
    check(&format!("{b}{a}"), &expected);
    // 反対に書けば、反対になる
    let a = beam("A", S, [0.0, 0.0], [700.0, 0.0]);
    let b = beam("B", S, [0.0, -60.0], [0.0, 700.0]);
    check(
        &format!("{a}{b}"),
        &[("A", [60.0, 0.0, -60.0], [700.0, 0.0, -60.0]), ("B", [0.0, -60.0, -60.0], [0.0, 700.0, -60.0])],
    );
    // 木鼻は書いた長さのまま残る
    let a = beam("A", S, [-300.0, 0.0], [700.0, 0.0]);
    let b = beam("B", S, [0.0, 0.0], [0.0, 700.0]);
    check(
        &format!("{a}{b}"),
        &[("A", [-300.0, 0.0, -60.0], [700.0, 0.0, -60.0]), ("B", [0.0, 60.0, -60.0], [0.0, 700.0, -60.0])],
    );
}

/// 柱と梁。梁の天端まで書いた柱に、梁を芯まで書けば柱が勝つ。梁が芯を越えれば梁が勝つ
#[test]
fn a_column_wins_unless_the_beam_passes_its_axis() {
    let c = column("P", -900.0, 0.0);
    let to_axis = beam("A", "120x240", [0.0, 0.0], [700.0, 0.0]);
    check(
        &format!("{c}{to_axis}"),
        &[("P", [0.0, 0.0, -900.0], [0.0, 0.0, 0.0]), ("A", [60.0, 0.0, -120.0], [700.0, 0.0, -120.0])],
    );
    let past = beam("A", "120x240", [-60.0, 0.0], [700.0, 0.0]);
    check(
        &format!("{c}{past}"),
        &[("P", [0.0, 0.0, -900.0], [0.0, 0.0, -240.0]), ("A", [-60.0, 0.0, -120.0], [700.0, 0.0, -120.0])],
    );
    // 柱の途中に取り付く梁
    let through = column("P", -900.0, 900.0);
    check(
        &format!("{through}{to_axis}"),
        &[("P", [0.0, 0.0, -900.0], [0.0, 0.0, 900.0]), ("A", [60.0, 0.0, -120.0], [700.0, 0.0, -120.0])],
    );
    // 上下の管柱の間を梁が通る。上の柱は天端に載る
    let upper = column("Q", 0.0, 900.0);
    check(
        &format!("{c}{upper}{}", beam("A", "120x240", [-700.0, 0.0], [700.0, 0.0])),
        &[("P", [0.0, 0.0, -900.0], [0.0, 0.0, -240.0]), ("Q", [0.0, 0.0, 0.0], [0.0, 0.0, 900.0])],
    );
}

/// 継手は書いた位置で突き付ける。片方だけが交わる材に勝って伸びていれば、もう片方はその端で止まる
#[test]
fn members_in_line_butt_where_they_are_written() {
    let left = beam("A", S, [-700.0, 0.0], [200.0, 0.0]);
    let right = beam("B", S, [200.0, 0.0], [700.0, 0.0]);
    check(
        &format!("{left}{right}"),
        &[("A", [-700.0, 0.0, -60.0], [200.0, 0.0, -60.0]), ("B", [200.0, 0.0, -60.0], [700.0, 0.0, -60.0])],
    );
    let left = beam("A", S, [-700.0, 0.0], [60.0, 0.0]);
    let right = beam("B", S, [0.0, 0.0], [700.0, 0.0]);
    let across = beam("C", S, [0.0, 0.0], [0.0, 700.0]);
    check(
        &format!("{left}{right}{across}"),
        &[
            ("A", [-700.0, 0.0, -60.0], [60.0, 0.0, -60.0]),
            ("B", [60.0, 0.0, -60.0], [700.0, 0.0, -60.0]),
            ("C", [0.0, 60.0, -60.0], [0.0, 700.0, -60.0]),
        ],
    );
    let w = warned(&format!("{left}{right}"));
    assert!(w.len() == 1 && w[0].1.contains("ほぼ同じ向きのまま重なって"), "{w:?}");
}

/// 決まらない所は、書いたまま描いて知らせる。計算は止めない
#[test]
fn an_open_joint_is_warned_about_and_drawn_as_written() {
    for (a, b) in [([0.0, 0.0], [0.0, 0.0]), ([-60.0, 0.0], [0.0, -60.0])] {
        let rows = format!("{}{}", beam("A", S, a, [700.0, 0.0]), beam("B", S, b, [0.0, 700.0]));
        let w = warned(&rows);
        assert!(w.len() == 1 && w[0].0 == "members.B" && w[0].1.contains("A と重なり"), "{w:?}");
        let a_ = drawn(&rows);
        assert_eq!([bar(&a_, "A").start[0], bar(&a_, "B").start[1]], [X + a[0], Y + b[1]]);
        assert!(a_.stops.is_empty() && a_.wall_quantity.is_some(), "{:?}", a_.stops);
    }
    // 途中どうしで交わる
    let cross =
        format!("{}{}", beam("A", S, [-700.0, 0.0], [700.0, 0.0]), beam("B", S, [0.0, -700.0], [0.0, 700.0]));
    assert_eq!(warned(&cross).len(), 1);
    // 負ける側を2行に分ければ決まる
    check(
        &format!(
            "{}{}{}",
            beam("A", S, [-700.0, 0.0], [700.0, 0.0]),
            beam("B", S, [0.0, -700.0], [0.0, 0.0]),
            beam("C", S, [0.0, 0.0], [0.0, 700.0])
        ),
        &[("B", [0.0, -700.0, -60.0], [0.0, -60.0, -60.0]), ("C", [0.0, 60.0, -60.0], [0.0, 700.0, -60.0])],
    );
}

/// 芯は越えたが、相手の外の面まで届いていない
#[test]
fn a_winner_that_falls_short_is_warned_about() {
    let rows =
        format!("{}{}", beam("A", S, [-30.0, 0.0], [700.0, 0.0]), beam("B", S, [0.0, 0.0], [0.0, 700.0]));
    let w = warned(&rows);
    assert!(w.len() == 1 && w[0].0 == "members.A" && w[0].1.contains("外の面に届いていません"), "{w:?}");
    assert_eq!(bar(&drawn(&rows), "B").start[1], Y + 60.0);
}

/// 芯が少しずつずれた3本が、互いに勝って一巡する
#[test]
fn a_cycle_is_warned_about() {
    // A は B に、B は P に、P は A に勝つ
    let rows = [
        row("A", "top", S, [0.0, -70.0, -30.0], [700.0, -70.0, -30.0]),
        beam("B", S, [50.0, -60.0], [50.0, 700.0]),
        column("P", -900.0, 0.0),
    ];
    let w = warned(&rows.concat());
    assert_eq!(w.iter().filter(|w| w.1.contains("一巡")).count(), 1, "{w:?}");
}

/// 斜めに取り付く材は、相手の面に沿って斜めに切る
#[test]
fn a_skewed_member_is_cut_along_the_face() {
    let mut rows = beam("A", S, [-700.0, 0.0], [700.0, 0.0]);
    write!(rows, "{}", beam("B", S, [0.0, 0.0], [600.0, 600.0])).unwrap();
    let a = drawn(&rows);
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let b = bar(&a, "B");
    // 芯は A の面(Y が 60)で切れる
    assert!((b.start[0] - X - 60.0).abs() < 1e-6 && (b.start[1] - Y - 60.0).abs() < 1e-6, "{:?}", b.start);
    assert!(b.cuts[1].is_empty() && b.cuts[0].len() == 1 && b.cuts[0][0].offset == 0.0, "{:?}", b.cuts);
    let [side, up] = b.cuts[0][0].slope;
    assert!((side.abs() - 1.0).abs() < 1e-9 && up.abs() < 1e-9, "{side} {up}");
    let text = ifc(&files(&rows), Timestamp { unix_seconds: 0 }).unwrap();
    assert_eq!(text.matches("IFCBOOLEANCLIPPINGRESULT(").count(), 1);
    assert_eq!(text.matches("'Clipping'").count(), 1);
}

/// 別の材に切られて、もう当たらなくなった相手の面では切らない
#[test]
fn a_member_is_not_cut_by_what_it_no_longer_meets() {
    let rows = [
        beam("A", S, [-700.0, 0.0], [700.0, 0.0]),
        beam("B", S, [0.0, 0.0], [600.0, 600.0]),
        row("C", "center", S, [0.0, 0.0, -60.0], [-500.0, -500.0, -560.0]),
    ];
    let a = drawn(&rows.concat());
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let cuts = &bar(&a, "C").cuts;
    // 高い方の端が、A の面だけで切れる
    assert!(cuts[0].is_empty() && cuts[1].len() == 1, "{cuts:?}");
}

/// 継手が 1 mm ほどずれていても、相手の側面で切って材をなくさない
#[test]
fn a_joint_slightly_out_of_line_is_not_cut_away() {
    let rows = [beam("A", S, [-900.0, 0.0], [0.0, 0.0]), beam("B", S, [0.0, 0.5], [900.0, -0.5])];
    let a = drawn(&rows.concat());
    assert!((bar(&a, "A").end[0] - X).abs() < 1e-6 && (bar(&a, "B").start[0] - X).abs() < 1e-6);
}

/// 折れ曲がる継手では、勝った材の側面でなく、端の面で止まる
#[test]
fn a_bent_joint_is_cut_at_the_end_face() {
    let [c, s] = [30f64.to_radians().cos(), 30f64.to_radians().sin()];
    let rows = [beam("A", S, [-900.0, 0.0], [60.0, 0.0]), beam("B", S, [0.0, 0.0], [900.0 * c, 900.0 * s])];
    let a = drawn(&rows.concat());
    let start = bar(&a, "B").start;
    assert!((start[0] - X - 60.0).abs() < 1e-6 && (start[1] - Y - 60.0 * s / c).abs() < 1e-6, "{start:?}");
}

/// 横に並んで重なる2本は、知らせるだけで、片方をなくさない
#[test]
fn members_side_by_side_are_only_warned_about() {
    let post = |id: &str, x: f64| row(id, "", S, [x, 0.0, -900.0], [x, 0.0, 0.0]);
    let rows = [post("P", 0.0), post("Q", 100.0), beam("A", S, [0.0, 0.0], [700.0, 0.0])].concat();
    let w = warned(&rows);
    assert!(w.iter().any(|w| w.0 == "members.Q" && w.1.contains("P と、ほぼ同じ向き")), "{w:?}");
    let a = drawn(&rows);
    assert!(["P", "Q"].iter().all(|id| bar(&a, id).end[2] - bar(&a, id).start[2] > 700.0));
}

/// 角だけが相手に触れる材は、書いた端より長くしない
#[test]
fn a_cut_never_lengthens_a_member() {
    let rows = [beam("A", S, [-700.0, 0.0], [700.0, 0.0]), beam("B", S, [100.0, 100.0], [600.0, 600.0])];
    let a = drawn(&rows.concat());
    let b = bar(&a, "B");
    assert!((b.start[0] - X - 100.0).abs() < 1e-6 && (b.start[1] - Y - 100.0).abs() < 1e-6, "{:?}", b.start);
    // 書いた端の面と、相手の面の両方で切る
    assert_eq!(b.cuts[0].len(), 2, "{:?}", b.cuts);
    let text = ifc(&files(&rows.concat()), Timestamp { unix_seconds: 0 }).unwrap();
    assert_eq!(text.matches("IFCBOOLEANCLIPPINGRESULT(").count(), 1);
}

/// 梁を断面の中心で押さえて書いても、天端まで書いた柱は梁の下で止まる
#[test]
fn a_centred_beam_still_stops_the_column() {
    let centred = row("A", "center", S, [-700.0, 0.0, -60.0], [700.0, 0.0, -60.0]);
    let expected = |low: f64, high: f64| [("P", [0.0, 0.0, low], [0.0, 0.0, high])];
    check(&format!("{}{centred}", column("P", -900.0, 0.0)), &expected(-900.0, -120.0));
    check(&format!("{}{centred}", column("P", 0.0, 900.0)), &expected(0.0, 900.0));
}

/// 端数しか残らない材は、つぶれた立体にせず誤りにする
#[test]
fn a_member_without_length_is_an_error() {
    for from in [-120.0, -120.0 - 1e-9] {
        let rows = format!("{}{}", column("P", from, 0.0), beam("A", S, [-700.0, 0.0], [700.0, 0.0]));
        let a = analyze(&files(&rows));
        assert!(
            a.diagnostics.iter().any(|d| d.message.contains("部材が残りません")),
            "{from} {:?}",
            a.diagnostics
        );
    }
}

/// 傾いた梁が、せいの小さい梁に負けても、下面でなく手前の面で切る。芯が相手の下を通っても、途中で下面へ入っても同じ
#[test]
fn a_deep_sloping_beam_is_cut_by_the_near_face() {
    for section in ["120x120", "120x180", "120x240", "120x270"] {
        let rows = [
            row("A", "top", S, [0.0, -700.0, 0.0], [0.0, 700.0, 0.0]),
            row("B", "top", section, [-900.0, 0.0, -90.0], [0.0, 0.0, 0.0]),
        ];
        let a = drawn(&rows.concat());
        assert!(a.warnings.is_empty(), "{section}: {:?}", a.warnings);
        let b = bar(&a, "B");
        assert!((b.end[0] - X + 60.0).abs() < 1e-6, "{section}: {:?}", b.end);
        // 鉛直な面で切るので、切り口の傾きは材の勾配と同じ 0.1
        let [side, up] = b.cuts[1][0].slope;
        assert!(side.abs() < 1e-9 && (up.abs() - 0.1).abs() < 1e-9, "{section}: {:?}", b.cuts);
    }
}

/// 傾いた梁の芯が相手の下を通ったり、下面へ抜けたりしていても、奥の面に届いたとはみなさない
#[test]
fn a_sloping_beam_does_not_win_by_passing_below() {
    for (section, rise) in [(S, 90.0), ("120x240", 90.0), ("120x240", 270.0), ("120x270", 90.0)] {
        let rows = [
            row("A", "top", S, [0.0, 0.0, 0.0], [0.0, 700.0, 0.0]),
            row("B", "top", section, [0.0, 0.0, 0.0], [900.0, 0.0, rise]),
        ];
        let w = warned(&rows.concat());
        assert!(w.len() == 1 && w[0].1.contains("どちらが勝つか決まりません"), "{section} {rise}: {w:?}");
    }
}

/// 同じ鉛直面か、わずかにずれた面の中で、傾いた梁が相手の端を越えて下へ抜けていれば、届いていないとは知らせない
#[test]
fn a_sloping_beam_past_the_end_of_a_beam_is_not_short() {
    for shift in [0.0, 1.0] {
        let rows = [
            beam("A", S, [0.0, 0.0], [900.0, 0.0]),
            row("B", "top", "120x270", [-600.0, 0.0, 240.0], [300.0, shift, -120.0]),
        ];
        let a = drawn(&rows.concat());
        assert!(a.warnings.iter().all(|w| !w.message.contains("届いていません")), "{:?}", a.warnings);
    }
}

/// 斜材の角だけが梁の下面に触れるなら、手前の面でなく、触れた下面で切る
#[test]
fn a_brace_touching_the_underside_is_cut_by_the_underside() {
    let slope = 40f64.to_radians().tan();
    let rows = [
        row("A", "top", S, [0.0, -700.0, 0.0], [0.0, 700.0, 0.0]),
        row("B", "center", "120x180", [-700.0, 0.0, -180.0 - 700.0 * slope], [0.0, 0.0, -180.0]),
    ];
    let a = drawn(&rows.concat());
    let b = bar(&a, "B");
    assert!((b.end[0] - X).abs() < 1e-6, "{:?}", b.end);
    let cut = b.cuts[1].iter().find(|c| c.offset > 0.0).unwrap();
    assert!((cut.slope[1].abs() - 1.0 / slope).abs() < 1e-9, "{:?}", b.cuts);
}

/// 斜めの梁の材軸が柱の芯から横へそれていても、梁が当たる手前の面で切る
#[test]
fn a_diagonal_beam_beside_the_column_centre_is_cut_by_the_face_it_meets() {
    let (sin, cos) = 50f64.to_radians().sin_cos();
    let end = [-90.0 * sin, 90.0 * cos];
    let rows =
        [column("P", -700.0, 700.0), beam("B", "120x120", [end[0] - 900.0 * cos, end[1] - 900.0 * sin], end)];
    let a = drawn(&rows.concat());
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let b = bar(&a, "B");
    // 柱の x = -60 の面に平行な切り口。梁の芯は、その面に当たる前に書いた端で終わる
    let [side, up] = b.cuts[1][0].slope;
    assert!((side.abs() - (sin / cos)).abs() < 1e-9 && up.abs() < 1e-9, "{:?}", b.cuts);
}

/// 短い傾いた梁も、下面で縦に裂かず、手前の面で切る
#[test]
fn a_short_sloping_beam_is_cut_by_the_near_face() {
    let rows = [
        row("A", "top", "120x120", [0.0, -700.0, 0.0], [0.0, 700.0, 0.0]),
        row("B", "top", "120x240", [-150.0, 0.0, -15.0], [0.0, 0.0, 0.0]),
    ];
    let a = drawn(&rows.concat());
    assert!((bar(&a, "B").end[0] - X + 60.0).abs() < 1e-6, "{:?}", bar(&a, "B"));
}

/// 傾いた柱も、梁の天端まで書けば勝つ。横の面から入って上面へ抜けても同じ
#[test]
fn a_tilted_post_to_the_top_of_a_beam_wins() {
    let rows = [
        row("P", "center", S, [0.0, -292.5, -900.0], [0.0, 0.0, 0.0]),
        beam("B", "120x240", [0.0, 0.0], [700.0, 0.0]),
    ];
    let a = drawn(&rows.concat());
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    assert!((bar(&a, "P").end[2] - Z).abs() < 1e-6, "{:?}", bar(&a, "P"));
    assert!((bar(&a, "B").start[0] - X - 60.0).abs() < 1e-6, "{:?}", bar(&a, "B"));
}

/// 天端で押さえた傾いた梁も、書いた端が相手の外の面にあれば、届いているとみなす
#[test]
fn a_sloping_beam_written_to_the_outer_face_is_not_short() {
    for slope in [-0.3, -0.1, 0.1, 0.3] {
        let rows = [
            row("A", "top", S, [0.0, 0.0, 0.0], [0.0, 700.0, 0.0]),
            row("B", "top", "120x240", [-900.0, 0.0, -900.0 * slope], [60.0, 0.0, 60.0 * slope]),
        ];
        let a = drawn(&rows.concat());
        assert!(a.warnings.is_empty(), "{slope}: {:?}", a.warnings);
    }
}

/// 梁の天端まで書いた45度の斜材は、端数によらず勝つ
#[test]
fn a_brace_at_45_degrees_wins_whatever_the_rounding() {
    for k in 0..40 {
        let (v, l) = (0.1 * f64::from(k), 500.0 + 1.7 * f64::from(k));
        let rows = [
            row("A", "top", "120x240", [v, 0.0, v], [v, 700.0, v]),
            row("B", "center", S, [v - l, 0.0, v - l], [v, 0.0, v]),
        ];
        let a = drawn(&rows.concat());
        assert!(a.warnings.is_empty(), "{k}: {:?}", a.warnings);
    }
}

/// 天端で押さえた急な斜材の上の面に、梁の書いた端が乗っているだけでは、梁の勝ちにしない
#[test]
fn a_beam_does_not_silently_beat_a_steep_brace() {
    let rise = 700.0 * 50f64.to_radians().tan();
    let rows = [
        row("A", "top", "120x240", [0.0, 0.0, 0.0], [0.0, 700.0, 0.0]),
        row("B", "top", S, [0.0, -700.0, -rise], [0.0, 0.0, 0.0]),
    ];
    let w = warned(&rows.concat());
    assert!(w.len() == 1 && w[0].1.contains("どちらが勝つか決まりません"), "{w:?}");
}

/// 隅の同じ点まで書いた緩い2本は、場所(座標の端数)によらず、勝ち負けが決まらない
#[test]
fn gentle_beams_to_the_same_corner_stay_open_wherever_they_are() {
    for o in [7.7, -21.9, 0.0, 13.3, -4.1] {
        let c = [o, o, o];
        for a in [[o, o + 900.0, o + 180.0], [o + 900.0, o + 900.0, o]] {
            let rows = [
                row("A", "top", "120x240", c, a),
                row("B", "center", S, [o - 636.4, o - 200.0, o - 180.0], c),
            ];
            let w = warned(&rows.concat());
            assert!(w.len() == 1 && w[0].1.contains("どちらが勝つか決まりません"), "{o} {a:?}: {w:?}");
        }
    }
}

/// 柱の天端に斜材の端が乗るときは、横の面まで切り詰めず、柱の天端で切る
#[test]
fn a_brace_standing_on_a_post_is_cut_by_its_top() {
    for z in [0.0, 0.01, 7.7] {
        let rows = [
            row("P", "", S, [0.0, 0.0, -700.0], [0.0, 0.0, z]),
            row("B", "center", S, [20.0, 0.0, z], [420.0, 0.0, z + 693.0]),
        ];
        let b = drawn(&rows.concat());
        let b = bar(&b, "B");
        assert!((b.start[0] - X - 20.0).abs() < 1e-6 && (b.start[2] - Z - z).abs() < 1e-6, "{b:?}");
    }
}

/// 同じ鉛直面の中では、登り梁の上の面まで書いた陸梁が勝つ。位置の丸めで、わずかに面からずれても同じ
#[test]
fn a_tie_beam_to_the_top_of_a_rafter_wins() {
    for (span, shift) in [(900.0, 0.0), (900.0, 0.01), (900.0, 5.0), (1700.0, 10.0), (5000.0, 10.0)] {
        let rows = [
            row("T", "center", S, [-span, 0.0, 0.0], [0.0, 0.0, 0.0]),
            row("R", "top", S, [0.0, 0.0, 0.0], [-700.0, shift, 404.0]),
        ];
        let a = drawn(&rows.concat());
        // 長い陸梁は見本の柱にも当たるので、登り梁との間の警告だけを見る
        let about_r = |w: &&bd_api::Stop| w.item == "members.R" || w.message.starts_with("R ");
        assert_eq!(a.warnings.iter().filter(about_r).count(), 0, "{span} {shift}: {:?}", a.warnings);
        assert!((bar(&a, "T").end[0] - X).abs() < 1e-6, "{shift}: {:?}", bar(&a, "T"));
    }
}

/// 平面で斜めの45度の斜材は、位置を 0.1 mm に丸めて書いても勝つ
#[test]
fn a_brace_at_45_degrees_in_a_diagonal_plane_wins() {
    for v in [-494.9, -495.0] {
        let rows = [
            beam("A", "120x240", [0.0, 0.0], [0.0, 700.0]),
            row("B", "center", S, [v, v, -700.0], [0.0, 0.0, 0.0]),
        ];
        let a = drawn(&rows.concat());
        assert!(a.warnings.is_empty(), "{v}: {:?}", a.warnings);
    }
}

/// 相手に沿うように取り付く短い材を、材軸が残らない面で切らない
#[test]
fn a_short_member_along_the_winner_is_not_cut_away() {
    let rows = [
        row("A", "top", S, [0.0, -900.0, 0.0], [0.0, 900.0, 0.0]),
        row("B", "center", "120x270", [0.0, 0.0, 0.0], [52.1, 295.4, 30.0]),
    ];
    let a = drawn(&rows.concat());
    assert!(bar(&a, "B").end[1] > bar(&a, "B").start[1] + 1.0, "{:?}", bar(&a, "B"));
}

/// 短い材や、浅い角度で交わる材を、通り抜けた材は、外の面に届いている
#[test]
fn a_beam_running_through_a_stub_is_not_short() {
    let narrow = r#"narrow = { shape = "rectangle", width = 60, depth = 120 }"#;
    for stub in [[58.0, 58.0], [60.0, 0.0]] {
        let rows = [beam("L", "120x240", [0.0, 0.0], stub), beam("W", "narrow", [0.0, -700.0], [0.0, 700.0])];
        let a = analyze(&common::with_sections(files(&rows.concat()), narrow));
        assert!(a.diagnostics.is_empty() && a.warnings.is_empty(), "{:?} {:?}", a.diagnostics, a.warnings);
    }
}

/// 斜めの隅でも、傾いた梁を相手の外の面まで書けば、届いているとみなす
#[test]
fn a_sloping_beam_to_the_outer_face_of_a_diagonal_is_not_short() {
    let rows = [
        beam("L", "120x180", [0.0, 0.0], [600.0, 600.0]),
        row("W", "top", "120x180", [0.0, -900.0, 270.0], [0.0, 85.0, -25.5]),
    ];
    let a = drawn(&rows.concat());
    assert!(a.warnings.iter().all(|w| !w.message.contains("届いていません")), "{:?}", a.warnings);
}

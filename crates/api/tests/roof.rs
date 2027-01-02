//! 床と小屋梁面と吹抜け。どれなのかは、外皮と層で決まる。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, Timestamp, WallQuantity, analyze, ifc};
use bd_model::Point;
use bd_wood::FloorArea;
use common::{at_level, edited, enclosed, sample, with_void};

const WHOLE: &str = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]]"#;
const EAST: &str = r#"[["X3", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"]]"#;
const WEST: &str = r#"[["X1", "Y1"], ["X3", "Y1"], ["X3", "Y5"], ["X1", "Y5"]]"#;
/// 角の 1.82 m × 1.82 m を除いた L 形
const CORNER: &str =
    r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y3"], ["X3", "Y3"], ["X3", "Y5"], ["X1", "Y5"]]"#;
/// 真ん中の 1.82 m × 1.82 m を囲む4枚
const RING: [&str; 4] = [
    r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y2"], ["X1", "Y2"]]"#,
    r#"[["X1", "Y4"], ["X5", "Y4"], ["X5", "Y5"], ["X1", "Y5"]]"#,
    r#"[["X1", "Y2"], ["X2", "Y2"], ["X2", "Y4"], ["X1", "Y4"]]"#,
    r#"[["X4", "Y2"], ["X5", "Y2"], ["X5", "Y4"], ["X4", "Y4"]]"#,
];

/// 1階の床、2階の床の層、小屋の層の面を差し替え、それに合わせて外皮を書いた見本
fn faces(first: &[&str], second: &[&str], roof: &[&str]) -> Files {
    let mut f = sample();
    for (file, id, level, loads, outlines) in [
        ("floor-1.toml", "F1", "1F土台", r#"dead_load = "合板24", "#, first),
        ("floor-2.toml", "F2", "2F梁", r#"dead_load = "合板24", live_load = "居室", "#, second),
        ("roof.toml", "RF", "RFL", r#"dead_load = "天井断熱", "#, roof),
    ] {
        let row = |(i, outline): (usize, &&str)| {
            let id = if i == 0 { id.to_string() } else { format!("{id}{i}") };
            format!("{id} = {{ role = \"床\", {loads}outline = {} }}", at_level(outline, level))
        };
        let rows: Vec<String> = outlines.iter().enumerate().map(row).collect();
        let old = format!("{id} = {{ role = \"床\", {loads}outline = {} }}", at_level(WHOLE, level));
        let text = f.get_mut(file).unwrap();
        assert!(text.contains(&old));
        *text = text.replace(&old, &rows.join("\n"));
    }
    enclosed(f)
}

/// `CORNER` の空いた角
const NOOK: &str = r#"[["X3", "Y3"], ["X5", "Y3"], ["X5", "Y5"], ["X3", "Y5"]]"#;
/// `RING` の真ん中
const CENTER: &str = r#"[["X2", "Y2"], ["X4", "Y2"], ["X4", "Y4"], ["X2", "Y4"]]"#;

fn rectangle(mut f: Files) -> Files {
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace(r#"aggregation = "actual""#, r#"aggregation = "rectangle""#);
    f
}

/// 2階に、`outline` の吹抜けを書いた入力
fn void(f: Files, outline: &str) -> Files {
    with_void(f, "floor-2.toml", &at_level(outline, "2F梁"))
}

fn ok(f: &Files) -> WallQuantity {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
    a.wall_quantity.unwrap()
}

fn stops(f: &Files) -> Vec<(String, String)> {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
    a.stops.iter().map(|s| (s.item.clone(), s.message.clone())).collect()
}

fn near(w: &WallQuantity, expected: &[(&str, f64)]) {
    for (id, expected) in expected {
        let v = w.steps.iter().find(|s| s.id == *id).unwrap().value;
        assert!((v - expected).abs() < 1e-6 * expected, "{id}: {v} と {expected}");
    }
}

/// 根拠の資料で確かめられていない、吹抜けの解釈を使う段
fn interpreted(w: &WallQuantity) -> Vec<&str> {
    w.steps.iter().filter(|s| s.source.unverified.contains("吹抜け")).map(|s| s.id.as_str()).collect()
}

fn slabs(f: &Files) -> Vec<String> {
    let text = ifc(f, Timestamp { unix_seconds: 0 }).unwrap();
    text.lines().filter(|l| l.contains("=IFCSLAB(")).map(String::from).collect()
}

#[test]
fn a_void_keeps_its_roof_and_outer_walls() {
    // 角にあっても、まわりを床に囲まれていても、同じ広さなら同じ重さになる
    for (second, open) in [(&[CORNER][..], NOOK), (&RING, CENTER)] {
        let w = ok(&void(faces(&[WHOLE], second, &[WHOLE]), open));
        near(
            &w,
            &[
                ("area-2", 3.64 * 3.64 - 1.82 * 1.82),
                ("top-2", 3.64 * 3.64 * (0.74 + 0.10)),
                ("walls-2", 4.0 * 3.64 * 2.7 * 0.67),
                ("weight-1", 63.1499960),
                ("weight-2", 24.2991840),
                ("seismic-1", 644.387714286),
                ("seismic-2", 327.722144600),
            ],
        );
        assert!(w.assumptions.iter().any(|a| a.contains("2階に 3.31 m²")), "{:?}", w.assumptions);
        // 吹抜けを書かなければ、1階だけの部分とみなし、書き忘れでないかを前提の最初に書く
        let w = ok(&rectangle(faces(&[WHOLE], second, &[WHOLE])));
        assert!(interpreted(&w).is_empty());
        let first = &w.assumptions[0];
        assert!(
            first.contains("3.31 m² に、床も吹抜けも") && first.contains("書き忘れではありませんか"),
            "{first}"
        );
        near(
            &w,
            &[
                ("weight-1", 42.9504712),
                ("weight-2", 15.5361024),
                ("seismic-1", 450.4864),
                ("seismic-2", 218.6184),
            ],
        );
    }
}

/// 長方形と仮定する集計では、吹抜けを含む床面積を、掛ける面積と側端部分だけに使い、重さの集計には使わない
#[test]
fn a_void_can_be_counted_in_the_floor_area() {
    for (second, open, text) in [
        (&[CORNER][..], NOOK, "1.820×1.820 + 3.640×1.820"),
        (&RING, CENTER, "3.640×0.910 + 0.910×1.820 + 0.910×1.820 + 3.640×0.910"),
    ] {
        let w = ok(&rectangle(void(faces(&[WHOLE], second, &[WHOLE]), open)));
        near(
            &w,
            &[
                ("area-1", 13.2496),
                ("area-2", 9.9372),
                ("multiplied-2", 13.2496),
                ("weight-1", 42.9504712),
                ("weight-2", 15.5361024),
                ("lw-2", 22.0),
                ("seismic-1", 450.4864),
                ("seismic-2", 291.4912),
            ],
        );
        assert_eq!(w.steps.iter().find(|s| s.id == "area-2").unwrap().substitution, text);
        assert!(interpreted(&w).is_empty());
        let noted = |text: &str| w.assumptions.iter().any(|a| a.contains(text));
        assert!(noted("吹抜けを含めて") && noted("吹抜けを除いた床面積を使い"), "{:?}", w.assumptions);
        // 側端部分は 0.91 m × 3.64 m。吹抜けの上でも分けない
        for side in w.balances.iter().filter(|x| x.storey == 2).flat_map(|x| &x.sides) {
            assert_eq!(side.parts.len(), 1, "{side:?}");
            assert!((side.area.0 - 3.3124).abs() < 1e-9 && (side.required.0 - 72.8728).abs() < 1e-6);
        }
    }
    // 実荷重を拾うときは、床だけの面積にする
    let w = ok(&void(faces(&[WHOLE], &[CORNER], &[WHOLE]), NOOK));
    near(&w, &[("area-2", 13.2496 - 3.3124)]);
    assert!(!w.floor_areas[1].counts_voids);
}

#[test]
fn a_building_without_a_void_has_no_note_about_it() {
    let w = ok(&sample());
    assert!(interpreted(&w).is_empty() && interpreted(&ok(&rectangle(sample()))).is_empty());
    assert!(
        !w.assumptions
            .iter()
            .any(|a| a.contains("役割を吹抜け") || a.contains("床も吹抜けも") || a.contains("下屋"))
    );
    assert!(w.assumptions.iter().any(|a| a.contains("層 小屋 の面のうち、屋根の下にある所は小屋梁面")));
}

/// 1階から空まで抜ける中庭。中庭に面する外壁の重さも入る
#[test]
fn walls_around_a_courtyard_are_outer_walls() {
    let w = ok(&faces(&RING, &RING, &RING));
    near(
        &w,
        &[
            ("weight-1", 80.3657400),
            ("weight-2", 28.1015280),
            ("seismic-1", 820.058571429),
            ("seismic-2", 387.582612222),
        ],
    );
    // 長方形と仮定する集計は外壁の長さを使わないので、加えていないことを書く
    let noted = |w: &WallQuantity| w.assumptions.iter().any(|a| a.starts_with("中庭など"));
    assert!(!noted(&w));
    assert!(noted(&ok(&rectangle(faces(&RING, &RING, &RING)))));
    assert!(!noted(&ok(&rectangle(sample()))));
}

#[test]
fn stops_where_faces_do_not_tell_what_a_place_is() {
    let one = |f: &Files, item: &str, message: &str| {
        let s = stops(f);
        assert!(s.len() == 1 && s[0].0 == item && s[0].1.contains(message), "{s:?}");
    };
    // 小屋梁面を書いていない
    one(&faces(&[WHOLE], &[WHOLE], &[]), "storeys.2F", "2F の小屋梁面がありません。層 小屋 のレベルで");
    // 2階の床と小屋梁面が重ならない。2階の部屋がない
    one(&faces(&[WHOLE], &[WEST], &[EAST]), "storeys.2F", "2F の床に、屋内の所がありません");
    // 1階の床が、土間などを除いて囲んでいる。どの集計でも、床面積から黙って除かない
    let mut hole = faces(&RING, &[WHOLE], &[WHOLE]);
    hole.insert("surfaces.toml".into(), faces(&[WHOLE], &[WHOLE], &[WHOLE])["surfaces.toml"].clone());
    for f in [hole.clone(), rectangle(hole)] {
        one(&f, "surfaces", "1階の床の書き忘れなら");
    }
}

/// 長方形と仮定する集計は2階の張り出しを認める。その下は屋外でも、柱と横架材に囲まれた耐力壁は1階に数える
#[test]
fn walls_under_an_overhang_are_counted() {
    let mut f = rectangle(faces(&[WEST], &[WHOLE], &[WHOLE]));
    let w = ok(&f);
    let existing: Vec<f64> = w.judgements.iter().map(|j| j.existing.0).collect();
    let whole: Vec<f64> = ok(&sample()).judgements.iter().map(|j| j.existing.0).collect();
    assert_eq!(existing, whole);
    assert!(w.assumptions.iter().any(|a| a.starts_with("壁 W2、W4、W7、W8 は、屋内の範囲に接していない")));
    // 張り出しのある建物の吹抜けでは、まわりの外壁の重さが1階に入らないことを書く
    let first = f.get_mut("floor-1.toml").unwrap();
    let keep = |l: &&str| !["W2 =", "W4 =", "W7 =", "W8 ="].iter().any(|w| l.starts_with(w));
    *first = first.lines().filter(keep).collect::<Vec<_>>().join("\n");
    let second = f.get_mut("floor-2.toml").unwrap();
    // 1階のある西側の角を吹抜けにする
    let corner = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"], ["X3", "Y3"], ["X1", "Y3"]]"#;
    *second = second.replace(&at_level(WHOLE, "2F梁"), &at_level(corner, "2F梁"));
    let corner = r#"[["X1", "Y3"], ["X3", "Y3"], ["X3", "Y5"], ["X1", "Y5"]]"#;
    let w = ok(&void(f, corner));
    let noted = |text: &str| w.assumptions.iter().any(|a| a.contains(text));
    assert!(noted("2階に 3.31 m²") && noted("大きい方の床面積を超える分の屋根の重さが入らず"));
}

/// 床面積に入れた範囲と、屋内で床のない所を、長方形で示す。寸法は手計算による
#[test]
fn the_floor_area_is_shown_as_rectangles() {
    // 長方形の X と Y の長さ m と、床のない所の面積 m²
    let shown = |a: &FloorArea| {
        assert!(!a.has_rest(), "{a:?}");
        let sizes: Vec<[f64; 2]> = a.parts.iter().map(|r| r.bounds().size().map(|v| v.0 / 1000.0)).collect();
        let void = a.voids.iter().map(|r| r.area().0).sum::<f64>();
        (sizes, (void * 1e6).round() / 1e6)
    };
    let whole = vec![[3.64, 3.64]];
    let w = ok(&void(faces(&[WHOLE], &[CORNER], &[WHOLE]), NOOK));
    assert_eq!(shown(&w.floor_areas[0]), (whole.clone(), 0.0));
    // 上の帯と下の帯。空いた角は吹抜け
    let corner = vec![[1.82, 1.82], [3.64, 1.82]];
    assert_eq!(shown(&w.floor_areas[1]), (corner, 3.3124));
    let text = |id: &str| w.steps.iter().find(|s| s.id == id).unwrap().substitution.as_str();
    assert_eq!([text("area-1"), text("area-2")], ["3.640×3.640", "1.820×1.820 + 3.640×1.820"]);

    let ring = vec![[3.64, 0.91], [0.91, 1.82], [0.91, 1.82], [3.64, 0.91]];
    let w = ok(&void(faces(&[WHOLE], &RING, &[WHOLE]), CENTER));
    assert_eq!(shown(&w.floor_areas[1]), (ring.clone(), 3.3124));
    let w = ok(&faces(&RING, &RING, &RING));
    for a in &w.floor_areas {
        assert_eq!(shown(a), (ring.clone(), 0.0));
    }

    // 2階の床の層の面のうち、2階の部屋の外は下屋
    let mut f = rectangle(faces(&[WHOLE], &[WHOLE], &[WEST]));
    let t = f.get_mut("floor-2.toml").unwrap();
    let outdoor = ["W22 ", "W24 ", "W27 ", "W28 "];
    *t = t.lines().filter(|l| !outdoor.iter().any(|w| l.starts_with(w))).collect::<Vec<_>>().join("\n");
    let w = ok(&f);
    assert_eq!(shown(&w.floor_areas[0]), (whole, 0.0));
    let half = vec![[1.82, 3.64]];
    assert_eq!(shown(&w.floor_areas[1]), (half, 0.0));
}

/// 小屋梁面には床版を作らず、床と下屋の小屋梁面にまたがる面は床の範囲だけにする
#[test]
fn slabs_are_written_only_for_floors() {
    let guid = |l: &String| l.split('\'').nth(1).unwrap().to_string();
    let whole = slabs(&sample());
    assert_eq!(whole.len(), 2);
    let lean_to = rectangle(faces(&[WHOLE], &[WHOLE], &[WEST]));
    // 下屋の上に残る2階の壁も、柱と横架材に囲まれているので数える
    let w = ok(&lean_to);
    assert!(
        w.assumptions.iter().any(|a| a.starts_with("壁 W22、W24、W27、W28 は、屋内の範囲に接していない"))
    );
    let cut = slabs(&lean_to);
    // 床の番号は、切り取っても変わらない
    assert_eq!(cut.iter().map(guid).collect::<Vec<_>>(), whole.iter().map(guid).collect::<Vec<_>>());
    let b = analyze(&lean_to).building.unwrap();
    let west = [(0.0, 0.0), (1820.0, 0.0), (1820.0, 3640.0), (0.0, 3640.0)];
    let parts: Vec<_> = b.floors.iter().map(|f| b.floor_parts(f)).collect();
    assert_eq!(parts[1], [west.map(|(x, y)| Point::new(x, y)).to_vec()]);
    assert!(parts[2].is_empty());
    // 2階の床が、下屋で左右に分かれる
    let ends = [
        r#"[["X1", "Y1"], ["X2", "Y1"], ["X2", "Y5"], ["X1", "Y5"]]"#,
        r#"[["X4", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X4", "Y5"]]"#,
    ];
    let apart = slabs(&rectangle(faces(&[WHOLE], &[WHOLE], &ends)));
    assert_eq!(apart.len(), 3);
    assert_eq!(guid(&apart[1]), guid(&whole[1]));
    // 分けた床の番号は、似た名前の床があっても重ならない
    let mut f = rectangle(faces(&[WHOLE], &[WHOLE], &ends));
    *f.get_mut("floor-2.toml").unwrap() = f["floor-2.toml"].replace("F2 = {", "\"F2/2\" = {");
    let named = slabs(&f);
    assert!(apart[1..].iter().all(|a| named[1..].iter().all(|b| guid(a) != guid(b))));
    assert_ne!(guid(&apart[1]), guid(&apart[2]));
}

/// 壁の屋外側は、吹抜けの側でも下屋の側でもなく、屋内の外側
#[test]
fn the_outside_of_a_wall_is_away_from_the_indoor_side() {
    let outward = |f: &Files, id: &str| {
        let b = analyze(f).building.unwrap();
        let w = b.walls.iter().find(|w| w.id == id).unwrap();
        bd_model::shape::wall_frame(&b, w).outward.map(|v| v.round() as i32)
    };
    // 2階の東側がすべて吹抜けでも、東の外壁の屋外側は東
    let open = void(faces(&[WHOLE], &[WEST], &[WHOLE]), EAST);
    assert_eq!(outward(&open, "W27"), [1, 0, 0]);
    // 下屋との境の X4 通りに立つ、2階の壁。from と to を逆にしても下屋の側
    for (from, to) in [("Y1", "Y5"), ("Y5", "Y1")] {
        let mut f =
            faces(&[WHOLE], &[WHOLE], &[r#"[["X1", "Y1"], ["X4", "Y1"], ["X4", "Y5"], ["X1", "Y5"]]"#]);
        let t = f.get_mut("floor-2.toml").unwrap();
        let wall = format!(
            "[walls]\nZ1 = {{ spec = \"A\", from = [\"X4\", \"{from}\"], to = [\"X4\", \"{to}\"], bottom = \"2F梁\", top = \"RFL\", side = \"+X\" }}"
        );
        *t = t.replace("[walls]", &wall);
        assert_eq!(outward(&f, "Z1"), [1, 0, 0]);
    }
}

/// 段差のある小屋の層も、面の高さで壁の上端を確かめられる
#[test]
fn a_wall_must_reach_the_roof_beams_at_its_place() {
    let mut f = edited(
        "frame.toml",
        r#"{ beam_level = "RFL" }"#,
        r#"{ beam_level = "RFL", other_beam_levels = ["低い軒"] }"#,
    );
    let t = f.get_mut("frame.toml").unwrap();
    *t = t.replace("[layers]\n", "\"低い軒\" = { base = \"RFL\", offset = -400 }\n[layers]\n");
    let t = f.get_mut("roof.toml").unwrap();
    let old =
        format!("RF = {{ role = \"床\", dead_load = \"天井断熱\", outline = {} }}", at_level(WHOLE, "RFL"));
    *t = t.replace(
        &old,
        &format!(
            "RF = {{ role = \"床\", dead_load = \"天井断熱\", outline = {} }}\nRG = {{ role = \"床\", dead_load = \"天井断熱\", outline = {} }}",
            at_level(WEST, "RFL"),
            at_level(EAST, "低い軒")
        ),
    );
    // 東の壁は、低い軒より高い所まで書いてある。その高さに軒桁があれば数え、なければ数えない
    assert!(ok(&f).uncounted.is_empty());
    let t = f.get_mut("roof.toml").unwrap();
    let is_beam = |l: &str| l.contains("role = \"軒桁\"") || l.contains("role = \"小屋梁\"");
    *t = t.lines().filter(|l| !is_beam(l)).collect::<Vec<_>>().join("\n");
    assert_eq!(ok(&f).uncounted, ["W22", "W24", "W27", "W28"]);
}

/// 厚み 100 mm の外壁と陸屋根の箱の見付面積。下屋の屋根に載る2階の外壁も、外へ 100 mm 出る。期待値は手計算による
#[test]
fn the_wind_area_of_boxes_follows_the_finished_faces() {
    let areas = |f: &Files| -> Vec<f64> {
        analyze(f)
            .wall_quantity
            .unwrap_or_else(|| panic!("{:?}", analyze(f).stops))
            .projections
            .iter()
            .flat_map(|p| p.areas.iter().map(|a| a.0))
            .collect()
    };
    let near = |found: Vec<f64>, expected: [f64; 4]| {
        assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6), "{found:?} と {expected:?}");
    };
    // 屋根の仕上げ面は 6.122 m。数えるのは 1.9 m と 4.7 m より上
    let whole = [3.84 * 4.222, 3.84 * 1.422];
    near(areas(&faces(&[WHOLE], &[WHOLE], &[WHOLE])), [whole[0], whole[1], whole[0], whole[1]]);
    // 東の半分は平屋で、下屋の屋根の仕上げ面は 3.422 m
    let mut f = faces(&[WHOLE], &[WHOLE], &[WEST]);
    let t = f.get_mut("floor-2.toml").unwrap();
    let outdoor = ["W22 ", "W24 ", "W27 ", "W28 "];
    *t = t.lines().filter(|l| !outdoor.iter().any(|w| l.starts_with(w))).collect::<Vec<_>>().join("\n");
    near(areas(&f), [whole[0], whole[1], 3.84 * 1.522 + 2.02 * 2.7, 2.02 * 1.422]);
    // 2階が東へ張り出す建物では、裏の面も下へ 100 mm 出る
    let mut f = faces(&[WEST], &[WHOLE], &[WHOLE]);
    let t = f.get_mut("floor-1.toml").unwrap();
    let outdoor = ["W2 ", "W4 ", "W7 ", "W8 "];
    *t = t.lines().filter(|l| !outdoor.iter().any(|w| l.starts_with(w))).collect::<Vec<_>>().join("\n");
    near(areas(&f), [whole[0], whole[1], 3.84 * 2.9 + 2.02 * 1.322, whole[1]]);
}

/// 屋外床はいつも上が表なので、角をどちら回りに書いても、仕上げ面は上へずれる
#[test]
fn an_outdoor_floor_faces_up_in_either_order() {
    let clockwise = r#"[["X1", "Y1"], ["X1", "Y5"], ["X5", "Y5"], ["X5", "Y1"]]"#;
    for outline in [WHOLE, clockwise] {
        let mut f = faces(&[WHOLE], &[WHOLE], &[WHOLE]);
        let t = f.get_mut("surfaces.toml").unwrap();
        *t = t.lines().filter(|l| !l.contains("role = \"屋根\"")).collect::<Vec<_>>().join("\n");
        let t = f.get_mut("roof.toml").unwrap();
        let old = at_level(WHOLE, "RFL");
        assert!(t.contains("RF = { role = \"床\", ") && t.contains(&old));
        *t = t
            .replace("RF = { role = \"床\", ", "RF = { role = \"屋外床\", thickness = 100, ")
            .replace(&old, &at_level(outline, "RFL"));
        let w = ok(&f);
        // 外壁の仕上げ面との境まで広がり、陸屋根の箱と同じ形になる
        assert!((w.projections[0].areas[0].0 - 3.84 * 4.222).abs() < 1e-6, "{:?}", w.projections[0].areas);
        let a = analyze(&f);
        let panel = a.panels.iter().find(|p| p.id == "RF").unwrap();
        assert!(panel.has_sides && panel.corners.iter().all(|c| (c[2] - 6122.0).abs() < 1e-9));
        for t in &panel.triangles {
            let [p, q, r] = t.map(|i| panel.corners[i]);
            assert!((q[0] - p[0]) * (r[1] - p[1]) > (q[1] - p[1]) * (r[0] - p[0]), "{panel:?}");
        }
        let json = serde_json::to_value(&a).unwrap();
        assert_eq!(json["building"]["enclosure"]["floors"][2]["parts"][0][0], "屋外(下は屋内)");
    }
}

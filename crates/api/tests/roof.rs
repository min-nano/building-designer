//! 床と小屋梁面と吹抜け。どれなのかは、上下の層の面の重なりで決まる。
//! 必要壁量の期待値は、Rust とは別に書いた検算(scripts/hand_calc.py)による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Files, Timestamp, WallQuantity, analyze, ifc};
use bd_model::Point;
use common::{edited, sample};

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

/// 1階の床、2階の床の層、小屋の層の面を差し替えた見本
fn faces(first: &[&str], second: &[&str], roof: &[&str]) -> Files {
    let mut f = sample();
    let loads = r#"spec = "合板24", live_load = "居室", "#;
    for (file, id, level, loads, outlines) in [
        ("floor-1.toml", "F1", "1F土台", "", first),
        ("floor-2.toml", "F2", "2F梁", loads, second),
        ("roof.toml", "RF", "RFL", "", roof),
    ] {
        let row = |(i, outline): (usize, &&str)| {
            let id = if i == 0 { id.to_string() } else { format!("{id}{i}") };
            format!("{id} = {{ level = \"{level}\", {loads}outline = {outline} }}")
        };
        let rows: Vec<String> = outlines.iter().enumerate().map(row).collect();
        let old = format!("{id} = {{ level = \"{level}\", {loads}outline = {WHOLE} }}");
        let text = f.get_mut(file).unwrap();
        assert!(text.contains(&old));
        *text = text.replace(&old, &rows.join("\n"));
    }
    f
}

fn rectangle(mut f: Files) -> Files {
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace(r#"aggregation = "outline""#, r#"aggregation = "rectangle""#);
    f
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
    for second in [&[CORNER][..], &RING] {
        let w = ok(&faces(&[WHOLE], second, &[WHOLE]));
        near(
            &w,
            &[
                ("area-2", 3.64 * 3.64 - 1.82 * 1.82),
                ("indoor-2", 3.64 * 3.64),
                ("weight-1", 67.8822144),
                ("weight-2", 27.7211844),
                ("seismic-1", 692.675657143),
                ("seismic-2", 368.622138302),
            ],
        );
        assert_eq!(interpreted(&w), ["indoor-2", "wall-area-2", "wall-2", "weight-2", "weight-1"]);
        assert!(w.assumptions.iter().any(|a| a.contains("(吹抜け)が 3.31 m²")), "{:?}", w.assumptions);
        let w = ok(&rectangle(faces(&[WHOLE], second, &[WHOLE])));
        // 床面積だけを使う表計算ツールと同じ式で、吹抜けの分の屋根と外壁は入らない
        assert_eq!(interpreted(&w), ["weight-2", "weight-1"]);
        assert!(!w.steps.iter().any(|s| s.id == "indoor-2"));
        assert!(w.assumptions.iter().any(|a| a.contains("(吹抜け)が 3.31 m²") && a.contains("小さく出ます")));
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

#[test]
fn a_building_without_a_void_has_no_extra_step() {
    let w = ok(&sample());
    assert!(!w.steps.iter().any(|s| s.id == "indoor-2") && interpreted(&w).is_empty());
    assert!(!w.assumptions.iter().any(|a| a.contains("吹抜け)が") || a.contains("下屋")));
    assert!(w.assumptions.iter().any(|a| a.contains("層 小屋 の面は小屋梁面")));
}

/// 1階から空まで抜ける中庭。中庭に面する外壁の重さも入る
#[test]
fn walls_around_a_courtyard_are_outer_walls() {
    let w = ok(&faces(&RING, &RING, &RING));
    near(
        &w,
        &[
            ("weight-1", 83.3060592),
            ("weight-2", 30.5493552),
            ("seismic-1", 850.061828571),
            ("seismic-2", 416.701883196),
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
    // 下屋の小屋梁面を書いていない。床面積から黙って除かない
    one(&faces(&[WHOLE], &[WEST], &[WEST]), "floors.F1", "2階の床も小屋梁面もない所が 6.63 m²");
    // 2階の床の上に小屋梁面が重ならない
    one(&faces(&[WHOLE], &[WEST], &[EAST]), "storeys.2F", "すべて下屋とみなす");
    // 1階の床が、土間などを除いて囲んでいる。どの集計でも、床面積から黙って除かない
    for f in [faces(&RING, &[WHOLE], &[WHOLE]), rectangle(faces(&RING, &[WHOLE], &[WHOLE]))] {
        one(&f, "floors.F1", "1階の床が、上に2階の床か小屋梁面のある所を囲んで");
    }
    // ポーチの屋根。長方形と仮定する集計でも、1階の外の屋根の重さは入らないので止める
    for f in [faces(&[WEST], &[WHOLE], &[WEST]), rectangle(faces(&[WEST], &[WHOLE], &[WEST]))] {
        one(&f, "floors.F2", "真下に1階の床のない所");
    }
    one(&faces(&[WEST], &[WEST], &[WHOLE]), "floors.RF", "真下に1階の床のない所");
}

/// 長方形と仮定する集計は2階の張り出しを認めるが、その下は屋外なので、耐力壁を1階に数えない
#[test]
fn walls_under_an_overhang_are_not_counted() {
    let mut f = rectangle(faces(&[WEST], &[WHOLE], &[WHOLE]));
    let s = stops(&f);
    assert_eq!(
        s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
        ["walls.W2", "walls.W4", "walls.W7", "walls.W8"]
    );
    assert!(s[0].1.starts_with("1階の屋内の範囲"), "{}", s[0].1);
    // 張り出しのある建物の吹抜けでは、1階の必要壁量からも屋根が抜けることを書く
    let first = f.get_mut("floor-1.toml").unwrap();
    let keep = |l: &&str| !["W2 =", "W4 =", "W7 =", "W8 ="].iter().any(|w| l.starts_with(w));
    *first = first.lines().filter(keep).collect::<Vec<_>>().join("\n");
    let second = f.get_mut("floor-2.toml").unwrap();
    // 1階のある西側の角を吹抜けにする
    let corner = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X3", "Y5"], ["X3", "Y3"], ["X1", "Y3"]]"#;
    *second = second.replace(WHOLE, corner);
    let noted = |f: &Files, text: &str| ok(f).assumptions.iter().any(|a| a.contains(text));
    assert!(noted(&f, "吹抜けの分の2階の外壁と屋根の重さが入らず"));
    assert!(noted(&rectangle(faces(&[WHOLE], &[CORNER], &[WHOLE])), "吹抜けの分の2階の外壁の重さが入らず"));
}

/// 小屋梁面には床版を作らず、床と下屋の小屋梁面にまたがる面は床の範囲だけにする
#[test]
fn slabs_are_written_only_for_floors() {
    let guid = |l: &String| l.split('\'').nth(1).unwrap().to_string();
    let whole = slabs(&sample());
    assert_eq!(whole.len(), 2);
    let mut lean_to = faces(&[WHOLE], &[WHOLE], &[WEST]);
    // 下屋の上に2階の壁が残っていれば、数えずに止める
    let outdoor = ["walls.W22", "walls.W24", "walls.W27", "walls.W28"];
    let s = stops(&lean_to);
    assert_eq!(s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), outdoor);
    assert!(s[0].1.starts_with("2階の屋内の範囲"), "{}", s[0].1);
    let t = lean_to.get_mut("floor-2.toml").unwrap();
    let keep = |l: &&str| !outdoor.iter().any(|w| l.starts_with(&format!("{} =", &w[6..])));
    *t = t.lines().filter(keep).collect::<Vec<_>>().join("\n");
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
    let apart = slabs(&faces(&[WHOLE], &[WHOLE], &ends));
    assert_eq!(apart.len(), 3);
    assert_eq!(guid(&apart[1]), guid(&whole[1]));
    // 分けた床の番号は、似た名前の床があっても重ならない
    let mut f = faces(&[WHOLE], &[WHOLE], &ends);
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
    let void = faces(&[WHOLE], &[WEST], &[WHOLE]);
    assert_eq!(outward(&void, "W27"), [1, 0, 0]);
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
    let old = format!("RF = {{ level = \"RFL\", outline = {WHOLE} }}");
    *t = t.replace(
        &old,
        &format!(
            "RF = {{ level = \"RFL\", outline = {WEST} }}\nRG = {{ level = \"低い軒\", outline = {EAST} }}"
        ),
    );
    // 東の壁は、低い軒桁より高い所まで書いてある
    assert_eq!(ok(&f).uncounted, ["W22", "W24", "W27", "W28"]);
}

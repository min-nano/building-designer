//! 外皮の面の読み取りと、外皮による屋内と屋外の判定。面積の期待値は、寸法からの手計算による。

#![allow(clippy::unwrap_used)]

mod common;
use bd_api::{Analysis, Files, analyze};
use bd_model::envelope::{Enclosure, FaceSpace, FloorUse};
use bd_model::units::SquareMeter;
use common::{at_level, oriented, sample, turned, with_void};
use std::fmt::Write;

/// 通りの位置を番号(1〜5)で書いた、面の角 (X, Y, レベル, 高さのずれ)
type Corner<'a> = (f64, f64, &'a str, f64);

/// 見本の床と外皮を差し替える。通りの間隔は 910 mm なので、番号は小数でもよい
#[derive(Clone)]
struct House {
    floors: Vec<(&'static str, &'static str, [f64; 4])>,
    faces: String,
}

const FIRST: &str = "1F土台";
const SECOND: &str = "2F梁";
const ROOF: &str = "RFL";
const FULL: [f64; 4] = [1., 1., 5., 5.];
/// 軒天の荷重(0)を選んだ外壁
const SOFFIT: &str = "軒天";

impl House {
    fn new(floors: &[(&'static str, &'static str, [f64; 4])]) -> Self {
        Self { floors: floors.to_vec(), faces: String::new() }
    }
    fn face(mut self, id: &str, role: &str, corners: &[Corner]) -> Self {
        let corner = |(x, y, level, z): &Corner| {
            let (dx, dy) = ((x - 1.0) * 910.0, (y - 1.0) * 910.0);
            format!("{{ at = [\"X1\", \"Y1\", \"{level}\"], offset = [{dx}, {dy}, {z}] }}")
        };
        let outline = corners.iter().map(corner).collect::<Vec<_>>().join(", ");
        let load = match role {
            "屋根" => "瓦屋根",
            INNER => "間仕切壁",
            _ => role,
        };
        let (role, load) = if role == SOFFIT { ("外壁", SOFFIT) } else { (role, load) };
        let thickness = if role == PARTITION { "" } else { "thickness = 100, " };
        writeln!(
            self.faces,
            "{id} = {{ role = \"{role}\", dead_load = \"{load}\", {thickness}outline = [{outline}] }}"
        )
        .unwrap();
        self
    }
    /// 長方形の範囲を囲む4枚の外壁
    fn walls(self, id: &str, r: [f64; 4], bottom: &str, top: &str) -> Self {
        let [x0, y0, x1, y1] = r;
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        (0..4).fold(self, |h, i| {
            let ((a, b), (c, d)) = (corners[i], corners[(i + 1) % 4]);
            h.wall(&format!("{id}{i}"), [a, b, c, d], bottom, top)
        })
    }
    fn wall(self, id: &str, [a, b, c, d]: [f64; 4], bottom: &str, top: &str) -> Self {
        self.face(id, "外壁", &[(a, b, bottom, 0.), (c, d, bottom, 0.), (c, d, top, 0.), (a, b, top, 0.)])
    }
    /// 陸屋根のまわりの、高さ 400 mm の外壁
    fn fascia(self, [x0, y0, x1, y1]: [f64; 4]) -> Self {
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        (0..4).fold(self, |h, i| {
            let ((a, b), (c, d)) = (corners[i], corners[(i + 1) % 4]);
            h.face(
                &format!("P{i}"),
                "外壁",
                &[(a, b, ROOF, 0.), (c, d, ROOF, 0.), (c, d, ROOF, 400.), (a, b, ROOF, 400.)],
            )
        })
    }
    /// 小屋の上の切妻屋根と妻壁と、屋根の裏の軒天。軒とけらばを 455 mm 出す
    fn gable(self) -> Self {
        let slope = |y: f64| (ROOF, 910.0 - (y - 3.0).abs() * 455.0);
        let point = |(x, y): (f64, f64)| (x, y, slope(y).0, slope(y).1);
        let south = [(0.5, 3.), (1., 3.), (1., 1.), (5., 1.), (5., 3.), (5.5, 3.), (5.5, 0.5), (0.5, 0.5)];
        let north = south.map(|(x, y)| (6. - x, 6. - y));
        self.bare_gable().face("S1", SOFFIT, &south.map(point)).face("S2", SOFFIT, &north.map(point))
    }
    /// 軒天のない切妻屋根と妻壁
    fn bare_gable(self) -> Self {
        let (e, rise) = (0.5, 910.0);
        // 勾配は 910 / 1820。軒先は小屋梁の天端より 227.5 mm 下がる
        let slope = |y: f64| (ROOF, rise - (y - 3.0).abs() * 455.0);
        let point = |x: f64, y: f64| (x, y, slope(y).0, slope(y).1);
        let (x0, x1) = (1.0 - e, 5.0 + e);
        self.face("R1", "屋根", &[point(x0, 1.0 - e), point(x1, 1.0 - e), point(x1, 3.), point(x0, 3.)])
            .face("R2", "屋根", &[point(x0, 3.), point(x1, 3.), point(x1, 5.0 + e), point(x0, 5.0 + e)])
            .face("G1", "外壁", &[point(1., 1.), point(1., 3.), point(1., 5.)])
            .face("G2", "外壁", &[point(5., 1.), point(5., 3.), point(5., 5.)])
    }
    fn files(&self) -> Files {
        let mut f = sample();
        let whole = r#"[["X1", "Y1"], ["X5", "Y1"], ["X5", "Y5"], ["X1", "Y5"]]"#;
        for (file, id, level) in
            [("floor-1.toml", "F1", FIRST), ("floor-2.toml", "F2", SECOND), ("roof.toml", "RF", ROOF)]
        {
            // 2階の床の層の面のうち、下屋の小屋梁面は L で始まる名前にする
            let loads = |id: &str| match (level, id.starts_with('L')) {
                (SECOND, false) => "dead_load = \"合板24\", live_load = \"居室\", ",
                (FIRST, _) => "dead_load = \"合板24\", ",
                _ => "dead_load = \"天井断熱\", ",
            };
            let mut rows = String::new();
            for (id, _, [x0, y0, x1, y1]) in self.floors.iter().filter(|(_, l, _)| *l == level) {
                let corner = |(x, y): (f64, f64)| {
                    let (dx, dy) = ((x - 1.0) * 910.0, (y - 1.0) * 910.0);
                    format!("{{ at = [\"X1\", \"Y1\", \"{level}\"], offset = [{dx}, {dy}, 0] }}")
                };
                let outline = [(*x0, *y0), (*x1, *y0), (*x1, *y1), (*x0, *y1)].map(corner).join(", ");
                // 吹抜けは V で始まる名前にする
                let (role, loads) = if id.starts_with('V') { ("吹抜け", "") } else { ("床", loads(id)) };
                writeln!(rows, "{id} = {{ role = \"{role}\", {loads}outline = [{outline}] }}").unwrap();
            }
            let old =
                format!("{id} = {{ role = \"床\", {}outline = {} }}", loads(id), at_level(whole, level));
            let text = f.get_mut(file).unwrap();
            assert!(text.contains(&old));
            *text = text.replace(&old, &rows);
        }
        f.insert("surfaces.toml".into(), format!("[surfaces]\n{}", self.faces));
        oriented(f)
    }
    fn analyze(&self) -> Analysis {
        let a = analyze(&self.files());
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        a
    }
    /// 面の誤りか、壁量計算を止める理由があるか
    fn is_stopped(&self) -> bool {
        let a = analyze(&self.files());
        !a.diagnostics.is_empty() || !a.stops.is_empty()
    }
    fn judge(&self) -> Enclosure {
        self.analyze().building.unwrap().enclosure.unwrap()
    }
}

/// 1マス(0.91 m 角)の数
fn squares(n: f64) -> f64 {
    n * 0.91 * 0.91
}

fn check(e: &Enclosure, floor: [f64; 2], void: f64) {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} と {b}: {e:?}");
    for (s, expected) in e.storeys.iter().zip(floor) {
        assert_eq!(s.leak, None);
        near(s.floor.0, squares(expected));
    }
    near(e.storeys[1].void.0, squares(void));
}

fn uses(e: &Enclosure, id: &str) -> Vec<(FloorUse, f64)> {
    let f = e.floors.iter().find(|f| f.id == id).unwrap();
    let mut parts: Vec<_> =
        f.parts.iter().map(|(u, a)| (*u, (a.0 / squares(1.0) * 1e6).round() / 1e6)).collect();
    parts.sort_by_key(|(u, _)| u.label());
    parts
}

fn plain() -> House {
    House::new(&[("F1", FIRST, FULL), ("F2", SECOND, FULL), ("RF", ROOF, FULL)])
        .walls("A", FULL, FIRST, SECOND)
        .walls("B", FULL, SECOND, ROOF)
}

#[test]
fn a_gabled_house_has_two_storeys_and_an_attic() {
    let a = plain().gable().analyze();
    let e = a.building.as_ref().unwrap().enclosure.clone().unwrap();
    check(&e, [16., 16.], 0.);
    assert_eq!(uses(&e, "RF"), [(FloorUse::UnderAttic, 16.)]);
    // 屋根1枚は、軒とけらばの出を含む 5 マス × 2.5 マスに、勾配の伸びを掛けた面積
    let roof = a.panels.iter().find(|p| p.id == "R1").unwrap();
    assert!((roof.area.0 - squares(12.5) * 1.25f64.sqrt()).abs() < 1e-9);
    assert_eq!((roof.triangles.len(), a.panels.len()), (2, 14));
}

/// 2階の南の壁が、床から小屋へ内側に傾く。小屋梁面の外側も、2階の床面積に入る
fn leaning(role: &str) -> House {
    let top = [1., 2., 5., 5.];
    House::new(&[("F1", FIRST, FULL), ("F2", SECOND, FULL), ("RF", ROOF, top)])
        .walls("A", FULL, FIRST, SECOND)
        .face(
            "S",
            role,
            &[(1., 1., SECOND, 0.), (5., 1., SECOND, 0.), (5., 2., ROOF, 0.), (1., 2., ROOF, 0.)],
        )
        .face(
            "E",
            "外壁",
            &[(5., 1., SECOND, 0.), (5., 5., SECOND, 0.), (5., 5., ROOF, 0.), (5., 2., ROOF, 0.)],
        )
        .face(
            "W",
            "外壁",
            &[(1., 1., SECOND, 0.), (1., 5., SECOND, 0.), (1., 5., ROOF, 0.), (1., 2., ROOF, 0.)],
        )
        .wall("N", [1., 5., 5., 5.], SECOND, ROOF)
        .fascia(top)
        .face(
            "R",
            "屋根",
            &[(1., 2., ROOF, 400.), (5., 2., ROOF, 400.), (5., 5., ROOF, 400.), (1., 5., ROOF, 400.)],
        )
}
#[test]
fn the_floor_under_a_leaning_wall_is_indoor_whatever_the_role() {
    for role in ["外壁", "屋根"] {
        let a = leaning(role).analyze();
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        check(a.building.as_ref().unwrap().enclosure.as_ref().unwrap(), [16., 16.], 0.);
        assert!(a.stops.is_empty(), "{:?}", a.stops);
    }
}

/// 東の2マスが平屋で、2階の壁へ向かって上がる片流れの下屋
fn lean_to() -> House {
    let west = [1., 1., 3., 5.];
    let gable = |y: f64| [(3., y, SECOND, 0.), (5., y, SECOND, 0.), (3., y, SECOND, 800.)];
    let east = [3., 1., 5., 5.];
    let soffit = [(3., 5.5), (5.5, 5.5), (5.5, 0.5), (3., 0.5), (3., 1.), (5., 1.), (5., 5.), (3., 5.)]
        .map(|(x, y): (f64, f64)| (x, y, SECOND, 800. - (x - 3.) * 400.));
    House::new(&[("F1", FIRST, FULL), ("F2", SECOND, west), ("LF", SECOND, east), ("RF", ROOF, west)])
        .walls("A", FULL, FIRST, SECOND)
        .walls("B", west, SECOND, ROOF)
        .face(
            "L",
            "屋根",
            &[
                (3., 0.5, SECOND, 800.),
                (5.5, 0.5, SECOND, -200.),
                (5.5, 5.5, SECOND, -200.),
                (3., 5.5, SECOND, 800.),
            ],
        )
        .face("LS", SOFFIT, &soffit)
        .face("L1", "外壁", &gable(1.))
        .face("L2", "外壁", &gable(5.))
        .face(
            "R",
            "屋根",
            &[(1., 1., ROOF, 500.), (3., 1., ROOF, 0.), (3., 5., ROOF, 0.), (1., 5., ROOF, 500.)],
        )
        .face("R1", "外壁", &[(1., 1., ROOF, 0.), (3., 1., ROOF, 0.), (1., 1., ROOF, 500.)])
        .face("R2", "外壁", &[(1., 5., ROOF, 0.), (3., 5., ROOF, 0.), (1., 5., ROOF, 500.)])
        .face(
            "R3",
            "外壁",
            &[(1., 1., ROOF, 0.), (1., 5., ROOF, 0.), (1., 5., ROOF, 500.), (1., 1., ROOF, 500.)],
        )
}

#[test]
fn an_attic_over_a_lean_to_is_not_a_room_upstairs() {
    let mut h = lean_to();
    let e = h.judge();
    check(&e, [16., 8.], 0.);
    assert_eq!(uses(&e, "F2"), [(FloorUse::Floor, 8.)]);
    assert_eq!(uses(&e, "LF"), [(FloorUse::UnderAttic, 8.)]);
    // 1枚の面で書いても、使われ方は場所ごとに決まる
    h.floors[1].2 = FULL;
    h.floors.remove(2);
    let e = h.judge();
    check(&e, [16., 8.], 0.);
    assert_eq!(uses(&e, "F2"), [(FloorUse::UnderAttic, 8.), (FloorUse::Floor, 8.)]);
}

#[test]
fn a_terrace_and_a_missing_roof_look_alike() {
    // 下屋の屋根を書かないと、2階の床の層の面は空に面する
    let mut h = lean_to();
    h.faces = h.faces.lines().filter(|l| !l.starts_with('L')).map(|l| format!("{l}\n")).collect();
    let e = h.judge();
    check(&e, [16., 8.], 0.);
    assert_eq!(uses(&e, "LF"), [(FloorUse::Terrace, 8.)]);
    // 床と書いてあれば、屋上のつもりなのか分からないので止める
    let stop = |h: &House| h.analyze().stops.into_iter().find(|s| s.item == "surfaces.LF").unwrap().message;
    let message = stop(&h);
    assert!(message.contains("上が屋外の所が 6.63 m²") && message.contains("role を屋外床に"), "{message}");
    // 屋根があるのに屋外床と書いても止める
    let mut f = outdoor(lean_to().files(), "天井断熱", "");
    let stops = analyze(&f).stops;
    assert!(
        stops.iter().any(|s| s.item == "surfaces.LF" && s.message.contains("上が屋内の所が 6.63 m²")),
        "{stops:?}"
    );
    // 1階でも同じ
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("F1 = { role = \"床\", ", "F1 = { role = \"屋外床\", thickness = 0, ");
    let stops = analyze(&f).stops;
    assert!(stops.iter().any(|s| s.item == "surfaces.F1" && s.message.contains("上が屋内の所が")));
}

/// 面 LF を屋外床にする。`live` は積載の項目
fn outdoor(mut f: Files, dead: &str, live: &str) -> Files {
    let t = f.get_mut("floor-2.toml").unwrap();
    let from = "LF = { role = \"床\", dead_load = \"天井断熱\", ";
    assert!(t.contains(from));
    *t = t.replace(
        from,
        &format!("LF = {{ role = \"屋外床\", dead_load = \"{dead}\", thickness = 100, {live}"),
    );
    f
}

#[test]
fn voids_and_courtyards_are_told_apart() {
    // 真ん中の 2×2 マスに、2階の床がない
    let ring = |level, ids: [&'static str; 4]| {
        [[1., 1., 5., 2.], [1., 4., 5., 5.], [1., 2., 2., 4.], [4., 2., 5., 4.]]
            .into_iter()
            .zip(ids)
            .map(move |(r, id)| (id, level, r))
    };
    let mut floors: Vec<_> = ring(SECOND, ["a", "b", "c", "d"]).collect();
    let second = floors.clone();
    floors.extend([("F1", FIRST, FULL), ("RF", ROOF, FULL), ("V1", SECOND, [2., 2., 4., 4.])]);
    let mut h = plain().gable();
    h.floors = floors;
    let e = h.judge();
    check(&e, [16., 12.], 4.);
    // 1階の床も小屋梁面もなく、外壁で囲まれて、空に開いていれば中庭
    let mut h = plain();
    h.floors = second;
    h.floors.extend(ring(FIRST, ["e", "f", "g", "h"]));
    h.floors.extend(ring(ROOF, ["i", "j", "k", "l"]));
    let court = [2., 2., 4., 4.];
    let e = h.walls("C", court, FIRST, SECOND).walls("D", court, SECOND, ROOF).judge();
    check(&e, [12., 12.], 0.);
}

#[test]
fn a_porch_and_a_balcony_are_outdoors() {
    // 1階の東の2マスは、屋根だけがあって壁がない。その上の面は、2階から出るバルコニー
    let west = [1., 1., 3., 5.];
    let h = House::new(&[("F1", FIRST, FULL), ("F2", SECOND, FULL), ("RF", ROOF, west)])
        .walls("A", west, FIRST, SECOND)
        .walls("B", west, SECOND, ROOF)
        .face(
            "R",
            "屋根",
            &[(0.5, 0.5, ROOF, 0.), (3.5, 0.5, ROOF, 0.), (3.5, 5.5, ROOF, 0.), (0.5, 5.5, ROOF, 0.)],
        );
    let e = h.judge();
    assert_eq!(uses(&e, "F1"), [(FloorUse::Outdoor, 8.), (FloorUse::Floor, 8.)]);
    assert_eq!(uses(&e, "F2"), [(FloorUse::Outdoor, 8.), (FloorUse::Floor, 8.)]);
}

#[test]
fn an_opening_is_reported_with_its_place() {
    // 2階の東の壁の、南の半分を書き忘れる
    let mut h = plain().gable();
    h.faces = h.faces.lines().filter(|l| !l.starts_with("B1 ")).map(|l| format!("{l}\n")).collect();
    let h = h.wall("B1", [5., 3., 5., 5.], SECOND, ROOF);
    let e = h.judge();
    assert_eq!(e.storeys[0].leak, None);
    let [x, y, z] = e.storeys[1].leak.unwrap();
    assert!((x - 3640.0).abs() < 1.0 && y < 1820.0 && (3322.0..6022.0).contains(&z), "{x} {y} {z}");
    let a = h.analyze();
    assert!(
        a.stops[0].message.contains("2F が屋外とつながっています") && a.stops.len() == 1,
        "{:?}",
        a.stops
    );
    // どの面の書き忘れかは分からないので、最初の surfaces を示す
    assert_eq!((a.stops[0].item.as_str(), a.stops[0].file.as_str()), ("surfaces", "floor-1.toml"));
}

#[test]
fn corners_a_few_millimetres_apart_stop() {
    let mut h = plain().gable();
    h.faces = h.faces.replace("910] }]", "906] }]").replace("682.5]", "679.5]");
    assert_ne!(h.faces, plain().gable().faces);
    assert!(h.is_stopped());
    // 妻壁の頂点だけが低い
    let mut h = plain().gable();
    h.faces = h.faces.lines().fold(String::new(), |all, l| {
        let row = if l.starts_with("G1") {
            l.replace("910] }]", "906] }]").replace(", 910] }", ", 906] }")
        } else {
            l.into()
        };
        all + &row + "\n"
    });
    assert_ne!(h.faces, plain().gable().faces);
    assert!(h.is_stopped());
}

/// 軒天のある、勾配が `slope` の切妻。高さは `write` で書く
fn sloped(slope: &str, write: impl Fn(f64) -> String) -> House {
    let south = [(0.5, 3.), (1., 3.), (1., 1.), (5., 1.), (5., 3.), (5.5, 3.), (5.5, 0.5), (0.5, 0.5)];
    let north = south.map(|(x, y)| (6. - x, 6. - y));
    let point = |(x, y): (f64, f64)| (x, y, ROOF, (2.0 - (y - 3.0).abs()) * 910.0);
    let mut h = plain()
        .face("R1", "屋根", &[(0.5, 0.5), (5.5, 0.5), (5.5, 3.), (0.5, 3.)].map(point))
        .face("R2", "屋根", &[(0.5, 3.), (5.5, 3.), (5.5, 5.5), (0.5, 5.5)].map(point))
        .face("G1", "外壁", &[(1., 1.), (1., 3.), (1., 5.)].map(point))
        .face("G2", "外壁", &[(5., 1.), (5., 3.), (5., 5.)].map(point))
        .face("S1", SOFFIT, &south.map(point))
        .face("S2", SOFFIT, &north.map(point));
    // 勾配 1 の高さを、勾配を掛けた値に書き換える
    for run in [1820.0, -455.0] {
        let old = format!(", {run}] }}");
        assert!(h.faces.contains(&old));
        let value = run * ratio(slope);
        let new = write(value).replace('#', &format!("{run}*{slope}"));
        h.faces = h.faces.replace(&old, &format!(", {new}] }}"));
    }
    h
}

/// "a/b" の値
fn ratio(text: &str) -> f64 {
    let (a, b) = text.split_once('/').unwrap();
    a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap()
}

/// 割り切れない高さは、式で書けば閉じ、途中の桁で切れば止まる
#[test]
fn heights_that_do_not_divide_evenly_close_when_written_as_formulas() {
    for slope in ["1/3", "0.45/1.1", "5/11"] {
        let h = sloped(slope, |_| "\"#\"".into());
        check(&h.judge(), [16., 16.], 0.);
        assert!(h.analyze().stops.is_empty(), "{slope}: {:?}", h.analyze().stops);
        for digits in [0, 1, 3, 6] {
            assert!(sloped(slope, |v| format!("{v:.digits$}")).is_stopped(), "{slope} {digits}");
        }
    }
}

/// 原点から離れた小数の座標では、足し算の端数が出る。同じ値で書いた角は、同じ位置とみなす
#[test]
fn round_off_of_decimal_coordinates_does_not_open_the_envelope() {
    let mut rounded = 0;
    for (x, y) in [(2988.3, 0.1), (-3942.7, 104_729.7), (987_654.1, -912_345.3)] {
        for h in [plain().gable(), sloped("1/3", |_| "\"#\"".into()), lean_to(), leaning("外壁")] {
            let before = h.analyze();
            let messages = |a: &Analysis| a.stops.iter().map(|s| s.message.clone()).collect::<Vec<_>>();
            let mut f = h.files();
            let t = f.get_mut("frame.toml").unwrap();
            for (axis, from) in [("X", x), ("Y", y)] {
                for i in 0..5 {
                    let old = format!("{axis}{} = {}", i + 1, i * 910);
                    assert_eq!(t.matches(&old).count(), 1, "{old}");
                    let at = ((from + f64::from(i) * 910.0) * 10.0_f64).round() / 10.0;
                    rounded += i32::from(at != from + f64::from(i) * 910.0);
                    *t = t.replace(&old, &format!("{axis}{} = {at}", i + 1));
                }
            }
            let a = analyze(&f);
            assert!(a.diagnostics.is_empty(), "{x}: {:?}", a.diagnostics);
            assert_eq!(messages(&a), messages(&before), "{x}");
            let [e, expected] = [a, before].map(|a| a.building.unwrap().enclosure.unwrap());
            for (s, t) in e.storeys.iter().zip(&expected.storeys) {
                assert_near(
                    &[s.floor.0, s.void.0, s.wall.0, s.gable.0, s.roof.0],
                    &[t.floor.0, t.void.0, t.wall.0, t.gable.0, t.roof.0],
                );
            }
        }
    }
    assert!(rounded > 0, "端数の出る座標を1つも試していない");
}

/// 向きの違う線が1点に集まると、交点の位置が線ごとに端数だけ違う。1枚欠けたときのほかは、すき間とみなさない
#[test]
fn hips_meeting_at_an_uneven_point_leave_no_gap() {
    for i in 1..8 {
        let (x, y) = (1. + f64::from(i) * 0.47, 5. - f64::from(i) * 0.31);
        let corners = [(1., 1.), (5., 1.), (5., 5.), (1., 5.)].map(|(x, y)| (x, y, ROOF, 0.));
        let h = (0..4).fold(plain(), |h, k| {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let middle = (a.0 + (b.0 - a.0) * 0.37, a.1 + (b.1 - a.1) * 0.37, ROOF, 0.);
            let top = (x, y, ROOF, 700.);
            h.face(&format!("R{k}"), "屋根", &[a, middle, top]).face(
                &format!("Q{k}"),
                "屋根",
                &[middle, b, top],
            )
        });
        check(&h.judge(), [16., 16.], 0.);
        assert!(h.analyze().stops.is_empty(), "{i}: {:?}", h.analyze().stops);
        assert!(without(h, &["R2"]).is_stopped(), "{i}");
    }
}

#[test]
fn mistakes_in_a_face_are_reported() {
    let base = |corners: &[Corner]| {
        let a = analyze(&plain().face("Z", "外壁", corners).files());
        a.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n")
    };
    let twisted = [(1., 1., FIRST, 0.), (5., 1., FIRST, 0.), (5., 5., SECOND, 0.), (1., 1., SECOND, 0.)];
    assert!(base(&twisted).contains("1つの平面にありません"), "{}", base(&twisted));
    let crossed = [(1., 1., FIRST, 0.), (5., 1., SECOND, 0.), (5., 1., FIRST, 0.), (1., 1., SECOND, 0.)];
    assert!(base(&crossed).contains("交差"), "{}", base(&crossed));
    // 棟の高さのずれを書き忘れた妻壁と、途中で折り返す外形
    let line = [(1., 1., ROOF, 0.), (1., 3., ROOF, 0.), (1., 5., ROOF, 0.)];
    assert!(base(&line).contains("折り返して"), "{}", base(&line));
    let spike = [(1., 1., FIRST, 0.), (5., 1., FIRST, 0.), (5., 1., SECOND, 0.), (5., 1., FIRST, 900.)];
    assert!(base(&spike).contains("折り返して"), "{}", base(&spike));
    let closed = [(1., 1., FIRST, 0.), (5., 1., FIRST, 0.), (5., 1., SECOND, 0.), (1., 1., FIRST, 0.)];
    assert!(base(&closed).contains("最初の角を最後に"), "{}", base(&closed));
    let error = |text: &str| {
        let mut f = sample();
        f.insert("surfaces.toml".into(), format!("[surfaces]\n{text}\n"));
        analyze(&f).diagnostics.into_iter().next().unwrap().message
    };
    assert!(
        error(r#"Z = { role = "窓", outline = [["X1", "Y1", "RFL"]] }"#)
            .contains("床、屋外床、吹抜け、小屋裏、外壁、屋根、内壁、間仕切壁 のどれか")
    );
    assert!(error(r#"Z = { role = "屋根", outline = "X1" }"#).contains("位置を並べて"));
    assert!(error(r#"Z = { role = "屋根", outline = [["X1", "Y1"]] }"#).contains("のように書いてください"));
    assert!(error(r#"Z = { role = "屋根", outline = [["X9", "Y1", "RFL"]] }"#).contains("X9"));
    assert!(error(r#"Z = { role = "屋根", outline = [["X1", "Y1", "9FL"]] }"#).contains("9FL"));
}

#[test]
fn a_hipped_roof_with_diagonal_edges_encloses_the_attic() {
    // 寄棟。隅棟が斜めなので、升は三角形にも分かれる。どの屋根も3つの角で決まるので、頂部の高さは mm に丸めてよい
    let (low, high) = ((ROOF, 0.), (ROOF, 607.));
    let at = |x: f64, y: f64, (level, z): (&'static str, f64)| (x, y, level, z);
    let ridge = at(3., 3., high);
    let corners = [(1., 1.), (5., 1.), (5., 5.), (1., 5.)].map(|(x, y)| at(x, y, low));
    let h = (0..4)
        .fold(plain(), |h, i| h.face(&format!("R{i}"), "屋根", &[corners[i], corners[(i + 1) % 4], ridge]));
    let e = h.judge();
    check(&e, [16., 16.], 0.);
    assert_eq!(uses(&e, "RF"), [(FloorUse::UnderAttic, 16.)]);
    // 1枚欠ければ、小屋梁面の上が屋外になり、入れる所は欠けた所
    let mut h = h;
    h.faces = h.faces.lines().filter(|l| !l.starts_with("R2")).map(|l| format!("{l}\n")).collect();
    let e = h.judge();
    assert_eq!(uses(&e, "RF"), [(FloorUse::Terrace, 16.)]);
    assert!(e.floors.iter().find(|f| f.id == "RF").unwrap().opening.is_some());
}

/// 指定した面を除く
fn without(mut h: House, ids: &[&str]) -> House {
    let is = |l: &&str| !ids.iter().any(|id| l.starts_with(&format!("{id} ")));
    h.faces = h.faces.lines().filter(is).map(|l| format!("{l}\n")).collect();
    h
}

#[test]
fn only_round_off_in_plan_is_closed_and_it_never_hides_an_opening() {
    let mm = |v: f64| v / 910.0;
    let house = || without(plain().gable(), &["B1"]);
    // 2階の東の壁の、X の両端のずれと、南の端の Y のずれ
    for (a, b, start) in [
        (0.0, 0.0, 5.0),
        (5.0, 5.0, 0.0),
        (-5.0, -5.0, 0.0),
        (0.9, 0.0, 0.0),
        (-0.5, 0.5, 0.0),
        (3.0, -4.0, 0.0),
        (-8.0, 2.0, 3.0),
        (0.0, 0.0, 1e-6),
        (1e-6, 1e-6, 0.0),
        (-1e-6, -1e-6, 0.0),
    ] {
        let wall = [5. + mm(a), 1. + mm(start), 5. + mm(b), 5.];
        assert!(house().wall("B1", wall, SECOND, ROOF).is_stopped(), "{a} {b} {start}");
    }
    for (a, b, start) in [
        (0.0, 0.0, 5e-12),
        (5e-12, 5e-12, 0.0),
        (-5e-12, -5e-12, 0.0),
        (3e-12, -4e-12, 0.0),
        (-4e-12, 2e-12, 3e-12),
    ] {
        let wall = [5. + mm(a), 1. + mm(start), 5. + mm(b), 5.];
        let h = house().wall("B1", wall, SECOND, ROOF);
        let e = h.judge();
        assert!(e.storeys.iter().all(|s| s.leak.is_none()), "{a} {b} {start}: {e:?}");
        assert!((e.storeys[1].floor.0 - squares(16.)).abs() < 0.05);
        assert!(h.analyze().stops.is_empty(), "{:?}", h.analyze().stops);
        // その下の1階の壁がなければ、必ず見つける
        let e = without(h, &["A1"]).judge();
        assert!(e.storeys[0].leak.is_some() && e.storeys[1].leak.is_none(), "{a} {b} {start}: {e:?}");
    }
}

/// 短い辺のある面は、書き誤りかもしれないと知らせるだけで、計算は続ける。止めるのは、端数のために面の形が決まらないときだけ
#[test]
fn faces_with_a_narrow_part_are_warned_about() {
    // 1階の南の壁を、西の端から `width` mm の所で2枚に分ける
    let split = |width: f64| {
        let x = 1. + width / 910.0;
        let h = without(plain().gable(), &["A0"]);
        h.wall("N", [1., 1., x, 1.], FIRST, SECOND).wall("A0", [x, 1., 5., 1.], FIRST, SECOND)
    };
    for (width, shown) in [(9.0, "9.0 mm"), (0.5, "0.5 mm"), (0.02, "0.0200 mm")] {
        let h = split(width);
        check(&h.judge(), [16., 16.], 0.);
        let a = h.analyze();
        assert!(a.wall_quantity.is_some(), "{width}: {:?}", a.stops);
        assert!(a.warnings.len() == 1 && a.warnings[0].item == "surfaces.N", "{:?}", a.warnings);
        assert!(a.warnings[0].message.contains(shown), "{}", a.warnings[0].message);
        // 狭い面があっても、書き忘れた面は見つける
        assert!(without(h, &["N"]).is_stopped(), "{width}");
    }
    assert!(split(10.5).analyze().warnings.is_empty());
    let a = analyze(&split(1e-4).files());
    assert!(
        a.diagnostics.len() == 1 && a.diagnostics[0].message.contains("離れた位置"),
        "{:?}",
        a.diagnostics
    );
    // 辺は長くても、辺と辺の間が狭い面
    let blade = [(1., 1., ROOF, 300.), (5., 1., ROOF, 300.), (5., 1., ROOF, 304.)];
    let a = plain().gable().face("Z", "外壁", &blade).analyze();
    assert!(
        a.warnings.iter().any(|w| w.item == "surfaces.Z" && w.message.contains("4.0 mm")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_roof_moved_off_its_walls_stops() {
    for z in [-9., -5., -2., -1., -1e-6, -5e-12, 0., 5e-12, 1e-6, 1., 5.] {
        let mut h = plain().gable();
        // 屋根2枚だけを下げる
        h.faces = h
            .faces
            .lines()
            .map(|l| {
                let lowered = l.replace(" }", &format!(", offset = [0, 0, {z}] }}"));
                let last = lowered.rfind(&format!(", offset = [0, 0, {z}] }}")).unwrap();
                let row = format!("{}{}\n", &l[..l.len() - 2], &lowered[last..]);
                if l.starts_with('R') { row } else { format!("{l}\n") }
            })
            .collect();
        // 小屋梁面にそろえた陸屋根
        let flat = [(1., 1., ROOF, z), (5., 1., ROOF, z), (5., 5., ROOF, z), (1., 5., ROOF, z)];
        let flat = plain().face("R", "屋根", &flat);
        if z.abs() >= 1e-6 {
            assert!(h.is_stopped() && flat.is_stopped(), "{z}");
            continue;
        }
        let e = h.judge();
        check(&e, [16., 16.], 0.);
        assert_eq!(uses(&e, "RF"), [(FloorUse::UnderAttic, 16.)], "{z}");
        let e = flat.judge();
        check(&e, [16., 16.], 0.);
        assert_eq!(uses(&e, "RF"), [(FloorUse::UnderAttic, 16.)], "{z}");
    }
}

#[test]
fn a_soffit_under_an_overhang_does_not_hide_the_floor() {
    // 2階が東へ2マス張り出し、その床の裏に外皮の面を書く
    let west = [1., 1., 3., 5.];
    for z in [-5., 0., 5.] {
        let under = [(3., 1., SECOND, z), (5., 1., SECOND, z), (5., 5., SECOND, z), (3., 5., SECOND, z)];
        let mut h = House::new(&[("F1", FIRST, west), ("F2", SECOND, FULL), ("RF", ROOF, FULL)])
            .walls("A", west, FIRST, SECOND)
            .walls("B", FULL, SECOND, ROOF)
            .face("U", "外壁", &under)
            .gable();
        let e = h.judge();
        check(&e, [8., 16.], 0.);
        assert_eq!(uses(&e, "F2"), [(FloorUse::Floor, 16.)]);
        // 面を書かなくても、2階の床が仕切る
        h = without(h, &["U"]);
        check(&h.judge(), [8., 16.], 0.);
    }
}

#[test]
fn a_void_under_a_leaning_wall_is_found_and_the_result_is_readable_as_json() {
    // 傾いた壁の下の 4 マスに2階の床がない。その上には小屋梁面もない
    let mut h = leaning("外壁");
    h.floors[1].2 = [1., 2., 5., 5.];
    h.floors.push(("V1", SECOND, [1., 1., 5., 2.]));
    let a = h.analyze();
    let e = a.building.as_ref().unwrap().enclosure.as_ref().unwrap();
    check(e, [16., 12.], 4.);
    let w = a.wall_quantity.as_ref().unwrap_or_else(|| panic!("{:?}", a.stops));
    assert!(w.assumptions.iter().any(|t| t.contains("2階に 3.31 m²")), "{:?}", w.assumptions);
    // 画面が読む名前
    let json = serde_json::to_value(&a).unwrap();
    assert_eq!(json["building"]["enclosure"]["floors"][0]["parts"][0][0], "床");
    assert_eq!(json["panels"][0]["role"], "外壁");
}

/// 外皮のどの部分も、どれか1つの階の外壁か屋根に1回だけ入る
#[test]
fn every_part_of_the_envelope_is_counted_once() {
    let soffit = [(3., 1., SECOND, 0.), (5., 1., SECOND, 0.), (5., 5., SECOND, 0.), (3., 5., SECOND, 0.)];
    let west = [1., 1., 3., 5.];
    let overhang = House::new(&[("F1", FIRST, west), ("F2", SECOND, FULL), ("RF", ROOF, FULL)])
        .walls("A", west, FIRST, SECOND)
        .walls("B", FULL, SECOND, ROOF)
        .face("U", "外壁", &soffit)
        .gable();
    // 1階と2階の外壁を1枚で書いても、階ごとに分かれる
    let tall = House::new(&plain().floors).walls("A", FULL, FIRST, ROOF).gable();
    // 屋内のどこにも接しない袖壁と、ポーチの屋根
    let porch = plain().gable().wall("Z", [5., 1., 6., 1.], FIRST, SECOND).face(
        "P",
        "屋根",
        &[(5., 1., SECOND, -300.), (6., 1., SECOND, -400.), (6., 3., SECOND, -400.), (5., 3., SECOND, -300.)],
    );
    let porch = porch.face(
        "PS",
        SOFFIT,
        &[(5., 3., SECOND, -300.), (6., 3., SECOND, -400.), (6., 1., SECOND, -400.), (5., 1., SECOND, -300.)],
    );
    let square = 0.91 * 0.91;
    let (first, second) = (4.0 * 3.64 * 2.8, 4.0 * 3.64 * 2.7);
    // 屋根の裏の軒天も、屋根と同じ階の小屋裏の外壁に入る
    let gable = 3.64 * 0.91 + 9.0 * square * 1.25f64.sqrt();
    let porch_roof = 1.82 * 0.91f64.hypot(0.1);
    let roof = 25.0 * square * 1.25f64.sqrt();
    // 1階の外壁、小屋裏の外壁、屋根、2階の外壁、小屋裏の外壁、屋根
    for (name, house, expected) in [
        ("gable", plain().gable(), [first, 0.0, 0.0, second, gable, roof]),
        ("tall", tall, [first, 0.0, 0.0, second, gable, roof]),
        // 床の裏の面は、その床を支える1階だけに入る
        ("overhang", overhang, [10.92 * 2.8, 8.0 * square, 0.0, second, gable, roof]),
        ("porch", porch, [first + 0.91 * 2.8, porch_roof, porch_roof, second, gable, roof]),
    ] {
        let a = house.analyze();
        let e = a.building.as_ref().unwrap().enclosure.as_ref().unwrap();
        let found: Vec<f64> = e.storeys.iter().flat_map(|s| [s.wall.0, s.gable.0, s.roof.0]).collect();
        for (a, b) in found.iter().zip(expected) {
            assert!((a - b).abs() < 1e-6, "{name}: {found:?} と {expected:?}");
        }
        // 見本の耐力壁には、張り出しの下になるものがある
        assert!(a.stops.iter().all(|s| s.item.starts_with("walls.")), "{name}: {:?}", a.stops);
    }
    let whole = |h: &House| {
        let a = h.analyze();
        let e = a.building.unwrap().enclosure.unwrap();
        let sum: f64 = e.storeys.iter().map(|s| s.wall.0 + s.gable.0 + s.roof.0).sum();
        assert!((sum - a.panels.iter().map(|p| p.area.0).sum::<f64>()).abs() < 1e-6);
    };
    whole(&lean_to());
    whole(&leaning("外壁"));
}

/// 期待値は scripts/hand_calc.py による
#[test]
fn the_weights_follow_the_faces() {
    for (house, first, second) in [
        (lean_to(), 59.0084011345, 17.4527071530),
        (leaning("外壁"), 66.5076511625, 24.2899615813),
        (leaning("屋根"), 67.2336344482, 28.4902934482),
    ] {
        // 2階の部屋の外になる耐力壁を除く
        let mut f = house.files();
        let t = f.get_mut("floor-2.toml").unwrap();
        *t = t.lines().filter(|l| !l.starts_with("W2")).collect::<Vec<_>>().join("\n");
        let a = analyze(&f);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?}", a.stops));
        // 傾いた壁の下では小屋梁面が部屋より 3.64 m × 0.91 m 小さい。その分の天井の重さは、黙って落とさない
        let open: Vec<_> =
            w.assumptions.iter().filter(|a| a.contains("天井の重さを加えていません")).collect();
        assert_eq!(open.len(), usize::from(second > 20.0), "{open:?}");
        assert!(open.iter().all(|a| a.starts_with("2F の屋内のうち 3.31 m²")), "{open:?}");
        for (id, expected) in [("weight-1", first), ("weight-2", second)] {
            let v = w.steps.iter().find(|s| s.id == id).unwrap().value;
            assert!((v - expected).abs() < 1e-6 * expected, "{id}: {v} と {expected}");
        }
    }
}

#[test]
fn a_building_without_an_envelope_is_shown_but_not_calculated() {
    let mut f = sample();
    f.insert("surfaces.toml".into(), "[surfaces]\n".into());
    let a = analyze(&f);
    assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none() && !a.bars.is_empty());
    assert!(a.stops.len() == 1 && a.stops[0].message.starts_with("外皮がありません"), "{:?}", a.stops);
    // 描く床は、書いた面のまま
    let b = a.building.unwrap();
    assert_eq!(b.floor_parts(&b.floors[1]), [b.floors[1].outline.clone()]);
}

#[test]
fn places_that_cannot_be_counted_stop_with_a_reason() {
    let stops = |h: &House| {
        let a = h.analyze();
        a.stops.iter().map(|s| format!("{}: {}", s.item, s.message)).collect::<Vec<_>>()
    };
    let has = |h: &House, item: &str, text: &str| {
        let s = stops(h);
        assert!(s.iter().any(|m| m.starts_with(item) && m.contains(text)), "{s:?}");
    };
    // 下屋の小屋梁面を書かず、2階とは外壁で仕切る
    let mut h = lean_to().wall("Z", [3., 1., 3., 5.], FIRST, SECOND);
    h.floors.remove(2);
    has(&h, "surfaces.F1", "1階の部屋ともつながっていない所が 6.63 m²");
    // 床の角を落とさずに、外壁だけを斜めにした。落ちる三角形は 0.91 m × 0.91 m ÷ 2
    let corners = [(1., 1.), (4., 1.), (5., 2.), (5., 5.), (1., 5.)];
    let mut h = House::new(&plain().floors);
    for (level, top) in [(FIRST, SECOND), (SECOND, ROOF)] {
        for i in 0..5 {
            let ((a, b), (c, d)) = (corners[i], corners[(i + 1) % 5]);
            h = h.wall(&format!("{}{i}", if level == FIRST { "A" } else { "B" }), [a, b, c, d], level, top);
        }
    }
    has(&h.gable(), "surfaces.F1", "外皮で囲まれていない所が 0.42 m²");
    // 床下まで囲んだ建物で、1階の床の一部を書いていない
    let mut h = plain().gable().face(
        "U",
        "外壁",
        &[(1., 1., FIRST, -400.), (5., 1., FIRST, -400.), (5., 5., FIRST, -400.), (1., 5., FIRST, -400.)],
    );
    for (i, [a, b, c, d]) in
        [[1., 1., 5., 1.], [5., 1., 5., 5.], [5., 5., 1., 5.], [1., 5., 1., 1.]].into_iter().enumerate()
    {
        let (low, high) = ((FIRST, -400.), (FIRST, 0.));
        h = h.face(
            &format!("V{i}"),
            "外壁",
            &[(a, b, low.0, low.1), (c, d, low.0, low.1), (c, d, high.0, high.1), (a, b, high.0, high.1)],
        );
    }
    assert_eq!(stops(&h), [""; 0]);
    h.floors[0].2 = [1., 1., 5., 4.];
    has(&h, "surfaces.F1", "1階の屋内に、床のない所が 3.32 m²");
}

/// 外壁や床の書き忘れで部屋が1つ抜けても、ほかの部屋だけで計算しない
#[test]
fn a_room_left_open_stops_the_calculation() {
    let stops = |h: &House| {
        let a = h.analyze();
        a.stops.iter().map(|s| format!("{}: {}", s.item, s.message)).collect::<Vec<_>>()
    };
    let has = |h: &House, item: &str, text: &str| {
        let s = stops(h);
        assert!(s.iter().any(|m| m.starts_with(item) && m.contains(text)), "{s:?}");
    };
    // 下屋の部屋を2階の下の部屋と外皮で仕切り、東の外壁を書かない
    let split = || lean_to().wall("Z", [3., 1., 3., 5.], FIRST, SECOND);
    has(&without(split(), &["A1"]), "surfaces.F1", "外皮で囲まれていない所が 6.63 m²");
    // 下屋の部屋の床を書かない
    let mut h = split();
    h.floors[0].2 = [1., 1., 3., 5.];
    has(&h, "surfaces.LF", "真下が屋外の所が 6.63 m²");
}

#[test]
fn faces_written_twice_at_one_place_are_warned_about() {
    let overlaps = |h: House| h.judge().overlaps;
    // 1階から小屋までの外壁と、同じ線の2階の外壁
    let twice = plain().gable().wall("T", [1., 1., 5., 1.], FIRST, ROOF);
    assert_eq!(overlaps(twice), [["A0", "T"], ["B0", "T"]].map(|p| p.map(String::from)));
    let roof = plain().gable();
    let copy = roof.faces.lines().find(|l| l.starts_with("R1 ")).unwrap().replace("R1 ", "R9 ");
    let mut h = roof;
    writeln!(h.faces, "{copy}").unwrap();
    // 計算は止めず、両方の重さを数える
    let load = |a: &Analysis| {
        let w = a.wall_quantity.as_ref().unwrap_or_else(|| panic!("{:?}", a.stops));
        w.steps.iter().find(|s| s.id == "weight-2").unwrap().value
    };
    let (once, a) = (plain().gable().analyze(), h.analyze());
    assert!(once.warnings.is_empty());
    assert!(a.warnings.len() == 1 && a.warnings[0].item == "surfaces.R1", "{:?}", a.warnings);
    assert!(a.warnings[0].message.contains("面 R9 と、同じ所で重なって"));
    assert!(a.warnings[0].message.contains("重さは両方を足して計算します。屋内外の判定と見付面積では、"));
    let roof = a.building.as_ref().unwrap().enclosure.as_ref().unwrap().storeys[1].roof.0;
    let single = once.building.as_ref().unwrap().enclosure.as_ref().unwrap().storeys[1].roof.0;
    assert_near(&[roof], &[single * 1.5]);
    assert!(load(&a) > load(&once) + 1.0, "{} {}", load(&a), load(&once));
    // 長方形と仮定する集計では、面の重さを使わない
    let mut f = h.files();
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
    let a = analyze(&f);
    assert!(a.wall_quantity.is_some() && a.warnings[0].message.contains("変わりません"), "{:?}", a.stops);
    for h in [plain().gable(), lean_to(), leaning("外壁")] {
        assert!(overlaps(h).is_empty());
    }
}

/// 面 `id` を `by` mm ずらして写した面 `to` を足す
fn copied(h: House, id: &str, to: &str, by: [f64; 3]) -> House {
    let head = format!("{id} ");
    let line = h.faces.lines().find(|l| l.starts_with(&head)).unwrap().replacen(id, to, 1);
    let mut parts = line.split("offset = [");
    let mut copy = parts.next().unwrap().to_string();
    for part in parts {
        let (offset, rest) = part.split_once(']').unwrap();
        let moved: Vec<String> = offset
            .split(',')
            .zip(by)
            .map(|(v, d)| (v.trim().parse::<f64>().unwrap() + d).to_string())
            .collect();
        write!(copy, "offset = [{}]{rest}", moved.join(", ")).unwrap();
    }
    House { faces: format!("{}{copy}\n", h.faces), ..h }
}

/// どの面を、どの向きに数 mm ずらして二重に書いても、警告だけで計算する
#[test]
fn a_shifted_copy_of_any_face_only_warns() {
    let house = || {
        let slope = |y: f64| 910.0 - (y - 3.0).abs() * 455.0;
        plain()
            .gable()
            .face(
                "C1",
                INNER,
                &[
                    (1., 1., ROOF, 0.),
                    (1., 3., ROOF, slope(3.)),
                    (5., 3., ROOF, slope(3.)),
                    (5., 1., ROOF, 0.),
                ],
            )
            .face("I1", INNER, &upright([5., 1., 1., 1.], (SECOND, 0.), (ROOF, 0.)))
            .face("P1", PARTITION, &upright([1., 3., 5., 3.], (FIRST, 0.), (SECOND, 0.)))
    };
    let once = house().analyze();
    assert!(once.stops.is_empty() && once.warnings.is_empty(), "{:?} {:?}", once.stops, once.warnings);
    let ids: Vec<String> = house().faces.lines().map(|l| l.split(' ').next().unwrap().to_string()).collect();
    let mut wrong = Vec::new();
    for id in &ids {
        for k in 0..3 {
            for d in [-9., 5.] {
                let mut by = [0.; 3];
                by[k] = d;
                let a = copied(house(), id, "Z9", by).analyze();
                if !a.stops.is_empty() || a.warnings.is_empty() {
                    wrong.push(format!(
                        "{id} {by:?} {:?} {}",
                        a.stops.iter().map(|s| (&s.item, &s.message)).collect::<Vec<_>>(),
                        a.warnings.len()
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // 斜めにずらしても同じ
    for id in &ids {
        for by in [[8., 8., 0.], [-8., -8., 4.], [8., -8., 4.]] {
            let a = copied(house(), id, "Z9", by).analyze();
            assert!(a.stops.is_empty() && !a.warnings.is_empty(), "{id} {by:?} {:?}", a.stops);
        }
    }
    // 2枚に分けた間仕切壁と同じ所に、1枚の壁をずらして書く
    let part = |x0: f64, x1: f64, d: f64| upright([x0, 3., x1, 3.], (SECOND, d), (ROOF, d));
    let h = plain().gable().face("P1", PARTITION, &part(1., 3., 0.)).face("P2", PARTITION, &part(3., 5., 0.));
    let a = h.face("P3", PARTITION, &part(1., 5., -5.)).analyze();
    assert!(a.stops.is_empty() && !a.warnings.is_empty(), "{:?}", a.stops);
    // 平面で斜めの間仕切壁を、縦にも横にもずらす
    for (x, y) in [(5., 5.), (5., 3.3), (3.3, 5.)] {
        let slanted = upright([1., 1., x, y], (SECOND, 0.), (ROOF, 0.));
        let a = copied(plain().gable().face("P1", PARTITION, &slanted), "P1", "Z9", [9., 9., 0.]).analyze();
        assert!(a.stops.is_empty() && a.warnings.len() == 1, "{x} {y} {:?}", a.stops);
    }
    // 急な勾配に沿い、下の縁に段のある間仕切壁
    let steep = || {
        let roof = |x: f64| (x - 1.) * 910. * 2.5;
        let top = roof(5.);
        let at = |x: f64, y: f64| (x, y, ROOF, roof(x));
        let low = |x: f64, z: f64| (x, 3., ROOF, z);
        plain()
            .face("R1", "屋根", &[at(1., 1.), at(5., 1.), at(5., 5.), at(1., 5.)])
            .face(
                "P1",
                PARTITION,
                &[low(2., 0.), low(3.3, 0.), low(3.3, 500.), low(4., 500.), at(4., 3.), at(2., 3.)],
            )
            .face(
                "G1",
                "外壁",
                &[(5., 1., ROOF, 0.), (5., 5., ROOF, 0.), (5., 5., ROOF, top), (5., 1., ROOF, top)],
            )
            .face("G2", "外壁", &[(1., 1., ROOF, 0.), (5., 1., ROOF, 0.), (5., 1., ROOF, top)])
            .face("G3", "外壁", &[(5., 5., ROOF, 0.), (1., 5., ROOF, 0.), (5., 5., ROOF, top)])
    };
    let known: Vec<String> = steep().analyze().stops.into_iter().map(|s| s.message).collect();
    for by in [[0., 0., 5.], [-9., 0., 0.], [0., 0., 0.], [-5., 5., 5.]] {
        let a = copied(steep(), "P1", "Z9", by).analyze();
        assert!(a.stops.iter().all(|s| known.contains(&s.message)), "{by:?} {:?}", a.stops);
        assert_eq!(a.warnings.len(), 1, "{by:?}");
    }
    // 数 mm の範囲を超えてはみ出す写しは、今までどおり止まる
    let a = copied(steep(), "P1", "Z9", [-30., 0., 0.]).analyze();
    assert!(a.stops.iter().any(|s| s.item == "surfaces.Z9"), "{:?}", a.stops);
    let a = copied(house(), "P1", "Z9", [12., 0., 0.]).analyze();
    assert_eq!(a.stops.iter().map(|s| s.item.as_str()).collect::<Vec<_>>(), ["surfaces.Z9"]);
    // 急な傾きの外壁では、数 mm ずらすと高さが 10 mm より大きく変わる
    let known: Vec<String> = leaning("外壁").analyze().stops.into_iter().map(|s| s.message).collect();
    for by in [[-4., 5., 3.], [-1., -5., 4.]] {
        let a = copied(leaning("外壁"), "S", "Z9", by).analyze();
        assert!(a.stops.iter().all(|s| known.contains(&s.message)), "{by:?} {:?}", a.stops);
        assert_eq!(a.warnings.len(), 1);
    }
}

/// ほかの階や小屋裏へ数 mm だけ突き出した間仕切壁は、警告だけで計算する
#[test]
fn a_partition_jutting_into_another_storey_is_warned_about() {
    let warned = |bottom: (&'static str, f64), top: (&'static str, f64)| {
        let a = plain().gable().face("P1", PARTITION, &upright([1., 3., 5., 3.], bottom, top)).analyze();
        assert!(a.stops.is_empty() && a.warnings.iter().all(|w| w.item == "surfaces.P1"), "{:?}", a.stops);
        a.warnings.into_iter().map(|w| w.message).collect::<Vec<_>>()
    };
    let up = warned((FIRST, 0.), (SECOND, 5.));
    assert!(up.len() == 1 && up[0].contains("2Fへ 5.0 mm だけ突き出しています"), "{up:?}");
    let down = warned((SECOND, -9.), (ROOF, 0.));
    assert!(down.len() == 1 && down[0].contains("1Fへ 9.0 mm だけ突き出しています"), "{down:?}");
    let attic = warned((SECOND, 0.), (ROOF, 0.5));
    assert!(attic.len() == 1 && attic[0].contains("2Fの小屋裏へ 0.5 mm だけ突き出しています"), "{attic:?}");
    for top in [(SECOND, 0.), (SECOND, -5.), (SECOND, 1e-9), (SECOND, 10.5), (ROOF, 0.)] {
        assert!(warned((FIRST, 0.), top).is_empty(), "{top:?}");
    }
    let of = |outline: &[Corner]| {
        let a = plain().gable().face("P1", PARTITION, outline).analyze();
        assert!(a.stops.is_empty(), "{:?}", a.stops);
        a.warnings.into_iter().map(|w| w.message).collect::<Vec<_>>()
    };
    // 上端が斜めなら、いちばん高い所の突き出しで比べる
    let slanted =
        |z: f64| of(&[(1., 3., FIRST, 0.), (5., 3., FIRST, 0.), (5., 3., SECOND, z), (1., 3., SECOND, 0.)]);
    let w = slanted(8.);
    assert!(w.len() == 1 && w[0].contains("2Fへ 8.0 mm だけ"), "{w:?}");
    assert!(slanted(15.).is_empty() && slanted(900.).is_empty());
    // 2階にも続く壁の、1階だけの部分の上端
    let stepped = |z: f64| {
        let low = [(1., 3., FIRST, 0.), (5., 3., FIRST, 0.), (5., 3., SECOND, z), (3., 3., SECOND, z)];
        of(&[&low[..], &[(3., 3., ROOF, 0.), (1., 3., ROOF, 0.)]].concat())
    };
    let w = stepped(5.);
    assert!(w.len() == 1 && w[0].contains("2Fへ 5.0 mm だけ"), "{w:?}");
    assert!(stepped(0.).is_empty() && stepped(20.).is_empty());
    // 上端が屋根の面にぴったり沿う壁。小屋裏へ続く所の低い端は、突き出しではない
    for x in [1.05, 2., 3.7] {
        let roof = [(x, 1., ROOF, 0.), (x, 3., ROOF, 910.), (x, 5., ROOF, 0.)];
        let slip = |z: f64| of(&[&[(x, 5., SECOND, 0.), (x, 1., SECOND, z)], &roof[..]].concat());
        assert!(slip(0.).is_empty() && slip(-15.).is_empty(), "{x} {:?}", slip(-15.));
        let w = slip(-8.);
        assert!(w.len() == 1 && w[0].contains("1Fへ 8.0 mm だけ"), "{w:?}");
    }
}

/// 警告は、どう扱って計算したかまで書く。書いたとおりに扱っていることも確かめる
#[test]
fn warnings_tell_how_the_part_is_treated() {
    let wall =
        |z: f64| plain().gable().face("P1", PARTITION, &upright([1., 3., 5., 3.], (FIRST, 0.), (SECOND, z)));
    let rectangle = |h: &House| {
        let mut f = h.files();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        f
    };
    let (flush, over) = (wall(0.).analyze(), wall(5.).analyze());
    assert!(
        over.warnings[0].message.contains("突き出した部分の重さは 2F の壁として、残りは元の階の壁として")
    );
    // 突き出した 5 mm の分だけが、2階の間仕切壁になる
    let partition = |a: &Analysis| {
        let e = a.building.as_ref().unwrap().enclosure.as_ref().unwrap();
        [0, 1].map(|i| e.storeys[i].partition.0)
    };
    let [first, second] = partition(&flush);
    assert_near(&partition(&over), &[first, second + 3.64 * 0.005]);
    // 床面積から重さを求めるなら、突き出しても必要壁量は同じ
    let [flush, over] = [wall(0.), wall(5.)].map(|h| analyze(&rectangle(&h)));
    assert!(over.warnings[0].message.contains("突き出していても変わりません"), "{:?}", over.warnings);
    let numbers =
        |a: &Analysis| serde_json::to_string(&a.wall_quantity.as_ref().unwrap().judgements).unwrap();
    assert_eq!(numbers(&flush), numbers(&over));
    // 見付面積を入力していれば、見付面積には触れない
    let mut f = copied(plain().gable(), "R1", "R9", [0.; 3]).files();
    for t in f.values_mut() {
        *t = t.replace("wind_area = \"auto\"", "wind_area = { x = 20, y = 20 }");
    }
    let message = &analyze(&f).warnings[0].message;
    assert!(message.contains("屋内外の判定では") && !message.contains("見付面積"), "{message}");
    // 屋内外の判定に関わらない間仕切壁どうしでは、そのことに触れない
    let twice = copied(wall(0.), "P1", "P2", [0.; 3]).analyze();
    let message = &twice.warnings[0].message;
    assert!(message.contains("両方を足して") && !message.contains("屋内外"), "{message}");
}

/// 屋根や軒天を二重に書いても、軒天の足りない帯は見つける
#[test]
fn a_copy_does_not_hide_a_missing_strip_of_soffit() {
    let short = || {
        let h = plain().gable();
        // 軒天のけらばの側だけを 12 mm 短くする
        let shorten = |l: &str| {
            if l.starts_with("S1 ") { l.replace("offset = [4095, ", "offset = [4083, ") } else { l.into() }
        };
        let faces = h.faces.lines().map(|l| shorten(l) + "\n").collect();
        House { faces, ..h }
    };
    let bare = |h: House| h.analyze().stops.iter().map(|s| s.item.clone()).collect::<Vec<_>>();
    assert_eq!(bare(short()), ["surfaces.R1"]);
    for by in [[0.; 3], [0., 0., 5.], [0., 0., -5.], [5., 0., 0.], [0., -5., 0.]] {
        let found = bare(copied(short(), "R1", "R9", by));
        assert!(found.contains(&"surfaces.R1".to_string()), "{by:?} {found:?}");
        let found = bare(copied(short(), "S1", "S9", by));
        assert_eq!(found, ["surfaces.R1"], "{by:?}");
    }
    // 短い軒天に合わせて、屋根をもう1枚短く書いても、もとの屋根の裏の空きは残る
    let slope = |y: f64| (ROOF, 910.0 - (y - 3.0).abs() * 455.0);
    let end = 5.5 - 12. / 910.;
    let copy = [(0.5, 0.5), (end, 0.5), (end, 3.), (0.5, 3.)].map(|(x, y)| (x, y, slope(y).0, slope(y).1));
    assert_eq!(bare(short().face("R9", "屋根", &copy)), ["surfaces.R1"]);
    // 切り欠きのある屋根を重ねても、切り欠きの所の軒天の不足は残る
    let notched = |x0: f64, x1: f64| {
        let at = [(0.5, 0.5), (x0, 0.5), (x0, 0.8), (x1, 0.8), (x1, 0.5), (5.5, 0.5), (5.5, 3.), (0.5, 3.)];
        at.map(|(x, y)| (x, y, slope(y).0, slope(y).1))
    };
    let bared = || {
        let h = plain().bare_gable();
        let mut south = [
            (0.5, 0.5),
            (2., 0.5),
            (2., 0.8),
            (3., 0.8),
            (3., 0.5),
            (5.5, 0.5),
            (5.5, 3.),
            (5., 3.),
            (5., 1.),
            (1., 1.),
            (1., 3.),
            (0.5, 3.),
        ];
        let whole = plain().gable();
        let s2 = whole.faces.lines().find(|l| l.starts_with("S2 ")).unwrap();
        let h = House { faces: format!("{}{s2}\n", h.faces), ..h };
        south.reverse();
        h.face("S1", SOFFIT, &south.map(|(x, y)| (x, y, slope(y).0, slope(y).1)))
    };
    assert_eq!(bare(bared()), ["surfaces.R1"]);
    assert_eq!(bare(bared().face("R9", "屋根", &notched(2., 3.))), ["surfaces.R1"]);
}

#[test]
fn a_small_cut_corner_is_not_taken_as_a_rectangle() {
    let cut = 5. - 0.1 / 0.91;
    let corners = [(1., 1.), (cut, 1.), (5., 6. - cut), (5., 5.), (1., 5.)];
    let h = (0..5).fold(House::new(&plain().floors), |h, i| {
        let ((a, b), (c, d)) = (corners[i], corners[(i + 1) % 5]);
        h.wall(&format!("A{i}"), [a, b, c, d], FIRST, SECOND)
    });
    let e = h.walls("B", FULL, SECOND, ROOF).gable().judge();
    // 1階だけ、角が 100 mm × 100 mm の三角形の分だけ小さい
    let corners: Vec<usize> = e.storeys.iter().map(|s| s.indoor.iter().map(Vec::len).sum()).collect();
    assert_eq!(corners, [5, 4]);
    let floors = e.storeys.iter().map(|s| s.floor_parts.iter().map(|t| t.area().0).sum::<f64>());
    for ((found, storey), expected) in floors.zip(&e.storeys).zip([squares(16.) - 0.005, squares(16.)]) {
        assert!((found - expected).abs() < 1e-9 && (storey.floor.0 - expected).abs() < 1e-9, "{found}");
    }
}

/// 小屋梁面に空きがあっても(勾配天井など)、妻壁の重さの入る階は変わらない
#[test]
fn an_open_ceiling_does_not_change_the_gables() {
    let mut h = plain().gable();
    h.floors[2].2 = [1., 1., 5., 3.];
    let e = h.judge();
    let gable = 3.64 * 0.91 + squares(9.) * 1.25f64.sqrt();
    assert!((e.storeys[1].gable.0 - gable).abs() < 1e-6, "{e:?}");
    assert!((e.storeys[1].wall.0 - 4.0 * 3.64 * 2.7).abs() < 1e-6);
}

/// 上端が数 mm ずれた外壁は、屋根や床と離れるので止める。数値の端数なら、鉛直な外壁と同じに扱う
#[test]
fn a_wall_a_few_millimetres_out_of_plumb_stops() {
    for z in [1e-6, 0.01, 0.5, 2., 5., -9., 5e-12, -5e-12] {
        let x = 5. + z / 910.;
        let lean = [(5., 1., SECOND, 0.), (5., 5., SECOND, 0.), (x, 5., ROOF, 0.), (x, 1., ROOF, 0.)];
        let h = without(plain().gable(), &["B1"]).face("B1", "外壁", &lean);
        if z.abs() >= 1e-6 {
            assert!(h.is_stopped(), "{z}");
            continue;
        }
        let a = h.analyze();
        assert!(a.stops.is_empty(), "{z}: {:?}", a.stops);
        let e = a.building.unwrap().enclosure.unwrap();
        assert!((e.storeys[1].wall.0 - 4.0 * 3.64 * 2.7).abs() < 1e-3, "{z}: {e:?}");
    }
}

/// 段差のある小屋の層で小屋梁面に空きがあっても、妻壁は小屋裏の外壁
#[test]
fn an_open_ceiling_under_a_stepped_roof_layer_does_not_change_the_gables() {
    let mut h = plain().gable();
    h.floors[2].2 = [1., 1., 5., 3.];
    let mut f = h.files();
    let t = f.get_mut("frame.toml").unwrap();
    *t = t
        .replace("[layers]\n", "\"低い桁\" = { base = \"RFL\", offset = -300 }\n[layers]\n")
        .replace(r#"beam_level = "RFL""#, r#"beam_level = "RFL", other_beam_levels = ["低い桁"]"#);
    let a = analyze(&f);
    let e = a.building.unwrap_or_else(|| panic!("{:?}", a.diagnostics)).enclosure.unwrap();
    let gable = 3.64 * 0.91 + squares(9.) * 1.25f64.sqrt();
    assert!((e.storeys[1].gable.0 - gable).abs() < 1e-6, "{e:?}");
}

const PARTITION: &str = "間仕切壁";
const INNER: &str = "内壁";

/// 平面の線の上の、`bottom` から `top` までの長方形
fn upright<'a>([a, b, c, d]: [f64; 4], bottom: (&'a str, f64), top: (&'a str, f64)) -> [Corner<'a>; 4] {
    [(a, b, bottom.0, bottom.1), (c, d, bottom.0, bottom.1), (c, d, top.0, top.1), (a, b, top.0, top.1)]
}

/// 階ごとの、部屋の中と小屋裏の間仕切壁の面積
fn partitions(e: &Enclosure) -> Vec<f64> {
    e.storeys.iter().flat_map(|s| [s.partition.0, s.attic_partition.0]).collect()
}

fn assert_near(found: &[f64], expected: &[f64]) {
    assert_eq!(found.len(), expected.len());
    for (a, b) in found.iter().zip(expected) {
        assert!((a - b).abs() < 1e-6, "{found:?} と {expected:?}");
    }
}

/// 棟の下で、1階の床から屋根までを1枚で書いた間仕切壁と、1階の斜めの間仕切壁
fn divided() -> House {
    plain().gable().face("P", PARTITION, &upright([1., 3., 5., 3.], (FIRST, 0.), (ROOF, 910.))).face(
        "Q",
        PARTITION,
        &upright([2., 1., 3., 2.], (FIRST, 0.), (SECOND, 0.)),
    )
}

#[test]
fn partitions_are_split_into_storeys_and_the_attic() {
    let e = divided().judge();
    let q = 0.91 * 2f64.sqrt() * 2.8;
    assert_near(&partitions(&e), &[3.64 * 2.8 + q, 0., 3.64 * 2.7, 3.64 * 0.91]);
    assert!(e.partitions_outside.is_empty() && e.overlaps.is_empty());
    // 下屋の小屋裏の間仕切壁は、1階だけに入る
    let triangle = [(3., 3., SECOND, 0.), (5., 3., SECOND, 0.), (3., 3., SECOND, 800.)];
    let e = lean_to().face("P", PARTITION, &triangle).judge();
    assert_near(&partitions(&e), &[0., 1.82 * 0.8 / 2.0, 0., 0.]);
    // 床の段差や下屋の境など、升の境の線の上にあっても、途中で終わっていても、1回だけ数える
    let e = lean_to().face("P", PARTITION, &upright([3., 1.5, 3., 4.], (FIRST, 0.), (SECOND, -400.))).judge();
    assert_near(&partitions(&e), &[2.5 * 0.91 * 2.4, 0., 0., 0.]);
}

/// 間仕切壁は屋内を分けるだけなので、どこにどう書いても、屋内の判定と外皮の面積は変わらない
#[test]
fn partitions_do_not_change_what_is_indoors() {
    let judged = |h: &House| {
        let e = h.judge();
        let storeys: Vec<_> =
            e.storeys.iter().map(|s| [s.floor.0, s.void.0, s.wall.0, s.gable.0, s.roof.0]).collect();
        (storeys, format!("{:?}", e.floors), e.storeys[1].leak)
    };
    let mm = 1.0 / 910.0;
    for base in [plain().gable(), lean_to(), without(plain().gable(), &["B1"])] {
        let expected = judged(&base);
        let h = base
            .face("P", PARTITION, &upright([1., 3., 5., 3.], (FIRST, 0.), (SECOND, 0.)))
            .face("Q", PARTITION, &upright([2., 1., 3., 2.], (FIRST, 0.), (SECOND, 0.)))
            .face(
                "S",
                PARTITION,
                &upright([1. + 30. * mm, 1., 1. + 30. * mm, 5.], (FIRST, 0.), (SECOND, 0.)),
            );
        assert_eq!(judged(&h), expected);
    }
    // 外壁を間仕切壁と書き間違えれば、閉じていないことに気付く
    let mut h = plain().gable();
    let row = "B1 = { role = \"外壁\", dead_load = \"外壁\", thickness = 100, ";
    assert!(h.faces.contains(row));
    h.faces = h.faces.replace(row, "B1 = { role = \"間仕切壁\", dead_load = \"間仕切壁\", ");
    assert!(h.judge().storeys[1].leak.is_some());
    // 間仕切壁だけでは、外皮がないのと同じ
    let mut h = House::new(&plain().floors);
    h = h.face("P", PARTITION, &upright([1., 3., 5., 3.], (FIRST, 0.), (SECOND, 0.)));
    assert!(h.analyze().stops[0].message.starts_with("外皮がありません"));
}

#[test]
fn partitions_that_cannot_be_weighed_stop_with_a_reason() {
    let stops = |corners: &[Corner]| {
        let a = plain().gable().face("P", PARTITION, corners).analyze();
        a.stops.iter().map(|s| format!("{}: {}", s.item, s.message)).collect::<Vec<_>>()
    };
    let one = |corners: &[Corner], text: &str| {
        let s = stops(corners);
        assert!(s.len() == 1 && s[0].contains(text), "{s:?}");
    };
    let full = (FIRST, 0.);
    // 東の外壁から 0.91 m 出ている。床の下に 0.1 m 出ている
    one(&upright([1., 3., 6., 3.], full, (SECOND, 0.)), "surfaces.P: 間仕切壁のうち 2.55 m²");
    one(&upright([1., 3., 5., 3.], (FIRST, -100.), (SECOND, 0.)), "surfaces.P: 間仕切壁のうち 0.37 m²");
    // はみ出しは、数値の端数の分だけ許す
    let wide = |by: f64| {
        let along = by / 910.;
        upright([1. - along, 3., 5. + along, 3.], (FIRST, -by), (ROOF, 910. + by))
    };
    assert_eq!(stops(&wide(5e-12)), [""; 0]);
    one(&wide(5.), "surfaces.P: 間仕切壁のうち 0.11 m²");
    // 外壁と同じ所
    let a = plain().gable().face("P", PARTITION, &upright([1., 1., 3., 1.], full, (SECOND, 0.))).analyze();
    assert!(a.stops.is_empty() && a.warnings.len() == 1, "{:?} {:?}", a.stops, a.warnings);
    // 間仕切壁どうし。線の向きが逆でも、斜めでも見つける
    for line in [[2., 1., 2., 4.], [2., 1., 3., 2.]] {
        let back = [line[2], line[3], line[0], line[1]];
        let h = plain().gable().face("P", PARTITION, &upright(line, full, (SECOND, 0.))).face(
            "Q",
            PARTITION,
            &upright(back, (FIRST, 1000.), (SECOND, 0.)),
        );
        assert_eq!(h.judge().overlaps, [["P", "Q"].map(String::from)]);
    }
    // 数 mm ずらして二重に書いた、短い斜めの壁
    let at = |x: f64, y: f64| (1. + x / 910., 1. + y / 910.);
    let short = |(c, d): (f64, f64)| {
        let (a, b) = at(500., 500.);
        upright([a, b, c, d], full, (SECOND, 0.))
    };
    let h = plain().gable().face("P", PARTITION, &short(at(1000., 1366.)));
    let h = h.face("Q", PARTITION, &short(at(1002., 1365.)));
    assert_eq!(h.judge().overlaps, [["P", "Q"].map(String::from)]);
    // 数 mm ずらして二重に書いた外壁と屋根
    let h = plain().gable().wall("B9", [5. + 5. / 910., 1., 5. + 5. / 910., 5.], SECOND, ROOF);
    assert_eq!(h.judge().overlaps, [["B1", "B9"].map(String::from)]);
    assert!(h.analyze().stops.is_empty(), "{:?}", h.analyze().stops);
    let lifted = [(0.5, 0.5, -222.5), (5.5, 0.5, -222.5), (5.5, 3., 915.), (0.5, 3., 915.)];
    let h = plain().gable().face("R9", "屋根", &lifted.map(|(x, y, z)| (x, y, ROOF, z)));
    assert_eq!(h.judge().overlaps, [["R1", "R9"].map(String::from)]);
    assert!(h.analyze().stops.is_empty(), "{:?}", h.analyze().stops);
    // 直角からわずかにずれて交わるだけの壁は、重なりではない
    for x in [15., -15., 12.] {
        let (from, to) = (at(1820., 0.), at(1820. + x, 3640.));
        for [p, q] in [["P", "Q"], ["Q", "P"]] {
            let h = plain().gable().face(p, PARTITION, &upright([1., 3., 5., 3.], full, (SECOND, 0.))).face(
                q,
                PARTITION,
                &upright([from.0, from.1, to.0, to.1], full, (SECOND, 0.)),
            );
            assert!(h.judge().overlaps.is_empty(), "{x}");
        }
    }
    // 角で接するだけの壁と、上下に続く壁は重なりではない
    let h = plain()
        .gable()
        .face("P", PARTITION, &upright([1., 3., 3., 3.], full, (SECOND, 0.)))
        .face("Q", PARTITION, &upright([3., 3., 5., 3.], full, (SECOND, 0.)))
        .face("S", PARTITION, &upright([3., 3., 3., 4.], full, (SECOND, 0.)))
        .face("T", PARTITION, &upright([1., 3., 5., 3.], (SECOND, 0.), (ROOF, 0.)));
    assert!(h.judge().overlaps.is_empty());
    // 傾いた間仕切壁
    let lean = [(1., 3., FIRST, 0.), (5., 3., FIRST, 0.), (5., 4., SECOND, 0.), (1., 4., SECOND, 0.)];
    let a = analyze(&plain().gable().face("P", PARTITION, &lean).files());
    assert!(
        a.diagnostics.len() == 1 && a.diagnostics[0].message.contains("鉛直な面で"),
        "{:?}",
        a.diagnostics
    );
}

/// 期待値は scripts/hand_calc.py による。長方形と仮定する集計では、間仕切壁の面を使わない
#[test]
fn partitions_are_weighed_by_their_area_only_in_the_actual_method() {
    let weights = |h: &House, method: &str| {
        let mut f = h.files();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", &format!("aggregation = \"{method}\""));
        let a = analyze(&f);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.stops, a.diagnostics));
        let value = |id: &str| w.steps.iter().find(|s| s.id == id).unwrap().value;
        let missing = w.assumptions.iter().find(|a| a.contains("間仕切壁が書かれていない")).cloned();
        ([value("weight-1"), value("weight-2")], missing)
    };
    let (found, missing) = weights(&divided(), "actual");
    assert_near(&found, &[82.7121494261, 36.3098210026]);
    assert_eq!(missing, None);
    // 書き忘れに気付けるように、間仕切壁のない階を書く
    let (_, missing) = weights(&plain().gable(), "actual");
    assert!(missing.unwrap().starts_with("1F、2F には"));
    // 1階の間仕切壁の上端が2階の床から 5 mm 出ていても、2階にあるとはみなさない
    let first = upright([1., 3., 5., 3.], (FIRST, 0.), (SECOND, 5.));
    let (_, missing) = weights(&plain().gable().face("P", PARTITION, &first), "actual");
    assert!(missing.unwrap().starts_with("2F には"));
    assert_eq!(weights(&divided(), "rectangle"), weights(&plain().gable(), "rectangle"));
}

/// 屋上もバルコニーも屋外床と書き、重さを加える。積載は省ける。期待値は scripts/hand_calc.py による
#[test]
fn outdoor_floors_are_weighed_with_or_without_a_live_load() {
    let west = [1., 1., 3., 5.];
    // 下屋の屋根がなく、1階の部屋の上が空に開いている
    let terrace = without_lean_to(lean_to());
    // 1階がなく、2階から外へ出ている
    let mut balcony = without_lean_to(lean_to());
    balcony.floors[0].2 = west;
    balcony.faces = balcony.faces.lines().filter(|l| !l.starts_with('A')).map(|l| format!("{l}\n")).collect();
    let under = [(3., 5., SECOND, 0.), (5., 5., SECOND, 0.), (5., 1., SECOND, 0.), (3., 1., SECOND, 0.)];
    let balcony = balcony.walls("A", west, FIRST, SECOND).face("U", SOFFIT, &under);
    for (house, use_, name, expected) in [
        (terrace, FloorUse::Terrace, "屋上とみなして", 60.2652951530),
        (balcony, FloorUse::Outdoor, "張り出したバルコニーとみなして", 56.8509751530),
    ] {
        let e = analyze(&outdoor(house.files(), "天井断熱", "")).building.unwrap().enclosure.unwrap();
        assert_eq!(uses(&e, "LF"), [(use_, 8.)]);
        let weigh = |live: &str, method: &str| {
            let mut f = outdoor(house.files(), "防水モルタル", live);
            for name in ["floor-1.toml", "floor-2.toml"] {
                let t = f.get_mut(name).unwrap();
                *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
            }
            let t = f.get_mut("project.toml").unwrap();
            *t = t
                .replace("\"瓦屋根\" =", "\"防水モルタル\" = 1.10\n\"瓦屋根\" =")
                .replace("aggregation = \"actual\"", &format!("aggregation = \"{method}\""));
            let a = analyze(&f);
            assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
            a
        };
        let value = |w: &bd_api::WallQuantity, id: &str| w.steps.iter().find(|s| s.id == id).unwrap().value;
        let note = |w: &bd_api::WallQuantity| {
            w.assumptions.iter().find(|a| a.starts_with("屋外床 LF の 6.62 m²")).unwrap().clone()
        };
        let a = weigh("live_load = \"居室\", ", "actual");
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?}", a.stops));
        assert_near(&[value(&w, "weight-1"), value(&w, "weight-2")], &[expected, 17.4527071530]);
        // 床面積には入れない
        assert_near(&[value(&w, "area-2")], &[1.82 * 3.64]);
        assert!(note(&w).contains(name) && !note(&w).contains("固定荷重だけ"), "{}", note(&w));
        // 積載 0.60 がなければ、その分だけ軽い
        let w = weigh("", "actual").wall_quantity.unwrap();
        assert_near(&[value(&w, "weight-1")], &[expected - 1.82 * 3.64 * 0.60]);
        assert!(note(&w).contains("固定荷重だけ"), "{}", note(&w));
        // 長方形と仮定する集計では、扱いが決まるまで止める
        let a = weigh("", "rectangle");
        assert!(
            a.wall_quantity.is_none() && a.stops[0].message.contains("まだ計算できません"),
            "{:?}",
            a.stops
        );
    }
}

/// 下屋の屋根と妻壁を除く
fn without_lean_to(h: House) -> House {
    without(h, &["L", "LS", "L1", "L2"])
}

/// 役割で屋外と分かるので、上の階の張り出しの下にある屋外床も計算できる
#[test]
fn an_outdoor_floor_may_be_under_an_upper_face() {
    // 1階は西の半分だけ。2階の床の高さで東へ出て、その上を屋根の軒が覆う
    let west = [1., 1., 3., 5.];
    let floors =
        [("F1", FIRST, west), ("F2", SECOND, west), ("LF", SECOND, [3., 1., 5., 5.]), ("RF", ROOF, west)];
    let flat = [(1., 1., ROOF, 0.), (5., 1., ROOF, 0.), (5., 5., ROOF, 0.), (1., 5., ROOF, 0.)];
    let h = House::new(&floors)
        .walls("A", west, FIRST, SECOND)
        .walls("B", west, SECOND, ROOF)
        .face("R", "屋根", &flat)
        .face("RS", SOFFIT, &[(3., 5., ROOF, 0.), (5., 5., ROOF, 0.), (5., 1., ROOF, 0.), (3., 1., ROOF, 0.)])
        .face(
            "U",
            SOFFIT,
            &[(3., 5., SECOND, 0.), (5., 5., SECOND, 0.), (5., 1., SECOND, 0.), (3., 1., SECOND, 0.)],
        );
    let mut f = outdoor(h.files(), "天井断熱", "");
    for name in ["floor-1.toml", "floor-2.toml"] {
        let t = f.get_mut(name).unwrap();
        *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
    }
    let a = analyze(&f);
    assert!(a.wall_quantity.is_some() && a.stops.is_empty(), "{:?} {:?}", a.diagnostics, a.stops);
}

/// 2階の東の半分が屋外床で、陸屋根が `edge` まで覆う建物。柱は見本のまま
fn inner_balcony(edge: f64) -> Files {
    let west = [1., 1., 3., 5.];
    let flat = [(1., 1., ROOF, 0.), (edge, 1., ROOF, 0.), (edge, 5., ROOF, 0.), (1., 5., ROOF, 0.)];
    let h = House::new(&[
        ("F1", FIRST, FULL),
        ("F2", SECOND, west),
        ("LF", SECOND, [3., 1., 5., 5.]),
        ("RF", ROOF, west),
    ])
    .walls("A", FULL, FIRST, SECOND)
    .walls("B", west, SECOND, ROOF)
    .face("R", "屋根", &flat)
    .face(
        "RS",
        SOFFIT,
        &[(3., 5., ROOF, 0.), (edge, 5., ROOF, 0.), (edge, 1., ROOF, 0.), (3., 1., ROOF, 0.)],
    );
    let mut f = outdoor(h.files(), "防水モルタル", "live_load = \"居室\", ");
    let t = f.get_mut("project.toml").unwrap();
    *t = t.replace("\"瓦屋根\" =", "\"防水モルタル\" = 1.10\n\"瓦屋根\" =");
    f
}

/// 上の階でも、屋根の下で柱に囲まれた屋外床は床面積に入る。期待値は scripts/hand_calc.py による
#[test]
fn an_inner_balcony_is_part_of_its_storey() {
    let f = inner_balcony(5.);
    let as_rectangle = |f: &Files| {
        let mut f = f.clone();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        analyze(&f)
    };
    let a = analyze(&f);
    let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
    let value = |id: &str| w.steps.iter().find(|s| s.id == id).unwrap().value;
    assert_near(&[value("weight-1"), value("weight-2")], &[63.156912000000005, 20.344324]);
    assert_near(&[value("area-1"), value("area-2")], &[13.2496, 13.2496]);
    let seismic = |w: &bd_api::WallQuantity, storey: usize| {
        let x = w.balances.iter().find(|x| x.storey == storey).unwrap();
        assert!(x.sides.iter().all(|s| s.as_storeys.is_none()));
        x.sides[0].per_area * w.floor_areas[storey - 1].area.0
    };
    assert_near(&[seismic(&w, 1), seismic(&w, 2)], &[644.4582857142858, 285.94677766131343]);
    let told = |w: &bd_api::WallQuantity, text: &str| w.assumptions.iter().any(|a| a.contains(text));
    assert!(told(&w, "屋外床 LF の 6.62 m² は、床面積に入れ、面に選んだ荷重を"), "{:?}", w.assumptions);
    assert!(told(&w, "2階の屋外床 LF の 6.62 m² を") && !told(&w, "とみなしています。床面積には入れず"));
    // 床版になり、柱にも割り振る
    let b = a.building.unwrap();
    let deck = b.floors.iter().find(|f| f.id == "LF").unwrap();
    assert_eq!(b.floor_parts(deck).len(), 1);
    let areas = w.columns.as_ref().unwrap().load_areas.as_ref().unwrap();
    assert_near(&[areas[1].area.0], &[13.2496]);

    let a = as_rectangle(&f);
    let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?}", a.stops));
    assert_near(&[seismic(&w, 1), seismic(&w, 2)], &[516.7344, 278.2416]);

    // 屋根のない所があれば、これまでどおり張り出しか屋上として扱う
    let f = inner_balcony(4.);
    let w = analyze(&f).wall_quantity.unwrap();
    assert_near(&[w.floor_areas[1].area.0], &[1.82 * 3.64]);
    assert!(told(&w, "2階の屋外床 LF は、上に屋根も") && told(&w, "屋上とみなしています。床面積には入れず"));
    let a = as_rectangle(&f);
    assert!(a.stops.iter().any(|s| s.item == "surfaces.LF" && s.message.contains("まだ計算できません")));
}

/// 下屋の小屋裏は1階だけに加え、平屋とみなす側端部分にも、面積と重さの両方を入れる。期待値は scripts/hand_calc.py による
#[test]
fn a_loft_over_a_lean_to_is_added_to_the_first_storey() {
    let mut f = lean_to().files();
    let loft = r#"LO = { role = "小屋裏", dead_load = "合板24", live_load = "居室", average_ceiling_height = 600, outline = [["X4", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X4", "Y5", "2F梁"]] }"#;
    writeln!(f.get_mut("surfaces.toml").unwrap(), "{loft}").unwrap();
    let a = analyze(&f);
    assert!(a.stops.is_empty() && a.diagnostics.is_empty(), "{:?} {:?}", a.stops, a.diagnostics);
    let w = a.wall_quantity.unwrap();
    let value = |id: &str| w.steps.iter().find(|s| s.id == id).unwrap().value;
    assert_eq!((w.lofts.len(), w.lofts[0].storey, value("loft-2")), (1, 1, 0.0));
    assert_near(&[value("loft-1")], &[0.9464]);
    assert_near(&[value("seismic-1"), value("seismic-2")], &[643.0245421890899, 253.8667853204659]);
    let of = |x: &&bd_wood::Balance| x.storey == 1 && x.direction == bd_model::Direction::Y;
    let sides = &w.balances.iter().find(of).unwrap().sides;
    assert_near(&[sides[1].required.0], &[107.89627694244119]);
}

/// 2階の部屋と下屋の小屋裏にまたがる小屋裏は、どちらの階に加えるか決まらないので止める
#[test]
fn a_loft_across_storeys_is_stopped() {
    let mut f = lean_to().files();
    let loft = r#"LO = { role = "小屋裏", dead_load = "合板24", live_load = "居室", average_ceiling_height = 600, offset = [0, 0, 200], outline = [["X2", "Y1", "2F梁"], ["X4", "Y1", "2F梁"], ["X4", "Y5", "2F梁"], ["X2", "Y5", "2F梁"]] }"#;
    writeln!(f.get_mut("surfaces.toml").unwrap(), "{loft}").unwrap();
    let stops = analyze(&f).stops;
    assert!(
        stops.len() == 1 && stops[0].message.contains("1F と 2F の小屋裏にまたがっています"),
        "{stops:?}"
    );
}

/// 平屋とみなす側端部分では、2階の床面積に入れた屋外床の重さも除く。期待値は scripts/hand_calc.py による
#[test]
fn an_inner_balcony_is_taken_off_with_its_storey() {
    let mut f = inner_balcony(5.);
    let at = |x: u32, y: u32, level: &str| {
        format!("{{ at = [\"X1\", \"Y1\", \"{level}\"], offset = [{x}, {y}, 0] }}")
    };
    let outline = |level: &str, corners: [(u32, u32); 4]| corners.map(|(x, y)| at(x, y, level)).join(", ");
    let up = [(3640, 0), (5460, 0), (5460, 3640), (3640, 3640)];
    let down = [(3640, 0), (3640, 3640), (5460, 3640), (5460, 0)];
    let faces = [
        ("PF", "屋外床", "天井断熱", outline(FIRST, up)),
        ("PR", "屋根", SOFFIT, outline(SECOND, up)),
        ("PS", "外壁", SOFFIT, outline(SECOND, down)),
    ]
    .map(|(id, role, load, outline)| {
        format!(
            "{id} = {{ role = \"{role}\", thickness = 0, dead_load = \"{load}\", outline = [{outline}] }}\n"
        )
    });
    let posts = [("PA", 0), ("PB", 3640)].map(|(id, y)| {
        let (from, to) = (at(5460, y, FIRST), at(5460, y, SECOND));
        format!("{id} = {{ role = \"柱\", from = {from}, to = {to}, section = \"120x120\" }}\n")
    });
    let t = f.get_mut("floor-1.toml").unwrap();
    *t = t.replace("[members]\n", &format!("[members]\n{}", posts.concat()));
    *t = t.replacen("\nF1 = ", &format!("\n{}F1 = ", faces.concat()), 1);
    let a = analyze(&f);
    let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
    assert_near(&[w.floor_areas[0].area.0], &[19.8744]);
    let x = w.balances.iter().find(|x| x.storey == 1 && x.direction == bd_model::Direction::Y).unwrap();
    assert_eq!(x.sides[1].as_storeys, Some(1));
    assert_near(&[x.sides[1].per_area], &[12.386185243328102]);
}

/// 外側の面を1枚ずつ裏返すと、その面だけを知らせる。屋内の判定は変わらない
#[test]
fn a_face_turned_over_is_pointed_out() {
    let f = plain().gable().files();
    let area = |f: &Files| {
        let e = analyze(f).building.unwrap().enclosure.unwrap();
        e.storeys.iter().map(|s| s.floor.0).collect::<Vec<_>>()
    };
    for id in ["A0", "B1", "R1", "R2", "G1"] {
        let mut g = f.clone();
        let t = g.get_mut("surfaces.toml").unwrap();
        *t = turned(t, id);
        assert_eq!(area(&g), area(&f));
        let s = analyze(&g).stops;
        assert_eq!((s.len(), s[0].item.as_str()), (1, format!("surfaces.{id}").as_str()), "{s:?}");
        assert!(s[0].message.contains("表と裏が逆です"));
    }
    // 張り出しの裏の、下向きの外壁
    let under = [(3., 1., SECOND, 0.), (5., 1., SECOND, 0.), (5., 5., SECOND, 0.), (3., 5., SECOND, 0.)];
    let west = [1., 1., 3., 5.];
    let h = House::new(&[("F1", FIRST, west), ("F2", SECOND, FULL), ("RF", ROOF, FULL)])
        .walls("A", west, FIRST, SECOND)
        .walls("B", FULL, SECOND, ROOF)
        .face("U", "外壁", &under)
        .gable();
    let of = |f: &Files, id: &str| analyze(f).stops.into_iter().find(|s| s.item == format!("surfaces.{id}"));
    let mut f = h.files();
    assert!(of(&f, "U").is_none());
    let t = f.get_mut("surfaces.toml").unwrap();
    *t = turned(t, "U");
    assert!(of(&f, "U").unwrap().message.contains("表と裏が逆です"));
    // 裏の面がなければ、外側の面がつながっていない
    let message = of(&without(h, &["U"]).files(), "F2").unwrap().message;
    assert!(message.contains("真下が屋外の所が 6.63 m²") && message.contains("軒天"), "{message}");
}

/// 内壁は、屋内の判定に使わず、表が部屋を向く片面として重さに入れる
#[test]
fn inner_faces_are_weighed_one_side_at_a_time() {
    let base = || plain().gable();
    let judged = |h: &House| {
        let e = h.judge();
        // 内壁の、階ごとの、部屋の中と小屋裏の面積
        let inner: Vec<f64> = (0..2)
            .flat_map(|i| {
                let of = |pick: fn(&FaceSpace) -> &Vec<SquareMeter>| {
                    let ours = h.faces.lines().zip(&e.faces).filter(|(l, _)| l.contains(INNER));
                    ours.map(|(_, f)| pick(f)[i].0).sum::<f64>()
                };
                [of(|f| &f.rooms), of(|f| &f.tops)]
            })
            .collect();
        (e.storeys.iter().map(|s| [s.floor.0, s.wall.0]).collect::<Vec<_>>(), inner)
    };
    let (indoor, none) = judged(&base());
    assert_near(&none, &[0.; 4]);
    // 外壁と同じ位置の、天井まで 2.4 m の仕上げ。内側の範囲は外側と違ってよい
    let lining =
        |h: House, id: &str| h.face(id, INNER, &upright([1., 1., 5., 1.], (FIRST, 0.), (FIRST, 2400.)));
    let h = lining(base(), "I");
    assert!(h.analyze().stops.is_empty(), "{:?}", h.analyze().stops);
    let (same, inner) = judged(&h);
    assert_eq!(same, indoor);
    assert_near(&inner, &[3.64 * 2.4, 0., 0., 0.]);
    // 向きが逆なら知らせる
    let mut f = h.files();
    let t = f.get_mut("surfaces.toml").unwrap();
    *t = turned(t, "I");
    let s = analyze(&f).stops;
    assert_eq!((s.len(), s[0].item.as_str()), (1, "surfaces.I"), "{s:?}");
    assert!(s[0].message.contains("表と裏が逆です"));
    // 同じ所に同じ向きで2枚書くと、重なりとして止める
    assert_eq!(lining(h, "J").judge().overlaps, [["I", "J"].map(String::from)]);
    // 間仕切壁の代わりに、背中合わせの2枚で書ける。向きが同じなら重なり
    let line = upright([1., 3., 5., 3.], (FIRST, 0.), (SECOND, 0.));
    let mut back = line;
    back.reverse();
    let two = base().face("I", INNER, &line).face("J", INNER, &back);
    assert!(two.analyze().stops.is_empty(), "{:?}", two.analyze().stops);
    assert_near(&judged(&two).1, &[3.64 * 2.8 * 2., 0., 0., 0.]);
    assert_eq!(base().face("I", INNER, &line).face("J", INNER, &line).judge().overlaps.len(), 1);
    // 屋根の下の面に沿う、傾いた天井。小屋裏の側に入る
    let under = |y: f64| 910. - (y - 3.0).abs() * 455.0;
    let slanted = |(a, b): (f64, f64)| {
        [(1., a, ROOF, under(a)), (1., b, ROOF, under(b)), (5., b, ROOF, under(b)), (5., a, ROOF, under(a))]
    };
    let h = base().face("I", INNER, &slanted((1., 3.))).face("J", INNER, &slanted((3., 5.)));
    assert!(h.analyze().stops.is_empty(), "{:?}", h.analyze().stops);
    // 屋根と同じ所で向きが逆なら、範囲でなく向きの誤りとして知らせる
    let mut f = h.files();
    let t = f.get_mut("surfaces.toml").unwrap();
    *t = turned(t, "I");
    let s = analyze(&f).stops;
    assert!(s.len() == 1 && s[0].item == "surfaces.I" && s[0].message.contains("表と裏が逆です"), "{s:?}");
    let (same, inner) = judged(&h);
    assert_eq!(same, indoor);
    assert_near(&inner, &[0., 0., 0., squares(16.) * 1.25f64.sqrt()]);
    // 屋外に出ていれば止める
    let s = base().face("I", INNER, &upright([1., 3., 6., 3.], (FIRST, 0.), (SECOND, 0.))).analyze().stops;
    assert!(s.len() == 1 && s[0].message.starts_with("内壁のうち 2.55 m²"), "{s:?}");
}

/// 階や部屋をまたいで1枚で書いた面は、床の位置と使われ方で区切って集計する。期待値は scripts/hand_calc.py による
#[test]
fn faces_across_storeys_and_rooms_are_divided() {
    let weights = |h: &House| {
        let mut f = h.files();
        for name in ["floor-1.toml", "floor-2.toml"] {
            let t = f.get_mut(name).unwrap();
            *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
        }
        let a = analyze(&f);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?}", a.stops));
        ["weight-1", "weight-2"].map(|id| w.steps.iter().find(|s| s.id == id).unwrap().value)
    };
    // 1階の床から小屋までの外壁と間仕切壁
    let (low, middle, high) = ((FIRST, 0.), (SECOND, 0.), (ROOF, 0.));
    let line = [1., 3., 5., 3.];
    let one = House::new(&plain().floors).walls("A", FULL, FIRST, ROOF).gable().face(
        "P",
        PARTITION,
        &upright(line, low, high),
    );
    let two = plain().gable().face("P", PARTITION, &upright(line, low, middle)).face(
        "Q",
        PARTITION,
        &upright(line, middle, high),
    );
    assert_near(&weights(&one), &weights(&two));
    // 2階の床と下屋の小屋梁面。下屋の部分に積載は加えない
    let mut h = lean_to();
    h.floors[1].2 = FULL;
    h.floors.remove(2);
    assert_near(&weights(&h), &[62.3870491345, 17.4527071530]);
}

/// 屋根はあるのに妻壁がない小屋裏は、屋上とみなさずに、入れる所を示して止める
#[test]
fn a_missing_gable_is_not_taken_as_a_terrace() {
    let stops = |h: &House| h.analyze().stops;
    assert!(stops(&plain().gable()).is_empty());
    let s = stops(&without(plain().gable(), &["G1"]));
    assert_eq!((s.len(), s[0].item.as_str()), (1, "surfaces.RF"), "{s:?}");
    assert!(s[0].message.contains("外壁の書き忘れです") && s[0].message.contains("で屋外とつながっています"));
    // 下屋の横の壁
    let s = stops(&without(lean_to(), &["L1"]));
    assert!(
        s.iter().any(|s| s.item == "surfaces.LF" && s.message.contains("上が屋外の所が 6.63 m²")),
        "{s:?}"
    );
}

/// 上に2階のない側端部分は、平屋とみなした必要壁量で確かめる。期待値は scripts/hand_calc.py による
#[test]
fn a_side_under_a_lean_to_is_balanced_as_one_storey() {
    for (aggregation, weight, per_area, sufficiency, ratio) in [
        ("actual", Some(31.238113135), 24.057802234, [6.045241, 7.422599], 0.814437),
        ("rectangle", None, 17.0, [9.811617, 10.504202], 0.934066),
    ] {
        let mut f = lean_to().files();
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", &format!("aggregation = \"{aggregation}\""));
        // 2階の壁は、下屋の上にあるものを除く
        let t = f.get_mut("floor-2.toml").unwrap();
        *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
        let a = analyze(&f);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?}", a.stops));
        let x = w.balances.iter().find(|x| x.storey == 1 && x.direction == bd_api::Direction::Y).unwrap();
        assert_eq!(x.sides.each_ref().map(|s| s.as_storeys), [None, Some(1)]);
        assert!((x.sides[1].per_area - per_area).abs() < 1e-6, "{}", x.sides[1].per_area);
        let step = w.balance_steps.iter().find(|s| s.id == "side-weight-1-1").map(|s| s.value);
        assert_eq!(step.is_some(), weight.is_some());
        assert!(step.zip(weight).is_none_or(|(a, b)| (a - b).abs() < 1e-6), "{step:?}");
        let c = &x.checks[0];
        for (found, expected) in c.sufficiency.iter().zip(sufficiency) {
            assert!((found.unwrap() - expected).abs() < 1e-5, "{c:?}");
        }
        assert!((c.ratio.unwrap() - ratio).abs() < 1e-5, "{c:?}");
    }
}

/// 軒とけらばとバルコニーの裏は、同じ所に重ねても、離して側面と囲んでもよい。どちらも屋内にはならない
#[test]
fn eaves_and_balconies_need_a_soffit() {
    let stops = |f: &Files| {
        let a = analyze(f);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        a.stops.into_iter().map(|s| (s.item, s.message)).collect::<Vec<_>>()
    };
    let bare = plain().bare_gable();
    let s = stops(&bare.files());
    assert_eq!(s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["surfaces.R1", "surfaces.R2"]);
    // 屋根1枚につき 4.5 マスに、勾配の伸びを掛けた面積
    assert!(s[0].1.contains("裏が屋外に出ている所が 4.17 m²") && s[0].1.contains("軒天"), "{s:?}");
    // 屋根と軒天の向きがどちらも上なら、裏の面がないのと同じ。屋根を二重に書いても、軒天の書き忘れは見つける
    let mut f = plain().gable().files();
    let t = f.get_mut("surfaces.toml").unwrap();
    *t = turned(t, "S1");
    let s = stops(&f);
    assert_eq!(s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["surfaces.R1", "surfaces.S1"]);
    assert!(s[0].1.contains("裏が屋外に出ている所が 4.17 m²"), "{s:?}");
    assert_eq!(analyze(&f).warnings.len(), 1);
    let mut twice = plain().bare_gable();
    let copy = twice.faces.lines().find(|l| l.starts_with("R1 ")).unwrap().replace("R1 ", "R9 ");
    writeln!(twice.faces, "{copy}").unwrap();
    let s = stops(&twice.files());
    assert_eq!(
        s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
        ["surfaces.R1", "surfaces.R2", "surfaces.R9"]
    );

    // 水平な軒天を軒先の高さに張り、破風で妻側を閉じる。軒先では屋根と軒天が接する
    let eave =
        |h: House, id: &str, y: [f64; 2]| {
            let [out, wall] = y;
            let z = (ROOF, -227.5);
            let level = |x: f64, y: f64| (x, y, z.0, z.1);
            // 表が外を向くように、南と北、西と東で逆に回る
            let side = |x: f64, is_back: bool| {
                let mut corners = [level(x, out), level(x, wall), (x, wall, ROOF, 0.)];
                if is_back {
                    corners.reverse();
                }
                corners
            };
            let is_south = out < wall;
            let mut floor = [level(1., out), level(5., out), level(5., wall), level(1., wall)];
            if is_south {
                floor.reverse();
            }
            h.face(&format!("{id}0"), SOFFIT, &floor)
                .face(&format!("{id}1"), SOFFIT, &side(1., is_south))
                .face(&format!("{id}2"), SOFFIT, &side(5., !is_south))
        };
    let slope = |y: f64| (ROOF, 910.0 - (y - 3.0).abs() * 455.0);
    let mut boxed = eave(eave(bare, "S", [0.5, 1.]), "T", [5.5, 5.]);
    // けらばの裏は、屋根と同じ所に書く
    for (id, [x0, x1]) in [("K", [0.5, 1.]), ("M", [5., 5.5])] {
        for (i, [y0, y1]) in [[0.5, 3.], [3., 5.5]].into_iter().enumerate() {
            let point = |x: f64, y: f64| (x, y, slope(y).0, slope(y).1);
            let corners = [point(x0, y1), point(x1, y1), point(x1, y0), point(x0, y0)];
            boxed = boxed.face(&format!("{id}{i}"), SOFFIT, &corners);
        }
    }
    let f = boxed.files();
    assert_eq!(stops(&f), []);
    // 軒先の鋭い角で、仕上げ面がとがって伸びない。屋根の厚み 100 を直角に切った分だけ、軒先から出る
    let ys = analyze(&f).panels.into_iter().flat_map(|p| p.corners).map(|c| c[1]);
    let (low, high) = ys.fold((0.0, 0.0), |(a, b): (f64, f64), y| (a.min(y), b.max(y)));
    let out = 455. + 100. * 0.5 / 1.25f64.sqrt();
    assert_near(&[low, high], &[-out, 3640. + out]);
    // 軒のふところに接する外壁の内側は、間仕切壁の書き忘れの注意を消さない
    let lining = [(5., 1., SECOND, 0.), (1., 1., SECOND, 0.), (1., 1., ROOF, 0.), (5., 1., ROOF, 0.)];
    let lined = boxed.clone().face("I", INNER, &lining).judge();
    assert!(lined.reversed.is_empty() && !lined.storeys[1].has_partition);
    let e = boxed.judge();
    check(&e, [16., 16.], 0.);
    assert_eq!(uses(&e, "RF"), [(FloorUse::UnderAttic, 16.)]);
    // 軒天と破風も、屋根と同じ階の小屋裏の外壁に入る。外壁と屋根は変わらない
    let small = 2. * 0.455 * 0.2275 / 2.;
    let soffits = squares(4.) + 2. * small + squares(5.) * 1.25f64.sqrt();
    assert_near(&[e.storeys[1].gable.0, e.storeys[1].wall.0], &[3.64 * 0.91 + soffits, 4. * 3.64 * 2.7]);
    // 水平な軒天を裏返すと、屋内と接していなくても知らせる
    let mut g = f.clone();
    let t = g.get_mut("surfaces.toml").unwrap();
    *t = turned(t, "S0");
    let s = stops(&g);
    assert!(s.len() == 1 && s[0].0 == "surfaces.S0" && s[0].1.contains("表と裏が逆です"), "{s:?}");
    // 破風がなければ、間が開いている
    let s = stops(&without(boxed, &["S1"]).files());
    assert_eq!(s.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["surfaces.R1", "surfaces.S0"], "{s:?}");

    // バルコニー。裏を同じ高さに書くか、300 mm 下げて側面と囲む
    let west = [1., 1., 3., 5.];
    let mut h = without_lean_to(lean_to());
    h.floors[0].2 = west;
    h.faces = h.faces.lines().filter(|l| !l.starts_with('A')).map(|l| format!("{l}\n")).collect();
    let h = h.walls("A", west, FIRST, SECOND);
    let files = |h: &House| {
        let mut f = outdoor(h.files(), "天井断熱", "");
        for name in ["floor-1.toml", "floor-2.toml"] {
            let t = f.get_mut(name).unwrap();
            *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
        }
        f
    };
    let s = stops(&files(&h));
    assert!(s.len() == 1 && s[0].0 == "surfaces.LF", "{s:?}");
    assert!(s[0].1.contains("真下が屋外の所が 6.63 m²") && s[0].1.contains("軒天"), "{s:?}");
    let side = |h: House, id: &str, [a, b, c, d]: [f64; 4]| {
        let corners = [(a, b, SECOND, -300.), (c, d, SECOND, -300.), (c, d, SECOND, 0.), (a, b, SECOND, 0.)];
        h.face(id, SOFFIT, &corners)
    };
    let low =
        [(3., 5., SECOND, -300.), (5., 5., SECOND, -300.), (5., 1., SECOND, -300.), (3., 1., SECOND, -300.)];
    let h = side(h.face("U", SOFFIT, &low), "U1", [3., 1., 5., 1.]);
    let h = side(side(h, "U2", [5., 1., 5., 5.]), "U3", [5., 5., 3., 5.]);
    let f = files(&h);
    assert_eq!(stops(&f), []);
    let e = analyze(&f).building.unwrap().enclosure.unwrap();
    assert_eq!(uses(&e, "LF"), [(FloorUse::Outdoor, 8.)]);
    check(&e, [8., 8.], 0.);
    // 床を支える1階の上に、全部入る
    assert_near(&[e.storeys[0].gable.0], &[squares(8.) + (2. * 1.82 + 3.64) * 0.3]);
}

/// 小屋裏が2階の外壁の外へ延びる建物。下が屋外床でも、裏の軒天を書き忘れれば止まる
#[test]
fn an_attic_over_the_outside_needs_a_soffit() {
    let west = [1., 1., 3., 5.];
    let stops = |f: &Files| {
        let mut f = f.clone();
        for name in ["floor-1.toml", "floor-2.toml"] {
            let t = f.get_mut(name).unwrap();
            *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
        }
        let a = analyze(&f);
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        a.stops.into_iter().map(|s| (s.item, s.message)).collect::<Vec<_>>()
    };
    let under = |level| [(3., 5., level, 0.), (5., 5., level, 0.), (5., 1., level, 0.), (3., 1., level, 0.)];
    let over_terrace = House::new(&[
        ("F1", FIRST, FULL),
        ("F2", SECOND, west),
        ("LF", SECOND, [3., 1., 5., 5.]),
        ("RF", ROOF, FULL),
    ])
    .walls("A", FULL, FIRST, SECOND)
    .walls("B", west, SECOND, ROOF)
    .gable();
    let over_ground = House::new(&[("F1", FIRST, west), ("F2", SECOND, west), ("RF", ROOF, FULL)])
        .walls("A", west, FIRST, SECOND)
        .walls("B", west, SECOND, ROOF)
        .gable();
    // 真下の下屋の小屋梁面は、下屋の屋根に覆われている
    let mut over_lean_to = without(lean_to(), &["R", "R1", "R2", "R3"]).gable();
    over_lean_to.floors[3].2 = FULL;
    for (h, is_terrace) in [(over_terrace, true), (over_ground, false), (over_lean_to, false)] {
        let files = |h: &House| if is_terrace { outdoor(h.files(), "天井断熱", "") } else { h.files() };
        let s = stops(&files(&h));
        assert!(
            s.len() == 1 && s[0].0 == "surfaces.RF" && s[0].1.contains("真下が屋外の所が 6.63 m²"),
            "{s:?}"
        );
        assert_eq!(stops(&files(&h.face("U", SOFFIT, &under(ROOF)))), []);
    }
    // 1階の天井が、2階の張り出しの下まで出ている。向きは正しいので、範囲の誤りとして知らせる
    let west_only = House::new(&[("F1", FIRST, west), ("F2", SECOND, FULL), ("RF", ROOF, FULL)])
        .walls("A", west, FIRST, SECOND)
        .walls("B", FULL, SECOND, ROOF)
        .gable()
        .face("U", SOFFIT, &under(SECOND))
        .face(
            "I",
            INNER,
            &[(1., 5., SECOND, 0.), (5., 5., SECOND, 0.), (5., 1., SECOND, 0.), (1., 1., SECOND, 0.)],
        );
    let s = stops(&west_only.files());
    assert!(s.iter().any(|s| s.0 == "surfaces.I" && s.1.starts_with("内壁のうち 6.63 m²")), "{s:?}");
    assert!(s.iter().all(|s| !s.1.contains("表と裏が逆です")), "{s:?}");
    // 建物の外に書いた天井は、重さを落とさずに止める
    let ceiling =
        [(11., 1., ROOF, -300.), (11., 5., ROOF, -300.), (12., 5., ROOF, -300.), (12., 1., ROOF, -300.)];
    let s = stops(&plain().gable().face("I", INNER, &ceiling).files());
    assert!(s.len() == 1 && s[0].0 == "surfaces.I" && s[0].1.starts_with("内壁のうち 3.32 m²"), "{s:?}");
}

/// 2階の東の半分が張り出す建物。`soffit` は、2階の床の高さから測った軒天の高さ mm
fn overhang(soffit: f64, has_floor: bool) -> Files {
    let (west, east) = ([1., 1., 3., 5.], [3., 1., 5., 5.]);
    let mut h = without(plain().gable(), &["A0", "A1", "A2", "A3"]).walls("A", west, FIRST, SECOND);
    h.floors = vec![("F1", FIRST, west), ("F2", SECOND, west), ("RF", ROOF, FULL)];
    if has_floor {
        h.floors.push(("F3", SECOND, east));
    }
    let z = soffit;
    h = h.face(
        "U",
        SOFFIT,
        &[(3., 5., SECOND, z), (5., 5., SECOND, z), (5., 1., SECOND, z), (3., 1., SECOND, z)],
    );
    if z < 0.0 {
        for (id, [a, b, c, d]) in
            [("V0", [3., 1., 5., 1.]), ("V1", [5., 1., 5., 5.]), ("V2", [5., 5., 3., 5.])]
        {
            h = h.face(
                id,
                "外壁",
                &[(a, b, SECOND, z), (c, d, SECOND, z), (c, d, SECOND, 0.), (a, b, SECOND, 0.)],
            );
        }
    }
    let mut f = h.files();
    for name in ["floor-1.toml", "floor-2.toml"] {
        let t = f.get_mut(name).unwrap();
        *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
    }
    f
}

/// 張り出した所には、床か吹抜けを書く。下に階がないので、書いていなければ書き忘れとして止める。軒天の高さによらない
#[test]
fn an_overhang_needs_a_floor_or_a_void() {
    let rectangle = |mut f: Files| {
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        f
    };
    let open = r#"[["X3", "Y1", "2F梁"], ["X5", "Y1", "2F梁"], ["X5", "Y5", "2F梁"], ["X3", "Y5", "2F梁"]]"#;
    for soffit in [0., -300.] {
        let s = stops(&rectangle(overhang(soffit, false)));
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(s[0].0 == "storeys.2F" && s[0].1.contains("張り出した所のうち 6.63 m²"), "{s:?}");

        let a = analyze(&rectangle(with_void(overhang(soffit, false), "floor-2.toml", open)));
        check(a.building.as_ref().unwrap().enclosure.as_ref().unwrap(), [8., 8.], 8.);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
        assert_near(&[w.floor_areas[1].area.0], &[squares(16.)]);
        // 屋根は1階と2階の床の大きい方に載るとするので、張り出した吹抜けの上の屋根は入らない
        assert!(w.assumptions.iter().any(|x| x.contains("大きい方の床面積を超える分の屋根の重さが入らず")));

        let a = analyze(&overhang(soffit, true));
        check(a.building.as_ref().unwrap().enclosure.as_ref().unwrap(), [8., 16.], 0.);
        assert!(!a.wall_quantity.unwrap().assumptions.iter().any(|x| x.contains("床も吹抜けも")));
    }
}

/// 東の2マスの下屋。2階との間に壁がなく、小屋裏が2階の部屋とつながる。`low` と `high` は、2階の床から測った屋根の下端と上端の高さ mm
fn open_lean_to(low: f64, high: f64, is_void: bool) -> Files {
    let (west, east) = ([1., 1., 3., 5.], [3., 1., 5., 5.]);
    let side = |id: &'static str, y: f64, h: House| {
        h.face(
            id,
            "外壁",
            &[(3., y, SECOND, 0.), (5., y, SECOND, 0.), (5., y, SECOND, low), (3., y, SECOND, high)],
        )
    };
    let mut h = House::new(&[("F1", FIRST, FULL), ("F2", SECOND, west), ("RF", ROOF, west)])
        .walls("A", FULL, FIRST, SECOND)
        .wall("B0", [1., 1., 3., 1.], SECOND, ROOF)
        .wall("B2", [3., 5., 1., 5.], SECOND, ROOF)
        .wall("B3", [1., 5., 1., 1.], SECOND, ROOF)
        .face("R1", "屋根", &[(1., 1., ROOF, 0.), (3., 1., ROOF, 0.), (3., 5., ROOF, 0.), (1., 5., ROOF, 0.)])
        .face(
            "B1",
            "外壁",
            &[(3., 1., SECOND, high), (3., 5., SECOND, high), (3., 5., ROOF, 0.), (3., 1., ROOF, 0.)],
        )
        .face(
            "E",
            "外壁",
            &[(5., 1., SECOND, 0.), (5., 5., SECOND, 0.), (5., 5., SECOND, low), (5., 1., SECOND, low)],
        )
        .face(
            "R2",
            "屋根",
            &[(3., 1., SECOND, high), (5., 1., SECOND, low), (5., 5., SECOND, low), (3., 5., SECOND, high)],
        );
    h = side("S", 1., h);
    h = side("N", 5., h);
    if is_void {
        h.floors.push(("V1", SECOND, east));
    }
    let mut f = h.files();
    let t = f.get_mut("floor-2.toml").unwrap();
    *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
    f
}

/// 下屋の小屋裏が2階とつながっていても、吹抜けと書かなければ、1階だけの部分とみなす。高さは、知らせ方だけを変える
#[test]
fn an_attic_open_to_the_second_storey_is_a_void_only_if_written() {
    // 階高は 2700 mm。その半分は 1350 mm。梁は [X の位置(マス), 2階の床から上端までの高さ]
    let (none, roof, beam) = (&[][..], "屋根のいちばん低い所", "軒桁か小屋梁の上端");
    for (low, high, beams, name, height, is_tall) in [
        (100., 1000., none, roof, "0.10", false),
        (1349., 2300., none, roof, "1.35", false),
        (1350., 2300., none, roof, "1.35", true),
        // 梁があれば、屋根でなく、いちばん高い梁で決める
        (1400., 2300., &[[4., 1349.]], beam, "1.35", false),
        (100., 2300., &[[4., 200.], [5., 1350.]], beam, "1.35", true),
        // 2階の床との境の梁と、屋根より上の梁は見ない
        (100., 1000., &[[3., 1900.], [4., 2200.]], roof, "0.10", false),
    ] {
        let with_beams = |mut f: Files| {
            let rows = beams.iter().enumerate().map(|(i, [x, z])| {
                let end = |y: &str| {
                    format!("{{ at = [\"X1\", \"{y}\", \"2F梁\"], offset = [{}, 0, {z}] }}", (x - 1.) * 910.)
                };
                format!("RX{i} = {{ role = \"小屋梁\", from = {}, to = {}, alignment = \"top\", section = \"120x180\" }}\n", end("Y1"), end("Y5"))
            });
            let t = f.get_mut("roof.toml").unwrap();
            assert_eq!(t.matches("[members]\n").count(), 1);
            *t = t.replace("[members]\n", &format!("[members]\n{}", rows.collect::<String>()));
            f
        };
        let a = analyze(&with_beams(open_lean_to(low, high, false)));
        assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
        let s = &a.building.as_ref().unwrap().enclosure.as_ref().unwrap().storeys[1];
        check(a.building.as_ref().unwrap().enclosure.as_ref().unwrap(), [16., 8.], 0.);
        assert_eq!(s.blanks.len(), 1);
        let found = &s.blanks[0];
        assert_near(&[found.area.0, found.heights[0].0, found.heights[1].0], &[squares(8.), low, high]);
        let warned = a
            .warnings
            .iter()
            .any(|w| w.item == "storeys.2F" && w.message.contains("書き忘れではありませんか"));
        assert_eq!(warned, is_tall);
        let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
        assert_near(&[w.floor_areas[1].area.0], &[squares(8.)]);
        let first = &w.assumptions[0];
        let told = format!("{name}は床の高さから {height} m、階高は 2.70 m");
        assert!(first.contains("6.62 m² に、床も吹抜けも") && first.contains(&told), "{first}");
        assert_eq!(first.contains("階高の半分以上"), is_tall, "{first}");
        // 四分割法の範囲も、床のある西半分だけ
        let y = w.balances.iter().find(|x| x.storey == 2 && x.direction == bd_model::Direction::Y).unwrap();
        assert_near(&[y.sides[1].area.0], &[squares(2.)]);

        let a = analyze(&open_lean_to(low, high, true));
        check(a.building.as_ref().unwrap().enclosure.as_ref().unwrap(), [16., 8.], 8.);
        assert!(!a.warnings.iter().any(|w| w.item == "storeys.2F"));
        assert!(!a.wall_quantity.unwrap().assumptions[0].contains("床も吹抜けも"));
    }
}

/// 床も吹抜けも書かれていない所の屋根の軒の出も、その所の外壁から測る
#[test]
fn the_eaves_of_an_open_lean_to_are_measured_from_its_outer_wall() {
    for is_void in [false, true] {
        let mut f = open_lean_to(100., 1000., is_void);
        // 下屋の東の柱は、2階の床の高さで止まる
        let t = f.get_mut("floor-2.toml").unwrap();
        *t = t
            .lines()
            .filter(|l| !(l.contains("role = \"柱\"") && l.contains("\"X5\"")))
            .collect::<Vec<_>>()
            .join("\n");
        let t = f.get_mut("floor-1.toml").unwrap();
        for y in ["Y1", "Y5"] {
            let top = format!("to = [\"X5\", \"{y}\", \"RFL\"]");
            assert_eq!(t.matches(&top).count(), 1);
            *t = t.replace(&top, &top.replace("RFL", "2F梁"));
        }
        let b = analyze(&f).building.unwrap();
        let eaves = b.roof_shape.eaves.as_ref().unwrap();
        assert!(eaves.value.abs() < 1e-6, "{is_void}: {} {}", eaves.value, eaves.face);
    }
}

/// 壁のない2層吹き放ちでも、上に屋根があれば吹抜けと書いて足せる。空に開いた所には書けない
#[test]
fn a_void_may_be_outdoors_under_a_roof_but_not_under_the_sky() {
    let (west, east) = ([1., 1., 3., 5.], [3., 1., 5., 5.]);
    let house = |to: f64| {
        House::new(&[("F1", FIRST, west), ("F2", SECOND, west), ("RF", ROOF, west), ("V1", SECOND, east)])
            .walls("A", west, FIRST, SECOND)
            .walls("B", west, SECOND, ROOF)
            .face(
                "U",
                SOFFIT,
                &[(3., 5., ROOF, 0.), (to, 5., ROOF, 0.), (to, 1., ROOF, 0.), (3., 1., ROOF, 0.)],
            )
            .face(
                "R",
                "屋根",
                &[(1., 1., ROOF, 0.), (to, 1., ROOF, 0.), (to, 5., ROOF, 0.), (1., 5., ROOF, 0.)],
            )
    };
    let files = |to: f64| {
        let mut f = house(to).files();
        for name in ["floor-1.toml", "floor-2.toml"] {
            let t = f.get_mut(name).unwrap();
            *t = t.lines().filter(|l| !l.starts_with('W')).collect::<Vec<_>>().join("\n");
        }
        let t = f.get_mut("project.toml").unwrap();
        *t = t.replace("aggregation = \"actual\"", "aggregation = \"rectangle\"");
        f
    };
    let a = analyze(&files(5.));
    check(a.building.as_ref().unwrap().enclosure.as_ref().unwrap(), [8., 8.], 8.);
    let w = a.wall_quantity.unwrap_or_else(|| panic!("{:?} {:?}", a.diagnostics, a.stops));
    assert_near(&[w.floor_areas[1].area.0], &[squares(16.)]);
    let s = stops(&files(4.));
    assert!(s.len() == 1 && s[0].0 == "surfaces.V1" && s[0].1.contains("3.32 m² の上に"), "{s:?}");
}

fn stops(f: &Files) -> Vec<(String, String)> {
    let a = analyze(f);
    assert!(a.diagnostics.is_empty() && a.wall_quantity.is_none(), "{:?}", a.diagnostics);
    a.stops.into_iter().map(|s| (s.item, s.message)).collect()
}

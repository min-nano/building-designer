use bd_api::Files;

pub fn read(example: &str) -> Files {
    let dir = format!("{}/../../examples/{example}", env!("CARGO_MANIFEST_DIR"));
    bd_api::load(bd_api::ENTRY, |n| std::fs::read_to_string(format!("{dir}/{n}")).map(Some)).unwrap()
}

/// モジュールに分けた見本。書き換える場所をファイルで選べるので、ほとんどのテストがこちらを使う。
/// 高さと屋根の形は、面の形によらず検算と同じ結果になるように、決まった値にする。形から求める場合は roof_shape.rs で確かめる
pub fn sample() -> Files {
    let mut f = read("sample-2x2-modules");
    let text = f.get_mut("project.toml").unwrap();
    for (from, to) in [
        ("height = \"auto\"", "height = 7.2"),
        ("eaves = \"auto\"", "roof_area_ratio = 1.3"),
        ("roof_slope = \"auto\"", ""),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        *text = text.replace(from, to);
    }
    f
}

/// 見本の1か所を書き換える。元の文字が1か所だけにあることを確かめる。
#[allow(dead_code)] // 使わないテストもある
pub fn edited(file: &str, from: &str, to: &str) -> Files {
    let mut f = sample();
    let text = f.get_mut(file).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{from}");
    *text = text.replace(from, to);
    f
}

/// 見本にない断面を足す。`rows` は `[sections]` の行
#[allow(dead_code)]
pub fn with_sections(mut f: Files, rows: &str) -> Files {
    let text = f.get_mut("project.toml").unwrap();
    assert_eq!(text.matches("[sections]\n").count(), 1);
    *text = text.replace("[sections]\n", &format!("[sections]\n{rows}\n"));
    f
}

/// 長方形の断面 `{幅}x{せい}` の行
#[allow(dead_code)]
pub fn rectangle(width: u32, depth: u32) -> String {
    format!("{width}x{depth} = {{ shape = \"rectangle\", width = {width}, depth = {depth} }}")
}

/// `[X通り, Y通り]` の並びに、床のレベルを書き足す
#[allow(dead_code)]
pub fn at_level(outline: &str, level: &str) -> String {
    outline.replace("\"]", &format!("\", \"{level}\"]"))
}

/// 役割が吹抜けの面を `file` の `[surfaces]` に足す。`outline` にはレベルも書く
#[allow(dead_code)]
pub fn with_void(mut f: Files, file: &str, outline: &str) -> Files {
    let text = f.get_mut(file).unwrap();
    assert_eq!(text.matches("[surfaces]\n").count(), 1);
    let row = format!("[surfaces]\nVF = {{ role = \"吹抜け\", outline = {outline} }}\n");
    *text = text.replace("[surfaces]\n", &row);
    f
}

/// 表と裏が逆の面の、角の順を逆にする。向きは屋内の判定に影響しないので、判定の結果で直せる。
/// 向きの誤りは、別のテストで確かめる。軒天は、床を屋外床に直す前の判定では決まらないので、書いたままにする
#[allow(dead_code)]
pub fn oriented(mut f: Files) -> Files {
    let enclosure = bd_api::analyze(&f).building.and_then(|b| b.enclosure);
    for id in enclosure.map(|e| e.reversed).unwrap_or_default() {
        let text = f.get_mut("surfaces.toml").unwrap();
        if !text.lines().any(|l| l.starts_with(&format!("{id} = ")) && l.contains("dead_load = \"軒天\"")) {
            *text = turned(text, &id);
        }
    }
    f
}

/// 面 `id` の、角の順を逆にした入力。1面を1行で書いたものに限る
#[allow(dead_code)]
pub fn turned(text: &str, id: &str) -> String {
    let row = text.lines().find(|l| l.starts_with(&format!("{id} = "))).unwrap();
    let (head, corners) = row.split_once("outline = [").unwrap();
    let corners = corners.strip_suffix("] }").unwrap();
    let mut depth = 0;
    let split = |c: char| {
        depth += i32::from("[{".contains(c)) - i32::from("]}".contains(c));
        c == ',' && depth == 0
    };
    let mut corners: Vec<&str> = corners.split(split).map(str::trim).collect();
    corners.reverse();
    text.replace(row, &format!("{head}outline = [{}] }}", corners.join(", ")))
}

/// 床と小屋梁面に合わせて、鉛直な外壁と陸屋根の外皮を書き直す。
/// 平面を床の角で区切った升ごとに、いちばん下の床からいちばん上の面までを屋内とし、その境に面を置く。
/// 上に面のない1階の床は、屋外になる。1階の床の上にない張り出しの裏には、下向きの外壁を置く
#[allow(dead_code)]
pub fn enclosed(mut f: Files) -> Files {
    use bd_model::Region;
    use std::fmt::Write;
    let a = bd_api::analyze(&f);
    // 入力の誤りを確かめるテストでは、外皮はそのままでよい
    let Some(b) = a.building else { return f };
    let cuts = |of: fn(&bd_model::Point) -> f64| {
        let mut v: Vec<f64> = b.floors.iter().flat_map(|f| &f.outline).map(of).collect();
        v.sort_by(f64::total_cmp);
        v.dedup();
        v
    };
    let (xs, ys) = (cuts(|p| p.x.0), cuts(|p| p.y.0));
    // 升の屋内の高さの範囲。屋外なら幅がない
    let range = |i: usize, j: usize| -> [f64; 2] {
        if i == 0 || j == 0 || i >= xs.len() || j >= ys.len() {
            return [0.0; 2];
        }
        let (x, y) = ((xs[i - 1] + xs[i]) / 2.0, (ys[j - 1] + ys[j]) / 2.0);
        let here = b.floors.iter().filter(|f| Region::from_iter([f.outline.as_slice()]).contains_point(x, y));
        let z = |f: &bd_model::Floor| f.height.z.0;
        here.fold(None, |r: Option<[f64; 2]>, f| {
            Some(r.map_or([z(f); 2], |[low, high]| [low.min(z(f)), high.max(z(f))]))
        })
        .unwrap_or_default()
    };
    let first = b.storeys[0].lower_layer;
    let is_grounded =
        |z: f64| b.floors.iter().any(|f| f.height.z.0 == z && b.layer_of(f.height) == Some(first));
    let level = &b.levels[b.floors[0].height.level];
    let (grid_x, grid_y) = (&b.grid_x[0], &b.grid_y[0]);
    let mut faces = String::from("[surfaces]\n");
    let mut count = 0;
    let mut face = |role: &str, corners: [[f64; 3]; 4]| {
        let corner = |[x, y, z]: [f64; 3]| {
            let offset = [x - grid_x.position.0, y - grid_y.position.0, z - level.z.0];
            format!(
                "{{ at = [\"{}\", \"{}\", \"{}\"], offset = {offset:?} }}",
                grid_x.label, grid_y.label, level.name
            )
        };
        count += 1;
        let load = if role == "屋根" { "瓦屋根" } else { role };
        writeln!(
            faces,
            "E{count} = {{ role = \"{role}\", dead_load = \"{load}\", thickness = 100, outline = [{}] }}",
            corners.map(corner).join(", ")
        )
        .unwrap();
    };
    for i in 0..=xs.len() {
        for j in 0..=ys.len() {
            let here = range(i, j);
            if here[1] > here[0] {
                let ([x0, x1], [y0, y1], z) = ([xs[i - 1], xs[i]], [ys[j - 1], ys[j]], here[1]);
                let level = |z: f64| [[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
                face("屋根", level(z));
                if !is_grounded(here[0]) {
                    face("外壁", level(here[0]));
                }
            }
            // 東と北の升との間で、片方だけが屋内の高さに外壁を置く
            for (next, ends) in [
                (
                    range(i + 1, j),
                    (j > 0 && j < ys.len() && i < xs.len()).then(|| [[xs[i], ys[j - 1]], [xs[i], ys[j]]]),
                ),
                (
                    range(i, j + 1),
                    (i > 0 && i < xs.len() && j < ys.len()).then(|| [[xs[i - 1], ys[j]], [xs[i], ys[j]]]),
                ),
            ] {
                let Some([p, q]) = ends else { continue };
                let mut z = [here[0], here[1], next[0], next[1]];
                z.sort_by(f64::total_cmp);
                for (low, high) in z.iter().zip(&z[1..]).filter(|(a, b)| b > a) {
                    let middle = (low + high) / 2.0;
                    let within = |[a, b]: [f64; 2]| a < middle && middle < b;
                    if within(here) != within(next) {
                        face(
                            "外壁",
                            [
                                [p[0], p[1], *low],
                                [q[0], q[1], *low],
                                [q[0], q[1], *high],
                                [p[0], p[1], *high],
                            ],
                        );
                    }
                }
            }
        }
    }
    f.insert("surfaces.toml".into(), faces);
    oriented(f)
}

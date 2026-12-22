//! TOML の読み取りと検査。
//!
//! 誤りは最初の1件で止めず、読めるところまで読んですべて返す。知らないキーは誤りにする
//! (書き間違いを黙って既定値で計算しないため)。既定値は置かない。

use crate::geometry::{edges, on_segment};
use crate::units::{KnPerM2, Meter, Mm, SquareMeter};
use crate::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::{Range, RangeInclusive};
use toml_edit::{Document, Item, TableLike, Value};

type Errors = RefCell<Vec<Diagnostic>>;

struct Source<'a> {
    file: &'a str,
    text: &'a str,
    errors: &'a Errors,
}

impl Source<'_> {
    fn line(&self, span: Option<Range<usize>>) -> usize {
        let at = span.map_or(0, |s| s.start).min(self.text.len());
        self.text.as_bytes()[..at].iter().filter(|b| **b == b'\n').count() + 1
    }
    fn error(&self, line: usize, message: impl Into<String>) {
        self.errors.borrow_mut().push(Diagnostic {
            file: self.file.to_string(),
            line,
            message: message.into(),
        });
    }
}

/// 表を1つ読む。読んだキーを覚え、最後に読まなかったキーを誤りとして出す。
struct Table<'a> {
    src: &'a Source<'a>,
    table: &'a dyn TableLike,
    /// 誤りの文に出す場所(例 "columns.C1")
    path: String,
    line: usize,
    seen: RefCell<BTreeSet<String>>,
}

impl<'a> Table<'a> {
    fn new(src: &'a Source<'a>, table: &'a dyn TableLike, path: String, line: usize) -> Self {
        Self { src, table, path, line, seen: RefCell::default() }
    }

    fn name(&self, key: &str) -> String {
        if self.path.is_empty() { key.to_string() } else { format!("{}.{key}", self.path) }
    }

    fn line_of(&self, key: &str) -> usize {
        match self.table.get_key_value(key) {
            Some((k, v)) => self.src.line(k.span().or_else(|| v.span())),
            None => self.line,
        }
    }

    fn error(&self, key: &str, message: impl std::fmt::Display) {
        self.src.error(self.line_of(key), format!("{}: {message}", self.name(key)));
    }

    fn optional(&self, key: &str) -> Option<&'a Item> {
        self.seen.borrow_mut().insert(key.to_string());
        self.table.get(key)
    }

    fn required(&self, key: &str) -> Option<&'a Item> {
        let item = self.optional(key);
        if item.is_none() {
            self.src.error(self.line, format!("{} がありません", self.name(key)));
        }
        item
    }

    fn number(&self, key: &str, range: RangeInclusive<f64>) -> Option<f64> {
        let v = number(self.required(key)?.as_value());
        self.check_number(key, v, &range)
    }

    fn check_number(&self, key: &str, v: Option<f64>, range: &RangeInclusive<f64>) -> Option<f64> {
        match v {
            Some(v) if range.contains(&v) => Some(v),
            Some(v) => {
                self.error(key, format!("{v} は範囲外です({}〜{})", range.start(), range.end()));
                None
            }
            None => {
                self.error(key, "数値で書いてください");
                None
            }
        }
    }

    /// 寸法 [a, b]
    fn size(&self, key: &str, range: RangeInclusive<f64>) -> Option<[Mm; 2]> {
        let array = self.required(key)?.as_array();
        let Some(array) = array.filter(|a| a.len() == 2) else {
            self.error(key, "[120, 120] のように2つの数値で書いてください");
            return None;
        };
        let a = self.check_number(key, number(array.get(0)), &range);
        let b = self.check_number(key, number(array.get(1)), &range);
        Some([Mm(a?), Mm(b?)])
    }

    fn string(&self, key: &str) -> Option<&'a str> {
        let item = self.required(key)?;
        self.to_string(key, item)
    }

    fn optional_string(&self, key: &str) -> Option<&'a str> {
        let item = self.optional(key)?;
        self.to_string(key, item)
    }

    fn to_string(&self, key: &str, item: &'a Item) -> Option<&'a str> {
        let s = item.as_str().filter(|s| !s.trim().is_empty());
        if s.is_none() {
            self.error(key, "空でない文字列で書いてください");
        }
        s
    }

    fn flag(&self, key: &str) -> bool {
        self.optional(key).is_some_and(|item| {
            item.as_bool().unwrap_or_else(|| {
                self.error(key, "true か false で書いてください");
                false
            })
        })
    }

    fn table(&self, key: &str) -> Option<Table<'a>> {
        let item = self.required(key)?;
        self.to_table(key, item)
    }

    fn to_table(&self, key: &str, item: &'a Item) -> Option<Table<'a>> {
        let Some(t) = item.as_table_like() else {
            self.error(key, "表([見出し] か { } )で書いてください");
            return None;
        };
        Some(Table::new(self.src, t, self.name(key), self.line_of(key)))
    }

    /// 「ID = { … }」が並ぶ表を1件ずつ読む。表がなければ0件とする。
    fn members<T>(&self, key: &str, mut read: impl FnMut(&str, &Table<'a>) -> Option<T>) -> Vec<(T, usize)> {
        let Some(list) = self.optional(key).and_then(|item| self.to_table(key, item)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, item) in list.table.iter() {
            if let Some(row) = list.to_table(id, item) {
                let value = read(id, &row);
                row.finish();
                out.extend(value.map(|v| (v, row.line)));
            }
        }
        out
    }

    fn finish(&self) {
        for (key, _) in self.table.iter() {
            if !self.seen.borrow().contains(key) {
                self.error(key, "知らない項目です。つづりを確かめてください");
            }
        }
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    let v = v?;
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).filter(|v| v.is_finite())
}

/// 通り芯。"X3+455 Y1" のような位置を座標に直す。
struct Grid {
    x: Vec<GridLine>,
    y: Vec<GridLine>,
}

impl Grid {
    fn point(&self, text: &str) -> Result<Point, String> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        let [x, y] = parts[..] else {
            return Err(format!(
                "位置 \"{text}\" は \"X1 Y1\" のように、X通りとY通りを空白で区切って書いてください"
            ));
        };
        Ok(Point { x: Self::axis(&self.x, x, "X")?, y: Self::axis(&self.y, y, "Y")? })
    }

    fn axis(lines: &[GridLine], text: &str, which: &str) -> Result<Mm, String> {
        let split = text.find(['+', '-']).unwrap_or(text.len());
        let (label, offset) = text.split_at(split);
        let line = lines
            .iter()
            .find(|l| l.label == label)
            .ok_or_else(|| format!("{which}通りに \"{label}\" がありません"))?;
        if offset.is_empty() {
            return Ok(line.position);
        }
        match offset.parse::<f64>() {
            Ok(v) if v.is_finite() && v.abs() <= 100_000.0 => Ok(line.position + Mm(v)),
            _ => Err(format!("ずれ \"{offset}\" は \"+455\" のように mm で書いてください")),
        }
    }
}

impl Table<'_> {
    fn point(&self, key: &str, grid: &Grid) -> Option<Point> {
        let text = self.string(key)?;
        grid.point(text).map_err(|m| self.error(key, m)).ok()
    }
}

/// 入力を読み、誤りがなければ建物データを返す。
pub fn parse(files: &Files) -> Result<Building, Vec<Diagnostic>> {
    let errors = Errors::default();
    let building = read_all(files, &errors);
    let mut errors = errors.into_inner();
    errors.sort_by_key(|e| (FILE_NAMES.iter().position(|n| *n == e.file), e.line));
    errors.dedup();
    match building {
        Some(b) if errors.is_empty() => Ok(b),
        _ => Err(errors),
    }
}

fn read_all(files: &Files, errors: &Errors) -> Option<Building> {
    let push = |file: &str, message: String| {
        errors.borrow_mut().push(Diagnostic { file: file.to_string(), line: 1, message });
    };
    for name in files.keys().filter(|n| !FILE_NAMES.contains(&n.as_str())) {
        push(name, "この版では使わないファイルです。名前を確かめてください".into());
    }
    let mut sources = Vec::new();
    let mut docs = Vec::new();
    for file in FILE_NAMES {
        let text = files.get(file).map(String::as_str);
        if text.is_none() {
            push(file, "ファイルがありません(この版は木造2階建てだけに対応します)".into());
        }
        let source = Source { file, text: text.unwrap_or(""), errors };
        docs.push(match Document::parse(source.text) {
            Ok(d) => text.map(|_| d),
            Err(e) => {
                let first = e.message().lines().next().unwrap_or("").to_string();
                source.error(source.line(e.span()), format!("TOML として読めません: {first}"));
                None
            }
        });
        sources.push(source);
    }
    let root = |i: usize| docs[i].as_ref().map(|d| Table::new(&sources[i], d.as_table(), String::new(), 1));

    let project = root(0).and_then(|t| read_project(&t));
    let frame = root(1).and_then(|t| read_frame(&t));
    let (id, name, co, wind_factor, height, loads) = project?;
    let (grid, levels) = frame?;

    let floor_1 = root(2).and_then(|t| read_floor(&t, &grid, 0));
    let floor_2 = root(3).and_then(|t| read_floor(&t, &grid, 1));
    let roof = root(4).map(|t| {
        let beams = read_beams(&t, &grid);
        t.finish();
        beams
    });
    let (f1, f2) = (floor_1?, floor_2?);
    let roof_beams = roof?;

    if height.0 * 1000.0 < levels.eaves.0 {
        let line = root(0).map_or(1, |t| t.line_of("height"));
        sources[0].error(line, "height: 建築物の高さが軒高(frame.toml の eaves)より低くなっています");
    }

    let b = Building {
        id,
        name,
        co,
        wind_factor,
        height,
        loads,
        levels,
        grid_x: grid.x,
        grid_y: grid.y,
        floors: [f1.floor, f2.floor],
        roof_beams,
    };
    check_columns(&b, 0, &f1.column_lines, &sources[2]);
    check_columns(&b, 1, &f2.column_lines, &sources[3]);
    // 柱の書き間違い1件が、壁の誤りとして何件も出るのを防ぐ
    if errors.borrow().is_empty() {
        check_walls(&b, 0, &f1.wall_lines, &sources[2]);
        check_walls(&b, 1, &f2.wall_lines, &sources[3]);
    }
    Some(b)
}

type Project = (String, String, f64, f64, Meter, Loads);

fn read_project(t: &Table) -> Option<Project> {
    if let Some(item) = t.required("format") {
        match item.as_integer() {
            Some(FORMAT) => {}
            _ => t.error("format", format!("この版が読める形式は {FORMAT} です")),
        }
    }
    let id = t.string("id").map(str::to_string);
    let name = t.string("name").map(str::to_string);
    let co = t.number("co", 0.2..=0.3);
    let wind = t.number("wind_factor", 50.0..=75.0);
    let height = t.number("height", 1.0..=16.0).map(Meter);
    let loads = t.table("loads").and_then(|l| {
        let v = |k: &str| l.number(k, 0.0..=20.0).map(KnPerM2);
        let (roof, ceiling_insulation, solar) = (v("roof"), v("ceiling_insulation"), v("solar"));
        let (outer_wall, inner_wall) = (v("outer_wall"), v("inner_wall"));
        let (wall_insulation, window) = (v("wall_insulation"), v("window"));
        let (floor, live) = (v("floor"), v("live"));
        l.finish();
        Some(Loads {
            roof: roof?,
            ceiling_insulation: ceiling_insulation?,
            solar: solar?,
            outer_wall: outer_wall?,
            inner_wall: inner_wall?,
            wall_insulation: wall_insulation?,
            window: window?,
            floor: floor?,
            live: live?,
        })
    });
    t.finish();
    Some((id?, name?, co?, wind?, height?, loads?))
}

fn read_frame(t: &Table) -> Option<(Grid, Levels)> {
    let grid = t.table("grid").and_then(|g| {
        let (x, y) = (read_grid(&g, "x"), read_grid(&g, "y"));
        g.finish();
        Some(Grid { x: x?, y: y? })
    });
    let levels = t.table("levels").and_then(|l| {
        let v = |k: &str| l.number(k, 0.0..=16_000.0).map(Mm);
        let (floor_1, floor_2, eaves) = (v("floor_1"), v("floor_2"), v("eaves"));
        let beam_top_drop = l.number("beam_top_drop", 0.0..=300.0).map(Mm);
        l.finish();
        let levels =
            Levels { floor_1: floor_1?, floor_2: floor_2?, eaves: eaves?, beam_top_drop: beam_top_drop? };
        for (storey, key) in [(0, "floor_2"), (1, "eaves")] {
            let h = levels.storey_height(storey).0;
            if !(2_000.0..=6_000.0).contains(&h) {
                l.error(key, format!("{}階の階高が {h} mm になります(2000〜6000 mm)", storey + 1));
            }
        }
        Some(levels)
    });
    t.finish();
    Some((grid?, levels?))
}

fn read_grid(g: &Table, key: &str) -> Option<Vec<GridLine>> {
    let t = g.table(key)?;
    let mut lines: Vec<GridLine> = Vec::new();
    for (label, item) in t.table.iter() {
        if label.contains(['+', '-']) || label.contains(char::is_whitespace) || label.is_empty() {
            t.error(label, "通り名に +、-、空白は使えません");
        }
        let Some(v) = t.check_number(label, number(item.as_value()), &(-1e6..=1e6)) else { continue };
        if lines.last().is_some_and(|l| v - l.position.0 < 1.0) {
            t.error(label, "通り芯は位置の小さい順に、1 mm 以上離して書いてください");
        }
        lines.push(GridLine { label: label.to_string(), position: Mm(v) });
    }
    if lines.len() < 2 {
        g.error(key, "通り芯は2本以上必要です");
        return None;
    }
    Some(lines)
}

struct FloorRead {
    floor: Floor,
    wall_lines: Vec<usize>,
    column_lines: Vec<usize>,
}

fn read_floor(t: &Table, grid: &Grid, storey: usize) -> Option<FloorRead> {
    let outline = read_outline(t, grid);
    let wind_area = t.table("wind_area").and_then(|w| {
        let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
        w.finish();
        Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) })
    });
    let columns = t.members("columns", |id, c| {
        let (at, size) = (c.point("at", grid), c.size("size", 60.0..=600.0));
        let through = c.flag("through");
        if through && storey == 1 {
            c.error("through", "通し柱は floor-1.toml に書いてください");
        }
        Some(Column { id: id.to_string(), at: at?, size: size?, through })
    });
    let outline_ref = outline.as_deref();
    let walls = t.members("walls", |id, w| read_wall(id, w, grid, outline_ref));
    let beams = read_beams(t, grid);
    t.finish();
    let (columns, column_lines) = columns.into_iter().unzip();
    let (walls, wall_lines) = walls.into_iter().unzip();
    Some(FloorRead {
        floor: Floor { outline: outline?, wind_area: wind_area?, columns, walls, beams },
        wall_lines,
        column_lines,
    })
}

fn read_outline(t: &Table, grid: &Grid) -> Option<Vec<Point>> {
    let Some(array) = t.required("outline")?.as_array() else {
        t.error("outline", "[\"X1 Y1\", \"X5 Y1\", …] のように角の位置を並べてください");
        return None;
    };
    let mut points = Vec::new();
    for v in array {
        match v
            .as_str()
            .ok_or_else(|| "角の位置は文字列で書いてください".to_string())
            .and_then(|s| grid.point(s))
        {
            Ok(p) => points.push(p),
            Err(m) => {
                t.src.error(t.src.line(v.span()), format!("outline: {m}"));
                return None;
            }
        }
    }
    let n = points.len();
    let parallel =
        |(a, b): (Point, Point)| ((a.x.0 - b.x.0).abs() < EPS_MM) != ((a.y.0 - b.y.0).abs() < EPS_MM);
    if n < 4 || !edges(&points).all(parallel) {
        t.error("outline", "角は4つ以上、辺はX方向かY方向に平行にしてください(斜めの辺には対応していません)");
        return None;
    }
    // 隣り合わない辺が触れていたら、外形が交差しているか、同じ所を2回通っている
    let e: Vec<_> = edges(&points).collect();
    let crossing = (0..n).any(|i| {
        (i + 1..n).any(|j| {
            let next_to = j == i + 1 || (i == 0 && j == n - 1);
            if next_to { backtracks(e[i], e[j], i == 0 && j == n - 1 && n > 2) } else { touch(e[i], e[j]) }
        })
    });
    if crossing {
        t.error("outline", "外形の辺が交差しているか、重なっています");
        return None;
    }
    Some(points)
}

type Edge = (Point, Point);

/// 軸に平行な線分どうしが触れるか
fn touch(a: Edge, b: Edge) -> bool {
    let range = |p: f64, q: f64| (p.min(q) - EPS_MM, p.max(q) + EPS_MM);
    let overlap = |a: (f64, f64), b: (f64, f64)| a.0 <= b.1 && b.0 <= a.1;
    overlap(range(a.0.x.0, a.1.x.0), range(b.0.x.0, b.1.x.0))
        && overlap(range(a.0.y.0, a.1.y.0), range(b.0.y.0, b.1.y.0))
}

/// 隣り合う辺が折り返して重なっているか
fn backtracks(a: Edge, b: Edge, wraps: bool) -> bool {
    let (first, second) = if wraps { (b, a) } else { (a, b) };
    on_segment(second.1, first.0, first.1) || on_segment(first.0, second.0, second.1)
}

fn read_wall(id: &str, w: &Table, grid: &Grid, outline: Option<&[Point]>) -> Option<Wall> {
    let (from, to) = (w.point("from", grid), w.point("to", grid));
    let outer = w.optional_string("outer").map(str::to_string);
    let inner = w.optional_string("inner").map(str::to_string);
    let brace = w.optional("brace").and_then(|i| w.to_table("brace", i)).and_then(|b| {
        let kind = b.string("kind").map(str::to_string);
        let foot = b.string("foot").and_then(|f| match f {
            "from" => Some(BraceFoot::From),
            "to" => Some(BraceFoot::To),
            "both" => Some(BraceFoot::Both),
            _ => {
                b.error("foot", "\"from\"、\"to\"、\"both\"(たすき掛け)のどれかで書いてください");
                None
            }
        });
        b.finish();
        Some(Brace { kind: kind?, foot: foot? })
    });
    let (from, to) = (from?, to?);
    let (dx, dy) = ((to.x.0 - from.x.0).abs(), (to.y.0 - from.y.0).abs());
    let direction = match (dx < EPS_MM, dy < EPS_MM) {
        (false, true) => Direction::X,
        (true, false) => Direction::Y,
        (true, true) => {
            w.error("to", "from と同じ位置です");
            return None;
        }
        _ => {
            w.error("to", "斜めの耐力壁には対応していません");
            return None;
        }
    };
    if outer.is_none() && inner.is_none() && brace.is_none() && w.table.get("brace").is_none() {
        w.src.error(w.line, format!("{}: outer、inner、brace のどれかを書いてください", w.path));
    }
    if outer.is_some() && outline.is_some_and(|o| !on_edge(from, to, o)) {
        w.error("outer", "外周の線上にない壁には屋外側の面材を付けられません。inner を使ってください");
    }
    Some(Wall { id: id.to_string(), from, to, direction, outer, inner, brace })
}

fn read_beams(t: &Table, grid: &Grid) -> Vec<Beam> {
    t.members("beams", |id, b| {
        let kind = b.string("kind");
        if kind.is_some_and(|k| !BEAM_KINDS.contains(&k)) {
            b.error("kind", format!("{} のどれかで書いてください", BEAM_KINDS.join("、")));
        }
        let (from, to) = (b.point("from", grid), b.point("to", grid));
        let size = b.size("size", 45.0..=1_000.0);
        let (from, to) = (from?, to?);
        if from.same(to) {
            b.error("to", "from と同じ位置です");
            return None;
        }
        Some(Beam { id: id.to_string(), kind: kind?.to_string(), from, to, size: size? })
    })
    .into_iter()
    .map(|(b, _)| b)
    .collect()
}

/// 耐力壁の両端に柱があること、重なりがないことを確かめる。
fn check_walls(b: &Building, storey: usize, lines: &[usize], src: &Source) {
    let walls = &b.floors[storey].walls;
    let columns: Vec<Point> = b.columns_on(storey).map(|c| c.at).collect();
    for (i, w) in walls.iter().enumerate() {
        let error = |m: String| src.error(lines[i], format!("walls.{}: {m}", w.id));
        for (key, p) in [("from", w.from), ("to", w.to)] {
            if !columns.iter().any(|c| c.same(p)) {
                error(format!("{key} の位置に柱がありません"));
            }
        }
        let between =
            columns.iter().any(|c| on_segment(*c, w.from, w.to) && !c.same(w.from) && !c.same(w.to));
        if w.brace.is_some() && between {
            error("途中に柱があります。筋かいは柱と柱の間ごとに分けて書いてください".into());
        }
        for other in &walls[..i] {
            if overlap(w, other) {
                error(format!("{} と重なっています。1つの壁にまとめてください", other.id));
            }
        }
    }
}

/// 同じ線の上で、端どうしが触れるだけでなく重なっているか
fn overlap(a: &Wall, b: &Wall) -> bool {
    if a.direction != b.direction {
        return false;
    }
    let split = |p: Point| match a.direction {
        Direction::X => (p.x.0, p.y.0),
        Direction::Y => (p.y.0, p.x.0),
    };
    let ((a0, line), (a1, _)) = (split(a.from), split(a.to));
    let ((b0, other), (b1, _)) = (split(b.from), split(b.to));
    (line - other).abs() < EPS_MM && a0.max(a1).min(b0.max(b1)) - a0.min(a1).max(b0.min(b1)) > EPS_MM
}

fn check_columns(b: &Building, storey: usize, lines: &[usize], src: &Source) {
    for (i, c) in b.floors[storey].columns.iter().enumerate() {
        let earlier = b.floors[storey].columns[..i].iter();
        let through = b.floors[0].columns.iter().filter(|o| storey == 1 && o.through);
        if let Some(o) = earlier.chain(through).find(|o| o.at.same(c.at)) {
            src.error(lines[i], format!("columns.{}: {} と同じ位置です", c.id, o.id));
        }
    }
}

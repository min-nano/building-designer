//! TOML の読み取りと検査。
//!
//! 誤りは最初の1件で止めず、読めるところまで読んですべて返す。知らないキーは誤りにする
//! (書き間違いを黙って既定値で計算しないため)。既定値は置かない。

use crate::doc::{Docs, Table};
use crate::geometry::{edges, on_segment};
use crate::units::{KnPerM2, Meter, Mm, SquareMeter};
use crate::*;
use std::ops::RangeInclusive;
use toml_edit::{Item, Value};

/// 部材の場所(例 "floors.1.columns.C1")と、書かれたファイル・行
type Places = BTreeMap<String, Place>;

impl<'a> Table<'a> {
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

    /// 「ID = { … }」が並ぶ表を1件ずつ読む。表がなければ0件とする。
    fn members<T>(
        &self,
        key: &str,
        places: &mut Places,
        mut read: impl FnMut(&str, &Table<'a>) -> Option<T>,
    ) -> Vec<T> {
        self.optional_table(key).map_or_else(Vec::new, |list| list.rows(places, &mut read))
    }

    /// この表に並ぶ「ID = { … }」を1件ずつ読む
    fn rows<T>(&self, places: &mut Places, mut read: impl FnMut(&str, &Table<'a>) -> Option<T>) -> Vec<T> {
        let mut out = Vec::new();
        for id in self.keys() {
            if let Some(row) = self.optional_table(id) {
                out.extend(read(id, &row));
                row.finish();
                places.insert(row.path.clone(), row.place());
            }
        }
        out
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
    let docs = Docs::read(files);
    let building = read_all(&docs);
    let errors = docs.into_errors();
    match building {
        Some(b) if errors.is_empty() => Ok(b),
        _ => Err(errors),
    }
}

fn read_all(docs: &Docs) -> Option<Building> {
    let root = docs.root()?;
    let project = read_project(&root);
    let grid = root.table("grid").and_then(|g| {
        let (x, y) = (read_grid(&g, "x"), read_grid(&g, "y"));
        g.finish();
        Some(Grid { x: x?, y: y? })
    });
    let levels = root.table("levels").and_then(|l| read_levels(&l));
    let floors = root.table("floors").map(|f| {
        let read = [f.table("1"), f.table("2")];
        f.finish();
        read
    });
    let roof = root.table("roof");
    let symbols = root.optional_table("wall_symbols");
    let specs = root.table("wall_specs");
    let combinations = root.optional_table("wall_combinations");
    root.finish();

    let grid = grid?;
    let mut places = Places::new();
    // 誤りのある形も id は残し、使った仕様の側で重ねて知らせない
    let wall_symbols =
        symbols.as_ref().map_or_else(Vec::new, |t| t.rows(&mut places, |id, s| Some(read_symbol(id, s))));
    let known =
        |id: &str| symbols.as_ref().is_some_and(Table::is_broken) || wall_symbols.iter().any(|s| s.id == id);
    let specs = specs.map_or_else(Specs::missing, |t| Specs::read(&t, &known, &mut places));
    let wall_combinations =
        combinations.map_or_else(Vec::new, |t| t.rows(&mut places, |id, c| read_combination(id, c, &specs)));
    let [f1, f2] = floors?;
    let f1 = f1.and_then(|t| read_floor(&t, &grid, &specs, 0, &mut places));
    let f2 = f2.and_then(|t| read_floor(&t, &grid, &specs, 1, &mut places));
    let roof_beams = roof.map(|t| {
        let beams = read_beams(&t, &grid, &mut places);
        t.finish();
        beams
    });
    let (id, name, co, wind_factor, height, loads) = project?;
    let levels = levels?;
    if height.0 * 1000.0 < levels.eaves.0 {
        root.error("height", "建築物の高さが軒高(levels.eaves)より低くなっています");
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
        wall_specs: specs.list.into_iter().filter_map(|(_, s)| s).collect(),
        wall_combinations,
        wall_symbols,
        floors: [f1?, f2?],
        roof_beams: roof_beams?,
        places,
    };
    check_columns(&b, docs);
    // 柱の書き間違い1件が、壁の誤りとして何件も出るのを防ぐ
    if !docs.has_errors() {
        check_walls(&b, docs);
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
    Some((id?, name?, co?, wind?, height?, loads?))
}

fn read_levels(l: &Table) -> Option<Levels> {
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
}

fn read_grid(g: &Table, key: &str) -> Option<Vec<GridLine>> {
    let t = g.table(key)?;
    let mut lines: Vec<GridLine> = Vec::new();
    for label in t.keys() {
        let item = t.optional(label)?;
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

fn read_floor(t: &Table, grid: &Grid, specs: &Specs, storey: usize, places: &mut Places) -> Option<Floor> {
    let outline = read_outline(t, grid);
    places.insert(t.name("outline"), t.place_of("outline"));
    let wind_area = t.table("wind_area").and_then(|w| {
        let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
        w.finish();
        Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) })
    });
    let columns = t.members("columns", places, |id, c| {
        let (at, size) = (c.point("at", grid), c.size("size", 60.0..=600.0));
        let through = c.flag("through");
        if through && storey == 1 {
            c.error("through", "通し柱は1階(floors.1)に書いてください");
        }
        Some(Column { id: id.to_string(), at: at?, size: size?, through })
    });
    let walls = t.members("walls", places, |id, w| read_wall(id, w, grid, specs));
    let beams = read_beams(t, grid, places);
    t.finish();
    Some(Floor { outline: outline?, wind_area: wind_area?, columns, walls, beams })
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
                t.error_at("outline", v.span(), m);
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

/// 仕様の id の長さの上限(半角で数えた文字数)。図の壁のそばに書ける長さ
const MAX_SPEC_ID: usize = 4;

/// 壁の仕様の表。誤りのある仕様は None にして、使った壁の側で重ねて知らせない
struct Specs {
    list: Vec<(String, Option<WallSpec>)>,
    /// 読めなかった部分があり、ない id を誤りと言えない
    incomplete: bool,
}

impl Specs {
    fn missing() -> Self {
        Self { list: Vec::new(), incomplete: true }
    }

    fn read(t: &Table, symbols: &dyn Fn(&str) -> bool, places: &mut Places) -> Self {
        let list = t.rows(places, |id, s| Some((id.to_string(), read_spec(id, s, symbols))));
        Self { list, incomplete: t.is_broken() }
    }

    fn get(&self, id: &str) -> Option<&Option<WallSpec>> {
        self.list.iter().find(|(k, _)| k == id).map(|(_, s)| s)
    }
}

fn read_spec(id: &str, t: &Table, symbols: &dyn Fn(&str) -> bool) -> Option<WallSpec> {
    let width: usize = id.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    if !(1..=MAX_SPEC_ID).contains(&width) || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        t.error_here(format!("id は図に書く記号です。空白のない、半角{MAX_SPEC_ID}文字までで書いてください"));
    }
    let (name, multiplier) = (t.string("name").map(str::to_string), t.number("multiplier", 0.1..=7.0));
    let approval = t.optional_string("approval").map(str::to_string);
    let symbol = t.optional_string("symbol").map(str::to_string);
    if let Some(name) = symbol.as_ref().filter(|s| !symbols(s)) {
        t.error("symbol", format!("図の形 \"{name}\" が wall_symbols にありません"));
    }
    let kind = t.string("type");
    // 種類に合わない寸法は、直すまで仕様として扱わない
    let mut misplaced = false;
    for (key, only) in [("thickness", "panel"), ("size", "brace")] {
        let other = ["panel", "brace", "other"].iter().any(|k| *k != only && kind == Some(k));
        if t.optional(key).is_some() && other {
            t.error(key, format!("{key} は type = \"{only}\" の仕様だけに書けます"));
            misplaced = true;
        }
    }
    let thickness = (kind == Some("panel")).then(|| t.number("thickness", 1.0..=100.0));
    let size = (kind == Some("brace")).then(|| t.size("size", 5.0..=300.0));
    if misplaced {
        return None;
    }
    let element = match kind? {
        "panel" => Element::Panel { thickness: Mm(thickness??) },
        "brace" => Element::Brace { size: size?? },
        "other" => Element::Other,
        _ => {
            t.error(
                "type",
                "\"panel\"(面材)、\"brace\"(筋かい)、\"other\"(そのほか)のどれかで書いてください",
            );
            return None;
        }
    };
    Some(WallSpec { id: id.to_string(), name: name?, multiplier: multiplier?, approval, symbol, element })
}

/// 図の形の点を書ける範囲。壁からの距離と、円の半径の mm
const SYMBOL_REACH: f64 = 5.0;

fn read_symbol(id: &str, t: &Table) -> WallSymbol {
    let numbers = |v: &Value, n: usize| -> Option<Vec<f64>> {
        let a = v.as_array().filter(|a| a.len() == n)?;
        a.iter().map(|v| number(Some(v))).collect()
    };
    let within = |p: &[f64]| (0.0..=1.0).contains(&p[0]) && p[1].abs() <= SYMBOL_REACH;
    let paths = |key: &str, least: usize| -> Vec<Vec<[f64; 2]>> {
        let Some(item) = t.optional(key) else { return Vec::new() };
        let point = |v: &Value| numbers(v, 2).filter(|p| within(p)).map(|p| [p[0], p[1]]);
        let path = |v: &Value| {
            let points: Option<Vec<_>> = v.as_array()?.iter().map(point).collect();
            points.filter(|p| p.len() >= least)
        };
        let read = item.as_array().and_then(|a| a.iter().map(path).collect::<Option<Vec<_>>>());
        read.unwrap_or_else(|| {
            t.error(
                key,
                format!(
                    "[[[0, 0], [1, 0], [1, 3]]] のように、[沿う位置(0〜1), 距離(±{SYMBOL_REACH} mm)] を{least}点以上並べた形を並べてください"
                ),
            );
            Vec::new()
        })
    };
    let (lines, polygons, filled) = (paths("lines", 2), paths("polygons", 3), paths("filled", 3));
    let circle = |v: &Value| {
        let c = numbers(v, 3).filter(|c| within(c) && (0.1..=SYMBOL_REACH).contains(&c[2]))?;
        Some([c[0], c[1], c[2]])
    };
    let circles = t.optional("circles").and_then(|item| {
        let read = item.as_array().and_then(|a| a.iter().map(circle).collect::<Option<Vec<_>>>());
        if read.is_none() {
            t.error("circles", "[[0.5, 0, 1]] のように、[沿う位置(0〜1), 距離 mm, 半径 mm] を並べてください");
        }
        read
    });
    if !["lines", "polygons", "filled", "circles"].iter().any(|k| t.has(k)) {
        t.error_here("lines、polygons、filled、circles のどれかで形を書いてください");
    }
    WallSymbol { id: id.to_string(), lines, polygons, filled, circles: circles.unwrap_or_default() }
}

fn read_combination(id: &str, t: &Table, specs: &Specs) -> Option<WallCombination> {
    let max = t.number("max", 0.1..=7.0);
    let item = t.required("specs")?;
    let slot = |v: &Value| match v.as_array() {
        Some(a) => a.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>(),
        None => v.as_str().map(|s| vec![s.to_string()]),
    };
    let slots: Option<Vec<Vec<String>>> = item.as_array().and_then(|a| a.iter().map(slot).collect());
    let Some(slots) = slots.filter(|s| s.len() >= 2 && s.iter().all(|c| !c.is_empty())) else {
        t.error(
            "specs",
            "[\"K\", \"A\"] か [\"K\", [\"A\", \"D\"]] のように、重ねる仕様を2つ以上並べてください",
        );
        return None;
    };
    let mut special = false;
    for id in slots.iter().flatten() {
        match specs.get(id) {
            Some(spec) => special |= spec.as_ref().is_none_or(|s| !s.is_standard()),
            None => {
                if !specs.incomplete {
                    t.error("specs", format!("仕様 \"{id}\" が wall_specs にありません"));
                }
                return None;
            }
        }
    }
    if !special {
        t.error(
            "specs",
            "認定番号のない面材と筋かいだけの組み合わせは告示で決まっているので、書く必要はありません",
        );
        return None;
    }
    Some(WallCombination { id: id.to_string(), specs: slots, max: max? })
}

fn read_wall(id: &str, w: &Table, grid: &Grid, specs: &Specs) -> Option<Wall> {
    let (from, to) = (w.point("from", grid), w.point("to", grid));
    let spec = w.string("spec").and_then(|id| match specs.get(id) {
        Some(spec) => spec.as_ref(),
        None => {
            if !specs.incomplete {
                w.error("spec", format!("仕様 \"{id}\" が wall_specs にありません"));
            }
            None
        }
    });
    let (side, foot) = (w.optional_string("side"), w.optional_string("foot"));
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
    let spec = spec?;
    let side = if matches!(spec.element, Element::Panel { .. }) {
        let axis = if direction == Direction::X { "Y" } else { "X" };
        match side.and_then(|s| s.strip_suffix(axis)) {
            Some("+") => Some(Side::Plus),
            Some("-") => Some(Side::Minus),
            _ => {
                w.error("side", format!("面材を張る側を \"+{axis}\" か \"-{axis}\" で書いてください"));
                return None;
            }
        }
    } else {
        if w.has("side") {
            w.error("side", format!("仕様 {} は面材ではないので、side は書きません", spec.id));
        }
        None
    };
    let foot = if matches!(spec.element, Element::Brace { .. }) {
        match foot {
            Some("from") => Some(BraceFoot::From),
            Some("to") => Some(BraceFoot::To),
            Some("both") => Some(BraceFoot::Both),
            _ => {
                w.error(
                    "foot",
                    "筋かいの下端がある側を \"from\" か \"to\"、たすき掛けなら \"both\" で書いてください",
                );
                return None;
            }
        }
    } else {
        if w.has("foot") {
            w.error("foot", format!("仕様 {} は筋かいではないので、foot は書きません", spec.id));
        }
        None
    };
    Some(Wall { id: id.to_string(), spec: spec.id.clone(), from, to, direction, side, foot })
}

fn read_beams(t: &Table, grid: &Grid, places: &mut Places) -> Vec<Beam> {
    t.members("beams", places, |id, b| {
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
}

fn error_on(b: &Building, docs: &Docs, item: String, message: String) {
    let at = b.place(&item);
    docs.error(&at.file, at.line, format!("{item}: {message}"));
}

/// 耐力壁の両端に柱があること、重なりがないことを確かめる。
fn check_walls(b: &Building, docs: &Docs) {
    for (storey, floor) in b.floors.iter().enumerate() {
        let columns: Vec<Point> = b.columns_on(storey).map(|c| c.at).collect();
        for (i, w) in floor.walls.iter().enumerate() {
            let error = |m: String| error_on(b, docs, floor_item(storey, "walls", &w.id), m);
            for (key, p) in [("from", w.from), ("to", w.to)] {
                if !columns.iter().any(|c| c.same(p)) {
                    error(format!("{key} の位置に柱がありません"));
                }
            }
            let between =
                columns.iter().any(|c| on_segment(*c, w.from, w.to) && !c.same(w.from) && !c.same(w.to));
            if w.foot.is_some() && between {
                error("途中に柱があります。筋かいは柱と柱の間ごとに分けて書いてください".into());
            }
            for other in floor.walls[..i].iter().filter(|o| overlap(w, o)) {
                if w.side.is_some() && w.side == other.side {
                    error(format!("{} と同じ面で重なっています", other.id));
                } else if w.foot.is_some() && other.foot.is_some() {
                    error(format!(
                        "筋かいが {} と重なっています。たすき掛けは、その倍率の仕様1つを foot = \"both\" で配置してください",
                        other.id
                    ));
                } else if w.side.is_none() && w.spec == other.spec {
                    error(format!("{} と同じ仕様が重なっています", other.id));
                }
            }
        }
    }
}

/// 同じ線の上で、端どうしが触れるだけでなく重なっているか
fn overlap(a: &Wall, b: &Wall) -> bool {
    let (([a0, a1], line), ([b0, b1], other)) = (a.span(), b.span());
    a.direction == b.direction && (line - other).abs() < EPS_MM && a1.min(b1) - a0.max(b0) > EPS_MM
}

fn check_columns(b: &Building, docs: &Docs) {
    for (storey, floor) in b.floors.iter().enumerate() {
        for (i, c) in floor.columns.iter().enumerate() {
            let through = b.floors[0].columns.iter().filter(|o| storey == 1 && o.through);
            if let Some(o) = floor.columns[..i].iter().chain(through).find(|o| o.at.same(c.at)) {
                let item = floor_item(storey, "columns", &c.id);
                error_on(b, docs, item, format!("{} と同じ位置です", o.id));
            }
        }
    }
}

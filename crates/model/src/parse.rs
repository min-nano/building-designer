//! TOML の読み取りと検査。
//!
//! 誤りは最初の1件で止めず、読めるところまで読んですべて返す。知らないキーは誤りにする
//! (書き間違いを黙って既定値で計算しないため)。既定値は置かない。

use crate::doc::{Docs, Table};
use crate::geometry::{edges, on_segment};
use crate::units::{Meter, Mm, SquareMeter};
use crate::wall::{Layer, SpecInput, WallType};
use crate::*;
use std::ops::RangeInclusive;
use toml_edit::{Item, Value};

/// 部材の場所(例 "members.C1")と、書かれたファイル・行
type Places = BTreeMap<String, Place>;

impl<'a> Table<'a> {
    pub fn number(&self, key: &str, range: RangeInclusive<f64>) -> Option<f64> {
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
    pub fn size(&self, key: &str, range: RangeInclusive<f64>) -> Option<[Mm; 2]> {
        let array = self.required(key)?.as_array();
        let Some(array) = array.filter(|a| a.len() == 2) else {
            self.error(key, "[120, 120] のように2つの数値で書いてください");
            return None;
        };
        let a = self.check_number(key, number(array.get(0)), &range);
        let b = self.check_number(key, number(array.get(1)), &range);
        Some([Mm(a?), Mm(b?)])
    }

    pub fn string(&self, key: &str) -> Option<&'a str> {
        let item = self.required(key)?;
        self.to_string(key, item)
    }

    pub fn optional_string(&self, key: &str) -> Option<&'a str> {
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
        Ok(line.position + read_offset(offset)?)
    }
}

/// 階の高さ。"2F-300" のような位置を高さに直す
struct Heights {
    /// 名前と横架材の天端。読めなかった階は None にして、使った部材の側で重ねて知らせない
    list: Vec<(String, Option<Mm>)>,
    /// 読めなかった部分があり、ない名前を誤りと言えない
    incomplete: bool,
}

impl Heights {
    fn find(&self, text: &str) -> Result<Option<Height>, String> {
        let (name, offset) = text.split_at(text.find(['+', '-']).unwrap_or(text.len()));
        let Some(level) = self.list.iter().position(|(n, _)| n == name) else {
            if self.incomplete {
                return Ok(None);
            }
            let known: Vec<&str> = self.list.iter().map(|(n, _)| n.as_str()).collect();
            return Err(format!("levels に \"{name}\" がありません({} のどれか)", known.join("、")));
        };
        let offset = if offset.is_empty() { Mm(0.0) } else { read_offset(offset)? };
        Ok(self.list[level].1.map(|top| Height { level, z: top + offset }))
    }
}

fn read_offset(text: &str) -> Result<Mm, String> {
    match text.parse::<f64>() {
        Ok(v) if v.is_finite() && v.abs() <= 100_000.0 => Ok(Mm(v)),
        _ => Err(format!("ずれ \"{text}\" は \"+455\" のように mm で書いてください")),
    }
}

impl Table<'_> {
    fn height(&self, key: &str, heights: &Heights) -> Option<Height> {
        let text = self.string(key)?;
        heights.find(text).unwrap_or_else(|m| {
            self.error(key, m);
            None
        })
    }

    /// 下端と上端
    fn vertical(&self, heights: &Heights) -> Option<(Height, Height)> {
        let (bottom, top) = (self.height("bottom", heights), self.height("top", heights));
        let (bottom, top) = (bottom?, top?);
        if top.z.0 - bottom.z.0 < 1.0 {
            self.error("top", "上端は下端(bottom)より高くしてください");
            return None;
        }
        Some((bottom, top))
    }

    /// 線材の端。"X1 Y1 2F-300" のように、平面の位置と高さを続けて書く
    fn end(&self, key: &str, grid: &Grid, heights: &Heights) -> Option<End> {
        let text = self.string(key)?;
        let parts: Vec<&str> = text.split_whitespace().collect();
        let [x, y, z] = parts[..] else {
            self.error(
                key,
                format!("位置 \"{text}\" は \"X1 Y1 2F\" のように、X通り、Y通り、高さを空白で区切って書いてください"),
            );
            return None;
        };
        let at = grid.point(&format!("{x} {y}")).map_err(|m| self.error(key, m)).ok();
        let height = heights.find(z).map_err(|m| self.error(key, m)).ok().flatten();
        Some(End { at: at?, height: height? })
    }

    fn point(&self, key: &str, grid: &Grid) -> Option<Point> {
        let text = self.string(key)?;
        grid.point(text).map_err(|m| self.error(key, m)).ok()
    }
}

/// 入力を読み、誤りがなければ建物データを返す。
pub fn parse(files: &Files, types: &[WallType]) -> Result<Building, Vec<Diagnostic>> {
    let docs = Docs::read(files);
    let building = read_all(&docs, types);
    let errors = docs.into_errors();
    match building {
        Some(b) if errors.is_empty() => Ok(b),
        _ => Err(errors),
    }
}

fn read_all(docs: &Docs, types: &[WallType]) -> Option<Building> {
    let root = docs.root()?;
    let project = read_project(&root);
    let grid = root.table("grid").and_then(|g| {
        let (x, y) = (read_grid(&g, "x"), read_grid(&g, "y"));
        g.finish();
        Some(Grid { x: x?, y: y? })
    });
    let levels = root.table("levels");
    // 読み込めないファイルがあれば、階の名前の間違いや、どれが最後の階かは言えない
    let incomplete = root.is_broken() || levels.as_ref().is_none_or(Table::is_broken);
    let level_tables = levels.as_ref().map_or_else(Vec::new, |t| read_level_tables(t, incomplete));
    let heights =
        Heights { list: level_tables.iter().map(|l| (l.name.clone(), l.beam_top())).collect(), incomplete };
    let tables = ["floors", "members", "walls"].map(|key| root.optional_table(key));
    let wind_table = root.table("wind_area");
    let specs = root.table("wall_specs");
    let combinations = root.optional_table("wall_combinations");
    let report = match root.optional_table("report") {
        Some(t) => report::ReportSetup::read(&t),
        None => Some(report::ReportSetup::default()),
    };
    root.finish();

    let grid = grid?;
    let mut places = Places::new();
    let specs = specs.map_or_else(Specs::missing, |t| Specs::read(&t, types, &mut places));
    let wall_combinations =
        combinations.map_or_else(Vec::new, |t| t.rows(&mut places, |id, c| read_combination(id, c, &specs)));
    // 途中で止めず、すべての階の誤りを知らせる
    let read_levels: Vec<Option<Level>> = level_tables.into_iter().map(LevelTable::finish).collect();
    let wind_areas = wind_table.and_then(|t| read_wind_areas(&t, &heights));
    places.extend(levels.as_ref().map(|t| ("levels".to_string(), t.place())));
    let [floors, members, walls] = tables;
    let floors =
        floors.map_or_else(Vec::new, |t| t.rows(&mut places, |id, f| read_floor(id, f, &grid, &heights)));
    let members =
        members.map_or_else(Vec::new, |t| t.rows(&mut places, |id, m| read_member(id, m, &grid, &heights)));
    let walls = walls
        .map_or_else(Vec::new, |t| t.rows(&mut places, |id, w| read_wall(id, w, &grid, &heights, &specs)));
    let (id, name, standard_shear_coefficient, wind_wall_quantity_per_area, height, loads) = project?;
    let levels = read_levels.into_iter().collect::<Option<Vec<Level>>>()?;
    let top = levels.last().filter(|_| levels.len() >= 2)?;
    if height.0 * 1000.0 < top.beam_top().0 {
        root.error(
            "height",
            format!(
                "建築物の高さが、levels.{} の横架材の天端(reference_level + beam_top_offset)より低くなっています",
                top.name
            ),
        );
    }

    let b = Building {
        id,
        name,
        standard_shear_coefficient,
        wind_wall_quantity_per_area,
        height,
        loads,
        levels,
        grid_x: grid.x,
        grid_y: grid.y,
        wall_specs: specs.list.into_iter().filter_map(|(_, s)| s).collect(),
        wall_combinations,
        floors,
        wind_areas: wind_areas?,
        members,
        walls,
        report: report?,
        places,
    };
    check_floors(&b, docs);
    check_members(&b, docs);
    // 柱の書き間違い1件が、壁の誤りとして何件も出るのを防ぐ
    if !docs.has_errors() {
        check_walls(&b, docs);
    }
    Some(b)
}

type Project = (String, String, f64, f64, Meter, seismic::Loads);

fn read_project(t: &Table) -> Option<Project> {
    if let Some(item) = t.required("format") {
        match item.as_integer() {
            Some(FORMAT) => {}
            _ => t.error("format", format!("この版が読める形式は {FORMAT} です")),
        }
    }
    let id = t.string("id").map(str::to_string);
    let name = t.string("name").map(str::to_string);
    let co = t.number("standard_shear_coefficient", 0.2..=0.3);
    let wind = t.number("wind_wall_quantity_per_area", 50.0..=75.0);
    let height = t.number("height", 1.0..=16.0).map(Meter);
    let loads = t.table("loads").and_then(|l| seismic::Loads::read(&l));
    Some((id?, name?, co?, wind?, height?, loads?))
}

/// 階1つの表と、先に読んだ高さ。部材の高さを直すのに要る
struct LevelTable<'a> {
    table: Table<'a>,
    name: String,
    reference_level: Option<Mm>,
    beam_top_offset: Option<Mm>,
}

fn read_level_tables<'a>(t: &Table<'a>, incomplete: bool) -> Vec<LevelTable<'a>> {
    let mut list: Vec<LevelTable> = Vec::new();
    for name in t.keys() {
        if name.contains(['+', '-']) || name.contains(char::is_whitespace) || name.is_empty() {
            t.error(name, "階の名前に +、-、空白は使えません");
        }
        let Some(table) = t.optional_table(name) else { continue };
        let level = LevelTable {
            name: name.to_string(),
            reference_level: table.number("reference_level", 0.0..=16_000.0).map(Mm),
            beam_top_offset: table.number("beam_top_offset", -600.0..=600.0).map(Mm),
            table,
        };
        if let Some((below, h)) = list
            .last()
            .and_then(|below| Some((below, level.beam_top()?.0 - below.beam_top()?.0)))
            .filter(|(_, h)| !(2_000.0..=6_000.0).contains(h))
        {
            level.table.error(
                "reference_level",
                format!(
                    "{} の階高が {h} mm になります(2000〜6000 mm)。levels は低い順に書いてください",
                    below.name
                ),
            );
        }
        list.push(level);
    }
    if list.len() < 2 && !incomplete {
        t.error_here("階と小屋を合わせて2つ以上必要です");
    }
    list
}

impl LevelTable<'_> {
    fn beam_top(&self) -> Option<Mm> {
        Some(self.reference_level? + self.beam_top_offset?)
    }

    fn finish(self) -> Option<Level> {
        self.table.finish();
        Some(Level {
            name: self.name,
            reference_level: self.reference_level?,
            beam_top_offset: self.beam_top_offset?,
        })
    }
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

/// 階ごとの見付面積。いちばん上の小屋を除く、すべての階に要る
fn read_wind_areas(t: &Table, heights: &Heights) -> Option<Vec<WindArea>> {
    let storeys = heights.list.len().saturating_sub(1);
    for name in t.keys() {
        match heights.list.iter().position(|(n, _)| n == name) {
            _ if heights.incomplete => {}
            None => t.error(name, format!("levels に \"{name}\" がありません")),
            Some(i) if i == storeys => {
                t.error(name, "いちばん上の高さは小屋なので、見付面積は書きません");
            }
            Some(_) => {}
        }
    }
    let read = |name: &str| {
        let w = if heights.incomplete { t.optional_table(name) } else { t.table(name) }?;
        let (x, y) = (w.number("x", 0.0..=1_000.0), w.number("y", 0.0..=1_000.0));
        w.finish();
        Some(WindArea { x: SquareMeter(x?), y: SquareMeter(y?) })
    };
    let areas: Vec<Option<WindArea>> = heights.list[..storeys].iter().map(|(name, _)| read(name)).collect();
    // ない階の名前は、上で知らせてある
    t.ignore_rest();
    areas.into_iter().collect()
}

fn read_floor(id: &str, f: &Table, grid: &Grid, heights: &Heights) -> Option<Floor> {
    let (height, outline) = (f.height("height", heights), read_outline(f, grid));
    Some(Floor { id: id.to_string(), height: height?, outline: outline? })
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

    fn read(t: &Table, types: &[WallType], places: &mut Places) -> Self {
        let list = t.rows(places, |id, s| Some((id.to_string(), read_spec(id, s, types))));
        Self { list, incomplete: t.is_broken() }
    }

    fn get(&self, id: &str) -> Option<&Option<WallSpec>> {
        self.list.iter().find(|(k, _)| k == id).map(|(_, s)| s)
    }
}

fn read_spec(id: &str, t: &Table, types: &[WallType]) -> Option<WallSpec> {
    let width: usize = id.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    if !(1..=MAX_SPEC_ID).contains(&width) || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        t.error_here(format!("id は図に書く符号です。空白のない、半角{MAX_SPEC_ID}文字までで書いてください"));
    }
    let key = t.string("type");
    let Some(kind) = types.iter().find(|k| Some(k.key) == key) else {
        if key.is_some() {
            let known: Vec<_> = types.iter().map(|k| k.key).collect();
            t.error("type", format!("{} のどれかで書いてください", known.join("、")));
        }
        t.ignore_rest();
        return None;
    };
    Some(WallSpec { id: id.to_string(), kind: kind.key, element: (kind.read)(&SpecInput(t))? })
}

pub(crate) fn read_one_spec(types: &[WallType], line: &str) -> Result<WallSpec, Vec<Diagnostic>> {
    let files = Files::from([(ENTRY.to_string(), line.to_string())]);
    let docs = Docs::read(&files);
    let list = docs.root().map(|t| Specs::read(&t, types, &mut Places::new()).list);
    let errors = docs.into_errors();
    match list.into_iter().flatten().find_map(|(_, s)| s) {
        Some(spec) if errors.is_empty() => Ok(spec),
        _ => Err(errors),
    }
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
            Some(spec) => special |= spec.as_ref().is_none_or(|s| !s.element.combines_by_notification()),
            None => {
                if !specs.incomplete {
                    t.error("specs", format!("仕様 \"{id}\" が wall_specs にありません"));
                }
                return None;
            }
        }
    }
    if !special {
        t.error("specs", "告示の面材と筋かいだけの組み合わせは告示で決まっているので、書く必要はありません");
        return None;
    }
    Some(WallCombination { id: id.to_string(), specs: slots, max: max? })
}

fn read_member(id: &str, m: &Table, grid: &Grid, heights: &Heights) -> Option<Member> {
    let role = m.string("role").and_then(|name| {
        let role = MemberRole::ALL.into_iter().find(|r| r.label() == name);
        if role.is_none() {
            let known = MemberRole::ALL.map(MemberRole::label).join("、");
            m.error("role", format!("{known} のどれかで書いてください"));
        }
        role
    });
    let (from, to) = (m.end("from", grid, heights), m.end("to", grid, heights));
    let size = m.size("size", 15.0..=1_000.0);
    let alignment = m.optional_string("alignment");
    let (from, to) = (from?, to?);
    let (vertical, horizontal) = (from.at.same(to.at), from.height.same(to.height.z));
    if vertical && horizontal {
        m.error("to", "from と同じ位置です");
        return None;
    }
    if role == Some(MemberRole::Column) && horizontal {
        m.error("to", "柱が水平になっています");
        return None;
    }
    let alignment = match alignment {
        None if vertical => Alignment::Center,
        _ if vertical => {
            if m.has("alignment") {
                m.error("alignment", "鉛直な部材の線は断面の中心を通るので、alignment は書きません");
            }
            return None;
        }
        Some("top") => Alignment::Top,
        Some("center") => Alignment::Center,
        _ => {
            m.error(
                "alignment",
                "from と to を結ぶ線の通る所を \"top\"(上面)か \"center\"(断面の中心)で書いてください",
            );
            return None;
        }
    };
    Some(Member { id: id.to_string(), role: role?, from, to, alignment, size: size? })
}

fn read_wall(id: &str, w: &Table, grid: &Grid, heights: &Heights, specs: &Specs) -> Option<Wall> {
    let vertical = w.vertical(heights);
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
    let side = if spec.element.layer() == Layer::Face {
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
    let foot = if spec.element.needs_foot() {
        match foot {
            Some("from") => Some(BraceFoot::From),
            Some("to") => Some(BraceFoot::To),
            _ => {
                w.error("foot", "筋かいの下端がある側を \"from\" か \"to\" で書いてください");
                return None;
            }
        }
    } else {
        if w.has("foot") {
            w.error("foot", format!("仕様 {} には向きがないので、foot は書きません", spec.id));
        }
        None
    };
    let (bottom, top) = vertical?;
    Some(Wall { id: id.to_string(), spec: spec.id.clone(), from, to, bottom, top, direction, side, foot })
}

fn error_on(b: &Building, docs: &Docs, item: String, message: String) {
    let at = b.place(&item);
    docs.error(&at.file, at.line, format!("{item}: {message}"));
}

/// 耐力壁の両端に柱があること、重なりがないことを確かめる。
fn check_walls(b: &Building, docs: &Docs) {
    let layer = |w: &Wall| b.wall_spec(&w.spec).map(|s| s.element.layer());
    for (i, w) in b.walls.iter().enumerate() {
        let error = |m: String| error_on(b, docs, format!("walls.{}", w.id), m);
        let range = [w.bottom.z, w.top.z];
        for (key, p) in [("from", w.from), ("to", w.to)] {
            if !b.columns_between(range).any(|c| c.from.at.same(p)) {
                error(format!("{key} の位置に柱がありません"));
            } else if !covered(b, p, range) {
                error(format!("{key} の位置の柱が、壁の下端から上端まで続いていません"));
            }
        }
        let between = b
            .columns_between(range)
            .any(|c| on_segment(c.from.at, w.from, w.to) && !c.from.at.same(w.from) && !c.from.at.same(w.to));
        if layer(w) == Some(Layer::Brace) && between {
            error("途中に柱があります。筋かいは柱と柱の間ごとに分けて書いてください".into());
        }
        for other in b.walls[..i].iter().filter(|o| overlap(w, o)) {
            if w.side.is_some() && w.side == other.side {
                error(format!("{} と同じ面で重なっています", other.id));
            } else if layer(w) == Some(Layer::Brace) && layer(other) == Some(Layer::Brace) {
                error(format!(
                    "筋かいが {} と重なっています。たすき掛けは、向きごとに分けず、たすき掛けの仕様1つで書いてください",
                    other.id
                ));
            } else if w.side.is_none() && w.spec == other.spec {
                error(format!("{} と同じ仕様が重なっています", other.id));
            }
        }
    }
}

/// その位置の柱が、継ぎ足したものも含めて、上下の範囲を切れ目なく占めるか
fn covered(b: &Building, p: Point, [bottom, top]: [Mm; 2]) -> bool {
    let mut columns: Vec<[Mm; 2]> =
        b.columns_between([bottom, top]).filter(|c| c.from.at.same(p)).map(Member::range).collect();
    columns.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
    let reach =
        columns.iter().fold(bottom.0, |z, [low, high]| if low.0 < z + EPS_MM { high.0.max(z) } else { z });
    reach > top.0 - EPS_MM
}

/// 同じ線の上で、長さも高さも、端が触れるだけでなく重なっているか
fn overlap(a: &Wall, b: &Wall) -> bool {
    let (([a0, a1], line), ([b0, b1], other)) = (a.span(), b.span());
    a.direction == b.direction
        && (line - other).abs() < EPS_MM
        && a1.min(b1) - a0.max(b0) > EPS_MM
        && overlaps([a.bottom.z, a.top.z], [b.bottom.z, b.top.z])
}

fn check_floors(b: &Building, docs: &Docs) {
    for (i, f) in b.floors.iter().enumerate() {
        let over = |o: &&Floor| o.height.same(f.height.z) && o.region().overlaps(&f.region());
        if let Some(o) = b.floors[..i].iter().find(over) {
            error_on(b, docs, format!("floors.{}", f.id), format!("{} と同じ高さで重なっています", o.id));
        }
    }
}

fn check_members(b: &Building, docs: &Docs) {
    for (i, m) in b.members.iter().enumerate() {
        let same = |o: &&Member| {
            let ends = |a: End, b: End| a.at.same(b.at) && a.height.same(b.height.z);
            let ([a, b], [c, d]) = ([o.from, o.to], [m.from, m.to]);
            let stacked =
                o.is_vertical() && m.is_vertical() && a.at.same(c.at) && overlaps(o.range(), m.range());
            stacked || (ends(a, c) && ends(b, d)) || (ends(a, d) && ends(b, c))
        };
        if let Some(o) = b.members[..i].iter().find(same) {
            error_on(
                b,
                docs,
                format!("members.{}", m.id),
                format!("{} と同じ位置で、高さも重なっています", o.id),
            );
        }
    }
}

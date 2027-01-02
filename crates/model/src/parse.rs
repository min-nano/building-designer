//! TOML の読み取りと検査。
//!
//! 誤りは最初の1件で止めず、読めるところまで読んですべて返す。知らないキーは誤りにする
//! (書き間違いを黙って既定値で計算しないため)。既定値は置かない。
//! 建築物の高さと屋根の形は、書かれていなければ面の形から求める([`crate::roof`])。

use crate::doc::{Docs, FORMAT_KEY, Table};
use crate::envelope::{Face, FaceRole};
use crate::geometry::{edges, on_segment};
use crate::position::Frame;
use crate::section::Sections;
use crate::shape::{dot, is_too_low, placement, sub, unit};
use crate::trim::{tolerance, trim};
use crate::units::{KnPerM2, Meter, Mm};
use crate::wall::{Layer, SpecInput, WallType};
use crate::*;
use seismic::Weights;
use std::ops::RangeInclusive;
use toml_edit::{Item, Value};

/// 部材の場所(例 "members.C1")と、書かれたファイル・行
pub(crate) type Places = BTreeMap<String, Place>;

impl<'a> Table<'a> {
    pub fn number(&self, key: &str, range: RangeInclusive<f64>) -> Option<f64> {
        let v = number(self.required(key)?.as_value());
        self.check_number(key, v, &range)
    }

    /// 面の形から求める項目か。書かれていないか、"auto" と書かれている
    pub fn is_auto(&self, key: &str) -> bool {
        self.optional(key).is_none_or(|v| v.as_str() == Some(AUTO))
    }

    pub fn check_number(&self, key: &str, v: Option<f64>, range: &RangeInclusive<f64>) -> Option<f64> {
        match v {
            Some(v) if range.contains(&v) => Some(v),
            Some(v) => {
                self.error(key, format!("{v} は範囲外です({}〜{})", range.start(), range.end()));
                None
            }
            None => {
                self.error(key, "数値か、\"1820/3\" のように引用符で囲んだ式で書いてください");
                None
            }
        }
    }

    /// 面積あたりの重さ kN/m²。N/m² で書いた間違いは範囲外になる
    pub fn weight(&self, key: &str) -> Option<KnPerM2> {
        self.number(key, 0.0..=20.0).map(KnPerM2)
    }

    pub fn optional_weight(&self, key: &str) -> Option<KnPerM2> {
        if self.has(key) { self.weight(key) } else { None }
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
    pub fn rows<T>(
        &self,
        places: &mut Places,
        mut read: impl FnMut(&str, &Table<'a>) -> Option<T>,
    ) -> Vec<T> {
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

/// 数値。引用符で囲んだ式なら、その値
pub(crate) fn number(v: Option<&Value>) -> Option<f64> {
    let v = v?;
    if let Some(text) = v.as_str() {
        return formula::evaluate(text);
    }
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).filter(|v| v.is_finite())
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
    let (project, load_names) = read_project(&root);
    let [grid, levels, layers, storeys] = ["grid", "levels", "layers", "storeys"].map(|key| root.table(key));
    let tables = ["surfaces", "members", "walls"].map(|key| root.optional_table(key));
    // 部材がなければ、断面もなくてよい
    let sections = root.optional_table("sections");
    if sections.is_none() && tables[1].is_some() {
        root.required("sections");
    }
    let specs = root.table("wall_specs");
    let combinations = root.optional_table("wall_combinations");
    let materials = root.optional_table("materials");
    let column_sizing = root.optional_table("column_size").map(|t| column::ColumnSizing::read(&t));
    let foundation = root.optional_table("foundation").map(|t| Foundation::read(&t));
    let report = match root.optional_table("report") {
        Some(t) => report::ReportSetup::read(&t),
        None => Some(report::ReportSetup::default()),
    };
    root.finish();

    let mut places = Places::new();
    // 読み込めないファイルがあれば、レベルの名前の間違いは言えない
    let frame = Frame::read(grid, levels, root.is_broken(), &mut places);
    let layers = layers.and_then(|t| storey::read_layers(&t, &frame, &mut places));
    let storeys = storeys.and_then(|t| storey::read(&t, layers.as_deref(), &frame, &mut places));
    let specs = specs.map_or_else(Specs::missing, |t| Specs::read(&t, types, &mut places));
    let wall_combinations =
        combinations.map_or_else(Vec::new, |t| t.rows(&mut places, |id, c| read_combination(id, c, &specs)));
    let [surfaces, members, walls] = tables;
    let (mut floors, mut voids, mut lofts, mut faces) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for surface in surfaces
        .map_or_else(Vec::new, |t| t.rows(&mut places, |id, s| read_surface(id, s, &frame, &load_names)))
    {
        match surface {
            Surface::Floor(f) if f.role == FloorRole::Void => voids.push(f),
            Surface::Floor(f) => floors.push(f),
            Surface::Loft(f) => lofts.push(f),
            Surface::Face(f) => faces.push(f),
        }
    }
    let material_names = Names::new("materials", materials.as_ref(), root.is_broken());
    let materials = materials.map_or_else(Vec::new, |t| t.rows(&mut places, column::Material::read));
    let sections = sections.map_or_else(Sections::missing, |t| Sections::read(&t, &mut places));
    let member = |id: &str, m: &Table| read_member(id, m, &frame, &sections, &material_names);
    let members = members.map_or_else(Vec::new, |t| t.rows(&mut places, member));
    let walls =
        walls.map_or_else(Vec::new, |t| t.rows(&mut places, |id, w| read_wall(id, w, &frame, &specs)));
    let (id, name, standard_shear_coefficient, wind_wall_quantity_per_area, height, loads) = project?;
    let (layers, storeys) = (layers?, storeys?);
    let (grid_x, grid_y, levels) = frame.finish(&layers, &storeys)?;
    if let Some(reason) = height.and_then(|h| too_low(h.0 * 1000.0, &layers, &levels)) {
        root.error("height", reason);
    }

    let mut b = Building {
        entry: docs.entry().to_string(),
        id,
        name,
        standard_shear_coefficient,
        wind_wall_quantity_per_area,
        height: height.unwrap_or_default(),
        roof_shape: Default::default(),
        auto: roof::Auto { height: height.is_none(), ..Default::default() },
        undecided: Vec::new(),
        loads,
        levels,
        layers,
        storeys,
        grid_x,
        grid_y,
        wall_specs: specs.list.into_iter().filter_map(|(_, s)| s).collect(),
        wall_combinations,
        materials,
        // 読めなかったときは、誤りとして止まる
        column_sizing: column_sizing.flatten(),
        floors,
        voids,
        lofts,
        surfaces: faces,
        enclosure: None,
        sections: sections.into_list(),
        members,
        walls,
        // 読めなかったときは、誤りとして止まる
        foundation: foundation.flatten(),
        report: report?,
        places,
        eps: 0.0,
        trimmed: Vec::new(),
        trim_notes: Vec::new(),
    };
    b.eps = round_off([b.farthest()]);
    (b.trimmed, b.trim_notes) = trim(&b);
    check_floors(&b, docs);
    check_members(&b, docs);
    // 柱の書き間違い1件が、壁の誤りとして何件も出るのを防ぐ
    if !docs.has_errors() {
        check_walls(&b, docs);
        b.enclosure = envelope::enclosure(&b);
        b.roof_shape = roof::shape(&b);
        b.fill(&root);
    }
    Some(b)
}

/// 高さが、いちばん高い層より低ければ、その理由。`found` は、設計GLからの高さ mm
fn too_low(found: f64, layers: &[FloorLayer], levels: &[Level]) -> Option<String> {
    let highest = |l: &FloorLayer| {
        let z = l.levels.iter().map(|&i| levels[i].z.0);
        z.fold(l.beam_level.z.0, f64::max)
    };
    let top = layers.iter().max_by(|a, b| highest(a).total_cmp(&highest(b)))?;
    // m と mm の換算で出る端数は、差とみなさない
    let is_low = found < highest(top) - round_off([highest(top)]);
    is_low.then(|| format!("建築物の高さが、いちばん高い層 {} より低くなっています", top.name))
}

impl Building {
    /// 入力していない高さと屋根の形を、面の形から求めた値で埋める。決まらなくても、書きかけの建物を表示できるように、
    /// 入力の誤りにはせず、壁量の計算を止める理由として残す
    fn fill(&mut self, root: &Table) {
        const HEIGHT: &str = "height";
        if self.auto.height {
            let found = self.roof_shape.height.as_ref();
            self.height = Meter(found.map_or(0.0, |f| f.value));
            let reason = match found {
                None => Some(
                    "外壁や屋根の面がないので、建築物の高さを求められません。面を書くか、数で書いてください"
                        .into(),
                ),
                Some(f) if !HEIGHTS.contains(&f.value) => Some(format!(
                    "面 {} の形から求めた建築物の高さ {:.3} は範囲外です({}〜{})",
                    f.face,
                    f.value,
                    HEIGHTS.start(),
                    HEIGHTS.end()
                )),
                Some(f) => too_low(f.value * 1000.0, &self.layers, &self.levels),
            };
            self.undecided.extend(reason.map(|r| (HEIGHT.to_string(), r)));
            self.places.insert(HEIGHT.into(), root.place_of(HEIGHT));
        }
        let Weights::Rectangle(l) = &mut self.loads.weights else { return };
        let Some(t) = root.optional_table("loads").and_then(|t| t.optional_table("rectangle")) else {
            return;
        };
        let (auto, reasons) = l.roof_area.fill(&self.roof_shape, &t);
        self.auto = roof::Auto { height: self.auto.height, ..auto };
        for (key, reason) in reasons {
            let item = format!("loads.rectangle.{key}");
            self.places.insert(item.clone(), t.place_of(key));
            self.undecided.push((item, reason));
        }
    }
}

/// 高さは、面の形から求めるなら None
type Project = (String, String, f64, f64, Option<Meter>, seismic::Loads);

/// 建築物の高さとして受け付ける範囲 m
const HEIGHTS: RangeInclusive<f64> = 1.0..=16.0;

fn read_project<'a>(t: &Table<'a>) -> (Option<Project>, seismic::LoadNames<'a>) {
    if let Some(item) = t.required(FORMAT_KEY) {
        match item.as_integer() {
            Some(FORMAT) => {}
            _ => t.error(FORMAT_KEY, format!("この版が読める形式は {FORMAT} です")),
        }
    }
    let id = t.string("id").map(str::to_string);
    let name = t.string("name").map(str::to_string);
    let co = t.number("standard_shear_coefficient", 0.2..=0.3);
    let wind = t.number("wind_wall_quantity_per_area", 50.0..=75.0);
    let height =
        if t.is_auto("height") { Some(None) } else { t.number("height", HEIGHTS).map(|h| Some(Meter(h))) };
    let (loads, names) = t.table("loads").map_or_else(Default::default, |l| seismic::Loads::read(&l));
    let project = || Some((id?, name?, co?, wind?, height?, loads?));
    (project(), names)
}

/// 面から選ぶ表の id。誤りのある行の id も入れて、使った面の側で重ねて知らせない
pub(crate) struct Names<'a> {
    table: &'static str,
    ids: Vec<&'a str>,
    /// 読めなかった部分があり、ない id を誤りと言えない
    incomplete: bool,
}

impl<'a> Names<'a> {
    pub fn new(name: &'static str, table: Option<&Table<'a>>, incomplete: bool) -> Self {
        Self {
            table: name,
            ids: table.map_or_else(Vec::new, Table::keys),
            incomplete: incomplete || table.is_some_and(Table::is_broken),
        }
    }

    pub fn unknown(name: &'static str) -> Self {
        Self::new(name, None, true)
    }

    fn check(&self, t: &Table, key: &str, id: &str) {
        if !self.incomplete && !self.ids.contains(&id) {
            t.error(key, format!("\"{id}\" が {} にありません", self.table));
        }
    }

    /// 項目 `key` で選んだ id
    fn chosen(&self, t: &Table, key: &str) -> Option<Choice> {
        let id = t.optional_string(key)?;
        self.check(t, key, id);
        Some(Choice { id: id.to_string(), place: t.place_of(key) })
    }

    /// 項目 `key` に、1つか、並べて選んだ id。書かれていなければ空
    fn chosen_list(&self, t: &Table, key: &str) -> Vec<Choice> {
        let Some(array) = t.optional(key).map(|item| item.as_array()) else { return Vec::new() };
        let Some(array) = array else { return self.chosen(t, key).into_iter().collect() };
        let ids: Option<Vec<&str>> =
            array.iter().map(|v| v.as_str().filter(|s| !s.trim().is_empty())).collect();
        let Some(ids) = ids.filter(|ids| !ids.is_empty()) else {
            t.error(
                key,
                format!(
                    "{} の名前を、\"屋根\" か [\"屋根\", \"太陽光\"] のように書いてください。重さを見込まない面では、0 の荷重を作って選びます",
                    self.table
                ),
            );
            return Vec::new();
        };
        let choice = |(i, id): (usize, &str)| {
            self.check(t, key, id);
            let mut place = t.place_of(key);
            place.path.push(i.to_string());
            Choice { id: id.to_string(), place }
        };
        ids.into_iter().enumerate().map(choice).collect()
    }
}

/// 値を面の形から求めるときの書き方
const AUTO: &str = "auto";

/// 角を書いた面から仕上げ面までの距離の範囲 mm
const THICKNESSES: RangeInclusive<f64> = 0.0..=1_000.0;

/// 小屋裏の内法高さの平均の範囲 mm
const CEILING_HEIGHTS: RangeInclusive<f64> = 100.0..=5_000.0;

/// 面1枚。床は層をつくり、ほかの面とは違う検査と計算をするので、読み取った後は分けて持つ
enum Surface {
    Floor(Floor),
    Loft(Loft),
    Face(Face),
}

fn read_surface(id: &str, t: &Table, frame: &Frame, names: &seismic::LoadNames) -> Option<Surface> {
    let name = t.string("role");
    let (shift, outline) = (t.shift("offset"), t.ends("outline", frame));
    let role = FaceRole::ALL.into_iter().find(|r| Some(r.label()) == name);
    let floor_role = FloorRole::ALL.into_iter().find(|r| Some(r.label()) == name);
    // 仕上げ面の位置は見付面積に影響するので、省かせない
    let finished = floor_role == Some(FloorRole::Outdoor) || role.is_some_and(FaceRole::has_sides);
    let thickness = if finished { t.number("thickness", THICKNESSES).map(Mm) } else { None };
    // 吹抜けには重さがないので、荷重の項目は、知らない項目として誤りになる
    let loads = if floor_role == Some(FloorRole::Void) {
        SurfaceLoads { dead: Vec::new(), live: None }
    } else {
        SurfaceLoads { dead: names.dead.chosen_list(t, "dead_load"), live: names.live.chosen(t, "live_load") }
    };
    let is_loft = floor_role == Some(FloorRole::Loft);
    let average = is_loft.then(|| t.number("average_ceiling_height", CEILING_HEIGHTS));
    if let Some(role) = floor_role {
        let (shift, corners) = (shift?, outline?);
        let (height, outline) = floor_outline(t, frame, &corners)?;
        let outline = outline.into_iter().map(|p| shift.point(p)).collect();
        let height = shift.height(height);
        let floor = Floor { id: id.to_string(), role, height, outline, thickness, loads };
        return Some(match average {
            Some(average) => Surface::Loft(Loft { floor, average_ceiling_height: Mm(average?) }),
            None => Surface::Floor(floor),
        });
    }
    let Some(role) = role else {
        if name.is_some() {
            let known: Vec<&str> = (FloorRole::ALL.map(FloorRole::label).into_iter())
                .chain(FaceRole::ALL.map(FaceRole::label))
                .collect();
            t.error("role", format!("{} のどれかで書いてください", known.join("、")));
        }
        t.ignore_rest();
        return None;
    };
    let (shift, outline) = (shift?, outline?);
    let moved = |e: End| End { at: shift.point(e.at), height: shift.height(e.height) };
    let outline = outline.into_iter().map(moved).collect();
    let face = Face { id: id.to_string(), role, outline, thickness, loads };
    if let Some(message) = face.mistake(frame.round_off(&face.outline)) {
        t.error("outline", message);
        return None;
    }
    Some(Surface::Face(face))
}

/// 床の高さと外形。どの層の床かはレベルの名前で決まるので、高さが同じでも、違うレベルの角は混ぜられない
fn floor_outline(t: &Table, frame: &Frame, corners: &[End]) -> Option<(Height, Vec<Point>)> {
    const SHAPE: &str =
        "角は3つ以上、離れた位置に、面を囲む順に書いてください(最初の角を最後にもう一度書く必要はありません)";
    let Some(height) = corners.first().map(|e| e.height) else {
        t.error("outline", SHAPE);
        return None;
    };
    let eps = frame.round_off(corners);
    if let Some(other) = corners.iter().find(|e| !e.height.is(height, eps)) {
        let name = |h: Height| format!("{}({} mm)", frame.level_name(h.level), h.z.0);
        t.error(
            "outline",
            format!(
                "床の角は、すべて同じレベルと同じ高さのずれで書いてください。{} と {} があります。段差のある床は、高さごとに分けてください",
                name(height),
                name(other.height)
            ),
        );
        return None;
    }
    let points: Vec<Point> = corners.iter().map(|e| e.at).collect();
    let n = points.len();
    if n < 3 || edges(&points).any(|(a, b)| a.same(b, eps)) {
        t.error("outline", SHAPE);
        return None;
    }
    // 隣り合わない辺が触れていたら、外形が交差しているか、同じ所を2回通っている
    let e: Vec<_> = edges(&points).collect();
    let crossing = (0..n).any(|i| {
        (i + 1..n).any(|j| {
            let next_to = j == i + 1 || (i == 0 && j == n - 1);
            if next_to {
                backtracks(e[i], e[j], i == 0 && j == n - 1 && n > 2, eps)
            } else {
                touch(e[i], e[j], eps)
            }
        })
    });
    if crossing {
        t.error("outline", "外形の辺が交差しているか、重なっています");
        return None;
    }
    Some((height, points))
}

type Edge = (Point, Point);

/// 線分どうしが触れるか
fn touch(a: Edge, b: Edge, eps: f64) -> bool {
    let on = |p: Point, e: Edge| on_segment(p, e.0, e.1, eps);
    let side =
        |e: Edge, p: Point| (e.1.x.0 - e.0.x.0) * (p.y.0 - e.0.y.0) - (e.1.y.0 - e.0.y.0) * (p.x.0 - e.0.x.0);
    let crosses = |a: Edge, b: Edge| side(a, b.0) * side(a, b.1) < 0.0;
    on(a.0, b) || on(a.1, b) || on(b.0, a) || on(b.1, a) || crosses(a, b) && crosses(b, a)
}

/// 隣り合う辺が折り返して重なっているか
fn backtracks(a: Edge, b: Edge, wraps: bool, eps: f64) -> bool {
    let (first, second) = if wraps { (b, a) } else { (a, b) };
    on_segment(second.1, first.0, first.1, eps) || on_segment(first.0, second.0, second.1, eps)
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

fn read_member(id: &str, m: &Table, frame: &Frame, sections: &Sections, materials: &Names) -> Option<Member> {
    let role = m.string("role").and_then(|name| {
        let role = MemberRole::ALL.into_iter().find(|r| r.label() == name);
        if role.is_none() {
            let known = MemberRole::ALL.map(MemberRole::label).join("、");
            m.error("role", format!("{known} のどれかで書いてください"));
        }
        role
    });
    let shift = m.shift("offset");
    let (from, to) = (m.end("from", frame), m.end("to", frame));
    let section = sections.chosen(m);
    let material = materials.chosen(m, "material");
    let alignment = m.optional_string("alignment");
    let (shift, from, to) = (shift?, from?, to?);
    let [from, to] = [from, to].map(|e| End { at: shift.point(e.at), height: shift.height(e.height) });
    let eps = frame.round_off(&[from, to]);
    let (vertical, horizontal) = (from.at.same(to.at, eps), from.height.same(to.height.z, eps));
    // 端数の差は消し、鉛直か水平かを、両端の値が等しいことだけで決められるようにする
    let to = End {
        at: if vertical { from.at } else { to.at },
        height: Height { z: if horizontal { from.height.z } else { to.height.z }, ..to.height },
    };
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
    Some(Member { id: id.to_string(), role: role?, from, to, alignment, section: section?, material })
}

fn read_wall(id: &str, w: &Table, frame: &Frame, specs: &Specs) -> Option<Wall> {
    let shift = w.shift("offset");
    let (bottom, top) = (w.height("bottom", frame), w.height("top", frame));
    let (from, to) = (w.point("from", frame), w.point("to", frame));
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
    let vertical = bottom.zip(top).filter(|(bottom, top)| {
        let above = top.z.0 - bottom.z.0 > 1.0;
        if !above {
            w.error("top", "上端は下端(bottom)より高くしてください");
        }
        above
    });
    let (shift, from, to) = (shift?, shift?.point(from?), shift?.point(to?));
    let eps = frame.round_off(&[]).max(round_off([from.x.0, from.y.0, to.x.0, to.y.0]));
    let Some(bearing) = Bearing::between(from, to, eps) else {
        w.error("to", "from と同じ位置です");
        return None;
    };
    let spec = spec?;
    let side = if spec.element.layer() == Layer::Face {
        // 斜めの壁の側は、どちらの軸の向きで書いてもよい
        let [nx, ny] = bearing.normal();
        let toward = |plus: f64| if plus > 0.0 { Side::Plus } else { Side::Minus };
        let sides = [("X", nx), ("Y", ny)].into_iter().filter(|(_, n)| *n != 0.0);
        let sides: Vec<(String, Side)> = sides
            .flat_map(|(axis, n)| [(format!("+{axis}"), toward(n)), (format!("-{axis}"), toward(-n))])
            .collect();
        match sides.iter().find(|(name, _)| side == Some(name.as_str())) {
            Some((_, side)) => Some(*side),
            None => {
                let names: Vec<String> = sides.iter().map(|(name, _)| format!("\"{name}\"")).collect();
                w.error("side", format!("面材を張る側を {} で書いてください", names.join(" か ")));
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
    let (bottom, top) = vertical.map(|(bottom, top)| (shift.height(bottom), shift.height(top)))?;
    Some(Wall { id: id.to_string(), spec: spec.id.clone(), from, to, bottom, top, bearing, side, foot })
}

fn error_on(b: &Building, docs: &Docs, item: String, message: String) {
    let at = b.place(&item);
    docs.error(&at.file, at.line, format!("{item}: {message}"));
}

/// 耐力壁の両端に柱があること、重なりがないことを確かめる。
fn check_walls(b: &Building, docs: &Docs) {
    for w in &b.walls {
        for height in [w.bottom, w.top] {
            check_beam_level(b, docs, format!("walls.{}", w.id), height);
        }
    }
    let layer = |w: &Wall| b.wall_spec(&w.spec).map(|s| s.element.layer());
    for (i, w) in b.walls.iter().enumerate() {
        let error = |m: String| error_on(b, docs, format!("walls.{}", w.id), m);
        let range = [w.bottom.z, w.top.z];
        for (key, p) in [("from", w.from), ("to", w.to)] {
            if !b.columns_between(range).any(|c| c.from.at.same(p, b.eps)) {
                error(format!("{key} の位置に柱がありません"));
            } else if !covered(b, p, range) {
                error(format!("{key} の位置の柱が、壁の下端から上端まで続いていません"));
            }
        }
        let at = placement(b, w);
        if let Some(spec) = b.wall_spec(&w.spec)
            && is_too_low(spec, &at)
        {
            let clear = at.clear[1] - at.clear[0];
            let over = at.storey_height - clear;
            let left = if over > b.eps {
                format!("上に載る横架材のせい {over} mm を引くと {clear} mm で")
            } else {
                format!("{clear} mm で")
            };
            error(format!(
                "下端から上端までの高さが、{left}、仕様 {} が納まりません。bottom と top の高さか、横架材の断面を確かめてください",
                spec.id
            ));
        }
        let between = b.columns_between(range).any(|c| {
            on_segment(c.from.at, w.from, w.to, b.eps)
                && !c.from.at.same(w.from, b.eps)
                && !c.from.at.same(w.to, b.eps)
        });
        if layer(w) == Some(Layer::Brace) && between {
            error("途中に柱があります。筋かいは柱と柱の間ごとに分けて書いてください".into());
        }
        for other in b.walls[..i].iter().filter(|o| w.overlaps(o, b.eps)) {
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
        b.columns_between([bottom, top]).filter(|c| c.from.at.same(p, b.eps)).map(Member::range).collect();
    columns.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
    let reach =
        columns.iter().fold(bottom.0, |z, [low, high]| if low.0 < z + b.eps { high.0.max(z) } else { z });
    reach > top.0 - b.eps
}

/// 代表の高さは実際の横架材の高さとは限らないので、そこに床や壁の端を置いていれば、層に入れるように知らせる
fn check_beam_level(b: &Building, docs: &Docs, item: String, height: Height) {
    let at = |l: &&FloorLayer| l.beam_level.is(height, b.eps);
    if b.layer_of(height).is_none()
        && let Some(layer) = b.layers.iter().find(at)
    {
        let message = format!(
            "層 {} の代表の高さにありますが、その高さは層の横架材の天端になっていません。横架材がこの高さなら、levels で名前を付けて、beam_level か other_beam_levels に書いてください",
            layer.name
        );
        error_on(b, docs, item, message);
    }
}

fn check_floors(b: &Building, docs: &Docs) {
    let all: Vec<&Floor> = b.floors.iter().chain(&b.voids).collect();
    for f in &all {
        check_beam_level(b, docs, format!("surfaces.{}", f.id), f.height);
    }
    for v in &b.voids {
        let layer = b.layer_of(v.height);
        let is_upper = |s: &Storey| Some(s.lower_layer) == layer && s.lower_layer != b.storeys[0].lower_layer;
        if !b.storeys.iter().any(is_upper) {
            let message = "吹抜けは、2階から上の階の床の層のレベルで書いてください";
            error_on(b, docs, format!("surfaces.{}", v.id), message.into());
        }
    }
    for (i, f) in all.iter().enumerate() {
        let over = |o: &&&Floor| o.height.same(f.height.z, b.eps) && o.region().overlaps(&f.region());
        let layer = b.layer_of(f.height);
        let stacked = |o: &&&Floor| {
            layer.is_some() && b.layer_of(o.height) == layer && o.region().overlaps(&f.region())
        };
        let error = |m: String| error_on(b, docs, format!("surfaces.{}", f.id), m);
        if let Some(o) = all[..i].iter().find(over) {
            error(format!("{} と同じ高さで重なっています", o.id));
        } else if let Some(o) = all[..i].iter().find(stacked) {
            let layer = layer.map_or("", |i| b.layers[i].name.as_str());
            error(format!("同じ層 {layer} の {} と、平面で重なっています", o.id));
        }
    }
    // 小屋裏は層をつくらないので、同じ高さの小屋裏どうしの二重書きだけを誤りとする
    for (i, l) in b.lofts.iter().enumerate() {
        let over = |o: &&Loft| {
            o.floor.height.same(l.floor.height.z, b.eps) && o.floor.region().overlaps(&l.floor.region())
        };
        if let Some(o) = b.lofts[..i].iter().find(over) {
            let message = format!("{} と同じ高さで重なっています", o.floor.id);
            error_on(b, docs, format!("surfaces.{}", l.floor.id), message);
        }
    }
    // レベルどうしの距離が範囲に入る相手があっても、実際に重なる床の間の階高が範囲に入るとは限らない。
    // 段差のない層どうしは、階の側で確かめてある
    for storey in b.storeys.iter().filter(|s| s.layers().iter().any(|&l| b.is_stepped(l))) {
        for upper in b.layer_floors(storey.upper_layer) {
            let height = |lower: &Floor| upper.height.z.0 - lower.height.z.0;
            let odd = |lower: &&Floor| {
                !STOREY_HEIGHTS.contains(&height(lower)) && lower.region().overlaps(&upper.region())
            };
            if let Some(lower) = b.layer_floors(storey.lower_layer).find(odd) {
                let message = format!(
                    "真下の {} の床からの高さが {} mm で、{} の階高の範囲(2000〜6000 mm)にありません",
                    lower.id,
                    height(lower),
                    storey.name
                );
                error_on(b, docs, format!("surfaces.{}", upper.id), message);
            }
        }
    }
}

fn check_members(b: &Building, docs: &Docs) {
    for (i, (m, t)) in b.members.iter().zip(&b.trimmed).enumerate() {
        // 両端で勝った材に切られて、長さが残らなければ形にできない
        let [low, high] = m.low_high().map(|e| [e.at.x.0, e.at.y.0, e.height.z.0]);
        if dot(sub(t.ends[1], t.ends[0]), unit(sub(high, low))) <= tolerance(b) {
            let message = "端の取り付く材の面で切ると、部材が残りません。from と to の位置か、取り付く材の断面を確かめてください";
            error_on(b, docs, format!("members.{}", m.id), message.into());
        }
        let same = |o: &&Member| {
            let ends = |p: End, q: End| p.at.same(q.at, b.eps) && p.height.same(q.height.z, b.eps);
            let ([p, q], [r, s]) = ([o.from, o.to], [m.from, m.to]);
            let stacked = o.is_vertical()
                && m.is_vertical()
                && p.at.same(r.at, b.eps)
                && overlaps(o.range(), m.range(), b.eps);
            stacked || (ends(p, r) && ends(q, s)) || (ends(p, s) && ends(q, r))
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

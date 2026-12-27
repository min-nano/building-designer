//! 位置の書き方。
//!
//! 位置は通りとレベルの名前で指し、そこからのずれは `offset` に分けて書く。名前と数値を1つの文字列に
//! 混ぜないので、名前にはどの文字も使える。

use crate::doc::Table;
use crate::parse::{Places, number};
use crate::storey::{MAX_FLOOR_DEPTH, reference_heights};
use crate::units::Mm;
use crate::{End, FloorLayer, GridLine, Height, Level, Point, Storey};
use toml_edit::Value;

/// ずれの絶対値の上限 mm
const MAX_OFFSET: f64 = 100_000.0;

/// 位置の基準になる通り芯とレベル
pub(crate) struct Frame {
    x: Option<Vec<GridLine>>,
    y: Option<Vec<GridLine>>,
    levels: Vec<Named>,
    /// 読めなかった部分があり、ないレベルの名前を誤りと言えない
    incomplete: bool,
}

/// 読んだレベル。高さが分からないものは None にして、使った側で重ねて知らせない
struct Named {
    name: String,
    /// 基準にしたレベルの番号
    base: Option<usize>,
    z: Option<Mm>,
}

/// 入力に書かれたレベルの高さ
enum Written<'a> {
    /// 設計GLから
    Height(Mm),
    /// ほかのレベルから
    Base(&'a str, Mm),
}

/// 部材全体のずれ
#[derive(Clone, Copy)]
pub(crate) struct Shift([f64; 3]);

impl Shift {
    pub fn point(self, p: Point) -> Point {
        Point { x: Mm(p.x.0 + self.0[0]), y: Mm(p.y.0 + self.0[1]) }
    }
    pub fn height(self, h: Height) -> Height {
        Height { z: Mm(h.z.0 + self.0[2]), ..h }
    }
}

impl Frame {
    pub fn read(grid: Option<Table>, levels: Option<Table>, broken: bool, places: &mut Places) -> Self {
        let (x, y) = grid.map_or((None, None), |g| {
            let lines = (read_grid(&g, "x"), read_grid(&g, "y"));
            g.finish();
            lines
        });
        let incomplete = broken || levels.as_ref().is_none_or(Table::is_broken);
        let levels = levels.map_or_else(Vec::new, |t| read_levels(&t, incomplete, places));
        Self { x, y, levels, incomplete }
    }

    pub fn is_incomplete(&self) -> bool {
        self.incomplete
    }

    pub fn z(&self, level: usize) -> Option<Mm> {
        self.levels[level].z
    }

    pub fn level_name(&self, level: usize) -> &str {
        &self.levels[level].name
    }

    /// 通り芯とレベルを、建物データの形にして渡す
    pub fn finish(
        self,
        layers: &[FloorLayer],
        storeys: &[Storey],
    ) -> Option<(Vec<GridLine>, Vec<GridLine>, Vec<Level>)> {
        let owners: Vec<usize> = (0..self.levels.len()).map(|i| self.owner(i, layers, storeys)).collect();
        let levels = self.levels.into_iter().zip(owners);
        let levels = levels.map(|(l, storey)| Some(Level { name: l.name, z: l.z?, storey }));
        Some((self.x?, self.y?, levels.collect::<Option<_>>()?))
    }

    /// レベルが属する階([`crate::Building::storey_levels`] の番号)。
    /// 層に入れたレベルと階の床の基準、それを基準にしたものはその階、ほかは高さで決める
    fn owner(&self, level: usize, layers: &[FloorLayer], storeys: &[Storey]) -> usize {
        let heights = reference_heights(layers, storeys);
        // 同じレベルを基準にした高さがいくつかあれば、レベルにいちばん近いもの。離れていれば、レベルはその階のものではない
        let of_level = |l: usize| {
            let from = |h: &Height| self.z(l).map_or(0.0, |z| (h.z.0 - z.0).abs());
            let based =
                heights.iter().enumerate().filter(|(_, h)| h.level == l && from(h) <= MAX_FLOOR_DEPTH);
            based.min_by(|a, b| from(a.1).total_cmp(&from(b.1))).map(|(i, _)| i)
        };
        let of_layer = |i: usize| heights.iter().position(|r| r.is(layers[i].reference()));
        let direct = |l: usize| {
            let layer = layers.iter().position(|layer| layer.levels.contains(&l));
            layer.map_or_else(|| of_level(l), of_layer)
        };
        std::iter::successors(Some(level), |&l| self.levels[l].base).find_map(direct).unwrap_or_else(|| {
            let z = |l: usize| self.z(l).map_or(0.0, |z| z.0);
            // 下にある、いちばん高い層
            let below =
                layers.iter().enumerate().flat_map(|(i, layer)| layer.levels.iter().map(move |&l| (i, z(l))));
            let below = below.filter(|(_, height)| *height <= z(level));
            below.max_by(|a, b| a.1.total_cmp(&b.1)).and_then(|(i, _)| of_layer(i)).unwrap_or(0)
        })
    }

    pub fn level(&self, name: &str) -> Result<Option<usize>, String> {
        let found = self.levels.iter().position(|l| l.name == name);
        if found.is_none() && !self.incomplete {
            let known: Vec<&str> = self.levels.iter().map(|l| l.name.as_str()).collect();
            return Err(format!("levels に \"{name}\" がありません({} のどれか)", known.join("、")));
        }
        Ok(found)
    }

    fn height(&self, name: &str, offset: f64) -> Result<Option<Height>, String> {
        let level = self.level(name)?;
        Ok(level.and_then(|level| Some(Height { level, z: Mm(self.z(level)?.0 + offset) })))
    }

    fn point(&self, [x, y]: [&str; 2], [dx, dy]: [f64; 2]) -> Result<Option<Point>, String> {
        // 通り芯の表に誤りがあれば、そちらで知らせてある
        let (Some(gx), Some(gy)) = (&self.x, &self.y) else { return Ok(None) };
        let find = |lines: &[GridLine], name: &str, which: &str| {
            let line = lines.iter().find(|l| l.label == name);
            line.map(|l| l.position.0).ok_or_else(|| format!("{which}通りに \"{name}\" がありません"))
        };
        Ok(Some(Point { x: Mm(find(gx, x, "X")? + dx), y: Mm(find(gy, y, "Y")? + dy) }))
    }
}

fn read_grid(g: &Table, key: &str) -> Option<Vec<GridLine>> {
    let t = g.table(key)?;
    let mut lines: Vec<GridLine> = Vec::new();
    for label in t.keys() {
        let item = t.optional(label)?;
        check_name(&t, label);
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

fn check_name(t: &Table, name: &str) {
    if name.trim().is_empty() {
        t.error(name, "空の名前は使えません");
    }
}

fn read_levels(t: &Table, incomplete: bool, places: &mut Places) -> Vec<Named> {
    let written = t.rows(places, |name, l| {
        check_name(t, name);
        Some((name.to_string(), read_level(l)))
    });
    let base = |i: usize| match written[i].1 {
        Some(Written::Base(name, _)) => written.iter().position(|(n, _)| n == name),
        _ => None,
    };
    let z = |i: usize| {
        let (mut at, mut sum) = (i, 0.0);
        // 基準をたどる回数がレベルの数を超えたら、循環している
        for _ in 0..written.len() {
            match written[at].1.as_ref()? {
                Written::Height(z) => return Some(Mm(sum + z.0)),
                Written::Base(name, offset) => {
                    sum += offset.0;
                    let Some(next) = base(at) else {
                        if at == i && !incomplete {
                            t.error(&written[i].0, format!("基準のレベル \"{name}\" が levels にありません"));
                        }
                        return None;
                    };
                    at = next;
                }
            }
        }
        t.error(&written[i].0, "base をたどると元のレベルに戻り、高さが決まりません");
        None
    };
    let levels: Vec<(Option<usize>, Option<Mm>)> = (0..written.len()).map(|i| (base(i), z(i))).collect();
    let named = |((name, _), (base, z)): ((String, _), _)| Named { name, base, z };
    written.into_iter().zip(levels).map(named).collect()
}

fn read_level<'a>(l: &Table<'a>) -> Option<Written<'a>> {
    match (l.has("height"), l.has("base")) {
        (true, false) => Some(Written::Height(Mm(l.number("height", -20_000.0..=20_000.0)?))),
        (false, true) => {
            let (base, offset) = (l.string("base"), l.number("offset", -20_000.0..=20_000.0));
            Some(Written::Base(base?, Mm(offset?)))
        }
        _ => {
            l.ignore_rest();
            l.error_here(
                "設計GLからの高さ height か、基準のレベル base とそこからのずれ offset の、どちらかで書いてください",
            );
            None
        }
    }
}

/// 名前と、そこからのずれ
type Anchor<'a, const N: usize> = ([&'a str; N], [f64; N]);

/// 名前だけの書き方と、ずれも書く { } の書き方の、見本
struct Form {
    /// { } の中で名前を書く項目
    key: &'static str,
    plain: &'static str,
    shifted: &'static str,
}

const POINT: Form =
    Form { key: "at", plain: "[\"X1\", \"Y1\"]", shifted: "{ at = [\"X1\", \"Y1\"], offset = [455, 0] }" };
const END: Form = Form {
    key: "at",
    plain: "[\"X1\", \"Y1\", \"1FL\"]",
    shifted: "{ at = [\"X1\", \"Y1\", \"1FL\"], offset = [455, 0, 0] }",
};
const HEIGHT: Form = Form { key: "level", plain: "\"1FL\"", shifted: "{ level = \"1FL\", offset = -300 }" };

impl Form {
    fn mistake(&self, t: &Table, key: &str, value: &Value) {
        let message = format!("{} か {} のように書いてください", self.plain, self.shifted);
        t.error_at(key, value.span(), message);
    }

    fn names<'a, const N: usize>(&self, t: &Table<'a>, key: &str, value: &'a Value) -> Option<[&'a str; N]> {
        let names: Option<Vec<&str>> = match value.as_array() {
            Some(a) if self.key == "at" => a.iter().map(Value::as_str).collect(),
            None if self.key == "level" => value.as_str().map(|s| vec![s]),
            _ => None,
        };
        let names = names.and_then(|n| n.try_into().ok());
        if names.is_none() {
            self.mistake(t, key, value);
        }
        names
    }

    /// 名前とずれの { }
    fn shifted<'a, const N: usize>(&self, t: &Table<'a>) -> Option<Anchor<'a, N>> {
        let names = t.required(self.key).and_then(|item| match item.as_value() {
            Some(v) => self.names(t, self.key, v),
            None => {
                t.error(self.key, format!("{} のように書いてください", self.plain));
                None
            }
        });
        // 高さのずれは1つなので、配列にしない
        let offset = match self.key {
            "level" if t.has("offset") => t.number("offset", -MAX_OFFSET..=MAX_OFFSET).map(|v| [v; N]),
            _ => t.offsets("offset"),
        };
        t.finish();
        Some((names?, offset?))
    }
}

impl<'a> Table<'a> {
    /// 向きごとのずれ mm。書かれていなければ 0
    fn offsets<const N: usize>(&self, key: &str) -> Option<[f64; N]> {
        let Some(item) = self.optional(key) else { return Some([0.0; N]) };
        let Some(array) = item.as_array().filter(|a| a.len() == N) else {
            let form = if N == 2 {
                "[455, 0] のように X、Y"
            } else {
                "[455, 0, -300] のように X、Y、高さ"
            };
            self.error(key, format!("{form} の向きのずれを mm で書いてください"));
            return None;
        };
        let read = |v| self.check_number(key, number(Some(v)), &(-MAX_OFFSET..=MAX_OFFSET));
        array.iter().map(read).collect::<Option<Vec<f64>>>()?.try_into().ok()
    }

    /// 部材全体のずれ
    pub fn shift(&self, key: &str) -> Option<Shift> {
        self.offsets(key).map(Shift)
    }

    fn anchor<const N: usize>(&self, key: &str, form: &Form) -> Option<Anchor<'a, N>> {
        let item = self.required(key)?;
        match item.as_value().filter(|v| !v.is_inline_table()) {
            Some(value) => Some((form.names(self, key, value)?, [0.0; N])),
            None => form.shifted(&self.optional_table(key)?),
        }
    }

    /// 誤りがあれば知らせて None にする
    pub fn found<T>(&self, key: &str, result: Result<Option<T>, String>) -> Option<T> {
        result.unwrap_or_else(|m| {
            self.error(key, m);
            None
        })
    }

    pub fn height(&self, key: &str, frame: &Frame) -> Option<Height> {
        let ([name], [offset]) = self.anchor(key, &HEIGHT)?;
        self.found(key, frame.height(name, offset))
    }

    /// レベルの名前だけを書く項目
    pub fn level(&self, key: &str, frame: &Frame) -> Option<usize> {
        let name = self.string(key)?;
        self.found(key, frame.level(name))
    }

    pub fn point(&self, key: &str, frame: &Frame) -> Option<Point> {
        let (names, offset) = self.anchor(key, &POINT)?;
        self.found(key, frame.point(names, offset))
    }

    /// 平面の位置と高さ
    pub fn end(&self, key: &str, frame: &Frame) -> Option<End> {
        let ([x, y, level], [dx, dy, dz]) = self.anchor(key, &END)?;
        let at = self.found(key, frame.point([x, y], [dx, dy]));
        let height = self.found(key, frame.height(level, dz));
        Some(End { at: at?, height: height? })
    }

    /// 平面の位置と高さの並び
    pub fn ends(&self, key: &str, frame: &Frame) -> Option<Vec<End>> {
        let Some(array) = self.required(key)?.as_array() else {
            self.error(
                key,
                "[[\"X1\", \"Y1\", \"1FL\"], [\"X5\", \"Y1\", \"1FL\"], …] のように位置を並べてください",
            );
            return None;
        };
        let read = |(i, value): (usize, &'a Value)| {
            let ([x, y, level], [dx, dy, dz]) = match self.element(key, i, value) {
                Some(t) => END.shifted(&t)?,
                None => (END.names(self, key, value)?, [0.0; 3]),
            };
            let told = |m: String| self.error_at(key, value.span(), m);
            let at = frame.point([x, y], [dx, dy]).unwrap_or_else(|m| {
                told(m);
                None
            });
            let height = frame.height(level, dz).unwrap_or_else(|m| {
                told(m);
                None
            });
            Some(End { at: at?, height: height? })
        };
        array.iter().enumerate().map(read).collect()
    }

    /// 平面の位置の並び
    pub fn points(&self, key: &str, frame: &Frame) -> Option<Vec<Point>> {
        let Some(array) = self.required(key)?.as_array() else {
            self.error(key, "[[\"X1\", \"Y1\"], [\"X5\", \"Y1\"], …] のように位置を並べてください");
            return None;
        };
        let read = |(i, value): (usize, &'a Value)| {
            let (names, offset) = match self.element(key, i, value) {
                Some(t) => POINT.shifted(&t)?,
                None => (POINT.names(self, key, value)?, [0.0; 2]),
            };
            frame.point(names, offset).unwrap_or_else(|m| {
                self.error_at(key, value.span(), m);
                None
            })
        };
        array.iter().enumerate().map(read).collect()
    }
}

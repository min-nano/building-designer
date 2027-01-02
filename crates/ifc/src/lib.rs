//! IFC2x3 Coordination View 2.0 の書き出し。
//!
//! 部材の番号(GUID)は、物件の id と部材の ID から決める。同じ部材は何度書き出しても同じ番号になり、
//! 作図ソフトの側で前回との対応が取れる。

mod step;

use bd_model::shape::{Bar, Kind, Vec3, add, bars, cross, length, sub, unit, wall_frame};
use bd_model::trim::EndCut;
use bd_model::{Building, SectionShape, area};
use std::collections::BTreeMap;
use step::{Lines, Ref, list, real, reals, text};
use uuid::Uuid;

/// このプログラムが作る番号の名前空間
const NAMESPACE: Uuid = Uuid::from_u128(0x6d2c_90a4_41f7_4c0e_9b53_7f2a_85d1_0e36);

/// 床版の厚さ mm。床の構成は入力にないため、作図の目安として固定値で書く。
const SLAB_THICKNESS: f64 = 28.0;

const Z: Vec3 = [0.0, 0.0, 1.0];

/// 書き出しの日時。このクレートは時計を読まないので、呼び出し側が渡す。
#[derive(Debug, Clone, Copy)]
pub struct Timestamp {
    /// 1970-01-01T00:00:00Z からの秒
    pub unix_seconds: i64,
}

impl Timestamp {
    /// `2026-12-22T06:00:00`(UTC)
    fn iso(self) -> String {
        let (days, rest) = (self.unix_seconds.div_euclid(86_400), self.unix_seconds.rem_euclid(86_400));
        // 3月始まりの暦で日付に直す
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60)
    }
}

/// IFC の 22 文字の番号
fn guid(namespace: Uuid, key: &str) -> String {
    const ALPHABET: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let v = Uuid::new_v5(&namespace, key.as_bytes()).as_u128();
    (0..22).rev().map(|i| char::from(ALPHABET[(v >> (6 * i)) as usize & 63])).collect()
}

struct Writer {
    lines: Lines,
    ids: Uuid,
    owner: Ref,
    context: Ref,
    /// 部材の種類(名前 → 種類の行と、それを使う部材)
    types: BTreeMap<String, (Ref, Vec<Ref>)>,
    /// 階ごとの部材
    contained: Vec<Vec<Ref>>,
    storey_placement: Vec<Ref>,
    /// 階の名前と高さ。床の基準のレベルから付ける
    storeys: Vec<(String, f64)>,
}

impl Writer {
    fn guid(&self, key: &str) -> String {
        format!("'{}'", guid(self.ids, key))
    }

    fn axis(&mut self, at: Vec3, axis: Vec3, x: Vec3) -> Ref {
        let p = self.lines.push(format!("IFCCARTESIANPOINT({})", reals(&at)));
        let a = self.lines.push(format!("IFCDIRECTION({})", reals(&axis)));
        let r = self.lines.push(format!("IFCDIRECTION({})", reals(&x)));
        self.lines.push(format!("IFCAXIS2PLACEMENT3D({p},{a},{r})"))
    }

    fn placement(&mut self, parent: Option<Ref>, at: Vec3, axis: Vec3, x: Vec3) -> Ref {
        let a = self.axis(at, axis, x);
        let parent = parent.map_or("$".into(), |p| p.to_string());
        self.lines.push(format!("IFCLOCALPLACEMENT({parent},{a})"))
    }

    /// 階の高さを基準にした配置
    fn in_storey(&mut self, storey: usize, at: Vec3, axis: Vec3, x: Vec3) -> Ref {
        let at = [at[0], at[1], at[2] - self.storeys[storey].1];
        self.placement(Some(self.storey_placement[storey]), at, axis, x)
    }

    fn polyline(&mut self, points: &[Vec<f64>]) -> Ref {
        let p: Vec<Ref> =
            points.iter().map(|p| self.lines.push(format!("IFCCARTESIANPOINT({})", reals(p)))).collect();
        self.lines.push(format!("IFCPOLYLINE({})", list(&p)))
    }

    fn rectangle(&mut self, x: f64, y: f64) -> Ref {
        let p = self.lines.push("IFCCARTESIANPOINT((0.0,0.0))");
        let a = self.lines.push(format!("IFCAXIS2PLACEMENT2D({p},$)"));
        self.lines.push(format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,{a},{},{})", real(x), real(y)))
    }

    fn circle(&mut self, diameter: f64) -> Ref {
        let p = self.lines.push("IFCCARTESIANPOINT((0.0,0.0))");
        let a = self.lines.push(format!("IFCAXIS2PLACEMENT2D({p},$)"));
        self.lines.push(format!("IFCCIRCLEPROFILEDEF(.AREA.,$,{a},{})", real(diameter / 2.0)))
    }

    fn polygon(&mut self, points: &[[f64; 2]]) -> Ref {
        let mut p: Vec<Vec<f64>> = points.iter().map(|p| p.to_vec()).collect();
        p.extend(p.first().cloned());
        let curve = self.polyline(&p);
        self.lines.push(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,{curve})"))
    }

    /// 断面を局所座標の +Z へ押し出した立体
    fn solid(&mut self, profile: Ref, from_z: f64, depth: f64) -> Ref {
        let a = self.axis([0.0, 0.0, from_z], Z, [1.0, 0.0, 0.0]);
        let d = self.lines.push(format!("IFCDIRECTION({})", reals(&Z)));
        let s = self.lines.push(format!("IFCEXTRUDEDAREASOLID({profile},{a},{d},{})", real(depth)));
        self.body("SweptSolid", s)
    }

    fn body(&mut self, kind: &str, solid: Ref) -> Ref {
        let r =
            self.lines.push(format!("IFCSHAPEREPRESENTATION({},'Body','{kind}',({solid}))", self.context));
        self.lines.push(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({r}))"))
    }

    /// 長さ `len` の線材。斜めに切る端は、切り口がすべて入る長さまで押し出してから、平面で切り落とす
    fn stick(&mut self, profile: Ref, len: f64, [width, depth]: [f64; 2], cuts: &[Vec<EndCut>; 2]) -> Ref {
        if cuts.iter().all(Vec::is_empty) {
            return self.solid(profile, 0.0, len);
        }
        let reach = |c: &EndCut| c.offset + (c.slope[0].abs() * width + c.slope[1].abs() * depth) / 2.0;
        let extra = cuts.each_ref().map(|c| c.iter().map(reach).reduce(f64::min).unwrap_or(0.0));
        let a = self.axis([0.0, 0.0, -extra[0]], Z, [1.0, 0.0, 0.0]);
        let d = self.lines.push(format!("IFCDIRECTION({})", reals(&Z)));
        let whole = real(len + extra[0] + extra[1]);
        let mut solid = self.lines.push(format!("IFCEXTRUDEDAREASOLID({profile},{a},{d},{whole})"));
        for (end, sign) in [(0, -1.0), (1, 1.0)] {
            // 材軸に直交する面は、押し出す長さで済む
            for c in cuts[end].iter().filter(|c| c.slope != [0.0; 2]) {
                let at = if end == 1 { len + c.offset } else { -c.offset };
                // 外へ向く法線と、面の中の向き
                let normal = unit([-c.slope[0], -c.slope[1], sign]);
                let x = unit(cross(normal, [0.0, 1.0, 0.0]));
                let axis = self.axis([0.0, 0.0, at], normal, x);
                let plane = self.lines.push(format!("IFCPLANE({axis})"));
                // .F. は、法線の向く側を占める半空間
                let half = self.lines.push(format!("IFCHALFSPACESOLID({plane},.F.)"));
                solid = self.lines.push(format!("IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,{solid},{half})"));
            }
        }
        self.body("Clipping", solid)
    }

    /// 部材を1つ書き、階と種類に結び付ける。
    fn element(&mut self, e: Element) {
        let guid = self.guid(&e.key);
        let object_type = e.object_type.map_or("$".into(), text);
        let head = format!(
            "{}({guid},{},{},$,{object_type},{},{},{}",
            e.class,
            self.owner,
            text(&e.name),
            e.placement,
            e.shape,
            text(&e.tag)
        );
        let element = self.lines.push(if e.class == "IFCSLAB" {
            format!("{head},.FLOOR.)")
        } else {
            format!("{head})")
        });
        self.contained[e.storey].push(element);

        let owner = self.owner;
        let type_guid = self.guid(&format!("type/{}", e.type_name));
        let lines = &mut self.lines;
        let (_, users) = self.types.entry(e.type_name.clone()).or_insert_with(|| {
            let t = lines.push(format!(
                "{}TYPE({type_guid},{owner},{},$,$,$,$,$,$,.{}.)",
                e.class,
                text(&e.type_name),
                e.predefined
            ));
            (t, Vec::new())
        });
        users.push(element);

        if !e.properties.is_empty() {
            let props: Vec<Ref> = e
                .properties
                .iter()
                .map(|(k, v)| self.lines.push(format!("IFCPROPERTYSINGLEVALUE({},$,{v},$)", text(k))))
                .collect();
            let (set, rel) =
                (self.guid(&format!("{}/pset", e.key)), self.guid(&format!("{}/pset-rel", e.key)));
            let set = self.lines.push(format!(
                "IFCPROPERTYSET({set},{owner},'JPPset_TimberFrameDimension',$,{})",
                list(&props)
            ));
            self.lines.push(format!("IFCRELDEFINESBYPROPERTIES({rel},{owner},$,$,({element}),{set})"));
        }
    }
}

struct Element {
    key: String,
    class: &'static str,
    name: String,
    object_type: Option<&'static str>,
    type_name: String,
    predefined: &'static str,
    tag: String,
    storey: usize,
    placement: Ref,
    shape: Ref,
    properties: Vec<(&'static str, String)>,
}

/// 多角形を半平面 `n·p <= c` で切る
fn clip(p: &[[f64; 2]], n: [f64; 2], c: f64) -> Vec<[f64; 2]> {
    let d = |q: [f64; 2]| n[0] * q[0] + n[1] * q[1] - c;
    let mut out = Vec::new();
    for (i, &a) in p.iter().enumerate() {
        let b = p[(i + 1) % p.len()];
        let (da, db) = (d(a), d(b));
        if da <= 0.0 {
            out.push(a);
        }
        if da * db < 0.0 {
            let t = da / (da - db);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

pub fn write(b: &Building, now: Timestamp) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut l = Lines::default();
    let person = l.push("IFCPERSON($,$,'-',$,$,$,$,$)");
    let org = l.push(format!("IFCORGANIZATION($,{},$,$,$)", text("みんなの建築設計")));
    let po = l.push(format!("IFCPERSONANDORGANIZATION({person},{org},$)"));
    let app = l.push(format!(
        "IFCAPPLICATION({org},'{version}',{},'min-nano-building-designer')",
        text("みんなの建築設計")
    ));
    let t = now.unix_seconds;
    let owner = l.push(format!("IFCOWNERHISTORY({po},{app},$,.ADDED.,$,$,$,{t})"));
    let units: Vec<Ref> = [
        "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)",
        "IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)",
        "IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)",
        "IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)",
    ]
    .iter()
    .map(|u| l.push(u))
    .collect();
    let units = l.push(format!("IFCUNITASSIGNMENT({})", list(&units)));

    let mut w = Writer {
        lines: l,
        ids: Uuid::new_v5(&NAMESPACE, b.id.as_bytes()),
        owner,
        context: owner, // すぐ下で置き換える
        types: BTreeMap::new(),
        contained: vec![Vec::new(); b.storey_levels().len()],
        storey_placement: Vec::new(),
        storeys: b.storey_levels().into_iter().map(|l| (l.name, l.z.0)).collect(),
    };
    let x = [1.0, 0.0, 0.0];
    let world = w.axis([0.0; 3], Z, x);
    let root = w.lines.push(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.0E-5,{world},$)"));
    w.context = w.lines.push(format!(
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,{root},$,.MODEL_VIEW.,$)"
    ));

    let project = w.guid("project");
    let project =
        w.lines.push(format!("IFCPROJECT({project},{owner},{},$,$,$,$,({root}),{units})", text(&b.name)));
    let site_at = w.placement(None, [0.0; 3], Z, x);
    let site = w.guid("site");
    let site = w.lines.push(format!("IFCSITE({site},{owner},$,$,$,{site_at},$,$,.ELEMENT.,$,$,$,$,$)"));
    let building_at = w.placement(Some(site_at), [0.0; 3], Z, x);
    let building = w.guid("building");
    let building = w.lines.push(format!(
        "IFCBUILDING({building},{owner},{},$,$,{building_at},$,$,.ELEMENT.,$,$,$)",
        text(&b.name)
    ));

    let mut storeys = Vec::new();
    for (name, z) in w.storeys.clone() {
        let at = w.placement(Some(building_at), [0.0, 0.0, z], Z, x);
        w.storey_placement.push(at);
        let id = w.guid(&format!("storey/{name}"));
        storeys.push(w.lines.push(format!(
            "IFCBUILDINGSTOREY({id},{owner},{},$,$,{at},$,$,.ELEMENT.,{})",
            text(&name),
            real(z)
        )));
    }
    for (key, parent, children) in [
        ("site", project, vec![site]),
        ("building", site, vec![building]),
        ("storeys", building, storeys.clone()),
    ] {
        let id = w.guid(&format!("aggregate/{key}"));
        w.lines.push(format!("IFCRELAGGREGATES({id},{owner},$,$,{parent},{})", list(&children)));
    }

    grid(&mut w, b, root);
    slabs(&mut w, b);
    let bars = bars(b);
    for bar in &bars {
        let same = bars.iter().filter(|o| o.item == bar.item && o.kind == bar.kind).count();
        member(&mut w, b, bar, same > 1);
    }

    for (i, storey) in storeys.iter().enumerate() {
        if !w.contained[i].is_empty() {
            let id = w.guid(&format!("contained/{}", w.storeys[i].0));
            let members = list(&w.contained[i]);
            w.lines.push(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE({id},{owner},$,$,{members},{storey})"));
        }
    }
    for (name, (kind, users)) in std::mem::take(&mut w.types) {
        let id = w.guid(&format!("type-rel/{name}"));
        w.lines.push(format!("IFCRELDEFINESBYTYPE({id},{owner},$,$,{},{kind})", list(&users)));
    }

    let system = text(&format!("みんなの建築設計 {version}"));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');\n\
         FILE_NAME({},'{}',(''),(''),'min-nano building-designer {version}',{system},'');\n\
         FILE_SCHEMA(('IFC2X3'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        text(&format!("{}.ifc", b.name)),
        now.iso(),
        w.lines.into_text()
    )
}

/// 通り芯。建物の外へ 1 m 延ばして描く。
fn grid(w: &mut Writer, b: &Building, context: Ref) {
    const MARGIN: f64 = 1_000.0;
    let range = |g: &[bd_model::GridLine]| {
        let at = |l: Option<&bd_model::GridLine>| l.map_or(0.0, |l| l.position.0);
        (at(g.first()) - MARGIN, at(g.last()) + MARGIN)
    };
    let ((x0, x1), (y0, y1)) = (range(&b.grid_x), range(&b.grid_y));
    let mut curves = Vec::new();
    let mut axes = [Vec::new(), Vec::new()];
    let lines = b
        .grid_x
        .iter()
        .map(|l| (0, l, [[l.position.0, y0], [l.position.0, y1]]))
        .chain(b.grid_y.iter().map(|l| (1, l, [[x0, l.position.0], [x1, l.position.0]])));
    for (which, line, ends) in lines {
        let curve = w.polyline(&ends.map(|e| e.to_vec()));
        curves.push(curve);
        axes[which].push(w.lines.push(format!("IFCGRIDAXIS({},{curve},.T.)", text(&line.label))));
    }
    let set = w.lines.push(format!("IFCGEOMETRICCURVESET({})", list(&curves)));
    let rep =
        w.lines.push(format!("IFCSHAPEREPRESENTATION({context},'FootPrint','GeometricCurveSet',({set}))"));
    let shape = w.lines.push(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({rep}))"));
    let at = w.placement(Some(w.storey_placement[0]), [0.0; 3], Z, [1.0, 0.0, 0.0]);
    let (id, owner) = (w.guid("grid"), w.owner);
    let grid = w.lines.push(format!(
        "IFCGRID({id},{owner},{},$,$,{at},{shape},{},{},$)",
        text("通り芯"),
        list(&axes[0]),
        list(&axes[1])
    ));
    w.contained[0].push(grid);
}

/// 床版。下端を横架材の天端に合わせる。小屋梁面(下屋を含む)には作らない。
fn slabs(w: &mut Writer, b: &Building) {
    let parts = b.floors.iter().flat_map(|f| b.floor_parts(f).into_iter().enumerate().map(move |p| (f, p)));
    for (floor, (part, outline)) in parts.filter(|(_, (_, outline))| area(outline).0 > 0.0) {
        let storey = b.storey_of(floor.height);
        let points: Vec<[f64; 2]> = outline.iter().map(|p| [p.x.0, p.y.0]).collect();
        let profile = w.polygon(&points);
        let shape = w.solid(profile, 0.0, SLAB_THICKNESS);
        let placement = w.in_storey(storey, [0.0, 0.0, floor.height.z.0], Z, [1.0, 0.0, 0.0]);
        w.element(Element {
            // 1枚の面の床がいくつかに分かれたら、2つめから番号を付ける。id には / も使えるので、ほかの床と同じにならないように別の頭にする
            key: if part == 0 {
                format!("floors/{}", floor.id)
            } else {
                format!("floor-parts/{}/{}", part + 1, floor.id)
            },
            class: "IFCSLAB",
            name: format!("床版:{}_{}", w.storeys[storey].0, floor.id),
            object_type: None,
            type_name: "床版".into(),
            predefined: "FLOOR",
            tag: floor.id.clone(),
            storey,
            placement,
            shape,
            properties: Vec::new(),
        });
    }
}

/// `double` は、同じ要素に同じ種類の部品がほかにもあること
fn member(w: &mut Writer, b: &Building, bar: &Bar, double: bool) {
    let storey = w.storeys[bar.storey].0.clone();
    let id = &bar.id;
    let no = format!("{storey}_{id}");
    let axis = unit(sub(bar.end, bar.start));
    let len = length(sub(bar.end, bar.start));
    let section =
        bar.section.as_ref().map_or_else(|| format!("{}×{}", bar.width, bar.depth), |s| s.shape.label());
    let dimension = |end: Option<&str>| {
        let mut p = vec![
            ("Width", format!("IFCPOSITIVELENGTHMEASURE({})", real(bar.width))),
            ("Height", format!("IFCPOSITIVELENGTHMEASURE({})", real(bar.depth))),
            ("StartingStorey", format!("IFCLABEL({})", text(&storey))),
        ];
        p.extend(end.map(|e| ("EndStorey", format!("IFCLABEL({})", text(e)))));
        p
    };
    let wall = || b.walls.iter().find(|w| w.id == *id);
    let mut e = Element {
        key: format!("{}/{id}", bar.table),
        class: "IFCBEAM",
        name: String::new(),
        object_type: None,
        type_name: String::new(),
        predefined: "BEAM",
        tag: id.clone(),
        storey: bar.storey,
        placement: w.owner,
        shape: w.owner,
        properties: Vec::new(),
    };
    match bar.kind {
        Kind::Column | Kind::Beam | Kind::Diagonal => {
            let profile = match bar.section.as_ref().map(|s| s.shape) {
                Some(SectionShape::Circle { diameter }) => w.circle(diameter.0),
                Some(SectionShape::Rectangle { .. }) | None => w.rectangle(bar.width, bar.depth),
            };
            e.shape = w.stick(profile, len, [bar.width, bar.depth], &bar.cuts);
            e.placement = w.in_storey(bar.storey, bar.start, axis, cross(bar.up, axis));
            let role = bar.name;
            if bar.kind == Kind::Beam {
                e.name = format!("木梁:{role}:{no}");
                e.type_name = format!("木梁:{role}:{section}");
                e.properties = dimension(None);
            } else {
                let column = bar.kind == Kind::Column;
                (e.class, e.predefined) =
                    if column { ("IFCCOLUMN", "COLUMN") } else { ("IFCMEMBER", "BRACE") };
                e.name = format!("{role}:{no}");
                e.type_name = format!("木{role}:{section}");
                let top = b.members.iter().find(|m| m.id == *id).map(|m| b.storey_of(m.low_high()[1].height));
                e.properties = dimension(top.map(|i| w.storeys[i].0.clone()).as_deref());
            }
        }
        Kind::Panel => {
            let Some(wall) = wall() else { return };
            let f = wall_frame(b, wall);
            // 屋外側と屋内側を、壁芯からの向きで見分ける
            let outside = dot(sub(bar.start, [wall.from.x.0, wall.from.y.0, 0.0]), f.outward) > 0.0;
            let normal = if outside { f.outward } else { f.outward.map(|v| -v) };
            let half = len / 2.0;
            let profile = w.polygon(&[[-half, 0.0], [half, 0.0], [half, bar.depth], [-half, bar.depth]]);
            e.shape = w.solid(profile, -bar.width / 2.0, bar.width);
            let bottom = add(add(bar.start, axis, half), Z, -bar.depth / 2.0);
            e.placement = w.in_storey(bar.storey, bottom, normal, cross(Z, normal));
            // 柱で分かれる面材は、2枚目から番号を足して見分ける
            if bar.part > 0 {
                e.key = format!("{}/part-{}", e.key, bar.part);
            }
            e.class = "IFCWALL";
            e.predefined = "NOTDEFINED";
            e.object_type = Some("STANDARD");
            let spec = b.wall_spec(&wall.spec).map_or(String::new(), |s| s.element.name());
            (e.name, e.type_name) = if bar.name.is_empty() {
                (format!("面材:{no}_{}", if outside { 1 } else { 2 }), format!("面材:{spec}"))
            } else {
                // 軸組の中の壁は、どちらの面でもない
                (format!("{}:{no}", bar.name), format!("{}:{spec}", bar.name))
            };
        }
        Kind::Brace => {
            let Some(wall) = wall() else { return };
            let f = wall_frame(b, wall);
            if bar.section.is_some() {
                // 鉄筋は、角から角までの丸い棒のままにする
                let profile = w.circle(bar.width);
                e.shape = w.stick(profile, len, [bar.width, bar.depth], &bar.cuts);
                e.placement = w.in_storey(bar.storey, bar.start, axis, cross(bar.up, axis));
            } else {
                let origin = [wall.from.x.0, wall.from.y.0, 0.0];
                let flat = |p: Vec3| [dot(sub(p, origin), f.along), p[2]];
                // 端を柱と横架材の内面で切り落とす
                let (s, t) = (add(bar.start, axis, -bar.depth), add(bar.end, axis, bar.depth));
                let h = bar.depth / 2.0;
                let strip =
                    [add(s, bar.up, -h), add(t, bar.up, -h), add(t, bar.up, h), add(s, bar.up, h)].map(flat);
                let mut shape = strip.to_vec();
                for (n, c) in [
                    ([-1.0, 0.0], -f.inner[0]),
                    ([1.0, 0.0], f.inner[1]),
                    ([0.0, -1.0], -f.z[0]),
                    ([0.0, 1.0], f.z[1]),
                ] {
                    shape = clip(&shape, n, c);
                }
                let y = cross(f.outward, axis);
                let local: Vec<[f64; 2]> = shape
                    .iter()
                    .map(|p| {
                        let v = sub(add(add(origin, f.along, p[0]), Z, p[1]), bar.start);
                        [dot(v, axis), dot(v, y)]
                    })
                    .collect();
                let profile = w.polygon(&local);
                e.shape = w.solid(profile, -bar.width / 2.0, bar.width);
                e.placement = w.in_storey(bar.storey, bar.start, f.outward, axis);
            }
            let foot_at_from = dot(axis, f.along) > 0.0;
            e.key = format!("{}/brace-{}", e.key, if foot_at_from { "from" } else { "to" });
            e.class = "IFCMEMBER";
            e.predefined = "BRACE";
            // たすき掛けは同じ名前の2本にする
            e.name = format!("{}:{no}", if double { "筋かいダブル" } else { "筋かい" });
            e.type_name = format!("筋かい({section})");
            e.properties = dimension(None);
        }
        Kind::Device => {
            let profile = w.rectangle(bar.width, bar.depth);
            e.shape = w.stick(profile, len, [bar.width, bar.depth], &bar.cuts);
            e.placement = w.in_storey(bar.storey, bar.start, axis, cross(bar.up, axis));
            e.key = format!("{}/part-{}", e.key, bar.part);
            e.class = "IFCMEMBER";
            e.predefined = "NOTDEFINED";
            e.name = format!("{}:{no}", bar.name);
            e.type_name = format!("{}({section})", bar.name);
            e.properties = dimension(None);
        }
        Kind::Slab => return,
    }
    w.element(e);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let iso = |s| Timestamp { unix_seconds: s }.iso();
        assert_eq!(iso(0), "1970-01-01T00:00:00");
        assert_eq!(iso(1_709_164_799), "2024-02-28T23:59:59");
        assert_eq!(iso(1_709_164_800), "2024-02-29T00:00:00");
        assert_eq!(iso(1_798_761_599), "2026-12-31T23:59:59");
    }

    #[test]
    fn guid_is_stable_and_well_formed() {
        let ns = Uuid::new_v5(&NAMESPACE, b"a");
        let g = guid(ns, "members/C1");
        assert_eq!(g, guid(ns, "members/C1"));
        assert_eq!(g.len(), 22);
        assert!(g.as_bytes()[0] < b'4');
        assert_ne!(g, guid(ns, "members/C2"));
    }

    #[test]
    fn clips_a_corner() {
        let square = [[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
        assert_eq!(clip(&square, [1.0, 0.0], 1.0), [[0., 0.], [1., 0.], [1., 2.], [0., 2.]]);
    }
}

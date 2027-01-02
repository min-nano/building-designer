// Rust の crates/api が返す JSON の型
export type Files = Record<string, string>;
/** 物件1件の入力。entry は最初に読むファイルの名前 */
export interface Input { entry: string; texts: Files }
export type Vec3 = [number, number, number];
export type Kind = 'column' | 'beam' | 'diagonal' | 'panel' | 'brace' | 'device' | 'slab';

export interface Diagnostic { file: string; line: number; message: string }
export interface Stop { file: string; line: number; item: string; message: string }
export interface Bar {
  /** 入力での場所(例 "members.C1") */
  item: string;
  /** 書かれたファイルと行、その中での場所 */
  file: string; line: number; path: string[];
  table: 'members' | 'walls'; id: string; kind: Kind; name: string; storey: number;
  start: Vec3; end: Vec3; width: number; depth: number; up: Vec3;
  /** 線材と鉄筋の筋かいの断面。width と depth は、これを囲む長方形。壁のほかの部品では null */
  section: Section | null;
  /** start と end の端を斜めに切る面。断面の中心から side、up へ (x, y) 離れた所で、材が offset + slope・(x, y) だけ外へ延びる */
  cuts: [EndCut[], EndCut[]];
}
export interface EndCut { offset: number; slope: [number, number] }
/** 入力した線材の断面。線材の section はこの id を指す */
export type Section = { id: string } & ({ shape: 'rectangle'; width: number; depth: number } | { shape: 'circle'; diameter: number });
export interface Source { title: string; checked_on: string; unverified: string }
export interface Step {
  /** 階ごとに同じ式で求める段の、階(1から)。題名には階が入らない */
  storey: number | null;
  /** 建物より階数の少ない側端部分に使う段の、みなす階数 */
  as_storeys: number | null;
  id: string; title: string; formula: string; substitution: string; value: number; result: string; source: Source;
}
/** 使った壁の仕様 */
export interface WallSpec { symbol: string; spec: string; multiplier: number | null; /** 柱の条件ごとの行に分けるときの、短い名前と印 */ heading: { title: string; mark: string } | null; /** multiplier が null のときの、柱の条件ごとの式 */ variants: { condition: string; formula: string }[]; source: Source }
/** 役割と荷重が同じ面の集まり。weight は固定荷重と地震用の積載を合わせた kN/m² */
export interface SurfaceLoad { role: string; dead: string[]; live: string | null; weight: number; ids: string[] }
/** 壁の向き。斜めなら、X軸からの角度(左回りが正、度) */
export type Bearing = 'x' | 'y' | number;
export interface WallRow {
  id: string; symbol: string; direction: Bearing; length_mm: number; multiplier: number; reduction: { symbol: string; factor: number; reason: string } | null;
}
/** 同じ要素が重なっている区間。quantity は壁に沿う向きの壁量で、斜めの壁では集計する前の値 */
export interface Segment {
  direction: Bearing; line: string; ends: [string, string]; span: [number, number]; position: number;
  walls: string[]; symbols: string[]; sum: number; multiplier: number; /** 倍率を配置から求めた壁があるときの式 */ formula: string | null; combination: string | null; quantity: number;
  /** X方向と Y方向に数える壁量 */
  counted: [number, number];
}
export interface WallLine {
  direction: 'x' | 'y'; label: string; position: number; slant: { angle: number; share: number } | null;
  groups: { multiplier: number; formula: string | null; length_cm: number }[]; quantity: number;
}
export interface Judgement {
  storey: number; direction: 'x' | 'y'; seismic: number; wind: number; required: number; existing: number; slanted: number;
  sufficiency: number | null; sufficiency_text: string; ok: boolean;
}
/** 柱1本の、1つの階の小径の検討。長さは mm */
export interface ColumnCheck {
  column: string; at: [string, string]; section: Section; material: [string, number] | null;
  /** 負担する床面積 m²。外周の柱かは、床を柱ごとに割り振ったときだけ */
  load_area: number | null; is_outer: boolean | null;
  /** length はその向きの横架材の間の距離。required は必要な小径で、告示の算定式だけ。allowable は負担できる床面積 m²。is_stocky は有効細長比の判定。is_enough は小径か床面積の判定で、面材の耐力壁が付いて検討を要しない向きでは null */
  checks: { direction: 'x' | 'y'; size: number; length: number; required: number | null; slenderness: number; is_stocky: boolean; allowable: number | null; is_enough: boolean | null; ok: boolean }[]; ok: boolean;
}
export type ColumnMethod = 'formula' | 'buckling';
/** 柱の小径の検討 */
export interface Columns {
  method: ColumnMethod; load_area: number | null; steps: Step[]; rules: { symbol: string; formula: string; source: Source }[];
  storeys: [ColumnCheck[], ColumnCheck[]]; undecided: Stop[]; assumptions: string[]; ok: boolean;
}
/** 平面の端から 1/4 の側端部分 */
export interface BalanceSide {
  /** 端に一番近い通りの名前を借りた呼び方。X1側 など */
  name: string; area: number; as_storeys: number | null; per_area: number; required: number;
}
/** 値の組は sides の順 */
export interface BalanceCheck {
  is_uncapped: boolean; existing: [number, number]; sufficiency_text: [string, string]; ratio_text: string; ok: boolean;
}
/** 階と方向ごとの壁の配置(四分割法) */
export interface Balance {
  storey: number; direction: 'x' | 'y'; sides: [BalanceSide, BalanceSide]; checks: BalanceCheck[]; ok: boolean;
}
/** 必要な接合方法。告示の表の範囲を超えれば symbol は null。strength は必要耐力 kN */
export interface Connection { symbol: string | null; strength: number }
/** 柱1本の、1つの階の接合部。head と foot は、通し柱で継ぎ目がなければ null。柱脚を決められないときも、foot は null */
export interface ColumnJoint {
  columns: string[]; at: [string, string]; is_corner: boolean;
  checks: { direction: Bearing; n: number }[]; n: number; head: Connection | null; foot: Connection | null; is_foot_undecided: boolean;
}
/** N値計算法で求めた、柱頭と柱脚の接合部 */
export interface Joints { columns: [ColumnJoint[], ColumnJoint[]]; undecided: Stop[]; /** 計算できない建物なら、その理由 */ unsupported: string | null; unresolved: { columns: string[]; at: [string, string] }[]; sources: Source[]; assumptions: string[]; ok: boolean }
export interface WallQuantity {
  balances: Balance[]; balance_steps: Step[];
  steps: Step[]; surface_loads: SurfaceLoad[]; walls: WallRow[][]; segments: Segment[][]; specs: WallSpec[]; lines: WallLine[][]; judgements: Judgement[];
  /** 柱の小径の求め方が入力に書かれていなければ null */
  columns: Columns | null;
  sources: Source[]; uncounted: string[]; assumptions: string[]; joints: Joints; foundation: FoundationCheck | null; ok: boolean;
}
export type FoundationType = 'べた基礎' | '布基礎';
/** 基礎の仕様と、法令の基準 */
export interface FoundationCheck {
  type: FoundationType; items: { part: string; name: string; spec: string; required: string; source: Source; ok: boolean }[]; assumptions: string[]; ok: boolean;
}
/** 外壁、屋根、屋外床、内壁、間仕切壁の面。厚みのある面の corners は仕上げ面の位置。triangles は corners の番号の組で、表から見て左回り */
export interface Panel {
  item: string; file: string; line: number; path: string[]; id: string; role: '外壁' | '屋根' | '屋外床' | '内壁' | '間仕切壁';
  corners: Vec3[]; triangles: [number, number, number][]; area: number; /** 表と裏の区別があるか */ has_sides: boolean;
}
/** 外皮から決めた屋内と屋外 */
export interface Enclosure {
  /** partition は階の部屋の中、attic_partition はその上の小屋裏にある間仕切壁の面積 */
  storeys: { name: string; floor: number; void: number; partition: number; attic_partition: number }[];
  floors: { id: string; parts: ['床' | '小屋裏の下' | '屋外(下は屋内)' | '屋外(下も屋外)', number][]; opening: Vec3 | null }[];
}
/** 面に選んだ荷重の名前。固定荷重は書いた順 */
export interface SurfaceLoads { dead: string[]; live: string | null }
export interface Place { file: string; path: string[] }
export interface GridLine { label: string; position: number }
export interface Building {
  name: string; grid_x: GridLine[]; grid_y: GridLine[];
  /** 入力した壁の仕様。壁の spec はこの id を指す */
  wall_specs: { id: string; multiplier: number | null; name: string; type: string; layer: 'face' | 'brace' | 'frame'; needs_foot: boolean }[];
  walls: { id: string; spec: string }[];
  sections: Section[];
  /** 床と小屋梁面、屋外床 */
  floors: { id: string; role: string; loads: SurfaceLoads }[];
  /** 外壁、屋根、内壁、間仕切壁 */
  surfaces: { id: string; role: string; loads: SurfaceLoads }[];
  /** 計算書の用紙と縮尺の分母(null は自動) */
  report: { paper: string; scale: number | null };
  /** 基礎。書かれていなければ null */
  foundation: { type: FoundationType; bearing_capacity: number; frost_depth: number | null } | null;
  /** 重さの集計の仕方 */
  loads: {
    aggregation: Aggregation; /** 重さの表が書かれている集計の仕方 */ written: Aggregation[];
    /** 実荷重のときは、名前の付いた固定荷重と積載(地震用) kN/m² */
    weights: { dead: { id: string; weight: number }[]; live: { id: string; seismic: number }[] } | { opening_ratio: number };
  };
  /** 外皮が書かれていなければ null */
  enclosure: Enclosure | null;
  /** 柱の小径の求め方。書かれていなければ null。load_area は、算定式で省かれていれば null */
  column_sizing: { method: ColumnMethod; load_area: 'nearest' | { fixed: number } | null } | null;
}
export interface Analysis {
  version: string; input_hash: string; files: string[]; diagnostics: Diagnostic[]; stops: Stop[];
  /** 計算を止めない注意 */
  warnings: Stop[];
  /** [report] が書かれた場所。なければ null */
  report_place: { file: string; path: string[] } | null;
  /** 重さの集計の仕方が書かれた場所 */
  aggregation_place: { file: string; path: string[] } | null;
  /** 柱の小径の求め方が書かれた場所。書かれていなければ null */
  column_method_place: { file: string; path: string[] } | null;
  /** 基礎の種類と地耐力が書かれた場所。[foundation] がなければ null */
  foundation_places: [Place, Place] | null;
  /** 凍結深度が書かれた場所。書かれていなければ null */
  frost_place: Place | null;
  /** 面の id と、荷重が書かれた場所 */
  load_places: Record<string, { dead: Place[]; live: Place | null }>;
  building: Building | null; bars: Bar[]; panels: Panel[]; wall_quantity: WallQuantity | null;
}

export type Aggregation = 'actual' | 'rectangle';

// Rust の crates/api が返す JSON の型
export type Files = Record<string, string>;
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
}
export interface Source { title: string; checked_on: string; unverified: string }
export interface Step {
  id: string; title: string; formula: string; substitution: string; value: number; result: string; source: Source;
}
/** 使った壁の仕様 */
export interface WallSpec { symbol: string; spec: string; multiplier: number; source: Source }
export interface WallRow {
  id: string; symbol: string; direction: 'x' | 'y'; length_mm: number; multiplier: number; reduction: { symbol: string; factor: number; reason: string } | null;
}
/** 同じ要素が重なっている区間 */
export interface Segment {
  direction: 'x' | 'y'; line: string; ends: [string, string]; span: [number, number]; position: number;
  walls: string[]; symbols: string[]; sum: number; multiplier: number; combination: string | null; quantity: number;
}
export interface WallLine {
  direction: 'x' | 'y'; label: string; position: number;
  groups: { multiplier: number; length_cm: number }[]; quantity: number;
}
export interface Judgement {
  storey: number; direction: 'x' | 'y'; seismic: number; wind: number; required: number; existing: number;
  sufficiency: number | null; sufficiency_text: string; ok: boolean;
}
export interface WallQuantity {
  steps: Step[]; walls: [WallRow[], WallRow[]]; segments: [Segment[], Segment[]]; specs: WallSpec[]; lines: [WallLine[], WallLine[]]; judgements: Judgement[];
  sources: Source[]; uncounted: string[]; assumptions: string[]; ok: boolean;
}
/** 外皮の面。triangles は corners の番号の組 */
export interface Panel {
  item: string; file: string; line: number; path: string[]; id: string; role: '外壁' | '屋根';
  corners: Vec3[]; triangles: [number, number, number][]; area: number;
}
/** 外皮から決めた屋内と屋外 */
export interface Enclosure {
  storeys: { name: string; floor: number; void: number }[];
  floors: { id: string; parts: ['床' | '小屋裏の下' | '屋上' | '屋外', number][]; opening: Vec3 | null }[];
}
export interface GridLine { label: string; position: number }
export interface Building {
  name: string; grid_x: GridLine[]; grid_y: GridLine[];
  /** 入力した壁の仕様。壁の spec はこの id を指す */
  wall_specs: { id: string; multiplier: number; name: string; type: string; layer: 'face' | 'brace' | 'frame'; needs_foot: boolean }[];
  walls: { id: string; spec: string }[];
  /** 計算書の用紙と縮尺の分母(null は自動) */
  report: { paper: string; scale: number | null };
  /** 重さの集計の仕方 */
  loads: { aggregation: 'outline' | 'rectangle' };
  /** 外皮が書かれていなければ null */
  enclosure: Enclosure | null;
}
export interface Analysis {
  version: string; input_hash: string; files: string[]; diagnostics: Diagnostic[]; stops: Stop[];
  /** [report] が書かれた場所。なければ null */
  report_place: { file: string; path: string[] } | null;
  /** 重さの集計の仕方が書かれた場所 */
  aggregation_place: { file: string; path: string[] } | null;
  building: Building | null; bars: Bar[]; panels: Panel[]; wall_quantity: WallQuantity | null;
}

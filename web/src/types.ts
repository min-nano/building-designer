// Rust の crates/api が返す JSON の型
export type Files = Record<string, string>;
export type Vec3 = [number, number, number];
export type Kind = 'column' | 'beam' | 'panel' | 'brace' | 'slab';

export interface Diagnostic { file: string; line: number; message: string }
export interface Stop { file: string; line: number; item: string; message: string }
export interface Bar {
  /** 入力での場所(例 "floors.1.columns.C1") */
  item: string;
  /** 書かれたファイルと行、その中での場所 */
  file: string; line: number; path: string[];
  table: 'columns' | 'walls' | 'beams'; id: string; kind: Kind; level: number;
  start: Vec3; end: Vec3; width: number; depth: number; up: Vec3;
}
export interface Source { title: string; checked_on: string; unverified: string }
export interface Step {
  id: string; title: string; formula: string; substitution: string; value: number; result: string; source: Source;
}
export interface WallSpec { symbol: string; spec: string; multiplier: number }
export interface WallRow {
  id: string; symbol: string; direction: 'x' | 'y'; length_mm: number; spec: string; multiplier: number; quantity: number;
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
  steps: Step[]; walls: [WallRow[], WallRow[]]; specs: WallSpec[]; lines: [WallLine[], WallLine[]]; judgements: Judgement[];
  sources: Source[]; assumptions: string[]; ok: boolean;
}
export interface GridLine { label: string; position: number }
export interface Building { name: string; grid_x: GridLine[]; grid_y: GridLine[] }
export interface Analysis {
  version: string; input_hash: string; files: string[]; diagnostics: Diagnostic[]; stops: Stop[];
  building: Building | null; bars: Bar[]; wall_quantity: WallQuantity | null;
}

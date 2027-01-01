// 計算はすべて wasm にした Rust が行う。ここは受け渡しだけをする。
import init, { analyze as run, is_entry, ifc as writeIfc, add_value, remove_value, set_value } from './gen/wasm.js';
import type { Analysis, Input } from './types';

const url = (name: string) => new URL(name, document.baseURI).href;

export const load = () => init({ module_or_path: url('wasm_bg.wasm') });
export const analyze = (input: Input): Analysis => JSON.parse(run(JSON.stringify(input)));
/** 物件のファイル(最初に読むファイル)か */
export const isEntry = (text: string): boolean => is_entry(text);
export const addValue = (text: string, path: string[], key: string, value: string) => add_value(text, JSON.stringify(path), key, value);
export const removeValue = (text: string, path: string[]) => remove_value(text, JSON.stringify(path));
export const setValue = (text: string, path: string[], value: string) => set_value(text, JSON.stringify(path), value);
export const ifc = (input: Input) => writeIfc(JSON.stringify(input), Date.now() / 1000);

let worker: Worker | undefined;
let last = 0;
const waiting = new Map<number, { ok: (b: Uint8Array<ArrayBuffer>) => void; no: (e: Error) => void }>();

export function pdf(input: Input): Promise<Uint8Array<ArrayBuffer>> {
  if (!worker) {
    worker = new Worker(url('report-worker.js'), { type: 'module' });
    worker.onmessage = ({ data }) => {
      const w = waiting.get(data.id);
      waiting.delete(data.id);
      if (data.error) w?.no(new Error(data.error));
      else w?.ok(data.bytes);
    };
    worker.onerror = (e) => {
      for (const w of waiting.values()) w.no(new Error(e.message || '計算書の処理を始められませんでした'));
      waiting.clear();
      worker = undefined;
    };
  }
  const id = ++last;
  return new Promise((ok, no) => {
    waiting.set(id, { ok, no });
    worker!.postMessage({ id, files: JSON.stringify(input), wasm: url('wasm_report_bg.wasm') });
  });
}

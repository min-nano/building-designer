// 物件のフォルダをまとめた ZIP を読み書きする。中身はメモリの上だけで扱い、ファイルには展開しない。
import { strToU8, unzipSync, zipSync } from 'fflate';
import type { Files } from './types';

/** 展開したあとの入力ファイルの、合計の上限。わざと大きく膨らむように作られた ZIP で止まらないようにする */
const MAX_BYTES = 10_000_000;

/** UTF-8 の印がない名前を読む。macOS は印を付けずに UTF-8 で、Windows は Shift_JIS で書くことがある */
function decodeName(bytes: Uint8Array): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder('shift_jis').decode(bytes);
  }
}

/** ZIP の中の .toml を、`entry` のあるフォルダから見た位置を名前にして読む */
export function unpack(data: Uint8Array, entry: string): Files {
  // 名前と大きさだけを先に見る。[ZIP に書かれた名前, フォルダの並び, 展開したあとの大きさ]
  const found: [string, string[], number][] = [];
  try {
    unzipSync(data, { filenameDecoder: decodeName, filter: ({ name, originalSize }) => {
      // Windows の古い道具は、フォルダを \ で区切ることがある
      const path = name.replaceAll('\\', '/').split('/');
      // macOS が加える __MACOSX/ と ._ のファイル、フォルダの外を指す名前を除く
      const extra = path.some((s) => ['', '.', '..', '__MACOSX'].includes(s)) || path.at(-1)!.startsWith('._');
      if (name.endsWith('.toml') && !extra) found.push([name, path, originalSize]);
      return false;
    } });
  } catch {
    throw new Error('ZIP として読めません');
  }
  // フォルダごと圧縮すると、中身は1段下に入る。いちばん浅い所の entry を物件とする
  const roots = found.map(([, path]) => path).filter((path) => path.at(-1) === entry);
  const depth = Math.min(...roots.map((path) => path.length));
  const [root, other] = roots.filter((path) => path.length === depth);
  if (!root) throw new Error(`ZIP の中に ${entry} がありません`);
  if (other) throw new Error(`ZIP の中に ${entry} が2つ以上あります(${root.join('/')}、${other.join('/')})。物件ごとに分けてください`);
  const base = root.slice(0, -1);
  const names = new Map(found.filter(([, path]) => base.every((s, i) => s === path[i])).map(([name, path]) => [name, path.slice(base.length).join('/')]));
  if (found.reduce((sum, [name, , size]) => sum + (names.has(name) ? size : 0), 0) > MAX_BYTES) {
    throw new Error(`ZIP の中の入力ファイルが大きすぎます(合計 ${MAX_BYTES / 1_000_000} MB まで)`);
  }
  let bodies: Record<string, Uint8Array>;
  try {
    bodies = unzipSync(data, { filenameDecoder: decodeName, filter: ({ name }) => names.has(name) });
  } catch {
    throw new Error('ZIP の中身を取り出せません。壊れているか、パスワードが付いています');
  }
  return Object.fromEntries(Object.entries(bodies).map(([name, body]) => {
    try {
      return [names.get(name)!, new TextDecoder('utf-8', { fatal: true }).decode(body)];
    } catch {
      throw new Error(`${names.get(name)} は UTF-8 の文字のファイルではありません`);
    }
  }));
}

export const pack = (files: Files) =>
  zipSync(Object.fromEntries(Object.entries(files).map(([name, body]) => [name, strToU8(body)])));

// 物件のフォルダをまとめた ZIP を読み書きする。中身はメモリの上だけで扱い、ファイルには展開しない。
import { inflateSync, strToU8, zipSync } from 'fflate';
import type { Files } from './types';

/** 展開したあとの入力ファイルの、合計の上限。わざと大きく膨らむように作られた ZIP で止まらないようにする */
const MAX_BYTES = 10_000_000;

interface Entry {
  /** フォルダの並びと、最後にファイル名 */
  path: string[];
  encrypted: boolean;
  /** 0 は無圧縮、8 は deflate */
  method: number;
  crc: number;
  /** ZIP の中での大きさと、展開したあとの大きさ */
  packed: number;
  size: number;
  offset: number;
}

/** UTF-8 の印がない名前を読む。macOS は印を付けずに UTF-8 で、Windows は Shift_JIS で書くことがある */
function decodeName(bytes: Uint8Array): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder('shift_jis').decode(bytes);
  }
}

/** 入力の本文を読む。ほかの文字コードを文字化けしたまま開くと、保存したときに元の文字が失われるので止める */
export function decodeBody(name: string, bytes: BufferSource): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    throw new Error(`${name} は UTF-8 の文字のファイルではありません`);
  }
}

/** ZIP の末尾にある目次を読む */
function entries(data: Uint8Array): Entry[] {
  const v = new DataView(data.buffer, data.byteOffset, data.byteLength);
  let end = data.length - 22;
  while (v.getUint32(end, true) !== 0x06054b50) end--; // 見つからなければ、範囲の外を読んで例外になる
  let at = v.getUint32(end + 16, true);
  return Array.from({ length: v.getUint16(end + 10, true) }, () => {
    if (v.getUint32(at, true) !== 0x02014b50) throw new Error('目次が壊れています');
    const length = v.getUint16(at + 28, true), flags = v.getUint16(at + 8, true);
    const bytes = data.subarray(at + 46, at + 46 + length);
    const name = flags & 0x800 ? new TextDecoder().decode(bytes) : decodeName(bytes);
    const entry = {
      // Windows の古い道具は、フォルダを \ で区切ることがある
      path: name.split(/[\\/]/).filter((s) => s !== '.'),
      encrypted: (flags & 1) === 1,
      method: v.getUint16(at + 10, true),
      crc: v.getUint32(at + 16, true),
      packed: v.getUint32(at + 20, true),
      size: v.getUint32(at + 24, true),
      offset: v.getUint32(at + 42, true),
    };
    at += 46 + length + v.getUint16(at + 30, true) + v.getUint16(at + 32, true);
    return entry;
  });
}

function crc32(data: Uint8Array): number {
  let c = ~0;
  for (const b of data) {
    c ^= b;
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
  }
  return ~c >>> 0;
}

/** 1つを取り出す。壊れて数字の変わった入力で計算しないように、大きさと CRC を照合する */
function extract(data: Uint8Array<ArrayBuffer>, e: Entry): Uint8Array<ArrayBuffer> {
  const v = new DataView(data.buffer, data.byteOffset, data.byteLength);
  const start = e.offset + 30 + v.getUint16(e.offset + 26, true) + v.getUint16(e.offset + 28, true);
  const packed = data.subarray(start, start + e.packed);
  if (e.method !== 0 && e.method !== 8) throw new Error('対応していない圧縮の方法です');
  const body = e.method === 0 ? packed : inflateSync(packed, { out: new Uint8Array(e.size) });
  if (body.length !== e.size || crc32(body) !== e.crc) throw new Error('中身が壊れています');
  return body;
}

/** 物件のファイルの、決まった名前。ほかの名前も使えるが、物件のファイルがいくつかあればこの名前を優先する */
export const ENTRY = 'project.toml';

/** ZIP の中の .toml を、物件のファイルのあるフォルダから見た位置を名前にして読む。`isEntry` は本文から物件のファイルかを見分ける */
export function unpack(data: Uint8Array<ArrayBuffer>, isEntry: (text: string) => boolean): { entry: string; opened: [string, string][] } {
  let all: Entry[];
  try {
    all = entries(data);
  } catch {
    throw new Error('ZIP として読めません');
  }
  // macOS が加える __MACOSX/ と ._ のファイル、フォルダの外を指す名前を除く
  const found = all.filter(({ path }) => /\.toml$/i.test(path.at(-1) ?? '')
    && !path.some((s) => ['', '..', '__MACOSX'].includes(s)) && !path.at(-1)!.startsWith('._'));
  const read = (e: Entry, name: string) => {
    if (e.encrypted) throw new Error('パスワードの付いた ZIP は開けません');
    let body: Uint8Array<ArrayBuffer>;
    try {
      body = extract(data, e);
    } catch {
      throw new Error(`ZIP の中の ${name} を取り出せません。壊れているか、対応していない形式です`);
    }
    return decodeBody(name, body);
  };
  const tooLarge = () => new Error(`ZIP の中の入力ファイルが大きすぎます(合計 ${MAX_BYTES / 1_000_000} MB まで)`);
  // 読めないファイルは理由を残す。それが物件のファイルかもしれないので、黙って別の物件を開かない
  let budget = MAX_BYTES, failure: unknown;
  const probe = (e: Entry) => {
    try {
      if (e.size > budget) throw tooLarge();
      budget -= e.size;
      return isEntry(read(e, e.path.join('/')));
    } catch (error) { failure ??= error; return false; }
  };
  // フォルダごと圧縮すると、中身は1段下に入る。いちばん浅い所の、物件のファイルを選ぶ
  const isUsual = (e: Entry) => e.path.at(-1) === ENTRY, folder = (e: Entry) => e.path.slice(0, -1).join('/');
  let roots: Entry[] = [];
  for (const depth of [...new Set(found.map((e) => e.path.length))].sort((a, b) => a - b)) {
    const here = found.filter((e) => e.path.length === depth), marked = here.filter(probe);
    if (failure && !marked.some(isUsual)) throw failure;
    roots = marked.filter((e) => isUsual(e) || !marked.some((o) => isUsual(o) && folder(o) === folder(e)));
    // format を書き忘れた project.toml も開き、誤りとして知らせる
    if (!roots.length) roots = here.filter(isUsual);
    if (roots.length) break;
  }
  const [root, other] = roots;
  if (!root) throw new Error('ZIP の中に物件のファイルがありません。先頭に format = 1 と書いた .toml を入れてください');
  if (other) throw new Error(`ZIP の中に物件のファイルが2つ以上あります(${root.path.join('/')}、${other.path.join('/')})。物件ごとに分けてください`);
  const base = root.path.slice(0, -1);
  const used = found.filter(({ path }) => base.every((s, i) => s === path[i]));
  if (used.reduce((sum, e) => sum + e.size, 0) > MAX_BYTES) throw tooLarge();
  return {
    entry: root.path.at(-1)!,
    opened: used.map((e) => {
      const name = e.path.slice(base.length).join('/');
      return [name, read(e, name)];
    }),
  };
}

export const pack = (files: Files) =>
  zipSync(Object.fromEntries(Object.entries(files).map(([name, body]) => [name, strToU8(body)])));

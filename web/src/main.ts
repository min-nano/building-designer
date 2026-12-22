import * as engine from './engine';
import type { Analysis, Bar, Files } from './types';
import { LAYERS, Viewer } from './viewer';

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const ORDER = ['project.toml', 'frame.toml', 'floor-1.toml', 'floor-2.toml', 'roof.toml'];
const KIND = { column: '柱', beam: '横架材', panel: '耐力壁(面材)', brace: '耐力壁(筋かい)', slab: '床' };
const DRAFT = 'building-designer/draft';
const text = $<HTMLTextAreaElement>('text');

/** 要素を作る。文字は必ず文字として入れ、HTML として読ませない。 */
function el(tag: string, props: Record<string, unknown> = {}, ...children: (Node | string)[]): HTMLElement {
  const e: HTMLElement = Object.assign(document.createElement(tag), props);
  e.append(...children);
  return e;
}

let files: Files = {};
let current = 'floor-1.toml';
let analysis: Analysis;
let selected: Bar | null = null;
let undo: { files: Files; at: number }[] = [];
let viewer: Viewer | null = null;

let toastTimer = 0;
function toast(message: string, hold = false) {
  $('toast').textContent = message;
  $('toast').hidden = false;
  clearTimeout(toastTimer);
  if (!hold) toastTimer = window.setTimeout(() => { $('toast').hidden = true; }, 5000);
}

/** 入力を差し替えて計算し直す。続けて打った文字は1回分の取り消しにまとめる。 */
function change(next: Files, typing = false) {
  const now = Date.now(), last = undo[undo.length - 1];
  if (!typing || !last || now - last.at > 1200) undo.push({ files, at: now });
  else last.at = now;
  if (undo.length > 200) undo.shift();
  files = next;
  recalc();
}

function recalc() {
  analysis = engine.analyze(files);
  try { localStorage.setItem(DRAFT, JSON.stringify(files)); } catch { /* 保存できない環境でも使える */ }
  $<HTMLButtonElement>('undo').disabled = !undo.length;
  const ok = analysis.building !== null;
  if (ok) { $('name').textContent = analysis.building!.name; viewer?.show(analysis); }
  $('stale').hidden = ok;
  for (const id of ['ifc', 'pdf']) $<HTMLButtonElement>(id).disabled = !analysis.wall_quantity;
  drawTabs(); drawEditor(); drawProblems(); drawMember(); drawResult();
}

// ---- 入力 ----
function drawTabs() {
  const bad = new Set([...analysis.diagnostics, ...analysis.stops].map((d) => d.file));
  $('tabs').replaceChildren(...[...new Set([...ORDER, ...Object.keys(files)])].map((name) => {
    const b = el('button', { textContent: name.replace('.toml', ''), className: bad.has(name) ? 'bad' : '', onclick: () => openFile(name) });
    b.setAttribute('role', 'tab');
    b.setAttribute('aria-selected', String(name === current));
    return b;
  }));
}

function openFile(name: string) { current = name; drawTabs(); drawEditor(); text.scrollTop = 0; $('lines').scrollTop = 0; }

function drawEditor() {
  const body = files[current] ?? '';
  if (text.value !== body) text.value = body;
  const bad = new Set(analysis.diagnostics.filter((d) => d.file === current).map((d) => d.line));
  $('lines').replaceChildren(...body.split('\n').map((_, i) => el(bad.has(i + 1) ? 'b' : 'span', {}, `${i + 1}\n`)));
  $('lines').scrollTop = text.scrollTop;
}

/** 指定の行を選んだ状態で開く */
function goto(file: string, line: number) {
  setView('input');
  openFile(file);
  const rows = (files[file] ?? '').split('\n'), start = rows.slice(0, line - 1).reduce((n, r) => n + r.length + 1, 0);
  text.focus({ preventScroll: true });
  text.setSelectionRange(start, start + (rows[line - 1]?.length ?? 0));
  text.scrollTop = Math.max(0, (line - 6) * parseFloat(getComputedStyle(text).lineHeight));
}

/** 部材が書かれた行。検査を通った入力だけで使う。 */
function lineOf(file: string, [table, id]: [string, string]) {
  let at = '';
  const rows = (files[file] ?? '').split('\n');
  const i = rows.findIndex((r) => {
    at = r.match(/^\s*\[([^\]]+)\]/)?.[1]?.trim() ?? at;
    return at === table && r.split('=')[0]!.trim().replaceAll('"', '') === id;
  });
  return i < 0 ? 1 : i + 1;
}

function drawProblems() {
  const rows = [
    ...analysis.diagnostics.map((d) => ({ file: d.file, line: d.line, at: `${d.file} ${d.line}行目`, message: d.message })),
    ...analysis.stops.map((s) => {
      const [table, id] = s.item.split('.');
      return { file: s.file, line: id ? lineOf(s.file, [table!, id]) : 1, at: `${s.file} ${s.item}`, message: s.message };
    }),
  ];
  $('problems').replaceChildren(...(rows.length ? [el('ul', {}, ...rows.map((r) =>
    el('li', {}, el('button', { onclick: () => goto(r.file, r.line) }, el('b', {}, r.at), r.message))))] : []));
}

// ---- 選んだ部材 ----
function drawMember() {
  const box = $('member'), s = selected;
  const bar = s && analysis.bars.find((b) => b.file === s.file && b.path[0] === s.path[0] && b.path[1] === s.path[1]);
  if (!analysis.building) return; // 誤りがある間は直前の表示を残す
  box.hidden = !bar;
  if (!bar) { selected = null; return; }
  const id = bar.path[1], size = bar.path[0] !== 'walls';
  const row = bar.path[0] === 'walls' ? analysis.wall_quantity?.walls[bar.level]?.find((w) => w.id === id) : undefined;
  const parts: Node[] = [el('h2', {}, `${KIND[bar.kind]} ${id}`)];
  if (row) parts.push(el('p', {}, `${row.spec}(倍率 ${row.multiplier.toFixed(2)}、長さ ${Math.round(row.length_mm)} mm)`));
  if (size) {
    const names = bar.kind === 'beam' ? ['幅', 'せい'] : ['X', 'Y'], now = [bar.width, bar.depth];
    const inputs = names.map((n, i) => el('input', { id: `size${i}`, type: 'number', step: 15, value: String(now[i]), inputMode: 'numeric' }) as HTMLInputElement);
    const apply = () => {
      if (inputs.some((i) => !Number.isFinite(i.valueAsNumber))) return;
      const value = `[${inputs.map((i) => i.valueAsNumber).join(', ')}]`;
      change({ ...files, [bar.file]: engine.setValue(files[bar.file]!, [...bar.path, 'size'], value) });
    };
    for (const i of inputs) i.onchange = apply;
    parts.push(el('div', { className: 'size' }, ...names.flatMap((n, i) => [el('label', {}, n, inputs[i]!)]), 'mm'));
  }
  parts.push(el('button', { onclick: () => goto(bar.file, lineOf(bar.file, bar.path)) }, '入力の行を開く'));
  const focused = document.activeElement?.id;
  box.replaceChildren(...parts);
  if (focused?.startsWith('size')) document.getElementById(focused)?.focus();
}

// ---- 結果 ----
const up = (v: number) => (Math.ceil(v * 10 - 1e-6) / 10).toFixed(1);
const down = (v: number) => (Math.floor(v * 10 + 1e-6) / 10).toFixed(1);

function drawResult() {
  const w = analysis.wall_quantity, box = $('result');
  if (!w) {
    box.replaceChildren(el('h2', { className: 'ng' }, '計算していません'),
      el('p', {}, analysis.diagnostics.length ? '入力の誤りを直すと計算します。' : 'この版の対応範囲を外れています。理由は入力欄の下にあります。'));
    return;
  }
  const open = new Set([...box.querySelectorAll('details[open]')].map((d) => d.id));
  const table = (head: string[], rows: (string | Node)[][]) => el('div', { className: 'scroll' }, el('table', {},
    el('thead', {}, el('tr', {}, ...head.map((h) => el('th', {}, h)))),
    el('tbody', {}, ...rows.map((r) => el('tr', {}, ...r.map((c) => (c instanceof HTMLTableCellElement ? c : el('td', {}, c))))))));
  const ng = w.judgements.filter((j) => !j.ok);
  const nodes: Node[] = [
    el('h2', { className: w.ok ? 'ok' : 'ng' }, w.ok ? '壁量は足りています' : `壁量が足りません(${ng.map((j) => `${j.storey}階${j.direction.toUpperCase()}方向`).join('、')})`),
    el('p', {}, '確かめたのは壁量だけです。壁の配置や柱、接合部、基礎は計算していません。'),
    table(['階・方向', '必要 cm', '存在 cm', '必要/存在', '判定'], w.judgements.map((j) => [
      `${j.storey}階 ${j.direction.toUpperCase()}`, up(j.required), down(j.existing), j.ratio_text,
      el('span', { className: j.ok ? 'ok' : 'ng' }, j.ok ? 'OK' : 'NG')])),
    el('h3', {}, '必要壁量の計算過程'),
    ...w.steps.map((s) => el('details', { id: `step-${s.id}`, open: open.has(`step-${s.id}`) },
      el('summary', {}, s.title, el('b', {}, s.result)),
      el('p', {}, s.formula, el('br'), `= ${s.substitution}`),
      el('p', { className: 'src' }, `根拠: ${s.source.title}${s.source.unverified ? `(未確認: ${s.source.unverified})` : ''}`))),
    el('h3', {}, '存在壁量'),
    ...w.walls.flatMap((rows, i) => [table([`${i + 1}階`, '向き', '仕様と倍率', '長さ mm', '壁量 cm'], rows.map((r) => [
      r.id, r.direction.toUpperCase(), el('td', { className: 'wrap' }, r.spec), down(r.length_mm), down(r.quantity)])), el('br')]),
    el('h3', {}, '前提と、確かめていないこと'),
    el('ul', {}, ...w.assumptions.map((a) => el('li', {}, a))),
  ];
  box.replaceChildren(...nodes);
}

// ---- 書き出し ----
declare global {
  interface Window {
    /** 画面を載せる側(デスクトップアプリなど)が保存の方法を持つときに入れる */
    hostSave?: (name: string, data: Blob) => Promise<void>;
  }
}

async function save(data: BlobPart, type: string, extension: string) {
  const name = `${(analysis.building?.name ?? 'building').replace(/[\\/:*?"<>|\s]+/g, '_')}.${extension}`;
  const blob = new Blob([data], { type });
  if (window.hostSave) {
    await window.hostSave(name, blob);
  } else {
    const url = URL.createObjectURL(blob);
    el('a', { href: url, download: name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }
  toast(`${name} を書き出しました`);
}

$('ifc').onclick = async () => {
  try { await save(engine.ifc(files), 'application/x-step', 'ifc'); } catch (e) { toast(`IFCを書き出せませんでした: ${e}`); }
};
$('pdf').onclick = async () => {
  const b = $<HTMLButtonElement>('pdf');
  b.disabled = true;
  toast('計算書を作っています。初回はフォントを読むため時間がかかります', true);
  try { await save(await engine.pdf(files), 'application/pdf', 'pdf'); } catch (e) { toast(`計算書を作れませんでした: ${(e as Error).message}`); }
  b.disabled = !analysis.wall_quantity;
};

// ---- 全体 ----
function setView(v: string) {
  document.body.dataset.view = v;
  for (const b of $('views').children as HTMLCollectionOf<HTMLElement>) b.setAttribute('aria-pressed', String(b.dataset.to === v));
}
$('views').onclick = (e) => { const to = (e.target as HTMLElement).dataset.to; if (to) setView(to); };
$('angles').onclick = (e) => { const a = (e.target as HTMLElement).dataset.angle; if (a) viewer?.view(a as 'all'); };
text.oninput = () => change({ ...files, [current]: text.value }, true);
text.onscroll = () => { $('lines').scrollTop = text.scrollTop; };
$('undo').onclick = () => { const u = undo.pop(); if (u) { files = u.files; recalc(); } };
$('open').onclick = () => $('files').click();
$<HTMLInputElement>('files').onchange = async (e) => {
  const input = e.target as HTMLInputElement, list = [...(input.files ?? [])];
  const next = Object.fromEntries(await Promise.all(list.map(async (f) => [f.name, await f.text()] as const)));
  input.value = '';
  // 一部のファイルだけを選んだときは、残りを今のまま使う
  if (list.length) change(ORDER.every((n) => n in next) ? next : { ...files, ...next });
};

function layers() {
  $('layers').replaceChildren(...LAYERS.map((l, i) => {
    const swatch = el('i');
    swatch.style.background = l.color;
    const b = el('button', { onclick: () => {
      const on = b.getAttribute('aria-pressed') !== 'true';
      b.setAttribute('aria-pressed', String(on));
      viewer?.toggle(i, on);
    } }, swatch, l.name);
    b.setAttribute('aria-pressed', 'true');
    return b;
  }));
}

function draft(): Files | null {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(DRAFT) ?? 'null');
    return v && typeof v === 'object' && Object.values(v).every((t) => typeof t === 'string') ? (v as Files) : null;
  } catch { return null; }
}

async function start() {
  const [sample] = await Promise.all([fetch('sample.json').then((r) => r.json() as Promise<Files>), engine.load()]);
  files = draft() ?? sample;
  try {
    viewer = new Viewer($<HTMLCanvasElement>('canvas'), $('labels'));
    viewer.onSelect = (bar) => { selected = bar; drawMember(); };
    layers();
  } catch (e) { toast((e as Error).message, true); }
  setView('model');
  recalc();
  Object.assign(window, { app: { viewer, analysis: () => analysis, files: () => files } });
}
start().catch((e) => toast(`起動できませんでした: ${e}`, true));

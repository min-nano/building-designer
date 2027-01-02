import { decodeBody, ENTRY, pack, unpack } from './archive';
import * as engine from './engine';
import type { Aggregation, Analysis, Balance, Bar, Bearing, ColumnMethod, Columns, Connection, Files, FoundationCheck, FoundationType, Input, Joints, Place, Section, Segment, Step, WallSpec } from './types';
import { BACK, LAYERS, PANEL, Viewer } from './viewer';

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
// 線材は、入力の role の名前で呼ぶ
const KIND = { panel: '耐力壁(面材)', brace: '耐力壁(筋かい)', device: '耐力壁(部品)', slab: '床' };
const DRAFT = 'building-designer/draft';
const text = $<HTMLTextAreaElement>('text');

/** 要素を作る。文字は必ず文字として入れ、HTML として読ませない。 */
function el(tag: string, props: Record<string, unknown> = {}, ...children: (Node | string)[]): HTMLElement {
  const e: HTMLElement = Object.assign(document.createElement(tag), props);
  e.append(...children);
  return e;
}

/** 式の中の「数/数」を、横線の分数にする */
function withFractions(text: string): (Node | string)[] {
  const of = (tag: string, ...children: (Node | string)[]) => {
    const e = document.createElementNS('http://www.w3.org/1998/Math/MathML', tag);
    e.append(...children);
    return e;
  };
  return text.split(/([\d.]+\/[\d.]+)/).filter((t) => t)
    .map((t) => t.includes('/') ? of('math', of('mfrac', ...t.split('/').map((n) => of('mn', n)))) : t);
}

let files: Files = {};
/** 最初に読むファイル。名前は自由 */
let entry = ENTRY;
let current = entry;
let analysis: Analysis;
let selected: Bar | null = null;
let undo: { files: Files; entry: string; at: number }[] = [];
let viewer: Viewer | null = null;

let toastTimer = 0;
function toast(message: string, hold = false) {
  $('toast').textContent = message;
  $('toast').hidden = false;
  clearTimeout(toastTimer);
  if (!hold) toastTimer = window.setTimeout(() => { $('toast').hidden = true; }, 5000);
}

/** 入力を差し替えて計算し直す。続けて打った文字は1回分の取り消しにまとめる。 */
function change(next: Files, typing = false, nextEntry = entry) {
  const now = Date.now(), last = undo[undo.length - 1];
  if (!typing || !last || now - last.at > 1200) undo.push({ files, entry, at: now });
  else last.at = now;
  if (undo.length > 200) undo.shift();
  files = next;
  entry = nextEntry;
  recalc();
}

const input = (): Input => ({ entry, texts: files });

function recalc() {
  analysis = engine.analyze(input());
  try { localStorage.setItem(DRAFT, JSON.stringify(input())); } catch { /* 保存できない環境でも使える */ }
  $<HTMLButtonElement>('undo').disabled = !undo.length;
  const ok = analysis.building !== null;
  if (ok) { $('name').textContent = analysis.building!.name; viewer?.show(analysis); trimLayers(); }
  $('stale').hidden = ok;
  for (const id of ['ifc', 'pdf']) $<HTMLButtonElement>(id).disabled = !analysis.wall_quantity;
  drawTabs(); drawEditor(); drawProblems(); drawMember(); drawResult();
}

// ---- 入力 ----
/** 計算に使うファイルを読み込みの順に並べ、使っていないファイルを後ろに置く */
const fileNames = () => [...new Set([entry, ...analysis.files, ...Object.keys(files)])];

function drawTabs() {
  if (!fileNames().includes(current)) current = entry;
  const bad = new Set([...analysis.diagnostics, ...analysis.stops].map((d) => d.file));
  $('tabs').replaceChildren(...fileNames().map((name) => {
    const b = el('button', { textContent: name.replace('.toml', ''), className: bad.has(name) ? 'bad' : analysis.files.includes(name) ? '' : 'unused', onclick: () => openFile(name) });
    b.setAttribute('role', 'tab');
    b.setAttribute('aria-selected', String(name === current));
    return b;
  }));
}

function openFile(name: string) { current = name; drawTabs(); drawEditor(); drawProblems(); text.scrollTop = 0; $('lines').scrollTop = 0; }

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
  // 欄の中では、改行が CRLF の入力も LF になる。選ぶ位置は欄の文字で数える
  const rows = text.value.split('\n'), start = rows.slice(0, line - 1).reduce((n, r) => n + r.length + 1, 0);
  text.focus({ preventScroll: true });
  text.setSelectionRange(start, start + (rows[line - 1]?.length ?? 0));
  text.scrollTop = Math.max(0, (line - 6) * parseFloat(getComputedStyle(text).lineHeight));
}

function drawProblems() {
  const rows = [
    ...analysis.diagnostics.map((d) => ({ ...d, mark: '' })),
    ...analysis.stops.map((s) => ({ ...s, message: `${s.item}: ${s.message}`, mark: '' })),
    ...analysis.warnings.map((s) => ({ ...s, message: `${s.item}: ${s.message}`, mark: '警告 ' })),
  ];
  const nodes: Node[] = rows.length ? [el('ul', {}, ...rows.map((r) =>
    el('li', {}, el('button', { onclick: () => goto(r.file, r.line) }, el('b', {}, `${r.mark}${r.file} ${r.line}行目`), r.message))))] : [];
  if (current !== entry && !analysis.files.includes(current)) {
    const name = current;
    nodes.unshift(el('p', {}, `このファイルは計算に使っていません。使うには、読み込む表に import = "${name}" と書きます。別の物件として開くには、このファイルの先頭に format = 1 が必要です。`,
      el('button', { onclick: () => { const { [name]: _, ...rest } = files; change(rest); } }, '一覧から外す')));
  }
  $('problems').replaceChildren(...nodes);
}

// ---- 選んだ部材 ----
function drawMember() {
  const box = $('member'), s = selected;
  const bar = s && analysis.bars.find((b) => b.item === s.item);
  if (!analysis.building) return; // 誤りがある間は直前の表示を残す
  box.hidden = !bar;
  if (!bar) { selected = null; return; }
  const id = bar.id;
  const row = bar.table === 'walls' ? analysis.wall_quantity?.walls.flat().find((w) => w.id === id) : undefined;
  const parts: Node[] = [el('h2', {}, `${bar.kind === 'panel' && bar.name ? `耐力壁(${bar.name})` : bar.kind in KIND ? KIND[bar.kind as keyof typeof KIND] : bar.name} ${id}`)];
  if (row) {
    const spec = analysis.wall_quantity?.specs.find((x) => x.symbol === row.symbol)?.spec ?? '';
    parts.push(el('p', {}, `${spec}(倍率 ${row.multiplier.toFixed(2)}、長さ ${Math.round(row.length_mm)} mm)`));
  }
  if (analysis.wall_quantity?.uncounted.includes(id) && bar.table === 'walls') {
    parts.push(el('p', {}, '階の途中で終わるか階をまたぐので、存在壁量に算入していません'));
  }
  if (bar.table === 'walls') {
    const now = analysis.building.walls.find((x) => x.id === id)?.spec;
    // 向きの書き方(side、foot)が同じ、同じ種類の仕様だけを選べるようにする
    const specs = analysis.building.wall_specs;
    const mine = specs.find((x) => x.id === now);
    const select = el('select', { id: 'spec' }, ...specs.filter((x) => x.layer === mine?.layer && x.needs_foot === mine.needs_foot).map((x) =>
      el('option', { value: x.id, selected: x.id === now }, `${x.id} ${x.name}(倍率 ${x.multiplier ?? '配置による'})`))) as HTMLSelectElement;
    select.onchange = () => change({ ...files, [bar.file]: engine.setValue(files[bar.file]!, [...bar.path, 'spec'], JSON.stringify(select.value)) });
    parts.push(el('div', { className: 'size' }, el('label', {}, '仕様', select)));
  }
  if (bar.table === 'members' && bar.section) {
    const now = bar.section.id, names = bar.start[0] === bar.end[0] && bar.start[1] === bar.end[1] ? ['X', 'Y'] : ['幅', 'せい'];
    const text = (s: Section) => s.shape === 'circle' ? `直径 ${s.diameter}` : `${names[0]} ${s.width} × ${names[1]} ${s.depth}`;
    const select = el('select', { id: 'section' }, ...analysis.building.sections.map((s) =>
      el('option', { value: s.id, selected: s.id === now }, `${s.id}(${text(s)} mm)`))) as HTMLSelectElement;
    select.onchange = () => change({ ...files, [bar.file]: engine.setValue(files[bar.file]!, [...bar.path, 'section'], JSON.stringify(select.value)) });
    parts.push(el('div', { className: 'size' }, el('label', {}, '断面', select)));
  }
  parts.push(el('button', { onclick: () => goto(bar.file, bar.line) }, '入力の行を開く'));
  const focused = document.activeElement?.id;
  box.replaceChildren(...parts);
  if (focused === 'spec' || focused === 'section') document.getElementById(focused)?.focus();
}

// ---- 重さの集計の仕方 ----
function loadAggregation(): HTMLElement {
  const { aggregation: now, written } = analysis.building!.loads, place = analysis.aggregation_place!;
  const options: [Aggregation, string][] = [['actual', '実荷重(面と床の実際の面積から)'], ['rectangle', '長方形と仮定(表計算ツールの方法)']];
  const select = el('select', { id: 'aggregation' }, ...options.map(([value, name]) => {
    const ready = written.includes(value);
    return el('option', { value, selected: value === now, disabled: !ready }, ready ? name : `${name}。[loads.${value}] に重さがありません`);
  })) as HTMLSelectElement;
  select.onchange = () => {
    change({ ...files, [place.file]: engine.setValue(files[place.file]!, place.path, JSON.stringify(select.value)) });
    document.getElementById('aggregation')?.focus();
  };
  return el('div', { className: 'size' }, el('label', {}, '重さの集計', select));
}

// ---- 面ごとの荷重 ----
function loadRows(): (string | Node)[][] {
  const { floors, surfaces, loads: { weights } } = analysis.building!;
  if (!('dead' in weights)) return [];
  const pick = (id: string, label: string, place: Place, now: string, options: [string, number][]) => {
    const select = el('select', { id, ariaLabel: label }, ...options.map(([value, weight]) =>
      el('option', { value, selected: value === now }, `${value}(${Number(weight.toFixed(4))} kN/m²)`))) as HTMLSelectElement;
    select.onchange = () => {
      change({ ...files, [place.file]: engine.setValue(files[place.file]!, place.path, JSON.stringify(select.value)) });
      document.getElementById(id)?.focus();
    };
    return select;
  };
  const dead = weights.dead.map((d): [string, number] => [d.id, d.weight]), live = weights.live.map((l): [string, number] => [l.id, l.seismic]);
  const total = new Map<string, number[]>();
  // 使われ方で区切った面は、2つの重さを持つ
  for (const l of analysis.wall_quantity!.surface_loads) for (const id of l.ids) total.set(id, [...(total.get(id) ?? []), l.weight]);
  return [...floors, ...surfaces].map(({ id, role, loads }) => {
    const places = analysis.load_places[id]!, weight = total.get(id);
    return [
      `${role} ${id}`,
      el('div', { className: 'picks' }, ...loads.dead.map((d, i) => pick(`dead_load-${id}${i ? `-${i}` : ''}`, `${id} の固定荷重`, places.dead[i]!, d, dead))),
      loads.live ? pick(`live_load-${id}`, `${id} の積載`, places.live!, loads.live, live) : '—',
      weight?.map((w) => Number(w.toFixed(4))).join('、') ?? '入れない',
    ];
  });
}

/** import で同じ行を使う面。1つを選び直すとほかも変わるので、名前を示す */
function sharedChoices(): HTMLElement[] {
  return ([['dead', '固定荷重'], ['live', '積載']] as const).flatMap(([key, label]) => {
    const users = new Map<string, string[]>();
    for (const [face, places] of Object.entries(analysis.load_places)) {
      for (const place of [places[key]].flat()) {
        if (!place) continue;
        const line = JSON.stringify(place);
        users.set(line, [...(users.get(line) ?? []), face]);
      }
    }
    return [...users.values()].filter((faces) => faces.length > 1).map((faces) =>
      el('p', { className: 'shared' }, `${faces.join('、')} の${label}は入力の同じ行で決めているので、1つを選び直すと一緒に変わります。`));
  });
}

// ---- 計算書の用紙と縮尺 ----
const PAPERS = ['A4', 'A4横', 'A3', 'A3横'];
const SCALES = [30, 50, 100, 150, 200];

function reportSetup(): HTMLElement {
  const { paper, scale } = analysis.building!.report, place = analysis.report_place;
  const now = { paper, scale: scale ? `1/${scale}` : 'auto' };
  const pick = (key: 'paper' | 'scale', label: string, options: [string, string][]) => {
    const select = el('select', { id: key }, ...options.map(([value, name]) => el('option', { value, selected: value === now[key] }, name))) as HTMLSelectElement;
    select.onchange = () => {
      const value = JSON.stringify(select.value);
      if (place) {
        change({ ...files, [place.file]: engine.setValue(files[place.file]!, [...place.path, key], value) });
      } else {
        const next = { ...now, [key]: select.value }, body = files[entry]!;
        change({ ...files, [entry]: `${body}${body.endsWith('\n') ? '' : '\n'}\n# 計算書の用紙と、図の縮尺\n[report]\npaper = "${next.paper}"\nscale = "${next.scale}"\n` });
      }
      document.getElementById(key)?.focus();
    };
    return el('label', {}, label, select);
  };
  const scales = [...new Set([...SCALES, ...(scale ? [scale] : [])])].sort((a, b) => a - b);
  return el('div', { className: 'size' },
    pick('paper', '計算書の用紙', PAPERS.map((p) => [p, p])),
    pick('scale', '図の縮尺', [['auto', '自動'], ...scales.map((n): [string, string] => [`1/${n}`, `1/${n}`])]));
}

// ---- 基礎 ----
const FOUNDATIONS: FoundationType[] = ['べた基礎', '布基礎'];

/** 種類、地耐力、凍結深度の欄。入力になければ、種類と地耐力の両方を決めたときに書き足す。値は補わない */
function foundationSetup(): HTMLElement {
  const now = analysis.building!.foundation, places = analysis.foundation_places;
  const none = now ? [] : [el('option', { value: '', selected: true }, '確かめない')];
  const type = el('select', { id: 'foundation' }, ...none, ...FOUNDATIONS.map((t) => el('option', { value: t, selected: t === now?.type }, t))) as HTMLSelectElement;
  const capacity = el('input', { id: 'capacity', type: 'number', min: '1', max: '1000', step: 'any', required: true, value: now ? String(now.bearing_capacity) : '' }) as HTMLInputElement;
  const set = (place: Place, value: string) => change({ ...files, [place.file]: engine.setValue(files[place.file]!, place.path, value) });
  const update = (id: string) => () => {
    if (!type.value || !capacity.checkValidity()) return;
    if (places) {
      if (id === 'foundation') set(places[0], JSON.stringify(type.value));
      else set(places[1], String(capacity.valueAsNumber));
    } else {
      const body = files[entry]!;
      change({ ...files, [entry]: `${body}${body.endsWith('\n') ? '' : '\n'}\n# 基礎の種類と、地盤の長期に生ずる力に対する許容応力度(地耐力) kN/m²\n[foundation]\ntype = "${type.value}"\nlong_term_bearing_capacity = ${capacity.valueAsNumber}\n` });
    }
    document.getElementById(id)?.focus();
  };
  // 凍結深度は省けるので、書かれていなければ表に書き足す。消したら項目ごと消す
  const frost = el('input', { id: 'frost', type: 'number', min: '0', max: '2000', step: 'any', disabled: !places, value: String(now?.frost_depth ?? '') }) as HTMLInputElement;
  frost.onchange = () => {
    // 0 より大きく 10 に満たない値は、m で書いた誤りとして計算が止まるので、書き込まない
    frost.setCustomValidity(frost.valueAsNumber > 0 && frost.valueAsNumber < 10 ? 'mm で入れてください' : '');
    if (!frost.checkValidity()) return;
    const place = analysis.frost_place, value = String(frost.valueAsNumber);
    if (!frost.value) {
      if (place) change({ ...files, [place.file]: engine.removeValue(files[place.file]!, place.path) });
    } else if (place) set(place, value);
    else {
      const { file, path } = places![0]; // [foundation] がなければ欄を使えない
      change({ ...files, [file]: engine.addValue(files[file]!, path.slice(0, -1), 'frost_depth', value) });
    }
    document.getElementById('frost')?.focus();
  };
  type.onchange = update('foundation');
  capacity.onchange = update('capacity');
  return el('div', { className: 'size' }, el('label', {}, '基礎', type), el('label', {}, '地耐力(長期)', capacity, 'kN/m²'), el('label', {}, '凍結深度', frost, 'mm'));
}

/** 基礎の仕様。断面図は計算書に描く */
function foundationTable(f: FoundationCheck): Node[] {
  return [
    el('h3', {}, `基礎の仕様(${f.type})`),
    ...(f.ok ? [] : [el('p', { className: 'ng' }, f.assumptions[0]!)]),
    el('div', { id: 'foundation-items' }, table(['部位', '項目', '仕様', '法令の基準', '判定'], f.items.map((x) => [
      x.part, x.name, el('td', { className: 'wrap' }, x.spec), el('td', { className: 'wrap' }, x.required),
      el('span', { className: x.ok ? 'ok' : 'ng' }, x.ok ? 'OK' : 'NG')]))),
    el('p', {}, '断面図と根拠は計算書に書きます。'),
  ];
}

// ---- 結果 ----
const up = (v: number) => (Math.ceil(v * 10 - 1e-6) / 10).toFixed(1);
const down = (v: number) => (Math.floor(v * 10 + 1e-6) / 10).toFixed(1);

const table = (head: string[], rows: (string | Node)[][]) => el('div', { className: 'scroll' }, el('table', {},
  el('thead', {}, el('tr', {}, ...head.map((h) => el('th', {}, h)))),
  el('tbody', {}, ...rows.map((r) => el('tr', {}, ...r.map((c) => (c instanceof HTMLTableCellElement ? c : el('td', {}, c))))))));

/** 壁の仕様と倍率。柱の条件で倍率が分かれる仕様は、短い名前の右に条件ごとの行を並べ、仕様の全体は表の下に書く */
function specTable(specs: WallSpec[]): Node[] {
  const isSplit = specs.some((s) => s.heading);
  const wrap = (text: string, props = {}) => el('td', { className: 'wrap', ...props }, text);
  const rows = specs.flatMap((s): (string | Node)[][] => {
    const { heading } = s;
    if (!heading) return [[s.symbol, wrap(s.spec, { colSpan: isSplit ? 2 : 1 }), s.multiplier?.toFixed(2) ?? '']];
    const rowSpan = s.variants.length;
    return s.variants.map((v, i) => [
      ...(i ? [] : [el('td', { rowSpan }, s.symbol), wrap(heading.title + heading.mark, { rowSpan })]), wrap(v.condition), v.formula]);
  });
  return [table(['符号', '仕様', ...(isSplit ? [''] : []), '倍率'], rows),
    ...specs.flatMap((s) => (s.heading ? [el('p', {}, `${s.heading.mark} ${s.spec}`)] : [])), el('br')];
}

/** 外皮から決めた屋内と屋外。外皮が書かれていなければ何も出さない */
function enclosure(): Node[] {
  const e = analysis.building?.enclosure;
  if (!e) return [];
  const m2 = (v: number) => v.toFixed(2);
  return [
    el('h3', {}, '外皮による屋内の判定'),
    table(['階', '床面積 [m²]', '吹抜け [m²]', '間仕切壁 [m²]'], e.storeys.map((s) => [s.name, m2(s.floor), m2(s.void), m2(s.partition + s.attic_partition)])), el('br'),
    // 上に屋根などがあるのに屋外とつながる面は、外皮のどこかが開いている
    table(['面', '使われ方と面積 [m²]', '外皮'], e.floors.map((f) => [f.id, f.parts.map(([use, area]) => `${use} ${m2(area)}`).join('、'),
      f.opening ? el('span', { className: 'ng' }, '開いている') : ''])),
  ];
}

const stepDetails = (s: Step, id: string, open: Set<string>, part = '') => el('details', { id, open: open.has(id) },
  el('summary', {}, part + (s.storey ? `${s.storey}階 ` : '') + s.title, el('b', {}, s.result)),
  el('p', {}, s.formula, el('br'), `= ${s.substitution}`),
  el('p', { className: 'src' }, `根拠: ${s.source.title}${s.source.unverified ? `(未確認: ${s.source.unverified})` : ''}`));

/** 柱の小径の確かめ方。書き方は「重さの集計」と同じ */
function columnMethod(now: ColumnMethod): HTMLElement {
  const place = analysis.column_method_place!;
  const options: [ColumnMethod, string][] = [['formula', '告示の算定式'], ['buckling', '座屈の理論式(表計算ツールの方法)']];
  const select = el('select', { id: 'column-method' }, ...options.map(([value, name]) => {
    // 負担する床面積は、算定式なら省ける。ないまま切り替えると、入力の誤りになる
    const ready = value === 'formula' || analysis.building!.column_sizing!.load_area !== null;
    return el('option', { value, selected: value === now, disabled: !ready }, ready ? name : `${name}。[column_size] に load_area がありません`);
  })) as HTMLSelectElement;
  select.onchange = () => {
    change({ ...files, [place.file]: engine.setValue(files[place.file]!, place.path, JSON.stringify(select.value)) });
    document.getElementById('column-method')?.focus();
  };
  return el('div', { className: 'size' }, el('label', {}, '小径の確かめ方', select));
}

/** 柱の小径 */
function columnTables(c: Columns, open: Set<string>): Node[] {
  const verdict = (ok: boolean | null) => ok === null ? '—' : el('span', { className: ok ? 'ok' : 'ng' }, ok ? 'OK' : 'NG');
  // 負担する面積は切り上げ、負担できる面積は切り捨てる
  const areaUp = (v: number) => (Math.ceil(v * 100 - 1e-6) / 100).toFixed(2);
  const areaDown = (v: number) => (Math.floor(v * 100 + 1e-6) / 100).toFixed(2);
  return [
    el('h3', {}, '柱の小径'),
    columnMethod(c.method),
    ...c.undecided.map((u) => el('p', { className: 'ng' }, `${u.item}: ${u.message}`)),
    ...c.steps.map((s) => stepDetails(s, `column-${s.id}`, open)),
    ...c.rules.map((r) => el('p', {}, `${r.symbol} = ${r.formula}`, el('br'), el('span', { className: 'src' }, `根拠: ${r.source.title}`))),
    ...(c.rules.length === 0 ? [] : [el('p', {}, '「—」は、面材の耐力壁がその向きに付くので、小径の検討を要しない向きです。有効細長比は、どの向きでも確かめます。' + (c.storeys.flat().some((x) => x.is_outer === false) ? '(内部)は、外壁に面しない柱です。外壁の重さを除いた荷重 Wni で確かめます。' : ''))]),
    ...[1, 0].flatMap((i) => (c.storeys[i]!.length ? [table([`${i + 1}階の柱`, '位置', '断面', '方向', 'l [mm]', '有効細長比', '判定', ...(c.method === 'formula' ? ['必要な小径 [mm]', '柱の小径 [mm]'] : ['負担する床面積 [m²]', '負担できる床面積 [m²]']), '判定'],
      c.storeys[i]!.flatMap((x) => x.checks.map((k) => [
        x.column, x.at.join(' ') + (x.is_outer === false ? '(内部)' : ''),
        x.section.id, k.direction.toUpperCase(), down(k.length), up(k.slenderness), verdict(k.is_stocky),
        k.required === null ? areaUp(x.load_area!) : up(k.required),
        k.is_enough === null ? '—' : k.allowable === null ? down(k.size) : areaDown(k.allowable), verdict(k.is_enough)]))), el('br')] : [])),
  ];
}

/** 四分割法の行。平面図で上から、左から並べ、壁率比と判定は2行に1つ書く */
function balanceRows(b: Balance): (string | Node)[][] {
  const order: (0 | 1)[] = b.direction === 'x' ? [1, 0] : [0, 1];
  return b.checks.flatMap((c) => order.map((i, row) => [
    row ? '' : `${b.storey}階 ${b.direction.toUpperCase()}${c.is_uncapped ? '(倍率の上限なし)' : ''}`,
    b.sides[i].name + (b.sides[i].as_storeys === null ? '' : b.sides[i].as_storeys === 1 ? '(平屋の値)' : `(${b.sides[i].as_storeys}階建ての値)`),
    up(b.sides[i].required), down(c.existing[i]), c.sufficiency_text[i],
    ...(row ? ['', ''] : [c.ratio_text, el('span', { className: c.ok ? 'ok' : 'ng' }, c.ok ? 'OK' : 'NG')]),
  ]));
}

/** 壁の向き。斜めなら、X軸からの角度 */
const bearingName = (b: Bearing) => typeof b === 'number' ? `斜め${b.toFixed(1)}°` : b.toUpperCase();

/** 区間の壁量。斜めの壁は、X方向と Y方向に数える分を並べる */
const segmentQuantity = ({ direction, quantity, counted: [x, y] }: Segment) =>
  typeof direction === 'number' ? `X ${down(x)}、Y ${down(y)}` : down(quantity);

/** 柱頭と柱脚の接合部。式と途中の値は計算書に書く */
function jointTables({ columns, undecided, unsupported }: Joints): Node[] {
  if (unsupported) return [];
  const n = (v: number) => (Math.ceil(v * 100 - 1e-6) / 100).toFixed(2);
  const end = (c: Connection | null) => (!c ? '—' : c.symbol ? `${c.symbol}(${c.strength.toFixed(1)} kN)`
    : el('span', { className: 'ng' }, `表の範囲を超える(${up(c.strength)} kN)`));
  return [
    el('h3', {}, '柱頭・柱脚の接合部(N値計算法)'),
    el('p', {}, '壁の倍率は、上限(7)をかける前の実際の和を使っています。符号は平12建告1460号 表三、( ) は必要耐力です。通し柱の、継ぎ目のない側は — です。'),
    ...undecided.map((u) => el('p', { className: 'ng' }, u.message)),
    ...[1, 0].flatMap((i) => [table([`${i + 1}階の柱`, '位置', 'N値', '柱頭', '柱脚'], columns[i]!.map((c) => [
      c.columns.join('、'), c.at.join(' ') + (c.is_corner ? '(出隅)' : ''),
      c.checks.map((x) => `${bearingName(x.direction)} ${n(x.n)}`).join('、'), end(c.head),
      c.is_foot_undecided ? el('span', { className: 'ng' }, '決められない') : end(c.foot)])), el('br')]),
  ];
}

function drawResult() {
  const w = analysis.wall_quantity, box = $('result');
  if (!w) {
    box.replaceChildren(el('h2', { className: 'ng' }, '計算していません'),
      el('p', {}, analysis.diagnostics.length ? '入力の誤りを直すと計算します。' : 'この版の対応範囲を外れています。理由は入力欄の下にあります。'),
      // 集計の仕方や基礎の種類を切り替えて止まったときに、戻せるようにする
      ...(analysis.building ? [loadAggregation(), foundationSetup()] : []), ...enclosure());
    return;
  }
  const open = new Set([...box.querySelectorAll('details[open]')].map((d) => d.id));
  const ng = (list: { storey: number; direction: string; ok: boolean }[]) =>
    list.filter((x) => !x.ok).map((x) => `${x.storey}階${x.direction.toUpperCase()}方向`).join('、');
  const [short, unbalanced] = [ng(w.judgements), ng(w.balances)];
  const nodes: Node[] = [
    el('h2', { className: short ? 'ng' : 'ok' }, short ? `壁量が足りません(${short})` : '壁量は足りています'),
    ...(unbalanced ? [el('h2', { className: 'ng' }, `壁の配置が偏っています(${unbalanced})`)] : []),
    ...(w.foundation && !w.foundation.ok ? [el('h2', { className: 'ng' }, `${w.foundation.type}は、この地耐力の地盤に使えません`)] : []),
    el('p', {}, `確かめたのは壁量、壁の配置(四分割法)${w.columns?.rules.length ? '、柱の小径' : ''}${w.joints.unsupported ? '' : '、柱頭・柱脚の接合部'}${w.foundation ? '、基礎の仕様' : ''}だけです。${w.columns ? '' : '柱の小径は、入力に column_size がないので計算していません。'}${w.foundation ? '基礎の強さ' : '基礎'}は計算していません。`),
    ...(analysis.warnings.length ? [el('p', { className: 'ng' }, `入力に、書き誤りかもしれない所が ${analysis.warnings.length} 件あります。「入力」の下の警告を見てください。`)] : []),
    ...(w.joints.ok ? [] : [el('p', { className: 'ng' }, w.joints.unsupported ?? '接合方法を告示の表から選べない柱があります。「柱頭・柱脚の接合部」を見てください。')]),
    ...(w.columns ? [el('p', { id: 'columns', className: w.columns.ok ? 'ok' : 'ng' }, w.columns.ok ? '柱の小径は足りています。'
      : '柱の小径が足りないか、確かめられない柱があります。下の「柱の小径」を見てください。')] : []),
    loadAggregation(),
    foundationSetup(),
    reportSetup(),
    table(['階・方向', '必要 [cm]', '存在 [cm]', '壁量充足率', '判定'], w.judgements.map((j) => [
      `${j.storey}階 ${j.direction.toUpperCase()}`, up(j.required), down(j.existing), j.sufficiency_text,
      el('span', { className: j.ok ? 'ok' : 'ng' }, j.ok ? 'OK' : 'NG')])),
    el('h3', {}, '壁の配置(四分割法)'),
    el('div', { id: 'balance' }, table(['階・方向', '側端部分', '必要 [cm]', '存在 [cm]', '壁量充足率', '壁率比', '判定'], w.balances.flatMap(balanceRows))),
    // 長方形と仮定する集計では、面ごとの荷重を使わない
    ...(w.surface_loads.length ? [el('details', { id: 'surface-loads', open: open.has('surface-loads') },
      el('summary', {}, '面ごとの荷重'), table(['面', '固定荷重', '積載(地震用)', '地震力に入れる重さ [kN/m²]'], loadRows()), ...sharedChoices())] : []),
    el('h3', {}, '必要壁量の計算過程'),
    ...w.steps.map((s) => stepDetails(s, `step-${s.id}`, open)),
    ...w.balance_steps.map((s) => stepDetails(s, `step-${s.id}`, open, `${s.as_storeys === 1 ? '平屋' : `${s.as_storeys}階`}建ての部分 `)),
    el('h3', {}, '存在壁量'),
    ...specTable(w.specs),
    ...w.segments.flatMap((rows, i) => [table([`${i + 1}階`, '区間', '符号', '倍率', '長さ [mm]', '壁量 [cm]'], rows.map((r) => [
      r.line, r.ends.join('〜'), r.symbols.join('+'), el('span', {}, ...withFractions(r.formula ?? r.multiplier.toFixed(2)), r.sum - r.multiplier > 1e-9 ? '(上限)' : ''),
      down(r.span[1] - r.span[0]), segmentQuantity(r)])), el('br')]),
    ...jointTables(w.joints),
    ...(w.columns ? columnTables(w.columns, open) : []),
    ...(w.foundation ? foundationTable(w.foundation) : []),
    ...enclosure(),
    el('h3', {}, '前提と、確かめていないこと'),
    el('ul', {}, ...[...w.assumptions, ...w.joints.assumptions, ...(w.columns?.assumptions ?? []), ...(w.foundation?.assumptions ?? [])].map((a) => el('li', {}, a))),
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

const named = (extension: string) => `${(analysis.building?.name ?? 'building').replace(/[\\/:*?"<>|\s]+/g, '_')}.${extension}`;

async function save(data: BlobPart, type: string, name: string) {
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

/** 保存したものを開くと、同じ物件になるか。開くときと同じ選び方で確かめる */
function reopens(list: [string, string][], data: string | Uint8Array<ArrayBuffer>): boolean {
  try {
    const again = typeof data === 'string' ? pick(list) : unpack(data, engine.isEntry);
    return again.entry === entry && again.opened.length === list.length;
  } catch { return false; }
}

// 入力に誤りがあっても保存できる。ファイルが1つなら、開いたときの名前で、分かれていれば ZIP にまとめる
$('save').onclick = async () => {
  const list = Object.entries(files), only = list.length === 1 ? files[entry] : undefined;
  try {
    const data = only ?? pack(files);
    if (only !== undefined) await save(data, 'application/toml', entry);
    else await save(data, 'application/zip', named('zip'));
    if (!reopens(list, data)) toast(`書き出しましたが、このままでは同じ物件として開き直せません。format = 1 を、${entry} の先頭だけに書いてください`);
  } catch (e) { toast(`保存できませんでした: ${(e as Error).message}`); }
};
$('ifc').onclick = async () => {
  try { await save(engine.ifc(input()), 'application/x-step', named('ifc')); } catch (e) { toast(`IFCを書き出せませんでした: ${e}`); }
};
$('pdf').onclick = async () => {
  const b = $<HTMLButtonElement>('pdf');
  b.disabled = true;
  toast('計算書を作っています。初回はフォントを読むため時間がかかります', true);
  try { await save(await engine.pdf(input()), 'application/pdf', named('pdf')); } catch (e) { toast(`計算書を作れませんでした: ${(e as Error).message}`); }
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
$('undo').onclick = () => { const u = undo.pop(); if (u) { ({ files, entry } = u); recalc(); } };
$('open').onclick = () => $('files').click();
/** 直接選んだ .toml から、物件のファイルを見分ける */
function pick(opened: [string, string][]) {
  const names = opened.filter(([, body]) => engine.isEntry(body)).map(([name]) => name);
  // format を書き忘れた project.toml も開き、誤りとして知らせる
  const usual = names.includes(ENTRY) || (!names.length && opened.some(([name]) => name === ENTRY));
  if (!usual && names.length > 1) throw new Error(`物件のファイルが2つ以上あります(${names.join('、')})。1つだけを選んでください`);
  return { entry: usual ? ENTRY : names[0], opened };
}

/** 選んだファイルを読む。ZIP は、ほかと混ぜずに1つだけ選ぶ。物件のファイルがなければ、entry は undefined */
async function read(list: File[]): Promise<{ texts: Files; entry: string | undefined }> {
  const zip = list.find((f) => /\.zip$/i.test(f.name));
  if (zip && list.length > 1) throw new Error('ZIP は1つだけを選んでください');
  const strange = list.find((f) => !/\.(toml|zip)$/i.test(f.name));
  if (strange) throw new Error(`${strange.name} は .toml でも .zip でもありません`);
  const { entry, opened } = zip
    ? unpack(new Uint8Array(await zip.arrayBuffer()), engine.isEntry)
    : pick(await Promise.all(list.map(async (f): Promise<[string, string]> => [f.name, decodeBody(f.name, await f.arrayBuffer())])));
  // macOS では濁点などが分かれた名前になることがある。その形で import に書かれていなければ、ふつうに打つ文字の形にそろえる。
  // 物件のファイルを含むときは今の物件と入れ替わるので、今の物件の書き方は見ない
  const texts = [...opened.map(([, body]) => body), ...(entry === undefined ? Object.values(files) : [])];
  const next: Files = {};
  const keyOf = (name: string) => (texts.some((t) => t.includes(name)) ? name : name.normalize('NFC'));
  for (const [name, body] of opened) {
    const key = keyOf(name);
    if (key in next) throw new Error(`同じ名前のファイル ${key} が2つあります`);
    next[key] = body;
  }
  return { texts: next, entry: entry === undefined ? undefined : keyOf(entry) };
}

$<HTMLInputElement>('files').onchange = async (e) => {
  const input = e.target as HTMLInputElement, list = [...(input.files ?? [])];
  if (!list.length) return;
  let next: Awaited<ReturnType<typeof read>>;
  try {
    next = await read(list);
  } catch (e) {
    toast(`開けませんでした: ${(e as Error).message}`);
    return;
  } finally { input.value = ''; }
  // 物件のファイルを含まないときは、今の物件に加えるモジュールとして扱う
  if (next.entry === undefined) change({ ...files, ...next.texts });
  else change(next.texts, false, next.entry);
  openFile(next.entry ?? Object.keys(next.texts)[0]!);
};

function layers() {
  const swatchOf = (color: string) => {
    const swatch = el('i');
    swatch.style.background = color;
    return swatch;
  };
  $('layers').replaceChildren(...LAYERS.map((l, i) => {
    const swatch = swatchOf(l.color);
    const b = el('button', { onclick: () => {
      const on = b.getAttribute('aria-pressed') !== 'true';
      b.setAttribute('aria-pressed', String(on));
      viewer?.toggle(i, on);
    } }, swatch, l.name);
    b.setAttribute('aria-pressed', 'true');
    return b;
  }), el('span', { className: 'back' }, swatchOf(BACK), '面の裏'));
}

/** 3D を狭くしないように、建物にない種類の面のボタンは出さない */
function trimLayers() {
  const buttons = $('layers').children;
  for (const [role, i] of Object.entries(PANEL)) (buttons[i] as HTMLElement | undefined)?.toggleAttribute('hidden', !analysis.panels.some((p) => p.role === role));
  document.querySelector('#layers .back')?.toggleAttribute('hidden', !analysis.panels.some((p) => p.has_sides));
}

function draft(): Input | null {
  try {
    const v = JSON.parse(localStorage.getItem(DRAFT) ?? 'null');
    // 以前の版は、project.toml から読むファイルの中身だけを残していた
    const kept: Input = typeof v.entry === 'string' ? v : { entry: ENTRY, texts: v };
    return kept.texts && typeof kept.texts === 'object' && Object.values(kept.texts).every((t) => typeof t === 'string') ? kept : null;
  } catch { return null; }
}

async function start() {
  const [sample] = await Promise.all([fetch('sample.json').then((r) => r.json() as Promise<Files>), engine.load()]);
  ({ entry, texts: files } = draft() ?? { entry: ENTRY, texts: sample });
  current = entry;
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

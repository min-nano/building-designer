// 本物のブラウザで、画面・計算・3D・書き出しが通ることを確かめる。
// 使い方: npm run build のあと node test/e2e.mjs [画像の保存先]
// 環境変数 COVERAGE を付けて両方を動かすと、カバレッジを web/coverage/lcov.info に書く。
import assert from 'node:assert/strict';
import { createReadStream, existsSync, readFileSync, readdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname } from 'node:path';
import { strToU8, zipSync } from 'fflate';

const { chromium } = createRequire(import.meta.url)('playwright');
const dist = `${import.meta.dirname}/../dist`;
const shots = process.argv[2];
const TYPE = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm' };
const server = createServer((q, r) => {
  const path = `${dist}${q.url === '/' ? '/index.html' : new URL(q.url, 'http://x').pathname}`;
  if (path.includes('..') && !path.startsWith(dist) || !existsSync(path)) { r.writeHead(404).end(); return; }
  r.writeHead(200, { 'content-type': TYPE[extname(path)] ?? 'application/octet-stream' });
  createReadStream(path).pipe(r);
});
await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
const url = `http://127.0.0.1:${server.address().port}/`;
// 日本語のファイル名を受け取るには UTF-8 の環境が要る
const browser = await chromium.launch({ env: { ...process.env, LC_ALL: 'C.UTF-8' }, args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'] });

// カバレッジは、ページを読み直すと消えるので、その前と最後に集める
const { CoverageReport } = process.env.COVERAGE ? await import('monocart-coverage-reports') : {};
const report = CoverageReport && new CoverageReport({
  outputDir: `${import.meta.dirname}/../coverage`,
  reports: ['lcovonly', 'console-details'],
  entryFilter: (e) => e.url.endsWith('/main.js'),
  sourceFilter: (path) => !path.includes('/gen/') && !path.includes('node_modules/'),
  sourcePath: (path) => `web/${path.slice(path.indexOf('src/'))}`,
});
const startCoverage = async (page) => { if (report) await page.coverage.startJSCoverage(); };
const collectCoverage = async (page) => { if (report) await report.add(await page.coverage.stopJSCoverage()); };

async function open(options, before) {
  const context = await browser.newContext(options);
  const page = await context.newPage();
  await startCoverage(page);
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error' && !m.text().includes('favicon')) errors.push(m.text()); });
  if (before) await page.addInitScript(before);
  await page.goto(url);
  await page.waitForFunction(() => window.app?.analysis().wall_quantity);
  return { page, errors };
}
const shot = async (page, name) => { if (shots) await page.screenshot({ path: `${shots}/${name}.png` }); };
const settle = (page) => page.waitForTimeout(500);
/** 視点: y と p は向き、d は遠さ、t は見ている点 */
const camera = (page) => page.evaluate(() => structuredClone(window.app.viewer.cam));
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-6, `${a} と ${b}`);

try {
  const { page, errors } = await open({ viewport: { width: 1280, height: 800 } });
  await settle(page);
  await shot(page, 'desktop');
  assert.match(await page.textContent('#result h2'), /足りています/);
  assert.match(await page.textContent('#result table'), /891\.4/);
  // 柱頭と柱脚の接合部。X1 Y5 は通し柱
  assert.match(await page.textContent('#result'), /C4X1 Y5\(出隅\)X 5\.00、Y 1\.00—ぬ\(30\.0 kN\)/);
  assert.match(await page.textContent('#result'), /C27X2 Y5X 0\.65ろ\(3\.4 kN\)へ\(10\.0 kN\)/);
  assert.doesNotMatch(await page.textContent('#result'), /選べない柱/);

  // 四分割法は、側端部分ごとに1行で、壁率比と判定を添える。1階Y方向は 910.0 と 591.5 cm
  const balance = () => page.locator('#balance tbody tr').evaluateAll((rows) => rows.map((r) => [...r.cells].map((c) => c.textContent)));
  assert.deepEqual((await balance()).slice(2, 4), [
    ['1階 Y', 'X1側', '204.4', '910.0', '4.45 > 1.0', '—', 'OK'], ['', 'X5側', '204.4', '591.5', '2.89 > 1.0', '', '']]);

  // 描いた画面が背景だけではないこと
  const countColors = () => page.evaluate(() => {
    const c = document.getElementById('canvas'), x = new OffscreenCanvas(c.width, c.height).getContext('2d');
    window.app.viewer.draw();
    return new Promise((ok) => requestAnimationFrame(() => {
      x.drawImage(c, 0, 0);
      const d = x.getImageData(0, 0, c.width, c.height).data, s = new Set();
      for (let i = 0; i < d.length; i += 400) s.add(`${d[i] >> 4},${d[i + 1] >> 4},${d[i + 2] >> 4}`);
      ok(s.size);
    }));
  });
  const colors = await countColors();
  assert.ok(colors > 8, `色の数 ${colors}`);
  // 描画の環境が失われても、戻れば描き直す
  await page.evaluate(async () => {
    const c = document.getElementById('canvas'), lost = c.getContext('webgl2').getExtension('WEBGL_lose_context');
    const next = (type) => new Promise((ok) => c.addEventListener(type, () => setTimeout(ok), { once: true }));
    const gone = next('webglcontextlost');
    lost.loseContext();
    await gone;
    const back = next('webglcontextrestored');
    lost.restoreContext();
    await back;
  });
  await settle(page);
  assert.equal(await countColors(), colors);

  // 3Dで梁を選び、断面を選び直すと、入力の該当行だけが変わる
  const canvas = await page.locator('#canvas').boundingBox();
  await page.click('button[data-angle=top]');
  await settle(page);
  const at = await page.evaluate(() => window.app.viewer.locate(window.app.analysis().bars.find((b) => b.id === 'R5')));
  await page.mouse.click(canvas.x + at[0], canvas.y + at[1]);
  assert.match(await page.textContent('#member h2'), /小屋梁 R5/);
  assert.match(await page.textContent('#member .size'), /120x210\(幅 120 × せい 210 mm\)/);
  await page.selectOption('#section', '120x240');
  const roof = await page.evaluate(() => window.app.files()['project.toml']);
  assert.match(roof, /R5 = .*section = "120x240"/);
  assert.match(roof, /# 小屋の横架材/);
  await shot(page, 'selected');
  await page.click('#undo');
  assert.match(await page.evaluate(() => window.app.files()['project.toml']), /R5 = .*section = "120x210"/);

  // 壁の仕様を選び直すと、入力の spec だけが変わり、壁量に反映される
  const start = await page.inputValue('#text');
  await page.fill('#text', start.replace('B = { type', 'D = { type = "plywood", mount = "outset", thickness = 9, nail = "CN50", spacing = [75, 150] }\nB = { type'));
  await page.evaluate(() => window.app.viewer.onSelect(window.app.analysis().bars.find((b) => b.item === 'walls.W1')));
  assert.equal(await page.inputValue('#spec'), 'A');
  assert.deepEqual(await page.locator('#spec option').evaluateAll((o) => o.map((x) => x.value)), ['A', 'D']);
  await page.selectOption('#spec', 'D');
  assert.match(await page.evaluate(() => window.app.files()['project.toml']), /W1 = \{ spec = "D", from = \["X1", "Y1"\], to = \["X2", "Y1"\], bottom = "1F土台", top = "2F梁", side = "-Y" \}/);
  assert.match(await page.textContent('#result table'), /1201\.2/); // 1092 + 91×(3.7−2.5)
  await shot(page, 'wall');

  // 倍率が柱の間隔で決まる壁は、仕様の選択肢に「配置による」、表に式を書く。面材でない壁は、種類の名前で呼ぶ
  const mud = 'coating = "both-sides", thickness = 70';
  await page.fill('#text', start.replace('B = { type', `M = { type = "mud-wall", ${mud} }\nH = { type = "mud-hanging-wall", ${mud}, hanging_height = 800 }\nB = { type`)
    .replace(/^(W1 = .*)spec = "A"(.*), side = "-Y"/m, '$1spec = "H"$2').replace(/^(W5 = .*)spec = "A"(.*), side = "-X"/m, '$1spec = "H"$2'));
  await page.evaluate(() => window.app.viewer.onSelect(window.app.analysis().bars.find((b) => b.item === 'walls.W1')));
  assert.equal(await page.textContent('#member h2'), '耐力壁(土塗壁) W1');
  assert.match(await page.textContent('#member'), /倍率 0\.33/);
  assert.match(await page.locator('#spec option[value=H]').textContent(), /倍率 配置による/);
  assert.match(await page.locator('#result tr', { hasText: '柱の小径150mm未満' }).first().textContent(), /0\.3÷柱間長さ/);
  // 柱の間隔が 1.5 m 以上の W5 は、同じ符号のまま別の行になる。共通の仕様は表の下に書く
  assert.equal(await page.locator('#result tr', { hasText: '柱間長さ1500mm以上' }).first().textContent(), '柱の小径150mm未満、柱間長さ1500mm以上0.1÷柱間長さ');
  assert.match(await page.textContent('#result'), /※ 土塗りの垂れ壁 塗り厚70mm/);
  assert.deepEqual(await page.locator('#result mfrac').first().locator('mn').allTextContents(), ['0.3', '0.91']);
  await page.selectOption('#spec', 'M');
  assert.match(await page.textContent('#member'), /倍率 1\.50/);

  // 壁量が足りていても、壁が片側に寄っていれば知らせる。倍率の和が 7 を超える所は、上限をかけない値でも確かめる
  const extra = ['+X', '-X'].map((side, i) => `P${i} = { spec = "A", from = ["X5", "Y4"], to = ["X5", "Y5"], bottom = "1F土台", top = "2F梁", side = "${side}" }\n`);
  await page.fill('#text', start.replace(/^W2[12] .*\n/gm, '').replace('[walls]\n', `[walls]\n${extra.join('')}`));
  assert.deepEqual(await page.locator('#result h2').allTextContents(), ['壁量は足りています', '壁の配置が偏っています(2階X方向)']);
  const rows = await balance();
  assert.deepEqual(rows.map((r) => r[0]).filter(Boolean), ['1階 X', '1階 Y', '1階 Y(倍率の上限なし)', '2階 X', '2階 Y']);
  assert.deepEqual(rows.slice(6, 8).map((r) => r.slice(3)), [['455.0', '4.06', '0.00 < 0.5', 'NG'], ['0.0', '0.00', '', '']]);
  await page.fill('#text', start);

  // 斜めの部材は、同じ形でも role で呼び名が変わる
  for (const role of ['柱', '斜材']) {
    await page.fill('#text', start.replace('[members]\n', `[members]\nS1 = { role = "${role}", from = ["X2", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"], alignment = "center", section = "120x120" }\n`));
    await page.evaluate(() => window.app.viewer.onSelect(window.app.analysis().bars.find((b) => b.item === 'members.S1')));
    assert.equal(await page.textContent('#member h2'), `${role} S1`);
    assert.match(await page.textContent('#member .size'), /幅.*せい/);
  }
  await page.click('button[data-angle=front]');
  await settle(page);
  await shot(page, 'inclined');
  await page.fill('#text', start);

  // 階の途中で終わる壁は、存在壁量に算入していないことを部材の欄にも書く
  await page.fill('#text', start.replace('[walls]\n', '[walls]\nQ1 = { spec = "A", from = ["X2", "Y1"], to = ["X4", "Y1"], bottom = "1F土台", top = { level = "1F土台", offset = 900 }, side = "-Y" }\n'));
  await page.evaluate(() => window.app.viewer.onSelect(window.app.analysis().bars.find((b) => b.item === 'walls.Q1')));
  assert.match(await page.textContent('#member'), /算入していません/);
  await shot(page, 'uncounted');
  await page.fill('#text', start);

  // 柱は断面を X と Y で示す。選び直したあとも、同じ欄で続けられる
  await page.evaluate(() => window.app.viewer.onSelect(window.app.analysis().bars.find((b) => b.item === 'members.C9')));
  assert.match(await page.textContent('#member .size'), /120x120\(X 120 × Y 120 mm\)/);
  await page.focus('#section');
  await page.selectOption('#section', '120x180');
  assert.match(await page.inputValue('#text'), /^C9 = .*section = "120x180"/m);
  assert.equal(await page.evaluate(() => document.activeElement.id), 'section');

  // 円の断面は円柱で描く。囲む四角の中でも、円の外を押したときは選ばない
  const logs = start.replace('[sections]\n', '[sections]\n"丸太" = { shape = "circle", diameter = 600 }\n').replace(/^(C9 = .*section = )"120x120"/m, '$1"丸太"');
  await page.fill('#text', logs);
  assert.match(await page.textContent('#member .size'), /丸太\(直径 600 mm\)/);
  await page.evaluate(() => window.app.viewer.onSelect(null));
  await page.click('button[data-angle=top]');
  await settle(page);
  const picked = (dx, dy) => page.evaluate(([dx, dy]) => {
    const { viewer, analysis } = window.app, bar = analysis().bars.find((b) => b.item === 'members.C9'), box = document.getElementById('canvas').getBoundingClientRect();
    const top = [bar.end[0] + dx, bar.end[1] + dy, bar.end[2]];
    const [x, y] = viewer.locate({ ...bar, start: top, end: top });
    return viewer.pick(viewer.at({ clientX: box.left + x, clientY: box.top + y }))?.item;
  }, [dx, dy]);
  assert.equal(await picked(-200, 200), 'members.C9');
  assert.notEqual(await picked(-270, 270), 'members.C9');
  assert.notEqual(await picked(3640, 1820), 'members.C9');
  await page.click('button[data-angle=all]');
  await settle(page);
  await shot(page, 'round');
  await page.fill('#text', start);

  // 続けて打った文字は、1回でまとめて取り消す
  await page.waitForTimeout(1300);
  await page.evaluate(() => {
    const t = document.getElementById('text');
    for (const c of '# メモ') { t.value += c; t.dispatchEvent(new Event('input')); }
  });
  assert.equal(await page.inputValue('#text'), `${start}# メモ`);
  await page.click('#undo');
  assert.equal(await page.inputValue('#text'), start);

  // 用紙と縮尺を選ぶと、入力の [report] だけが変わる。なければ書き足す
  assert.deepEqual([await page.inputValue('#paper'), await page.inputValue('#scale')], ['A4', 'auto']);
  await page.selectOption('#paper', 'A3横');
  await page.selectOption('#scale', '1/100');
  assert.equal(await page.inputValue('#text'), start.replace('paper = "A4"', 'paper = "A3横"').replace('scale = "auto"', 'scale = "1/100"'));
  await page.fill('#text', start.replace(/\n[^\n]*\n\[report\][^[]*/, '\n'));
  await page.selectOption('#scale', '1/200');
  assert.match(await page.inputValue('#text'), /\n\[report\]\npaper = "A4"\nscale = "1\/200"\n$/);
  await shot(page, 'report-setup');
  // 最後に改行がない入力でも、前の行につなげない
  await page.fill('#text', start.replace(/\n[^\n]*\n\[report\][^[]*/, '\n').trimEnd());
  await page.selectOption('#paper', 'A3');
  assert.match(await page.inputValue('#text'), /\}\n\n[^\n]*\n\[report\]\npaper = "A3"\n/);
  await page.fill('#text', start);

  // 基礎の種類と地耐力を選ぶと、入力の1項目だけが変わり、仕様の表も変わる
  const base = () => page.textContent('#foundation-items');
  assert.deepEqual([await page.inputValue('#foundation'), await page.inputValue('#capacity')], ['べた基礎', '30']);
  assert.match(await base(), /縦横に D10以上@300以下/);
  await page.selectOption('#foundation', '布基礎');
  await page.fill('#capacity', '50');
  await page.press('#capacity', 'Enter');
  assert.equal(await page.inputValue('#text'), start.replace('type = "べた基礎"', 'type = "布基礎"').replace('capacity = 30 ', 'capacity = 50 '));
  assert.match(await base(), /360 mm以上/);
  await shot(page, 'foundation');
  // 凍結深度は書かれていなければ書き足し、次からは値だけを変える
  assert.equal(await page.inputValue('#frost'), '');
  for (const [depth, pattern] of [['600', /600 mm以上/], ['100', /240 mm以上、かつ凍結深度 100 mm/], ['0450', /450 mm以上/]]) {
    await page.fill('#frost', depth);
    await page.press('#frost', 'Enter');
    assert.equal((await page.inputValue('#text')).split(`\nfrost_depth = ${Number(depth)}\n`).length, 2);
    assert.match(await base(), pattern);
  }
  // 範囲の外の値は書き込まない
  for (const wrong of ['3000', '0.6']) {
    await page.fill('#frost', wrong);
    await page.press('#frost', 'Enter');
    assert.match(await page.inputValue('#text'), /\nfrost_depth = 450\n/);
  }
  // 消すと、書かれていない状態に戻る
  await page.fill('#frost', '');
  await page.press('#frost', 'Enter');
  assert.doesNotMatch(await page.inputValue('#text'), /frost_depth/);
  assert.match(await base(), /240 mm以上、かつ凍結深度より深く/);
  await page.fill('#capacity', '25');
  await page.press('#capacity', 'Enter');
  assert.match(await page.textContent('#result'), /布基礎は、この地耐力の地盤に使えません/);
  // 範囲の外の値は書き込まない
  await page.fill('#capacity', '0');
  await page.press('#capacity', 'Enter');
  assert.match(await page.inputValue('#text'), /capacity = 25 /);
  // 入力になければ、種類と地耐力の両方を決めたときに書き足す
  await page.fill('#text', start.replace(/\n[^\n]*\n\[foundation\][^[]*/, '\n').trimEnd());
  assert.equal(await page.locator('#foundation-items').count(), 0);
  await page.selectOption('#foundation', '布基礎');
  assert.doesNotMatch(await page.inputValue('#text'), /\[foundation\]/);
  await page.fill('#capacity', '70');
  await page.press('#capacity', 'Enter');
  assert.match(await page.inputValue('#text'), /\}\n\n[^\n]*\n\[foundation\]\ntype = "布基礎"\nlong_term_bearing_capacity = 70\n$/);
  assert.match(await base(), /240 mm以上/);
  await page.fill('#text', start);

  // 重さの集計の仕方を選ぶと、入力の1項目だけが変わり、計算し直す
  assert.equal(await page.inputValue('#aggregation'), 'actual');
  await page.selectOption('#aggregation', 'rectangle');
  assert.equal(await page.inputValue('#text'), start.replace('aggregation = "actual"', 'aggregation = "rectangle"'));
  assert.match(await page.textContent('#step-lw-1 summary'), /1階 単位面積あたりの必要壁量 Lwi\d+ \[cm\/m²\]/);
  await shot(page, 'rectangle');
  assert.equal(await page.locator('#surface-loads').count(), 0); // 面ごとの荷重は使わない
  await page.selectOption('#aggregation', 'actual');
  assert.equal(await page.inputValue('#text'), start);

  // 重さの表がない集計の仕方は選べず、足りない表を示す
  await page.fill('#text', start.replace(/\[loads\.rectangle\][^[]*/, ''));
  assert.ok(await page.locator('#aggregation option[value=rectangle]').evaluate((o) => o.disabled));
  assert.match(await page.textContent('#aggregation'), /\[loads\.rectangle\] に重さがありません/);
  await page.fill('#text', start);

  // 切り替えた先で計算が止まっても、元の集計の仕方に戻せる
  const unchosen = start.replace('dead_load = "合板24", live_load = "居室", ', '').replace('aggregation = "actual"', 'aggregation = "rectangle"');
  await page.fill('#text', unchosen);
  assert.match(await page.textContent('#result h2'), /壁量は足りています/);
  await page.selectOption('#aggregation', 'actual');
  assert.match(await page.textContent('#result h2'), /計算していません/);
  await page.selectOption('#aggregation', 'rectangle');
  assert.equal(await page.inputValue('#text'), unchosen);
  await page.fill('#text', start);

  // 柱の小径。求め方を切り替えると、入力のその値だけが変わる
  assert.match(await page.textContent('#columns'), /足りています/);
  assert.match(await page.textContent('#result'), /C5X2 Y1120x120X2560\.074\.0OK1\.71——/);
  assert.equal(await page.inputValue('#column-method'), 'buckling');
  await page.selectOption('#column-method', 'formula');
  assert.equal(await page.inputValue('#text'), start.replace('method = "buckling"', 'method = "formula"'));
  assert.equal(await page.evaluate(() => document.activeElement.id), 'column-method');
  assert.match(await page.textContent('#columns'), /足りないか/);
  assert.match(await page.textContent('#result'), /C5X2 Y1120x120X2560\.0.*120x120Y2560\.074\.0OK128\.5120\.0NG/);
  await page.locator('#column-method').scrollIntoViewIfNeeded();
  await shot(page, 'columns');
  await page.fill('#text', start.replace(', frame = 1.30', ''));
  assert.match(await page.textContent('#result'), /column_size: .*架構用の積載 frame がありません/);
  // 床を割り振らずに、どの柱も同じ面積と仮定する
  await page.fill('#text', start.replace('load_area = "nearest"', 'load_area = 5.0'));
  assert.match(await page.textContent('#result'), /C5X2 Y1120x120X2560\.074\.0OK5\.00——/);
  // 負担する床面積がなければ、座屈の理論式は選べない
  await page.fill('#text', start.replace('method = "buckling"', 'method = "formula"').replace('load_area = "nearest"', ''));
  assert.match(await page.textContent('#column-method option:disabled'), /load_area がありません/);
  // 外壁に面しない柱を足す
  const post = (id, from, to) => `${id} = { role = "柱", from = ["X3", "Y3", "${from}"], to = ["X3", "Y3", "${to}"], section = "120x120", material = "すぎ無等級" }\n`;
  await page.fill('#text', start.replace('\nC29 = ', `\n${post('C91', '1F土台', '2F梁')}${post('C92', '2F梁', 'RFL')}C29 = `));
  assert.match(await page.textContent('#result'), /\(内部\)は、外壁に面しない柱です/);
  assert.match(await page.textContent('#result'), /C91X3 Y3\(内部\)120x120X[\d.]+OK3\.39/);
  await page.fill('#text', start.replace(/\[column_size\][^[]*/, ''));
  assert.equal(await page.locator('#columns').count(), 0);
  assert.match(await page.textContent('#result'), /column_size がないので計算していません/);
  await page.fill('#text', start);

  // 面の荷重を選び直すと、その面の行だけが変わり、計算し直す
  const stock = start.replace('"瓦屋根" =', '"太陽光" = 0.15\n"モルタル" = 1.10\n"瓦屋根" =').replace('"居室" =', '"書庫" = { seismic = 2.10 }\n"居室" =')
    .replace(/(R1 = \{ role = "屋根", dead_load = )"瓦屋根"/, '$1["瓦屋根", "モルタル"]');
  await page.fill('#text', stock);
  await page.click('#surface-loads summary');
  assert.equal(await page.inputValue('#dead_load-F2'), '合板24');
  await page.selectOption('#dead_load-F2', 'モルタル');
  await page.selectOption('#live_load-F2', '書庫');
  await page.selectOption('#dead_load-R1-1', '太陽光'); // 並べて重ねた2つめ
  assert.equal(await page.inputValue('#text'), stock.replace('dead_load = "合板24", live_load = "居室"', 'dead_load = "モルタル", live_load = "書庫"').replace('["瓦屋根", "モルタル"]', '["瓦屋根", "太陽光"]'));
  assert.match(await page.textContent('#step-top-1 summary'), /42\.40 \[kN\]/); // (1.10+2.10)×13.2496
  assert.match(await page.textContent('#surface-loads'), /屋根 R1.*0\.89外壁|屋根 R1.*0\.89屋根/);
  assert.equal(await page.evaluate(() => document.activeElement.id), 'dead_load-R1-1');
  assert.equal(await page.locator('.shared').count(), 0);
  await shot(page, 'surface-loads');
  await page.fill('#text', start);

  // 図の縮尺が用紙に収まらないと、計算書を作れない理由を示し、ほかの操作は続けられる
  await page.fill('#text', start.replace('scale = "auto"', 'scale = "1/20"'));
  assert.equal(await page.inputValue('#scale'), '1/20');
  await page.click('#pdf');
  await page.waitForFunction(() => /計算書を作れませんでした.*1\/20/.test(document.getElementById('toast').textContent));
  assert.ok(await page.isEnabled('#pdf'));

  // 重なった倍率の和が上限を超える区間には、そのことを添える
  await page.fill('#text', start.replace('[walls]\n', ['+Y', '-Y'].reduce((t, side, i) => `${t}Z${i} = { spec = "A", from = ["X1", "Y3"], to = ["X3", "Y3"], bottom = "1F土台", top = "2F梁", side = "${side}" }\n`, '[walls]\nZ2 = { spec = "C", from = ["X1", "Y3"], to = ["X3", "Y3"], bottom = "1F土台", top = "2F梁" }\n'))
    .replace('[members]\n', '[members]\nZ3 = { role = "柱", from = ["X3", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"], section = "120x120" }\n'));
  assert.match(await page.textContent('#result'), /7\.00\(上限\)/);

  // 接合部は、上限をかける前の和で求める。告示の表の範囲を超えれば、必要な耐力を示して知らせる
  await page.fill('#text', start.replace('W9 = { spec = "B"', 'W9 = { spec = "C"').replace(', foot = "to" }', ' }')
    .replace('[walls]\n', '[walls]\nZ4 = { spec = "A", from = ["X1", "Y5"], to = ["X2", "Y5"], bottom = "1F土台", top = "2F梁", side = "-Y" }\n'));
  await page.waitForFunction(() => /X 8\.20、Y 1\.00—表の範囲を超える\(43\.4 kN\)/.test(document.getElementById('result').textContent));
  assert.match(await page.textContent('#result'), /接合方法を告示の表から選べない柱があります/);
  assert.match(await page.textContent('#result h2'), /壁量は足りています/);

  // 引抜き力を受ける1階の柱が決まらなければ、理由を示す
  await page.fill('#text', start.split('\n').filter((l) => !/^(C6|C2|W2) = /.test(l)).join('\n')
    .replace('C26 = { role = "柱"', 'C2 = { role = "柱", from = ["X5", "Y1", "2F梁"], to = ["X5", "Y1", "RFL"], section = "120x120" }\nC26 = { role = "柱"')
    .replace('from = ["X5", "Y1"], to = ["X5", "Y2"], bottom = "1F土台"', 'from = ["X5", "Y2"], to = ["X5", "Y4"], bottom = "1F土台"'));
  await page.waitForFunction(() => /柱 C2\(X5 Y1\) の真下に1階の柱がなく/.test(document.getElementById('result').textContent));

  // 外壁と屋根の面を3Dに描き、屋内の判定を示す。屋根がなければ、小屋梁面の上が屋外なので止め、外皮がなければ書くように知らせる
  const bare = start.slice(0, start.indexOf('# 外壁、屋根、間仕切壁\n'));
  const wall = (id, [a, b], [c, d], [low, high]) => `${id} = { role = "外壁", dead_load = "外壁", thickness = 100, outline = [["${a}", "${b}", "${low}"], ["${c}", "${d}", "${low}"], ["${c}", "${d}", "${high}"], ["${a}", "${b}", "${high}"]] }\n`;
  const round = [['X1', 'Y1'], ['X5', 'Y1'], ['X5', 'Y5'], ['X1', 'Y5']];
  const outer = [['1F土台', '2F梁'], ['2F梁', 'RFL']].flatMap((z, i) => round.map((p, k) => wall(`E${i}${k}`, p, round[(k + 1) % 4], z))).join('');
  const hipped = round.map(([x, y], k) => `R${k}0 = { role = "屋根", dead_load = "瓦屋根", thickness = 100, outline = [["${x}", "${y}", "RFL"], ["${round[(k + 1) % 4].join('", "')}", "RFL"], { at = ["X3", "Y3", "RFL"], offset = [0, 0, 728] }] }\n`).join('');
  await page.fill('#text', `${bare}${outer}${hipped}`);
  await page.waitForFunction(() => /小屋裏の下 13\.25/.test(document.getElementById('result').textContent));
  assert.match(await page.textContent('#result h2'), /足りています/);
  assert.equal(await page.evaluate(() => window.app.analysis().panels.length), 12);
  await settle(page);
  await shot(page, 'envelope');
  // 間仕切壁は、屋内の判定を変えずに、面積と重さに入る
  const weight = async () => Number((await page.textContent('#step-weight-1 summary')).match(/([\d.]+) \[kN\]/)[1]);
  const unloaded = await weight();
  assert.match(await page.textContent('#result'), /1F、2F には間仕切壁が書かれていない/);
  await page.fill('#text', `${bare}${outer}${hipped}${wall('P1', ['X1', 'Y3'], ['X5', 'Y3'], ['1F土台', 'RFL']).replaceAll('外壁', '間仕切壁').replace('thickness = 100, ', '')}`);
  await page.waitForFunction(() => /1F13\.250\.0010\.19/.test(document.getElementById('result').textContent));
  assert.ok(Math.abs(await weight() - unloaded - 0.3 * 3.64 * (2.7 + 2.8 / 2)) < 0.011); // 1階の下半分は入らない
  assert.equal(await page.evaluate(() => window.app.analysis().panels.filter((p) => p.role === '間仕切壁').length), 1);
  await settle(page);
  await shot(page, 'partition');
  await page.fill('#text', `${bare}${outer}`);
  await page.waitForFunction(() => /屋外\(下は屋内\) 13\.25/.test(document.getElementById('result').textContent));
  assert.match(await page.textContent('#problems'), /surfaces\.RF.*上が屋外の所が 13\.25 m².*role を屋外床に/);
  // 屋上なら屋外床と書けば計算でき、図にも描く
  const terrace = bare.replace('RF = { role = "床", ', 'RF = { role = "屋外床", thickness = 50, ');
  assert.notEqual(terrace, bare);
  await page.fill('#text', `${terrace}${outer}`);
  await page.waitForFunction(() => /屋外床 RF の 13\.25 m² は、屋上とみなしています/.test(document.getElementById('result').textContent));
  assert.equal(await page.evaluate(() => window.app.analysis().panels.filter((p) => p.role === '屋外床').length), 1);
  // 表と裏が逆の面は、名前を示して止め、裏の色で描く
  const flipped = outer.replace(/^(E00 .*outline = \[)(\[.*?\]), (\[.*?\]), (\[.*?\]), (\[.*?\])\]/m, '$1$5, $4, $3, $2]');
  assert.notEqual(flipped, outer);
  await page.fill('#text', `${bare}${flipped}${hipped}`);
  await page.waitForFunction(() => /surfaces\.E00.*表と裏が逆です/.test(document.getElementById('problems').textContent));
  await settle(page);
  await shot(page, 'reversed');
  // 屋根を1枚だけ書き忘れたときは、開いている所を示して止める
  await page.fill('#text', `${bare}${outer}${hipped.replace(/^R00 .*\n/m, '')}`);
  await page.waitForFunction(() => /RF[^R]*13\.25開いている/.test(document.getElementById('result').textContent));
  assert.match(await page.textContent('#problems'), /surfaces\.RF.*屋外とつながっています/);
  // 東の半分が平屋の建物。上に2階のない側端部分は、平屋の必要壁量で確かめる。壁量も配置も足りなければ、両方を知らせる
  const level = (id, role, load, [x0, x1], z) => `${id} = { role = "${role}", dead_load = "${load}",${role === '床' ? '' : ' thickness = 100,'} outline = [["${x0}", "Y1", "${z}"], ["${x1}", "Y1", "${z}"], ["${x1}", "Y5", "${z}"], ["${x0}", "Y5", "${z}"]] }\n`;
  const [west, east] = [['X1', 'X3'], ['X3', 'X5']];
  const upstairs = [['X1', 'Y1'], ['X3', 'Y1'], ['X3', 'Y5'], ['X1', 'Y5']];
  const leanTo = bare.replace(/^(W2\d|F2|RF) .*\n/gm, '')
    + level('F2', '床', '合板24', west, '2F梁').replace(', outline', ', live_load = "居室", outline') + level('LF', '床', '天井断熱', east, '2F梁') + level('RF', '床', '天井断熱', west, 'RFL')
    + round.map((p, k) => wall(`E${k}`, p, round[(k + 1) % 4], ['1F土台', '2F梁'])).join('') + upstairs.map((p, k) => wall(`U${k}`, p, upstairs[(k + 1) % 4], ['2F梁', 'RFL'])).join('')
    + level('LR', '屋根', '瓦屋根', east, '2F梁') + level('RR', '屋根', '瓦屋根', west, 'RFL');
  await page.fill('#text', leanTo);
  await page.waitForFunction(() => /平屋の値/.test(document.getElementById('balance')?.textContent));
  assert.deepEqual((await balance()).map((r) => r[1]), ['Y5側', 'Y1側', 'X1側', 'X5側(平屋の値)', 'Y5側', 'Y1側', 'X1側', 'X3側']);
  // 建物全体の段と同じ題名なので、どちらの値かを添える
  assert.match(await page.textContent('#step-side-lw-1-1 summary'), /^平屋建ての部分 1階 単位面積あたりの必要壁量 Lwi/);
  assert.match(await page.textContent('#step-lw-1 summary'), /^1階 /);
  assert.deepEqual(await page.locator('#result h2').allTextContents(), ['壁量が足りません(2階X方向、2階Y方向)', '壁の配置が偏っています(2階X方向、2階Y方向)']);
  await page.fill('#text', bare);
  await page.waitForFunction(() => !/外皮による/.test(document.getElementById('result').textContent));
  assert.match(await page.textContent('#problems'), /外皮がありません/);
  await page.fill('#text', start);

  // 3階建て。階数の少ない側端部分の値と、接合部を計算していない理由を示す
  await page.fill('#text', readFileSync(`${import.meta.dirname}/../../examples/sample-three-storeys/project.toml`, 'utf8'));
  await page.waitForFunction(() => /2階建ての値/.test(document.getElementById('balance')?.textContent));
  assert.deepEqual((await balance()).map((r) => r[1]).filter((t) => t.includes('(')), ['X5側(平屋の値)', 'X4側(2階建ての値)']);
  assert.match(await page.textContent('#step-side-lw-2-2 summary'), /^2階建ての部分 2階 単位面積あたりの必要壁量 Lwi/);
  assert.match(await page.textContent('#result'), /柱頭・柱脚の接合部は計算していません/);
  assert.doesNotMatch(await page.textContent('#result'), /柱頭・柱脚の接合部\(N値計算法\)/);
  await settle(page);
  await shot(page, 'three-storeys');
  // 布基礎は2階建てまで。選んで計算が止まっても、べた基礎に戻せる
  await page.selectOption('#foundation', '布基礎');
  await page.fill('#capacity', '50');
  await page.press('#capacity', 'Enter');
  assert.match(await page.textContent('#result h2'), /計算していません/);
  await page.selectOption('#foundation', 'べた基礎');
  assert.match(await page.textContent('#foundation-items'), /底盤補強筋/);
  // 柱の小径は2階建てだけに対応している。理由だけを示し、確かめたことに入れない
  await page.fill('#text', `${await page.inputValue('#text')}\n[column_size]\nmethod = "formula"\n`);
  await page.waitForFunction(() => /足りないか/.test(document.getElementById('columns')?.textContent));
  assert.match(await page.textContent('#result'), /column_size: 柱の小径の検討は、2階建てだけに対応しています/);
  assert.doesNotMatch(await page.textContent('#result'), /検討を要しない向き|\(四分割法\)、柱の小径/);
  await page.fill('#text', start);

  // 平面で斜めの壁。壁量は X方向と Y方向に分けて、N値の向きは角度で示す
  await page.fill('#text', readFileSync(`${import.meta.dirname}/../../examples/sample-slanted/project.toml`, 'utf8'));
  await page.waitForFunction(() => /斜め26\.6°/.test(document.getElementById('result')?.textContent));
  assert.match(await page.textContent('#result'), /X 366\.2、Y 91\.5/);
  assert.match(await page.textContent('#result'), /X 0\.79、斜め26\.6° 1\.43/);
  assert.equal(await page.textContent('#result h2'), '壁量は足りています');
  await settle(page);
  await shot(page, 'slanted');
  await page.fill('#text', start);

  // 対応範囲の外では、入力の誤りとは別の案内を出す
  await page.fill('#text', start.replace(/^F2 = .*\n/m, ''));
  assert.match(await page.textContent('#result'), /対応範囲を外れています/);
  assert.match(await page.textContent('#problems'), /storeys\.2F/);
  await page.fill('#text', start);

  // ドラッグで回し、Shift を押すと動かす
  const middle = [canvas.x + canvas.width / 2, canvas.y + canvas.height / 2];
  const drag = async (dx, dy, from = middle) => {
    await page.mouse.move(...from);
    await page.mouse.down();
    await page.mouse.move(from[0] + dx, from[1] + dy, { steps: 4 });
    await page.mouse.up();
  };
  await page.click('button[data-angle=all]');
  await settle(page);
  const home = await camera(page);
  await drag(100, 40);
  const turned = await camera(page);
  near(turned.y, home.y - 0.6);
  near(turned.p, home.p + 0.24);
  near(turned.d, home.d);
  // 画面の端にある部材の上から回しても、画面の中心を軸にする
  const edge = await page.evaluate(() => {
    const { viewer, analysis } = window.app, c = document.getElementById('canvas');
    const off = ([x, y]) => Math.hypot(x - c.clientWidth / 2, y - c.clientHeight / 2);
    return analysis().bars.map((b) => viewer.locate(b)).reduce((a, b) => (off(b) > off(a) ? b : a));
  });
  assert.ok(Math.hypot(edge[0] - canvas.width / 2, edge[1] - canvas.height / 2) > 100, `端の部材 ${edge}`);
  await drag(-60, 20, [canvas.x + edge[0], canvas.y + edge[1]]);
  const again = await camera(page);
  near(again.y, turned.y + 0.36);
  near(again.p, turned.p + 0.12);
  again.t.forEach((v, i) => near(v, home.t[i]));
  await page.keyboard.down('Shift');
  await drag(100, 0);
  await page.keyboard.up('Shift');
  const panned = await camera(page);
  assert.deepEqual([panned.y, panned.p, panned.d], [again.y, again.p, again.d]);
  assert.ok(Math.hypot(...panned.t.map((v, i) => v - again.t[i])) > 0.1);

  // ホイールは拡大、トラックパッドの2本指は移動、ピンチは拡大。Safari のピンチと回転は gesture で届く
  const wheel = (...events) => page.evaluate((list) => {
    const c = document.getElementById('canvas'), b = c.getBoundingClientRect();
    for (const e of list) c.dispatchEvent(new WheelEvent('wheel', { cancelable: true, clientX: b.x + b.width / 2, clientY: b.y + b.height / 2, ...e }));
    return structuredClone(window.app.viewer.cam);
  }, events);
  const pause = () => page.waitForTimeout(300); // 続けて回したとはみなされないように待つ
  const zoomed = await wheel({ deltaY: -3, deltaMode: 1 });
  assert.ok(zoomed.d < panned.d);
  await pause();
  const slid = await wheel({ deltaX: 30, deltaY: 12 });
  assert.ok(slid.d === zoomed.d && Math.hypot(...slid.t.map((v, i) => v - zoomed.t[i])) > 0.01);
  const pinched = await wheel({ deltaY: 10, ctrlKey: true });
  near(pinched.d, slid.d * Math.exp(0.12));
  const gestured = await page.evaluate(() => {
    const c = document.getElementById('canvas'), b = c.getBoundingClientRect();
    const send = (type, scale, rotation) => c.dispatchEvent(Object.assign(new Event(type, { cancelable: true }), { scale, rotation, clientX: b.x + b.width / 2, clientY: b.y + b.height / 2 }));
    send('gesturestart', 1, 0); send('gesturechange', 2, 90); send('gestureend', 2, 90);
    send('gesturechange', 4, 0); // 終わったあとは動かさない
    return structuredClone(window.app.viewer.cam);
  });
  near(gestured.d, pinched.d / 2);
  near(gestured.y, pinched.y - Math.PI / 2);

  // マウスの1目盛りは拡大。続く小さい値も、同じ操作の途中なら移動に切り替えない
  await pause();
  const notch = { deltaY: 100, wheelDeltaY: -120 }, small = { deltaY: 3, wheelDeltaY: -9 };
  const out = await wheel(notch, small);
  near(out.d, gestured.d * Math.exp(103 * 0.0022));
  await pause();
  const moved = await wheel(small);
  assert.ok(moved.d === out.d && Math.hypot(...moved.t.map((v, i) => v - out.t[i])) > 0);
  // トラックパッドで Alt を押すと回す
  await pause();
  near((await wheel({ deltaX: 10, deltaY: 5, altKey: true })).y, moved.y + 0.06);
  // 1ページ分の指定でも、1回で動く量には上限がある
  await pause();
  near((await wheel({ deltaY: 1, deltaMode: 2 })).d, moved.d * Math.exp(120 * 0.0022));
  // マウスの横向きのホイールでも拡大する。機器の種類を決めておけば、小さい値でもマウスとして扱う
  await pause();
  const paged = await camera(page);
  near((await wheel({ deltaX: 3, deltaMode: 1 })).d, paged.d * Math.exp(54 * 0.0022));
  await page.evaluate(() => { window.app.viewer.wheelDevice = 'mouse'; });
  near((await wheel(small)).d, paged.d * Math.exp(57 * 0.0022));
  await page.evaluate(() => { window.app.viewer.wheelDevice = 'auto'; });

  // キーで回す・拡大する・選択を外す
  await page.focus('#canvas');
  const unkeyed = await camera(page);
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('+');
  const keyed = await camera(page);
  near(keyed.y, unkeyed.y - 13 * 0.006);
  near(keyed.d, unkeyed.d * 0.88);
  await page.keyboard.press('-');
  near((await camera(page)).d, keyed.d * 1.14);

  // 部材のダブルクリックで近づき、何もない所のダブルクリックで全体に戻る。Esc で選択を外す
  await page.click('button[data-angle=top]');
  await settle(page);
  const beam = () => page.evaluate(() => window.app.viewer.locate(window.app.analysis().bars.find((b) => b.id === 'R5')));
  const [bx, by] = await beam();
  await page.mouse.dblclick(canvas.x + bx, canvas.y + by);
  await settle(page);
  assert.match(await page.textContent('#member h2'), /R5/);
  near((await camera(page)).d, 3.52 * 1.8); // 軒桁の面の間
  await page.keyboard.press('Escape');
  assert.ok(await page.isHidden('#member'));
  await page.click('button[data-angle=all]');
  await settle(page);
  await page.mouse.dblclick(canvas.x + canvas.width - 5, canvas.y + canvas.height / 2);
  await settle(page);
  near((await camera(page)).d, home.d);

  // 側面から見る
  await page.click('button[data-angle=side]');
  await settle(page);
  const side = await camera(page);
  near(side.y, 0);
  near(side.p, 0);

  // 選んだ部材を入力から消すと、部材の欄も閉じる
  await page.click('button[data-angle=top]');
  await settle(page);
  const chosen = await beam();
  await page.mouse.click(canvas.x + chosen[0], canvas.y + chosen[1]);
  assert.match(await page.textContent('#member h2'), /R5/);
  await page.fill('#text', start.replace(/^R5 = .*\n/m, ''));
  assert.ok(await page.isHidden('#member'));
  await page.fill('#text', start);

  // 隠した種類の部材は選べず、通り芯を隠すと名前も消える
  const layer = (name) => page.click(`#layers button:has-text("${name}")`);
  await page.click('button[data-angle=top]');
  await settle(page);
  await layer('横架材');
  const hiddenAt = await beam();
  await page.mouse.click(canvas.x + hiddenAt[0], canvas.y + hiddenAt[1]);
  assert.ok(!/R5/.test(await page.textContent('#member')) || await page.isHidden('#member'));
  await layer('横架材');
  assert.ok(await page.isVisible('#labels span >> nth=0'));
  await layer('通り芯');
  await settle(page);
  assert.ok(await page.isHidden('#labels span >> nth=0'));
  await layer('通り芯');

  // 同じ所に重ねて書いた面は、行を示して警告するだけで、計算と書き出しは止めない。数値は式でも書ける
  const asWritten = await page.inputValue('#text');
  const doubled = asWritten.replace(/^A1 = (.*)$/m, '$&\nA9 = $1').replace(/^height = "auto"/m, 'height = "36/5"');
  assert.ok(doubled.includes('A9 = ') && doubled.includes('"36/5"'));
  await page.fill('#text', doubled);
  await page.waitForFunction(() => /警告 project\.toml \d+行目/.test(document.getElementById('problems').textContent));
  assert.match(await page.textContent('#result'), /書き誤りかもしれない所が 1 件/);
  assert.ok(await page.isEnabled('#ifc') && await page.isEnabled('#pdf') && await page.isHidden('#stale'));
  await page.fill('#text', asWritten);
  await page.waitForFunction(() => !/警告/.test(document.getElementById('problems').textContent));

  // 誤りを書くと行を示し、計算と書き出しを止める。直すと戻る
  const good = await page.inputValue('#text');
  await page.fill('#text', good.replace('W2 = { spec = "A", from = ["X4", "Y1"]', 'W2 = { spec = "A", from = ["X9", "Y1"]'));
  assert.match(await page.textContent('#problems'), /project\.toml \d+行目.*X9/);
  assert.ok(await page.isDisabled('#ifc') && await page.isDisabled('#pdf') && await page.isVisible('#stale'));
  await page.click('#problems button');
  assert.match(await page.evaluate(() => { const t = document.getElementById('text'); return t.value.slice(t.selectionStart, t.selectionEnd); }), /^W2 = .*X9/);
  await shot(page, 'error');
  await page.fill('#text', good.replace(/\[walls\][^]*/, (t) => t.replace(/^W[12349] = .*\n/gm, '')));
  assert.match(await page.textContent('#result h2'), /足りません\(1階X方向\)/);
  await page.fill('#text', good);

  // 再読み込みしても書きかけが残る
  await page.fill('#text', `${good}# 書きかけ\n`);
  await collectCoverage(page);
  await startCoverage(page);
  await page.reload();
  await page.waitForFunction(() => window.app?.analysis().wall_quantity);
  assert.match(await page.evaluate(() => window.app.files()['project.toml']), /# 書きかけ/);

  // モジュールに分けた見本を開いても同じ結果になり、部材は書かれたファイルで開く
  const parts = `${import.meta.dirname}/../../examples/sample-2x2-modules`;
  const before = await page.textContent('#result table');
  await page.setInputFiles('#files', readdirSync(parts).map((n) => `${parts}/${n}`));
  await page.waitForFunction(() => window.app.analysis().files.length === 6);
  assert.equal(await page.textContent('#result table'), before);
  const g1 = await page.evaluate(() => window.app.viewer.locate(window.app.analysis().bars.find((b) => b.id === 'R5')));
  await page.mouse.click(canvas.x + g1[0], canvas.y + g1[1]);
  await page.click('#member button:has-text("入力の行を開く")');
  assert.equal(await page.textContent('#tabs [aria-selected=true]'), 'roof');
  await shot(page, 'modules');

  // 読み込んでいないファイルは、加えただけでは計算に使わず、そのことを示す
  await page.setInputFiles('#files', [{ name: 'memo.toml', mimeType: 'text/plain', buffer: Buffer.from('a = 1\n') }]);
  await page.waitForFunction(() => 'memo.toml' in window.app.files());
  assert.match(await page.textContent('#problems'), /計算に使っていません/);
  assert.ok(await page.isEnabled('#pdf'));
  await page.click('#problems p button');
  assert.equal(await page.textContent('#tabs [aria-selected=true]'), 'project');

  assert.equal(await page.getAttribute('#files', 'accept'), null); // 付けると、iOS で .toml を選べない
  // 「開く」で選んだファイルは、拡張子が違っても捨てずに一覧に出す
  await page.setInputFiles('#files', [{ name: 'WALLS.TOML', mimeType: 'text/plain', buffer: Buffer.from('a = 1\n') }]);
  await page.waitForFunction(() => 'WALLS.TOML' in window.app.files());
  await page.click('#undo');

  // 改行が CRLF の入力でも、誤りの行をちょうど選ぶ
  const crlf = good.replace('W2 = { spec = "A", from = ["X4", "Y1"]', 'W2 = { spec = "A", from = ["X9", "Y1"]').replaceAll('\n', '\r\n');
  await page.setInputFiles('#files', [{ name: 'project.toml', mimeType: 'text/plain', buffer: Buffer.from(crlf) }]);
  await page.waitForFunction(() => /X9/.test(document.getElementById('problems').textContent));
  await page.click('#problems button');
  assert.match(await page.evaluate(() => { const t = document.getElementById('text'); return t.value.slice(t.selectionStart, t.selectionEnd); }), /^W2 = .*X9.*\}$/);
  await page.click('#undo');

  // ZIP を開くと、サブフォルダのファイルもパスを保って読み込む
  const raw = Object.fromEntries(readdirSync(parts).map((n) => [n, readFileSync(`${parts}/${n}`, 'utf8')]));
  const nfd = 'パーツ'.normalize('NFD');
  /** 1階をサブフォルダ `dir` に移した物件。import には `written` と書く */
  const nested = (dir, written = dir) => {
    const { 'floor-1.toml': floor, ...rest } = raw;
    return { ...rest, 'project.toml': raw['project.toml'].replace('"floor-1.toml"', `"${written}/floor-1.toml"`), [`${dir}/floor-1.toml`]: floor };
  };
  const under = (dir, tree) => Object.fromEntries(Object.entries(tree).map(([n, t]) => [`${dir}/${n}`, t]));
  const zip = (tree) => Buffer.from(zipSync(Object.fromEntries(Object.entries(tree).map(([n, t]) => [n, typeof t === 'string' ? strToU8(t) : t]))));
  /** UTF-8 の印を外し、名前のバイトを `rename` で置き換える(長さは同じにする) */
  const unflag = (buffer, rename = (b) => b) => {
    const b = Buffer.from(buffer);
    for (let i = 0; i < b.length - 4; i++) {
      const [flag, length, at] = { 0x04034b50: [6, 26, 30], 0x02014b50: [8, 28, 46] }[b.readUInt32LE(i)] ?? [];
      if (!flag) continue;
      b.writeUInt16LE(b.readUInt16LE(i + flag) & ~2048, i + flag);
      const name = b.subarray(i + at, i + at + b.readUInt16LE(i + length));
      rename(Buffer.from(name)).copy(name);
    }
    return b;
  };
  const choose = (...list) => page.setInputFiles('#files', list.map(([name, buffer]) => ({ name, mimeType: 'application/octet-stream', buffer })));
  const keys = () => page.evaluate(() => Object.keys(window.app.files()).sort());
  const opens = async (buffer, floor) => {
    await page.fill('#text', '');
    await choose(['物件.zip', buffer]);
    await page.waitForFunction((name) => window.app.analysis().files.includes(name), floor);
    assert.equal((await keys()).length, 6);
    assert.equal(await page.textContent('#result table'), before);
    assert.equal(await page.textContent('#tabs [aria-selected=true]'), 'project');
  };
  await opens(zip(nested('パーツ')), 'パーツ/floor-1.toml');
  // 1段下に入っていて、macOS の加えるファイルや、関係のないファイルがあってもよい
  const extras = { '__MACOSX/物件/._project.toml': 'x', '物件/._roof.toml': 'x', '物件/図.png': 'x', '物件/../out.toml': 'x', 'other/walls.toml': 'x' };
  await opens(zip({ ...under('物件', nested('パーツ')), ...extras }), 'パーツ/floor-1.toml');
  // 名前が ./ で始まる ZIP
  await opens(zip(under('.', nested('パーツ'))), 'パーツ/floor-1.toml');
  // macOS の、印のない UTF-8 で濁点の分かれた名前。import も分かれた形なら、そのまま使う
  await opens(unflag(zip(nested(nfd, 'パーツ'))), 'パーツ/floor-1.toml');
  await opens(unflag(zip(nested(nfd))), `${nfd}/floor-1.toml`);
  await opens(zip(nested(nfd, 'パーツ')), 'パーツ/floor-1.toml'); // 前に開いていた物件の書き方には左右されない
  // Windows の、Shift_JIS の名前と \ の区切り。「表」は2バイト目が \ と同じ
  const sjis = (b) => Buffer.from(b.toString('latin1').replace('ZZ/', '\x95\x5c\\'), 'latin1');
  await opens(unflag(zip(nested('ZZ', '表')), sjis), '表/floor-1.toml');

  // 保存すると ZIP になり、開き直すと同じ入力に戻る。1つのファイルなら project.toml のまま保存する
  const saveInput = async () => {
    const [d] = await Promise.all([page.waitForEvent('download'), page.click('#save')]);
    return [d.suggestedFilename(), readFileSync(await d.path())];
  };
  await choose(['WALLS.TOML', Buffer.from('a = 1\n')]); // 計算に使わないファイルも失わない
  await page.waitForFunction(() => 'WALLS.TOML' in window.app.files());
  const inputs = await page.evaluate(() => window.app.files());
  const archive = await saveInput();
  assert.match(archive[0], /^見本.*\.zip$/);
  await choose(['project.toml', Buffer.from(good)]);
  await page.waitForFunction(() => Object.keys(window.app.files()).length === 1);
  const [single, body] = await saveInput();
  assert.deepEqual([single, body.toString()], ['project.toml', good]);
  await choose(archive);
  await page.waitForFunction(() => Object.keys(window.app.files()).length === 7);
  assert.deepEqual(await page.evaluate(() => window.app.files()), inputs);

  // 物件のファイルの名前は自由。format のあるファイルから読み、同じ名前で保存する
  const { 'project.toml': main, ...modules } = raw;
  await choose(['案A.toml', Buffer.from(good)]);
  await page.waitForFunction(() => window.app.analysis().files[0] === '案A.toml');
  assert.deepEqual(await keys(), ['案A.toml']);
  assert.equal(await page.textContent('#result table'), before);
  await page.selectOption('#scale', '1/100');
  assert.match(await page.evaluate(() => window.app.files()['案A.toml']), /scale = "1\/100"/);
  await page.click('#undo');
  assert.deepEqual((await saveInput()).map(String), ['案A.toml', good]);
  await collectCoverage(page);
  await startCoverage(page);
  await page.reload();
  await page.waitForFunction(() => window.app?.analysis().files[0] === '案A.toml');
  await choose(['walls.toml', Buffer.from('a = 1\n')]); // format がなければ、今の物件に加える
  await page.waitForFunction(() => 'walls.toml' in window.app.files());
  assert.deepEqual(await keys(), ['walls.toml', '案A.toml']);
  for (const list of [
    Object.entries({ '案B.toml': main, ...modules }).map(([name, body]) => [name, Buffer.from(body)]),
    [['a.zip', zip({ ...under('物件', { '案B.toml': main, ...modules }), '物件/old/project.toml': good })]],
    // 物件より深い所の、関係のないファイルは読めなくてもよい。project.toml という名前のモジュールは、物件のファイルと取り違えない
    [['a.zip', zip({ ...under('物件', { '案B.toml': main.replace('"roof.toml"', '"project.toml"'), ...modules, 'roof.toml': '', 'project.toml': modules['roof.toml'] }), 'other/old/x.toml': Uint8Array.of(0x95, 0x5c) })]],
  ]) {
    await choose(...list);
    await page.waitForFunction(() => window.app.analysis().files[0] === '案B.toml' && window.app.analysis().files.length === 6);
    assert.equal(await page.textContent('#result table'), before);
    await page.click('#undo'); // 取り消すと、前の物件のファイルから読む
    assert.equal(await page.evaluate(() => window.app.analysis().files[0]), '案A.toml');
  }
  // 物件のファイルが同じフォルダにいくつかあれば、project.toml から読む
  await choose(['a.zip', zip({ '案B.toml': good, 'project.toml': good })]);
  await page.waitForFunction(() => window.app.analysis().files[0] === 'project.toml');
  assert.deepEqual(await keys(), ['project.toml', '案B.toml']);
  await page.click('#undo');
  // format のないまま保存すると、開き直せないことを知らせる
  await page.fill('#text', good.replace('format = 1', ''));
  await saveInput();
  assert.match(await page.textContent('#toast'), /同じ物件として開き直せません.*format = 1/);
  await page.click('#undo');
  // モジュールにも format があり、同じ物件として開き直せない ZIP でも知らせる。物件のファイルより先に選ばれる名前でも同じ
  for (const name of ['walls.toml', 'project.toml']) {
    await choose(['a.zip', zip({ '案A.toml': good, [name]: 'a = 1\n' })]);
    await page.waitForFunction((name) => name in window.app.files() && window.app.analysis().files[0] === '案A.toml', name);
    await page.click(`#tabs button:text-is("${name.replace('.toml', '')}")`);
    await page.fill('#text', 'format = 1\n');
    await saveInput();
    assert.match(await page.textContent('#toast'), /同じ物件として開き直せません/);
  }
  await choose(archive);
  await page.waitForFunction(() => Object.keys(window.app.files()).length === 7);

  // 開けない ZIP は理由を示し、今の入力を変えない
  /** 1つだけ入った ZIP の、目次の1か所を書き換える */
  const patched = (at, write) => {
    const b = zip({ 'project.toml': good });
    write(b, b.indexOf(Buffer.from([0x50, 0x4b, 1, 2])) + at);
    return b;
  };
  const stored = Buffer.from(zipSync({ 'project.toml': strToU8(good) }, { level: 0 }));
  stored[stored.indexOf('"sample') + 1] ^= 1; // 文字としては読めるまま、1ビットだけ変わった入力
  for (const [list, reason] of [
    [[['a.zip', Buffer.from('ZIP ではない')]], /ZIP として読めません/],
    [[['a.zip', zip({ 'a/walls.toml': 'a = 1' })]], /物件のファイルがありません/],
    [[['a.zip', zip({ ...under('A', raw), ...under('B', raw) })]], /2つ以上あります/],
    [[['a.zip', zip({ ...raw, 'big.toml': new Uint8Array(10_000_001) })]], /大きすぎます/],
    [[['a.zip', stored]], /project\.toml を取り出せません/],
    [[['a.zip', patched(10, (b, i) => b.writeUInt16LE(12, i))]], /取り出せません/],
    [[['a.zip', patched(8, (b, i) => b.writeUInt16LE(1, i))]], /パスワード/],
    [[['a.zip', patched(0, (b, i) => b.writeUInt16LE(0, i))]], /ZIP として読めません/],
    [[['a.zip', zip({ ...raw, 'a/b.toml': '', 'a\\b.toml': '' })]], /同じ名前のファイル a\/b\.toml/],
    [[['a.zip', zip({ 'project.toml': Uint8Array.of(0x95, 0x5c) })]], /project\.toml は UTF-8/],
    [[['project.toml', Buffer.from([0x95, 0x5c])]], /project\.toml は UTF-8/],
    [[['A.toml', Buffer.from(good)], ['B.toml', Buffer.from(good)]], /A\.toml、B\.toml.*1つだけ/],
    [[['a.zip', zip({ 'A.toml': good, 'B.toml': good })]], /2つ以上あります.*A\.toml、B\.toml/],
    // 読めないファイルが物件のファイルかもしれないときは、深い所の別の物件を開かない
    [[['a.zip', zip({ '案A.toml': Uint8Array.of(0x95, 0x5c), 'old/project.toml': good })]], /案A\.toml は UTF-8/],
    [[['a.zip', zip({ '案A.toml': new Uint8Array(10_000_001), 'old/案A.toml': good })]], /大きすぎます/],
    [[['memo.txt', Buffer.from('')]], /memo\.txt は \.toml でも/],
    [[['a.zip', zip(raw)], ['b.toml', Buffer.from('')]], /1つだけ/],
  ]) {
    await page.evaluate(() => { document.getElementById('toast').textContent = ''; });
    await choose(...list);
    await page.waitForFunction(() => document.getElementById('toast').textContent);
    assert.match(await page.textContent('#toast'), reason);
    assert.deepEqual(await page.evaluate(() => window.app.files()), inputs);
  }

  // ファイルを選ばずに閉じたときは、何も変えない
  const names = await page.evaluate(() => Object.keys(window.app.files()));
  await page.evaluate(() => document.getElementById('files').dispatchEvent(new Event('change')));
  assert.deepEqual(await page.evaluate(() => Object.keys(window.app.files())), names);

  // 書き出し
  const download = async (id) => {
    const [d] = await Promise.all([page.waitForEvent('download', { timeout: 60_000 }), page.click(id)]);
    return { name: d.suggestedFilename(), data: readFileSync(await d.path()) };
  };
  const ifc = await download('#ifc');
  assert.ok(ifc.name.endsWith('.ifc') && ifc.data.includes("FILE_SCHEMA(('IFC2X3'))"));
  for (const n of [1, 2]) {
    const t = Date.now(), pdf = await download('#pdf');
    assert.ok(pdf.name.endsWith('.pdf') && pdf.data.subarray(0, 5).toString() === '%PDF-' && pdf.data.length > 50_000);
    console.log(`計算書PDF ${n}回目 ${Date.now() - t} ms、${pdf.data.length} バイト`);
  }
  // 載せる側が保存の方法を持つときは、それに渡す
  await page.evaluate(() => { window.hostSave = async (name, data) => { window.saved = [name, data.size]; }; });
  await page.click('#ifc');
  await page.waitForFunction(() => window.saved);
  const saved = await page.evaluate(() => window.saved);
  assert.ok(saved[0] === ifc.name && saved[1] > 10_000, String(saved));

  // 荷重を同じファイルから取り込む面があれば、一緒に変わることを示す
  const row = stock.match(/^F2 = .*$/m)[0];
  const half = (id, a, b) => row.replace('F2 =', `${id} =`).replace('dead_load = "合板24", live_load = "居室"', 'import = "loads.toml"').replace(/outline.*/, (outline) => outline.replace(/X1|X5/g, (x) => (x === 'X1' ? a : b)));
  const shared = { 'project.toml': stock.replace(row, `${half('F2', 'X1', 'X3')}\n${half('F3', 'X3', 'X5')}`), 'loads.toml': 'dead_load = "モルタル"\nlive_load = "居室"\n' };
  await page.setInputFiles('#files', Object.entries(shared).map(([name, text]) => ({ name, mimeType: 'text/plain', buffer: Buffer.from(text) })));
  await page.click('#surface-loads summary');
  await page.waitForSelector('.shared');
  assert.match((await page.locator('.shared').allTextContents()).join(), /F2、F3 の固定荷重.*F2、F3 の積載/);
  await page.selectOption('#live_load-F2', '書庫');
  assert.equal(await page.inputValue('#live_load-F3'), '書庫');
  assert.deepEqual(errors, []);
  await collectCoverage(page);

  const phone = await open({ viewport: { width: 375, height: 667 }, hasTouch: true, isMobile: true, colorScheme: 'dark' });
  await settle(phone.page);
  await shot(phone.page, 'phone-model');
  const buttons = await phone.page.locator('.actions button').evaluateAll((list) => list.map((b) => [b.offsetTop, b.scrollWidth <= b.clientWidth]));
  assert.ok(buttons.every(([top, fits]) => fits && top === buttons[0][0]), '上のボタンは1行に並び、文字がはみ出さない');
  // 指1本で回すと離したあとも滑り、2本で広げると近づく。時刻を添えて、実行機の速さに左右されないようにする
  const cdp = await phone.page.context().newCDPSession(phone.page);
  const area = await phone.page.locator('#canvas').boundingBox();
  const [cx, cy] = [area.x + area.width / 2, area.y + area.height / 2];
  let clock = Date.now() / 1000;
  const touch = (type, ...points) => cdp.send('Input.dispatchTouchEvent', { type, timestamp: (clock += 0.016), touchPoints: points.map(([x, y], id) => ({ x: cx + x, y: cy + y, id })) });
  const rest = await camera(phone.page);
  await touch('touchStart', [-40, 0]);
  for (const x of [-20, 0, 20, 40]) await touch('touchMove', [x, 0]);
  await touch('touchEnd');
  await phone.page.waitForFunction(() => !window.app.viewer.running);
  const flicked = await camera(phone.page);
  assert.ok(rest.y - flicked.y > 80 * 0.006 + 0.05, `${rest.y} から ${flicked.y}`);
  await touch('touchStart', [-40, 0], [40, 0]);
  await touch('touchMove', [-60, 0], [60, 0]);
  await touch('touchMove', [-80, 0], [80, 0]);
  await touch('touchEnd');
  await phone.page.waitForFunction(() => !window.app.viewer.running);
  near((await camera(phone.page)).d, flicked.d / 2);
  // 2本指のあとに残った1本では回さない
  await touch('touchStart', [-40, 0], [40, 0]);
  await touch('touchMove', [-40, 0]);
  const left = await camera(phone.page);
  await touch('touchMove', [20, 0]);
  await touch('touchEnd');
  assert.equal((await camera(phone.page)).y, left.y);
  // 滑っている間に触れると止まるだけで、部材は選ばない。取り消された操作でも選ばない
  await phone.page.click('button[data-angle=top]');
  await settle(phone.page);
  await touch('touchStart', [-40, 0]);
  for (const x of [-20, 0, 20, 40]) await touch('touchMove', [x, 0]);
  await touch('touchEnd');
  await touch('touchStart', [0, 0]);
  assert.equal(await phone.page.evaluate(() => window.app.viewer.glide), null);
  await touch('touchEnd');
  await touch('touchStart', [0, 0]);
  await touch('touchCancel');
  assert.ok(await phone.page.isHidden('#member'));
  for (const v of ['input', 'result']) {
    await phone.page.click(`#views button[data-to=${v}]`);
    assert.ok(await phone.page.isVisible(`#${v}`) && !(await phone.page.isVisible('#model')));
    assert.ok(await phone.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), '横にはみ出さない');
    await shot(phone.page, `phone-${v}`);
  }
  assert.deepEqual(phone.errors, []);
  await collectCoverage(phone.page);

  // 保存した書きかけが壊れていれば、見本で始める
  const broken = await open({}, () => localStorage.setItem('building-designer/draft', '{'));
  assert.match(await broken.page.textContent('#result h2'), /足りています/);
  assert.deepEqual(broken.errors, []);
  // 計算書を作る処理を読み込めなければ理由を示し、つながればやり直せる
  await broken.page.route('**/report-worker.js', (r) => r.abort());
  await broken.page.click('#pdf');
  await broken.page.waitForFunction(() => /計算書を作れませんでした/.test(document.getElementById('toast').textContent));
  await broken.page.unroute('**/report-worker.js');
  await Promise.all([broken.page.waitForEvent('download', { timeout: 60_000 }), broken.page.click('#pdf')]);
  await collectCoverage(broken.page);

  // 以前の版が残した書きかけ(ファイル名 → 本文だけ)も開く
  const old = await open({}, `localStorage.setItem('building-designer/draft', ${JSON.stringify(JSON.stringify({ 'project.toml': `${good}# 以前` }))})`);
  assert.match(await old.page.evaluate(() => window.app.files()['project.toml']), /# 以前/);
  assert.match(await old.page.textContent('#result h2'), /足りています/);
  await collectCoverage(old.page);

  // 3Dも書きかけの保存も使えない環境でも、理由を示して計算は続ける
  const flat = await open({}, () => {
    Storage.prototype.setItem = () => { throw new Error('保存できない'); };
    const get = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (type, ...rest) { return type === 'webgl2' ? null : get.call(this, type, ...rest); };
  });
  assert.match(await flat.page.textContent('#toast'), /3D表示\(WebGL2\)を使えません/);
  assert.match(await flat.page.textContent('#result h2'), /足りています/);
  assert.deepEqual(flat.errors, []);
  await collectCoverage(flat.page);
  await report?.generate();
  console.log('画面の確認はすべて通りました');
} finally {
  await browser.close();
  server.close();
}

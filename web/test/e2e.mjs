// 本物のブラウザで、画面・計算・3D・書き出しが通ることを確かめる。
// 使い方: npm run build のあと node test/e2e.mjs [画像の保存先]
// 環境変数 COVERAGE を付けて両方を動かすと、カバレッジを web/coverage/lcov.info に書く。
import assert from 'node:assert/strict';
import { createReadStream, existsSync, readFileSync, readdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname } from 'node:path';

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
  sourceFilter: (path) => !path.includes('/gen/'),
  sourcePath: (path) => `web/${path.slice(path.indexOf('src/'))}`,
});
const startCoverage = async (page) => { if (report) await page.coverage.startJSCoverage(); };
const collectCoverage = async (page) => { if (report) await report.add(await page.coverage.stopJSCoverage()); };

async function open(options) {
  const context = await browser.newContext(options);
  const page = await context.newPage();
  await startCoverage(page);
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error' && !m.text().includes('favicon')) errors.push(m.text()); });
  await page.goto(url);
  await page.waitForFunction(() => window.app?.analysis().wall_quantity);
  return { page, errors };
}
const shot = async (page, name) => { if (shots) await page.screenshot({ path: `${shots}/${name}.png` }); };
const settle = (page) => page.waitForTimeout(500);

try {
  const { page, errors } = await open({ viewport: { width: 1280, height: 800 } });
  await settle(page);
  await shot(page, 'desktop');
  assert.match(await page.textContent('#result h2'), /足りています/);
  assert.match(await page.textContent('#result table'), /880\.0/);

  // 描いた画面が背景だけではないこと
  const colors = await page.evaluate(() => {
    const c = document.getElementById('canvas'), x = new OffscreenCanvas(c.width, c.height).getContext('2d');
    window.app.viewer.draw();
    return new Promise((ok) => requestAnimationFrame(() => {
      x.drawImage(c, 0, 0);
      const d = x.getImageData(0, 0, c.width, c.height).data, s = new Set();
      for (let i = 0; i < d.length; i += 400) s.add(`${d[i] >> 4},${d[i + 1] >> 4},${d[i + 2] >> 4}`);
      ok(s.size);
    }));
  });
  assert.ok(colors > 8, `色の数 ${colors}`);

  // 3Dで梁を選び、せいを変えると、入力の該当行だけが変わる
  const canvas = await page.locator('#canvas').boundingBox();
  await page.click('button[data-angle=top]');
  await settle(page);
  const at = await page.evaluate(() => window.app.viewer.locate(window.app.analysis().bars.find((b) => b.id === 'R5')));
  await page.mouse.click(canvas.x + at[0], canvas.y + at[1]);
  assert.match(await page.textContent('#member h2'), /小屋梁 R5/);
  await page.fill('#size1', '240');
  await page.press('#size1', 'Tab');
  const roof = await page.evaluate(() => window.app.files()['project.toml']);
  assert.match(roof, /R5 = .*size = \[120, 240\]/);
  assert.match(roof, /# 小屋の横架材/);
  await shot(page, 'selected');
  await page.click('#undo');
  assert.match(await page.evaluate(() => window.app.files()['project.toml']), /R5 = .*size = \[120, 210\]/);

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
  await page.fill('#text', start);

  // 斜めの部材は、同じ形でも role で呼び名が変わる
  for (const role of ['柱', '斜材']) {
    await page.fill('#text', start.replace('[members]\n', `[members]\nS1 = { role = "${role}", from = ["X2", "Y3", "1F土台"], to = ["X3", "Y3", "2F梁"], alignment = "center", size = [120, 120] }\n`));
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

  // 用紙と縮尺を選ぶと、入力の [report] だけが変わる。なければ書き足す
  assert.deepEqual([await page.inputValue('#paper'), await page.inputValue('#scale')], ['A4', 'auto']);
  await page.selectOption('#paper', 'A3横');
  await page.selectOption('#scale', '1/100');
  assert.equal(await page.inputValue('#text'), start.replace('paper = "A4"', 'paper = "A3横"').replace('scale = "auto"', 'scale = "1/100"'));
  await page.fill('#text', start.replace(/\n[^\n]*\n\[report\][^[]*/, '\n'));
  await page.selectOption('#scale', '1/200');
  assert.match(await page.inputValue('#text'), /\n\[report\]\npaper = "A4"\nscale = "1\/200"\n$/);
  await shot(page, 'report-setup');
  await page.fill('#text', start);

  // 重さの集計の仕方を選ぶと、入力の1項目だけが変わり、計算し直す
  assert.equal(await page.inputValue('#aggregation'), 'outline');
  await page.selectOption('#aggregation', 'rectangle');
  assert.equal(await page.inputValue('#text'), start.replace('aggregation = "outline"', 'aggregation = "rectangle"'));
  assert.match(await page.textContent('#step-lw-1 summary'), /床面積あたりの必要壁量 Lw1\d+ \[cm\/m²\]/);
  await shot(page, 'rectangle');
  await page.selectOption('#aggregation', 'outline');
  assert.equal(await page.inputValue('#text'), start);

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
  await page.waitForFunction(() => window.app.analysis().files.length === 5);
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
  assert.deepEqual(errors, []);
  await collectCoverage(page);

  const phone = await open({ viewport: { width: 375, height: 667 }, hasTouch: true, isMobile: true, colorScheme: 'dark' });
  await settle(phone.page);
  await shot(phone.page, 'phone-model');
  for (const v of ['input', 'result']) {
    await phone.page.click(`#views button[data-to=${v}]`);
    assert.ok(await phone.page.isVisible(`#${v}`) && !(await phone.page.isVisible('#model')));
    assert.ok(await phone.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), '横にはみ出さない');
    await shot(phone.page, `phone-${v}`);
  }
  assert.deepEqual(phone.errors, []);
  await collectCoverage(phone.page);
  await report?.generate();
  console.log('画面の確認はすべて通りました');
} finally {
  await browser.close();
  server.close();
}

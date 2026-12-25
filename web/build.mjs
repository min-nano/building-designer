// 画面を web/dist に作る。--serve を付けると手元で開ける。
// 環境変数 COVERAGE があれば、カバレッジを元のソースに結び付けるソースマップも作る。
import { context } from 'esbuild';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';

const root = import.meta.dirname;
const out = `${root}/dist`;
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const files = { 'project.toml': readFileSync(`${root}/../examples/sample-2x2/project.toml`, 'utf8') };
writeFileSync(`${out}/sample.json`, JSON.stringify(files));
for (const f of ['index.html', 'style.css']) cpSync(`${root}/src/${f}`, `${out}/${f}`);
for (const f of ['wasm_bg.wasm', 'wasm_report_bg.wasm']) cpSync(`${root}/src/gen/${f}`, `${out}/${f}`);

const serve = process.argv.includes('--serve');
const ctx = await context({
  entryPoints: [`${root}/src/main.ts`, `${root}/src/report-worker.ts`],
  bundle: true,
  format: 'esm',
  target: 'es2022',
  outdir: out,
  sourcemap: serve || !!process.env.COVERAGE,
});
await ctx.rebuild();
if (serve) {
  const { port } = await ctx.serve({ servedir: out, host: '127.0.0.1', port: 8080 });
  console.log(`http://127.0.0.1:${port}/`);
} else {
  await ctx.dispose();
}

// 画面を web/dist に作る。--serve を付けると手元で開ける。
import { context } from 'esbuild';
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';

const root = import.meta.dirname;
const out = `${root}/dist`;
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const sample = `${root}/../examples/sample-2x2`;
const files = Object.fromEntries(
  readdirSync(sample).filter((n) => n.endsWith('.toml')).sort().map((n) => [n, readFileSync(`${sample}/${n}`, 'utf8')]),
);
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
  sourcemap: serve,
});
await ctx.rebuild();
if (serve) {
  const { port } = await ctx.serve({ servedir: out, host: '127.0.0.1', port: 8080 });
  console.log(`http://127.0.0.1:${port}/`);
} else {
  await ctx.dispose();
}

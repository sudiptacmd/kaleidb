// Builds the real Kaleidb UI (repo root) for the browser, served by the built-in mock backend.
// The app source and vite.config.ts are not touched: base and outDir are CLI overrides.
import { spawnSync } from 'node:child_process';
import { rmSync, existsSync, writeFileSync, readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '../..');
const out = resolve(here, '../public/demo/app');
const base = process.env.DEMO_BASE || '/kaleidb/demo/app/';

if (!existsSync(resolve(repo, 'node_modules'))) {
  console.error('Root dependencies missing: run `pnpm install` in the repo root first.');
  process.exit(1);
}
rmSync(out, { recursive: true, force: true });
const r = spawnSync(process.execPath, [resolve(repo, 'node_modules/vite/bin/vite.js'), 'build', '--base', base, '--outDir', out, '--emptyOutDir'], { cwd: repo, stdio: 'inherit' });
if (r.error) console.error(r.error);
if (r.status !== 0) process.exit(r.status ?? 1);

// The app itself is not an indexable page: the wrapper at /demo/ is.
const idx = resolve(out, 'index.html');
let html = readFileSync(idx, 'utf8');
if (!/name="robots"/.test(html)) html = html.replace('<head>', '<head>\n    <meta name="robots" content="noindex, nofollow" />');
writeFileSync(idx, html);
console.log('Demo built into', out);

// The app references its logo as a root-absolute "/favicon.png"; re-point it at the demo base without touching app source.
for (const f of readdirSync(resolve(out, 'assets')).filter((f) => f.endsWith('.js'))) {
  const p = resolve(out, 'assets', f);
  const src = readFileSync(p, 'utf8');
  const next = src.replaceAll('"/favicon.png"', JSON.stringify(base + 'favicon.png')).replaceAll('`/favicon.png`', JSON.stringify(base + 'favicon.png')).replaceAll("'/favicon.png'", JSON.stringify(base + 'favicon.png'));
  if (next !== src) { writeFileSync(p, next); console.log('patched logo path in', f); }
}

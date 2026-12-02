// Marketing screenshots for the README / website. Usage:
//   node scripts/screenshots/capture.mjs [--only 03,05] [--theme dark|light] [--rebuild] [--scale 2]
// Drives the real UI (built-in demo backend) with Playwright; see docs/assets/README.md.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { serveApp, launch, newApp, item, openItem, park } from './lib.mjs';
import { SHOTS } from './shots.mjs';
import { optimize } from './optimize.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const OUT = path.resolve(HERE, '../../docs/assets/screenshots');
const arg = (k) => { const i = process.argv.indexOf('--' + k); return i < 0 ? null : (process.argv[i + 1] ?? true); };
const only = arg('only') ? String(arg('only')).split(',') : null;
const themes = arg('theme') ? [arg('theme')] : ['dark', 'light'];
const scale = Number(arg('scale') || 2);
const raw = process.argv.includes('--raw');

if (process.argv.includes('--optimize-only')) {
  const files = ['dark', 'light'].flatMap((t) => fs.existsSync(path.join(OUT, t)) ? fs.readdirSync(path.join(OUT, t)).filter((f) => /^\d\d-.*\.png$/.test(f)).map((f) => path.join(OUT, t, f)) : []);
  await optimize(files);
  process.exit(0);
}
await serveApp(process.argv.includes('--rebuild'));
const browser = await launch();
const written = [];
for (const theme of themes) {
  fs.mkdirSync(path.join(OUT, theme), { recursive: true });
  for (const [id, name, fn, opts] of SHOTS) {
    if (only && !only.includes(id)) continue;
    const { ctx, p } = await newApp(browser, theme, { scale, ...(opts || {}) });
    try {
      await fn(p, theme);
      await park(p);
      await p.waitForTimeout(250);
      const file = path.join(OUT, theme, `${id}-${name}.png`);
      await p.screenshot({ path: file });
      written.push(file);
      const errs = p.errors.filter((e) => !/favicon/.test(e));
      console.log(`${theme}/${id}-${name}`, errs.length ? 'CONSOLE ERRORS: ' + errs.join(' | ') : 'ok');
    } catch (e) {
      console.log(`FAILED ${theme}/${id}-${name}: ${e.message.split('\n')[0]}`);
      await p.screenshot({ path: path.join(OUT, theme, `${id}-${name}.FAILED.png`) }).catch(() => {});
    }
    await ctx.close();
  }
}
await browser.close();
if (!raw) await optimize(written);
process.exit(0);

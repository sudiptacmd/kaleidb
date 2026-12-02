// Renders hero shots, the social preview and the feature poster from design/poster/*.html.
//   node scripts/screenshots/render-poster.mjs [--only hero,social,poster]
// Needs docs/assets/screenshots/** (run capture.mjs first).
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { launch } from './lib.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '../..');
const url = (f, q = '') => 'file://' + path.join(ROOT, 'design/poster', f) + q;
const only = process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1].split(',') : ['hero', 'social', 'poster'];
const out = (f) => path.join(ROOT, 'docs/assets', f);
const shrink = (f, colors = 256) => {
  const before = (execFileSync('stat', ['-c', '%s', f]) + '') / 1024 | 0;
  const tmp = f + '.tmp.png';
  execFileSync('magick', [f, '-strip', '-dither', 'None', '-colors', String(colors), '-define', 'png:compression-level=9', tmp]);
  execFileSync('mv', [tmp, f]);
  console.log(`  ${path.relative(ROOT, f)}  ${before}KB -> ${(execFileSync('stat', ['-c', '%s', f]) + '') / 1024 | 0}KB`);
};

const browser = await launch();
async function render(file, q, w, h, scale, dest, { fullPage = false } = {}) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: scale });
  ctx.setDefaultTimeout(30000);
  const p = await ctx.newPage();
  await p.goto(url(file, q), { waitUntil: 'load' });
  await p.evaluate(() => document.fonts.ready);
  await p.waitForFunction(() => [...document.images].every((i) => i.complete && i.naturalWidth > 0));
  await p.waitForTimeout(400);
  await p.screenshot({ path: dest, fullPage });
  await ctx.close();
}

if (only.includes('hero')) for (const t of ['dark', 'light']) {
  const f = out(`hero-${t}.png`);
  await render('frame.html', `?mode=hero&theme=${t}&shot=02-table-grid`, 1920, 1240, 2, f);
  execFileSync('magick', [f, '-strip', '-quality', '85', f.replace('.png', '.webp')]);
  shrink(f, 256);
}
if (only.includes('social')) {
  const f = out('social-preview.png');
  await render('frame.html', '?mode=social&theme=dark&shot=02-table-grid', 1280, 640, 1, f);
  shrink(f, 256);
}
if (only.includes('poster')) {
  const f = out('poster.png');
  await render('poster.html', '?theme=dark', 1600, 1000, 1.5, f, { fullPage: true });
  const webp = out('poster-dark.webp');
  execFileSync('magick', [f, '-strip', '-quality', '85', '-define', 'webp:method=6', webp]);
  shrink(f, 256);
}
await browser.close();
process.exit(0);

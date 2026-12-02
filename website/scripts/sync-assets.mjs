// Copies generated marketing assets from docs/assets/ into the site, and derives favicons from design/icon.png.
import { cpSync, mkdirSync, existsSync, readdirSync, rmSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import sharp from 'sharp';

const here = dirname(fileURLToPath(import.meta.url));
const site = resolve(here, '..');
const repo = resolve(site, '..');
const docs = resolve(repo, 'docs/assets');
const missing = [];

const copy = (from, to) => {
  if (!existsSync(from)) { missing.push(from.replace(repo + '/', '')); return false; }
  mkdirSync(dirname(to), { recursive: true });
  cpSync(from, to);
  return true;
};

rmSync(resolve(site, 'src/assets/shots'), { recursive: true, force: true });
for (const theme of ['dark', 'light']) {
  const dir = resolve(docs, 'screenshots', theme);
  if (!existsSync(dir)) { missing.push(`docs/assets/screenshots/${theme}/`); continue; }
  const files = readdirSync(dir);
  for (const f of files.filter((f) => f.endsWith('.webp'))) copy(resolve(dir, f), resolve(site, 'src/assets/shots', theme, f));
  // PNG-only captures are converted so the site never waits on a webp export.
  for (const f of files.filter((f) => f.endsWith('.png') && !f.includes('FAILED') && !files.includes(f.replace(/\.png$/, '.webp')))) {
    mkdirSync(resolve(site, 'src/assets/shots', theme), { recursive: true });
    await sharp(resolve(dir, f)).resize({ width: 2000, withoutEnlargement: true }).webp({ quality: 82 }).toFile(resolve(site, 'src/assets/shots', theme, f.replace(/\.png$/, '.webp')));
  }
}
for (const f of ['hero-dark.png', 'hero-light.png', 'poster.png']) copy(resolve(docs, f), resolve(site, 'src/assets', f));

// Social preview: 1200x630 JPEG keeps the file small for crawlers.
const social = resolve(docs, 'social-preview.png');
if (existsSync(social)) {
  await sharp(social).resize(1200, 630, { fit: 'cover' }).jpeg({ quality: 84, mozjpeg: true }).toFile(resolve(site, 'public/social-preview.jpg'));
} else missing.push('docs/assets/social-preview.png');

// One screenshot at a stable URL for JSON-LD.
const sc = resolve(site, 'src/assets/shots/dark/02-table-grid.webp');
if (existsSync(sc)) { mkdirSync(resolve(site, 'public/img'), { recursive: true }); cpSync(sc, resolve(site, 'public/img/kaleidb-table-grid.webp')); }

// Icons from the brand mark.
const icon = resolve(repo, 'design/icon.png');
mkdirSync(resolve(site, 'public/icons'), { recursive: true });
for (const [name, size] of [['favicon-32.png', 32], ['apple-touch-icon.png', 180], ['icon-192.png', 192], ['icon-512.png', 512], ['logo-96.png', 96]]) {
  await sharp(icon).resize(size, size).png({ compressionLevel: 9 }).toFile(resolve(site, 'public', name === 'logo-96.png' ? 'icons/logo-96.png' : name));
}
await sharp(icon).resize(96, 96).webp({ quality: 90 }).toFile(resolve(site, 'public/icons/logo-96.webp'));

if (missing.length) console.warn('sync-assets: missing (pages fall back gracefully):\n  ' + missing.join('\n  '));
else console.log('sync-assets: all assets copied');

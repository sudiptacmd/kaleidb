// Post-build checks over dist/: internal links and assets, JSON-LD validity, one h1, titles/descriptions, sitemap, llms.txt.
import { readdirSync, readFileSync, existsSync, statSync } from 'node:fs';
import { resolve, join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = resolve(dirname(fileURLToPath(import.meta.url)), '../dist');
const BASE = '/kaleidb';
const ORIGIN = 'https://sudiptacmd.github.io';
const errs = [];
const warn = [];
const walk = (d) => readdirSync(d).flatMap((f) => { const p = join(d, f); return statSync(p).isDirectory() ? (p.includes('/demo/app') ? [] : walk(p)) : [p]; });
const htmlFiles = walk(dist).filter((f) => f.endsWith('.html'));

const exists = (urlPath) => {
  let p = urlPath.split('#')[0].split('?')[0];
  if (!p.startsWith(BASE)) return true; // external-looking root path
  p = p.slice(BASE.length) || '/';
  const f = join(dist, p);
  return existsSync(f) && (statSync(f).isFile() || existsSync(join(f, 'index.html')));
};
const ids = new Map();
const idsOf = (file) => {
  if (!ids.has(file)) ids.set(file, new Set([...readFileSync(file, 'utf8').matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])));
  return ids.get(file);
};
const fileFor = (urlPath) => {
  const p = urlPath.split('#')[0].slice(BASE.length) || '/';
  const f = join(dist, p);
  return statSync(f).isFile() ? f : join(f, 'index.html');
};

let linkCount = 0, ldCount = 0;
for (const file of htmlFiles) {
  const rel = file.replace(dist, '') || '/';
  const html = readFileSync(file, 'utf8');
  const is404 = rel === '/404.html';
  const h1 = (html.match(/<h1[\s>]/g) || []).length;
  if (h1 !== 1 && !(html.includes('<noscript>') && rel.includes('demo'))) errs.push(`${rel}: ${h1} h1 elements`);
  const title = html.match(/<title>([^<]*)<\/title>/)?.[1] ?? '';
  const desc = html.match(/<meta name="description" content="([^"]*)"/)?.[1] ?? '';
  if (!title) errs.push(`${rel}: no title`);
  if (title.length > 65) warn.push(`${rel}: title ${title.length} chars: ${title}`);
  if (desc.length < 70 || desc.length > 175) warn.push(`${rel}: description ${desc.length} chars`);
  if (!is404 && !/<link rel="canonical" href="https:\/\/sudiptacmd\.github\.io\/kaleidb\//.test(html)) errs.push(`${rel}: canonical missing`);
  for (const m of html.matchAll(/<img\b[^>]*>/g)) if (!/\salt="/.test(m[0])) errs.push(`${rel}: <img> without alt: ${m[0].slice(0, 80)}`);
  for (const m of html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)) {
    ldCount++;
    try {
      const j = JSON.parse(m[1]);
      const g = j['@graph'] ?? [j];
      const types = g.map((n) => n['@type']);
      for (const n of g) {
        if (n['@type'] === 'SoftwareApplication') for (const k of ['name', 'applicationCategory', 'operatingSystem', 'offers', 'softwareVersion', 'downloadUrl', 'screenshot', 'license', 'sameAs']) if (!n[k]) errs.push(`${rel}: SoftwareApplication missing ${k}`);
        if (n['@type'] === 'FAQPage' && !(n.mainEntity?.length >= 1)) errs.push(`${rel}: FAQPage empty`);
        if (n['@type'] === 'HowTo' && !(n.step?.length >= 2)) errs.push(`${rel}: HowTo steps`);
        if (n['@type'] === 'BreadcrumbList' && !(n.itemListElement?.length >= 2)) errs.push(`${rel}: Breadcrumb short`);
      }
      if (!types.includes('WebSite') || !types.includes('Person')) errs.push(`${rel}: graph lacks WebSite/Person`);
      // FAQ answers must appear on the page.
      for (const n of g.filter((x) => x['@type'] === 'FAQPage')) for (const q of n.mainEntity) {
        const esc = (s) => s.replace(/&/g, '&amp;').replace(/'/g, '&#39;').replace(/"/g, '&quot;');
        if (!html.includes(q.name.replace(/&/g, '&amp;').slice(0, 30)) && !html.includes(esc(q.name).slice(0, 30))) errs.push(`${rel}: FAQ question not visible: ${q.name}`);
      }
    } catch (e) { errs.push(`${rel}: invalid JSON-LD ${e.message}`); }
  }
  for (const m of html.matchAll(/\s(?:href|src|srcset|imagesrcset)="([^"]+)"/g)) {
    for (const raw of m[1].split(',').map((s) => s.trim().split(' ')[0])) {
      if (!raw || raw.startsWith('http') || raw.startsWith('mailto:') || raw.startsWith('data:') || raw.startsWith('tel:')) continue;
      linkCount++;
      if (raw.startsWith('#')) { if (raw.length > 1 && !idsOf(file).has(raw.slice(1))) errs.push(`${rel}: missing anchor ${raw}`); continue; }
      if (!raw.startsWith('/')) { errs.push(`${rel}: relative URL ${raw}`); continue; }
      if (!raw.startsWith(BASE + '/') && raw !== BASE) { errs.push(`${rel}: URL outside base ${raw}`); continue; }
      if (!exists(raw)) { if (raw.startsWith(BASE + '/demo/app/') || /\/demo\/app/.test(raw)) { if (!existsSync(join(dist, 'demo/app/index.html'))) errs.push(`${rel}: demo app missing ${raw}`); } else errs.push(`${rel}: broken link ${raw}`); continue; }
      const hash = raw.split('#')[1];
      if (hash && !raw.includes('/demo/app')) { try { if (!idsOf(fileFor(raw)).has(hash)) errs.push(`${rel}: anchor #${hash} not in ${raw.split('#')[0]}`); } catch {} }
    }
  }
}
for (const f of ['robots.txt', 'sitemap-index.xml', 'sitemap-0.xml', 'llms.txt', 'llms-full.txt', 'rss.xml', 'manifest.webmanifest', 'social-preview.jpg', 'demo/app/index.html', 'humans.txt']) if (!existsSync(join(dist, f))) errs.push(`dist/${f} missing`);
if (existsSync(join(dist, 'sitemap-0.xml'))) {
  const sm = readFileSync(join(dist, 'sitemap-0.xml'), 'utf8');
  const locs = [...sm.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
  for (const l of locs) if (!l.startsWith(ORIGIN + BASE + '/')) errs.push(`sitemap URL off-site: ${l}`); else if (!exists(l.slice(ORIGIN.length))) errs.push(`sitemap URL 404: ${l}`);
  console.log(`sitemap: ${locs.length} URLs`);
}
console.log(`checked ${htmlFiles.length} pages, ${linkCount} internal URLs, ${ldCount} JSON-LD blocks`);
warn.forEach((w) => console.log('warn:', w));
if (errs.length) { console.error(`\n${errs.length} problem(s):\n` + errs.map((e) => ' - ' + e).join('\n')); process.exit(1); }
console.log('verify: OK');

import { chromium } from 'playwright-core';
import os from 'node:os';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const HERE = path.dirname(fileURLToPath(import.meta.url));
export let BASE = process.env.KALEIDB_URL || '';
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.png': 'image/png', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.woff': 'font/woff', '.json': 'application/json', '.ico': 'image/x-icon', '.webp': 'image/webp' };
/** Serve a production build of the app (built into scripts/screenshots/.dist, so a moving dev server can't disturb captures). */
export async function serveApp(rebuild = false) {
  if (BASE) return () => {};
  const dist = path.join(HERE, '.dist');
  if (rebuild || !fs.existsSync(path.join(dist, 'index.html'))) {
    const { execFileSync } = await import('node:child_process');
    const root = path.resolve(HERE, '../..');
    execFileSync('node', ['node_modules/vite/bin/vite.js', 'build', '--outDir', dist, '--emptyOutDir'], { cwd: root, stdio: 'inherit' });
  }
  const srv = http.createServer((req, res) => {
    let f = path.join(dist, decodeURIComponent(new URL(req.url, 'http://x').pathname));
    if (!f.startsWith(dist) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) f = path.join(dist, 'index.html');
    res.writeHead(200, { 'content-type': MIME[path.extname(f)] || 'application/octet-stream' });
    fs.createReadStream(f).pipe(res);
  });
  await new Promise((r) => srv.listen(0, '127.0.0.1', r));
  BASE = `http://127.0.0.1:${srv.address().port}/`;
  return () => srv.close();
}
const exe = process.env.CHROME_PATH || os.homedir() + '/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome';

export async function launch() {
  return chromium.launch({ executablePath: exe, args: ['--force-color-profile=srgb', '--font-render-hinting=none'] });
}

/** Fresh context + page on a clean localStorage with the chosen theme. */
export async function newApp(browser, theme, { scale = 2, w = 1600, h = 1000, settings = {} } = {}) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: scale, colorScheme: theme });
  ctx.setDefaultTimeout(15000); ctx.setDefaultNavigationTimeout(60000);
  const p = await ctx.newPage();
  p.errors = [];
  p.on('console', (m) => { if (m.type() === 'error') p.errors.push(m.text()); });
  p.on('pageerror', (e) => p.errors.push(String(e)));
  await p.addInitScript(([t, s]) => {
    try {
      if (!sessionStorage.__k) { sessionStorage.__k = 1; localStorage.clear(); localStorage.setItem('kaleidb.settings', JSON.stringify({ theme: t, ...s })); }
    } catch {}
  }, [theme, settings]);
  await p.addStyleTag({ content: '' }).catch(() => {});
  await p.goto(BASE, { waitUntil: 'load' });
  await p.addStyleTag({ content: `*{caret-color:transparent !important} *, *::before, *::after{animation-duration:0s !important;animation-delay:0s !important;transition-duration:0s !important;transition-delay:0s !important} ::selection{background:transparent} .cm-cursor,.cm-cursorLayer{display:none !important}` });
  await p.waitForSelector('.sb');
  await p.waitForTimeout(400);
  return { ctx, p };
}

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export const item = (p, name) => p.locator('.sb [role=treeitem]').filter({ hasText: name }).first();
export async function openItem(p, name) { await item(p, name).click(); await p.waitForTimeout(500); }
export async function waitIdle(p, ms = 600) { await p.waitForTimeout(ms); }
/** Park the mouse somewhere neutral. */
export async function park(p) { await p.mouse.move(1000, 18); await p.waitForTimeout(150); }

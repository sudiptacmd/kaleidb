// Progressive enhancement only: every page works without this file.
const root = document.documentElement;

function applyPictures() {
  const t = root.dataset.theme;
  document.querySelectorAll<HTMLSourceElement>('source[data-theme-src="light"]').forEach((s) => {
    s.media = t === 'light' ? 'all' : t === 'dark' ? 'not all' : '(prefers-color-scheme: light)';
  });
  const meta = document.querySelector('meta[name="color-scheme"]');
  meta?.setAttribute('content', t ?? 'dark light');
}
applyPictures();

document.querySelectorAll('[data-theme-toggle]').forEach((b) =>
  b.addEventListener('click', () => {
    const current = root.dataset.theme ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');
    const next = current === 'light' ? 'dark' : 'light';
    root.dataset.theme = next;
    try { localStorage.setItem('kaleidb-theme', next); } catch {}
    applyPictures();
  }),
);

// OS detection for download buttons.
type OS = 'windows' | 'macos' | 'linux';
function detectOS(): OS | null {
  const ua = navigator.userAgent;
  const plat = (navigator as any).userAgentData?.platform || navigator.platform || '';
  if (/android|iphone|ipad|ipod/i.test(ua)) return null;
  if (/win/i.test(plat) || /Windows/.test(ua)) return 'windows';
  if (/mac/i.test(plat) || /Macintosh/.test(ua)) return 'macos';
  if (/linux|x11|cros/i.test(plat + ua)) return 'linux';
  return null;
}
const LABEL: Record<OS, [string, string]> = {
  windows: ['Download for Windows', 'Installers: .msi or .exe, or Scoop.'],
  macos: ['Download for macOS', 'Installers: .dmg for Apple Silicon and Intel, or Homebrew.'],
  linux: ['Download for Linux', 'Installers: .AppImage, .deb or .rpm.'],
};
const os = detectOS();
if (os) {
  document.querySelectorAll<HTMLElement>('[data-dl-label]').forEach((el) => (el.textContent = LABEL[os][0]));
  document.querySelectorAll<HTMLElement>('[data-dl-note]').forEach((el) => (el.textContent = LABEL[os][1]));
  document.querySelectorAll<HTMLElement>(`[data-os="${os}"]`).forEach((el) => el.setAttribute('data-match', ''));
}

// Copy buttons.
document.querySelectorAll<HTMLButtonElement>('[data-copy]').forEach((btn) => {
  btn.hidden = false;
  btn.addEventListener('click', async () => {
    const text = btn.closest('[data-code]')?.querySelector('code')?.textContent ?? '';
    try { await navigator.clipboard.writeText(text); btn.textContent = 'Copied'; } catch { btn.textContent = 'Press Ctrl+C'; }
    setTimeout(() => (btn.textContent = 'Copy'), 1600);
  });
});

// Click-to-start demo: the poster image keeps LCP fast; the app loads only on request.
document.querySelectorAll<HTMLElement>('[data-demo]').forEach((box) => {
  const link = box.querySelector<HTMLAnchorElement>('[data-demo-start]');
  if (!link) return;
  link.addEventListener('click', (e) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey) return;
    e.preventDefault();
    const f = document.createElement('iframe');
    f.src = box.dataset.src ?? '';
    f.title = 'Kaleidb live demo: the real app running in your browser on fake data';
    f.setAttribute('allow', 'clipboard-read; clipboard-write');
    f.loading = 'eager';
    box.replaceChildren(f);
    f.focus();
  });
});

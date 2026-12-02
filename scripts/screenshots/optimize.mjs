import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
const has = (c) => { try { execFileSync('which', [c], { stdio: 'ignore' }); return true; } catch { return false; } };
/** Shrink PNGs (pngquant/oxipng if present, else ImageMagick palette quantisation) and write .webp siblings. */
export async function optimize(files, { webp = true, maxKB = 600 } = {}) {
  for (const f of files) {
    const before = fs.statSync(f).size;
    if (has('pngquant')) execFileSync('pngquant', ['--force', '--quality=80-95', '--skip-if-larger', '--ext', '.png', f], { stdio: 'ignore' });
    if (has('oxipng')) execFileSync('oxipng', ['-o', '3', '--strip', 'safe', f], { stdio: 'ignore' });
    if (!has('pngquant') && !has('oxipng') && before > maxKB * 1024) {
      // Lossy palette quantisation keeps UI screenshots visually identical at a fraction of the size.
      const tmp = f + '.tmp.png';
      execFileSync('magick', [f, '-strip', '-dither', 'None', '-colors', '256', '-define', 'png:compression-level=9', tmp]);
      if (fs.statSync(tmp).size < before) fs.renameSync(tmp, f); else fs.unlinkSync(tmp);
    } else if (!has('pngquant') && !has('oxipng')) {
      execFileSync('magick', [f, '-strip', '-define', 'png:compression-level=9', f]);
    }
    if (webp) execFileSync('magick', [f, '-strip', '-quality', '85', '-define', 'webp:method=6', f.replace(/\.png$/, '.webp')]);
    console.log(`  ${f.split('docs/assets/').pop()}  ${(before / 1024) | 0}KB -> ${(fs.statSync(f).size / 1024) | 0}KB`);
  }
}

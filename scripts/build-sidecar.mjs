#!/usr/bin/env node
// Builds the kaleidb-mcp binary and copies it to src-tauri/binaries/kaleidb-mcp-<target-triple>[.exe],
// where Tauri's `bundle.externalBin` expects it. Used by src-tauri/tauri.release.conf.json
// (beforeBuildCommand). The target triple comes from, in order: argv[2], TAURI_ENV_TARGET_TRIPLE
// (set by `tauri build --target ...`), the host triple reported by rustc.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');

function hostTriple() {
  const out = execFileSync('rustc', ['-vV'], { encoding: 'utf8' });
  const m = out.match(/^host: (.+)$/m);
  if (!m) throw new Error('Could not read the host triple from `rustc -vV`');
  return m[1].trim();
}

const triple = process.argv[2] || process.env.TAURI_ENV_TARGET_TRIPLE || hostTriple();
const isWindows = triple.includes('windows');
const ext = isWindows ? '.exe' : '';

console.log(`[sidecar] building kaleidb-mcp for ${triple}`);
const build = spawnSync('cargo', ['build', '-p', 'kaleidb-mcp', '--release', '--target', triple], { cwd: root, stdio: 'inherit' });
if (build.status !== 0) process.exit(build.status ?? 1);

const targetDir = process.env.CARGO_TARGET_DIR || join(root, 'target');
const from = join(targetDir, triple, 'release', `kaleidb-mcp${ext}`);
const outDir = join(root, 'src-tauri', 'binaries');
const to = join(outDir, `kaleidb-mcp-${triple}${ext}`);
mkdirSync(outDir, { recursive: true });
copyFileSync(from, to);
console.log(`[sidecar] ${to}`);

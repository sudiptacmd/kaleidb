#!/usr/bin/env node
// Renders the Homebrew cask (Casks/kaleidb.rb) and the Scoop manifest (bucket/kaleidb.json) for a release.
// Usage: node scripts/gen-manifests.mjs <version> <dir-with-installers> <owner/repo>
// Installers are looked up by Tauri's file names: Kaleidb_<v>_aarch64.dmg, Kaleidb_<v>_x64.dmg, Kaleidb_<v>_x64-setup.exe.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [version, dir, repo = 'sudiptacmd/kaleidb'] = process.argv.slice(2);
if (!version || !dir) {
  console.error('usage: gen-manifests.mjs <version> <dir> [owner/repo]');
  process.exit(2);
}
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const sha = (name) => createHash('sha256').update(readFileSync(join(dir, name))).digest('hex');
const base = `https://github.com/${repo}/releases/download/v${version}`;

const armDmg = `Kaleidb_${version}_aarch64.dmg`;
const x64Dmg = `Kaleidb_${version}_x64.dmg`;
const winExe = `Kaleidb_${version}_x64-setup.exe`;

const cask = `cask "kaleidb" do
  arch arm: "aarch64", intel: "x64"

  version "${version}"
  sha256 arm:   "${sha(armDmg)}",
         intel: "${sha(x64Dmg)}"

  url "https://github.com/${repo}/releases/download/v#{version}/Kaleidb_#{version}_#{arch}.dmg"
  name "Kaleidb"
  desc "Fast, lightweight database viewer with a built-in MCP server"
  homepage "https://github.com/${repo}"

  # :github_releases and :github_latest skip pre-releases, so read the releases list directly.
  livecheck do
    url "https://api.github.com/repos/${repo}/releases"
    regex(/"tag_name"\\s*:\\s*"v?(\\d+(?:\\.\\d+)+)"/i)
    strategy :page_match
  end

  auto_updates true
  depends_on macos: ">= :big_sur"

  app "Kaleidb.app"

  zap trash: [
    "~/Library/Application Support/dev.kaleidb.app",
    "~/Library/Caches/dev.kaleidb.app",
    "~/Library/WebKit/dev.kaleidb.app",
  ]

  caveats <<~EOS
    Kaleidb is not signed with an Apple Developer ID yet, so macOS may refuse to open it.
    If that happens, right-click the app and choose Open, or run:
      xattr -dr com.apple.quarantine /Applications/Kaleidb.app
  EOS
end
`;

// Tauri's NSIS installer is silent with /S and installs per user into %LOCALAPPDATA%\Kaleidb.
const scoop = {
  version,
  description: 'Fast, lightweight database viewer with a built-in MCP server',
  homepage: `https://github.com/${repo}`,
  license: 'Apache-2.0',
  notes: 'Kaleidb is not code-signed yet. If SmartScreen appears, choose More info, then Run anyway.',
  architecture: { '64bit': { url: `${base}/${winExe}`, hash: sha(winExe) } },
  installer: {
    script: [
      "$setup = Get-ChildItem \"$dir\" -Filter '*-setup.exe' | Select-Object -First 1",
      "Start-Process -FilePath $setup.FullName -ArgumentList '/S' -Wait",
    ],
  },
  uninstaller: {
    script: "Start-Process -FilePath \"$env:LOCALAPPDATA\\Kaleidb\\uninstall.exe\" -ArgumentList '/S' -Wait",
  },
  // The releases list (not /latest) so pre-releases are seen too.
  checkver: { url: `https://api.github.com/repos/${repo}/releases`, jsonpath: '$[0].tag_name', regex: 'v([\\d.]+)' },
  autoupdate: { architecture: { '64bit': { url: `https://github.com/${repo}/releases/download/v$version/Kaleidb_\${version}_x64-setup.exe` } } },
};

mkdirSync(join(root, 'Casks'), { recursive: true });
mkdirSync(join(root, 'bucket'), { recursive: true });
writeFileSync(join(root, 'Casks', 'kaleidb.rb'), cask);
writeFileSync(join(root, 'bucket', 'kaleidb.json'), JSON.stringify(scoop, null, 2) + '\n');
console.log(`Wrote Casks/kaleidb.rb and bucket/kaleidb.json for v${version}`);

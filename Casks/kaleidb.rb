cask "kaleidb" do
  arch arm: "aarch64", intel: "x64"

  version "0.1.0"
  sha256 arm:   "e3c706ddc6b2a465c6730a53c9ccb83cc01505660a2afa75bc6bd9846eca46ba",
         intel: "d3f32aecbbb20fff618dd2d791cd7e7204ce28070c912a7b35ebacb5c3d32d0f"

  url "https://github.com/sudiptacmd/kaleidb/releases/download/v#{version}/Kaleidb_#{version}_#{arch}.dmg"
  name "Kaleidb"
  desc "Fast, lightweight database viewer with a built-in MCP server"
  homepage "https://github.com/sudiptacmd/kaleidb"

  # :github_releases and :github_latest skip pre-releases, so read the releases list directly.
  livecheck do
    url "https://api.github.com/repos/sudiptacmd/kaleidb/releases"
    regex(/"tag_name"\s*:\s*"v?(\d+(?:\.\d+)+)"/i)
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

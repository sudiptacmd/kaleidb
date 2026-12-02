#!/usr/bin/env bash
# Installs the test database servers in USER SPACE (no root needed).
#   postgres 18, mariadb, valkey : official Arch Linux packages (extra repo),
#                                  sha256-checked against the local pacman sync db,
#                                  extracted into $KDB_TEST_HOME/root
#   qdrant                       : official GitHub release binary (sha256 digest checked)
#   chroma                       : `uv tool install chromadb` (PyPI)
# Idempotent: anything already installed is skipped. Requires: curl, bsdtar,
# sha256sum, gh (for qdrant digest) and uv. Runtime deps (icu, krb5, openssl, ...)
# are assumed present system-wide (they are on any box with pacman-installed
# postgres/mariadb deps).
set -euo pipefail

KDB_TEST_HOME="${KDB_TEST_HOME:-$HOME/.cache/kaleidb-testdb}"
ROOT="$KDB_TEST_HOME/root"
BIN="$KDB_TEST_HOME/bin"
DL="$KDB_TEST_HOME/downloads"
SYNC_DB="${KDB_SYNC_DB:-/var/lib/pacman/sync/extra.db}"
ARCH_PKGS="postgresql postgresql-libs mariadb mariadb-clients mariadb-libs valkey"
MIRRORS="${KDB_MIRRORS:-}"
skipped=()

mkdir -p "$ROOT" "$BIN" "$DL"
log() { printf '%s\n' "$*"; }
need() { command -v "$1" >/dev/null 2>&1 || { echo "missing tool: $1" >&2; exit 1; }; }
need curl; need bsdtar; need sha256sum

if [ -z "$MIRRORS" ] && [ -r /etc/pacman.d/mirrorlist ]; then
  MIRRORS="$(sed -n 's/^Server *= *//p' /etc/pacman.d/mirrorlist | head -8)"
fi
[ -n "$MIRRORS" ] || MIRRORS="https://geo.mirror.pkgbuild.com/\$repo/os/\$arch"

# ---- Arch packages ---------------------------------------------------------
install_arch_pkgs() {
  local tmp; tmp="$(mktemp -d)"
  [ -r "$SYNC_DB" ] || { echo "cannot read $SYNC_DB (run 'pacman -Sy' once, or set KDB_SYNC_DB)" >&2; exit 1; }
  bsdtar -xf "$SYNC_DB" -C "$tmp"
  local pkg d file sha stamp
  for pkg in $ARCH_PKGS; do
    d="$(ls -d "$tmp/$pkg"-[0-9]* 2>/dev/null | while read -r x; do
          n="$(sed -n '/^%NAME%$/{n;p}' "$x/desc")"; [ "$n" = "$pkg" ] && echo "$x"; done | head -1)"
    [ -n "$d" ] || { echo "package $pkg not found in $SYNC_DB" >&2; exit 1; }
    file="$(sed -n '/^%FILENAME%$/{n;p}' "$d/desc")"
    sha="$(sed -n '/^%SHA256SUM%$/{n;p}' "$d/desc")"
    stamp="$ROOT/.installed-$pkg"
    if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$file" ]; then
      skipped+=("$file (already installed)"); continue
    fi
    if [ ! -f "$DL/$file" ] || ! echo "$sha  $DL/$file" | sha256sum -c --quiet - 2>/dev/null; then
      local m url ok=0
      for m in $MIRRORS; do
        m="${m//\$repo/extra}"; m="${m//\$arch/x86_64}"
        url="$m/$file"
        if curl -fsSL --retry 2 -o "$DL/$file.part" "$url" 2>/dev/null; then
          mv "$DL/$file.part" "$DL/$file"; ok=1; break
        fi
      done
      [ "$ok" = 1 ] || { echo "download failed for $file from all mirrors" >&2; exit 1; }
    fi
    echo "$sha  $DL/$file" | sha256sum -c --quiet - || { echo "checksum mismatch: $file" >&2; rm -f "$DL/$file"; exit 1; }
    log "extracting $file (sha256 ok)"
    # skip package metadata files
    bsdtar -xf "$DL/$file" -C "$ROOT" --exclude='.PKGINFO' --exclude='.BUILDINFO' --exclude='.MTREE' --exclude='.INSTALL' --exclude='.CHANGELOG'
    echo "$file" > "$stamp"
  done
  rm -rf "$tmp"
}
install_arch_pkgs

# ---- wrappers --------------------------------------------------------------
wrap() { # name realpath [extra args...]
  local name="$1" real="$2"; shift 2
  [ -x "$real" ] || { echo "warning: $real missing, no wrapper for $name" >&2; return 0; }
  {
    echo '#!/usr/bin/env bash'
    echo "export LD_LIBRARY_PATH=\"$ROOT/usr/lib\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}\""
    if [ $# -gt 0 ]; then
      # MariaDB requires --no-defaults / --defaults-* to be the very first options, before our injected flags.
      echo 'first=(); rest=()'
      echo 'for a in "$@"; do case "$a" in --no-defaults|--defaults-file=*|--defaults-extra-file=*|--defaults-group-suffix=*) first+=("$a") ;; *) rest+=("$a") ;; esac; done'
      echo "exec \"$real\" \"\${first[@]}\" $* \"\${rest[@]}\""
    else
      echo "exec \"$real\" \"\$@\""
    fi
  } > "$BIN/$name"
  chmod +x "$BIN/$name"
}
U="$ROOT/usr/bin"
for b in postgres initdb pg_ctl psql createdb createuser dropdb pg_isready pg_dump pg_restore; do wrap "$b" "$U/$b"; done
MDB_FLAGS="--basedir=$ROOT/usr --plugin-dir=$ROOT/usr/lib/mysql/plugin --lc-messages-dir=$ROOT/usr/share/mysql"
wrap mariadbd "$U/mariadbd" "$MDB_FLAGS"
# mariadb-install-db is a shell script: it needs --basedir; lc-messages/plugin flags are passed through to mariadbd
wrap mariadb-install-db "$U/mariadb-install-db" "--basedir=$ROOT/usr --plugin-dir=$ROOT/usr/lib/mysql/plugin --lc-messages-dir=$ROOT/usr/share/mysql"
for b in mariadb mariadb-admin mariadb-dump; do wrap "$b" "$U/$b"; done
wrap valkey-server "$U/valkey-server"
wrap valkey-cli "$U/valkey-cli"

# ---- qdrant ----------------------------------------------------------------
if [ -x "$BIN/qdrant" ]; then
  skipped+=("qdrant (already installed: $("$BIN/qdrant" --version 2>/dev/null | head -1))")
else
  need gh
  tag="$(gh release view -R qdrant/qdrant --json tagName -q .tagName)"
  asset="qdrant-x86_64-unknown-linux-musl.tar.gz"
  digest="$(gh release view -R qdrant/qdrant --json assets -q ".assets[]|select(.name==\"$asset\")|.digest" | sed 's/^sha256://')"
  [ -n "$digest" ] || { echo "no digest for $asset" >&2; exit 1; }
  curl -fsSL -o "$DL/$asset" "https://github.com/qdrant/qdrant/releases/download/$tag/$asset"
  echo "$digest  $DL/$asset" | sha256sum -c --quiet - || { echo "qdrant checksum mismatch" >&2; rm -f "$DL/$asset"; exit 1; }
  q="$(mktemp -d)"; bsdtar -xf "$DL/$asset" -C "$q"
  install -m 755 "$q/qdrant" "$BIN/qdrant"; rm -rf "$q"
  log "installed qdrant $tag (sha256 ok)"
fi

# ---- chroma ----------------------------------------------------------------
if command -v chroma >/dev/null 2>&1 || [ -x "$HOME/.local/bin/chroma" ]; then
  skipped+=("chromadb (chroma CLI already present)")
else
  need uv
  uv tool install chromadb
fi

# ---- path.sh ---------------------------------------------------------------
cat > "$KDB_TEST_HOME/path.sh" <<PEOF
# source me: puts the user-space test DB binaries on PATH
export KDB_TEST_HOME="$KDB_TEST_HOME"
export PATH="$KDB_TEST_HOME/bin:\$HOME/.local/bin:\$PATH"
PEOF

log
log "done. source $KDB_TEST_HOME/path.sh"
[ ${#skipped[@]} -eq 0 ] || { log "skipped:"; printf '  %s\n' "${skipped[@]}"; }

# Shared settings for the throwaway local test databases.
# Sourced by the other scripts in this directory; not meant to be executed.
#   source scripts/testdb/env.sh

KDB_TEST_HOME="${KDB_TEST_HOME:-$HOME/.cache/kaleidb-testdb}"
KDB_LOG_DIR="$KDB_TEST_HOME/logs"
KDB_PID_DIR="$KDB_TEST_HOME/pids"
KDB_MARIADB_SOCKET="$KDB_TEST_HOME/mariadb.sock"
KDB_ENGINES="postgres mariadb valkey mongo qdrant chroma"

KDB_PG_PORT=55432
KDB_MARIADB_PORT=53306
KDB_VALKEY_PORT=56379
KDB_MONGO_PORT=57017
KDB_QDRANT_PORT=56333
KDB_QDRANT_GRPC_PORT=56334
KDB_CHROMA_PORT=58000

export KDB_TEST_HOME
export KALEIDB_TEST_PG_URL="postgres://kaleidb:kaleidb@127.0.0.1:${KDB_PG_PORT}/kaleidb"
export KALEIDB_TEST_MYSQL_URL="mysql://kaleidb:kaleidb@127.0.0.1:${KDB_MARIADB_PORT}/kaleidb"
export KALEIDB_TEST_REDIS="redis://127.0.0.1:${KDB_VALKEY_PORT}/0"
export KALEIDB_TEST_MONGO="mongodb://127.0.0.1:${KDB_MONGO_PORT}"
export KALEIDB_TEST_QDRANT="http://127.0.0.1:${KDB_QDRANT_PORT}"
export KALEIDB_TEST_CHROMA="http://127.0.0.1:${KDB_CHROMA_PORT}"

# Put our own bin dir (qdrant) and common non-default install locations on PATH.
for _kdb_dir in "$HOME/.local/bin" "$KDB_TEST_HOME/bin" /usr/lib/postgresql/*/bin \
  /opt/homebrew/opt/postgresql@*/bin /usr/local/opt/postgresql@*/bin \
  /opt/homebrew/opt/mariadb/bin /usr/local/opt/mariadb/bin; do
  if [ -d "$_kdb_dir" ]; then
    PATH="$_kdb_dir:$PATH"
  fi
done
export PATH
unset _kdb_dir

kdb_log() { printf '%s\n' "$*"; }
kdb_warn() { printf 'warning: %s\n' "$*" >&2; }
kdb_die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

kdb_ensure_dirs() {
  mkdir -p "$KDB_TEST_HOME" "$KDB_LOG_DIR" "$KDB_PID_DIR"
}

# Map user-facing names (aliases allowed) to canonical engine names.
kdb_canonical() {
  case "$1" in
    pg | postgres | postgresql) echo postgres ;;
    mariadb | mysql) echo mariadb ;;
    valkey | redis) echo valkey ;;
    mongo | mongodb) echo mongo ;;
    qdrant) echo qdrant ;;
    chroma) echo chroma ;;
    *) return 1 ;;
  esac
}

kdb_port_of() {
  case "$1" in
    postgres) echo "$KDB_PG_PORT" ;;
    mariadb) echo "$KDB_MARIADB_PORT" ;;
    valkey) echo "$KDB_VALKEY_PORT" ;;
    mongo) echo "$KDB_MONGO_PORT" ;;
    qdrant) echo "$KDB_QDRANT_PORT" ;;
    chroma) echo "$KDB_CHROMA_PORT" ;;
  esac
}

kdb_have() { command -v "$1" >/dev/null 2>&1; }

kdb_valkey_server_bin() {
  if kdb_have valkey-server; then
    echo valkey-server
  elif kdb_have redis-server; then
    echo redis-server
  fi
}

kdb_valkey_cli_bin() {
  if kdb_have valkey-cli; then
    echo valkey-cli
  elif kdb_have redis-cli; then
    echo redis-cli
  fi
}

kdb_qdrant_bin() {
  if [ -x "$KDB_TEST_HOME/bin/qdrant" ]; then
    echo "$KDB_TEST_HOME/bin/qdrant"
  elif kdb_have qdrant; then
    command -v qdrant
  fi
}

# Prints the server binaries an engine needs that are missing (space separated).
# Empty output means the engine is installed.
kdb_missing_bins() {
  local m="" b
  case "$1" in
    postgres)
      for b in initdb pg_ctl psql; do
        kdb_have "$b" || m="$m $b"
      done
      ;;
    mariadb)
      for b in mariadb-install-db mariadbd mariadb mariadb-admin; do
        kdb_have "$b" || m="$m $b"
      done
      ;;
    valkey)
      [ -n "$(kdb_valkey_server_bin)" ] || m="$m valkey-server"
      [ -n "$(kdb_valkey_cli_bin)" ] || m="$m valkey-cli"
      ;;
    mongo)
      kdb_have mongod || m="$m mongod"
      ;;
    qdrant)
      [ -n "$(kdb_qdrant_bin)" ] || m="$m qdrant"
      ;;
    chroma)
      kdb_have chroma || m="$m chroma"
      ;;
  esac
  echo "${m# }"
}

kdb_install_hint() {
  case "$1" in
    postgres) echo "sudo pacman -S postgresql   (apt: postgresql, brew: postgresql)" ;;
    mariadb) echo "sudo pacman -S mariadb   (apt: mariadb-server, brew: mariadb)" ;;
    valkey) echo "sudo pacman -S valkey   (apt: valkey-server or redis-server, brew: valkey)" ;;
    mongo) echo "MongoDB Community Server (Arch AUR: mongodb-bin; brew: tap mongodb/brew, then mongodb-community)" ;;
    qdrant) echo "official release binary placed at $KDB_TEST_HOME/bin/qdrant (github.com/qdrant/qdrant/releases)" ;;
    chroma) echo "uv tool install chromadb" ;;
  esac
}

kdb_port_open() { (exec 3<>"/dev/tcp/127.0.0.1/$1") >/dev/null 2>&1; }

kdb_http_ok() { curl -sf -o /dev/null --max-time 2 "$1"; }

# kdb_wait_until SECONDS cmd [args...]: retry cmd until it succeeds or time runs out.
kdb_wait_until() {
  local secs=$1 i
  shift
  for ((i = 0; i < secs * 4; i++)); do
    if "$@"; then
      return 0
    fi
    sleep 0.25
  done
  return 1
}

kdb_port_closed() { ! kdb_port_open "$1"; }

kdb_wait_port_closed() { kdb_wait_until "$2" kdb_port_closed "$1"; }

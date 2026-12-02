#!/usr/bin/env bash
# Start throwaway local test databases, all data under $KDB_TEST_HOME.
# Usage: scripts/testdb/up.sh [engine...]     (default: every installed engine)
# Engines: postgres mariadb valkey mongo qdrant chroma (aliases: pg, mysql, redis, mongodb)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=env.sh
. "$SCRIPT_DIR/env.sh"

WAIT_SECS=30

up_postgres() {
  local data="$KDB_TEST_HOME/pg"
  if [ ! -f "$data/PG_VERSION" ]; then
    kdb_log "postgres: initdb (first run)"
    initdb -D "$data" -U postgres --auth=trust >"$KDB_LOG_DIR/pg-initdb.log" 2>&1 ||
      { kdb_warn "initdb failed, see $KDB_LOG_DIR/pg-initdb.log"; return 1; }
  fi
  pg_ctl -D "$data" -o "-p $KDB_PG_PORT -k $KDB_TEST_HOME -c listen_addresses=127.0.0.1" \
    -l "$KDB_LOG_DIR/pg.log" -w start >/dev/null ||
    { kdb_warn "pg_ctl start failed, see $KDB_LOG_DIR/pg.log"; return 1; }
  psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$KDB_PG_PORT" -U postgres -d postgres <<'SQL' || return 1
SELECT 'CREATE ROLE kaleidb LOGIN SUPERUSER PASSWORD ''kaleidb'''
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'kaleidb')\gexec
SELECT 'CREATE DATABASE kaleidb OWNER kaleidb'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'kaleidb')\gexec
SQL
}

up_mariadb() {
  local data="$KDB_TEST_HOME/mariadb"
  mkdir -p "$data" || return 1
  if [ ! -d "$data/mysql" ]; then
    kdb_log "mariadb: mariadb-install-db (first run)"
    mariadb-install-db --no-defaults --datadir="$data" --auth-root-authentication-method=normal \
      >"$KDB_LOG_DIR/mariadb-install.log" 2>&1 ||
      { kdb_warn "mariadb-install-db failed, see $KDB_LOG_DIR/mariadb-install.log"; return 1; }
  fi
  nohup mariadbd --no-defaults --datadir="$data" --port="$KDB_MARIADB_PORT" \
    --bind-address=127.0.0.1 --socket="$KDB_MARIADB_SOCKET" \
    --pid-file="$KDB_PID_DIR/mariadb.pid" --log-error="$KDB_LOG_DIR/mariadb.log" \
    >/dev/null 2>&1 &
  disown
  kdb_wait_until "$WAIT_SECS" mariadb_ping ||
    { kdb_warn "mariadb did not accept connections, see $KDB_LOG_DIR/mariadb.log"; return 1; }
  mariadb --no-defaults --protocol=socket --socket="$KDB_MARIADB_SOCKET" -uroot <<'SQL' || return 1
CREATE DATABASE IF NOT EXISTS kaleidb;
CREATE USER IF NOT EXISTS 'kaleidb'@'%' IDENTIFIED BY 'kaleidb';
CREATE USER IF NOT EXISTS 'kaleidb'@'localhost' IDENTIFIED BY 'kaleidb';
GRANT ALL PRIVILEGES ON kaleidb.* TO 'kaleidb'@'%';
GRANT ALL PRIVILEGES ON kaleidb.* TO 'kaleidb'@'localhost';
FLUSH PRIVILEGES;
SQL
}

mariadb_ping() {
  mariadb-admin --no-defaults --protocol=socket --socket="$KDB_MARIADB_SOCKET" -uroot ping >/dev/null 2>&1
}

valkey_ping() {
  local cli
  cli="$(kdb_valkey_cli_bin)"
  [ -n "$cli" ] && "$cli" -h 127.0.0.1 -p "$KDB_VALKEY_PORT" ping 2>/dev/null | grep -q PONG
}

up_valkey() {
  local dir="$KDB_TEST_HOME/valkey" srv
  srv="$(kdb_valkey_server_bin)"
  mkdir -p "$dir" || return 1
  "$srv" --port "$KDB_VALKEY_PORT" --bind 127.0.0.1 --dir "$dir" --daemonize yes \
    --pidfile "$KDB_PID_DIR/valkey.pid" --logfile "$KDB_LOG_DIR/valkey.log" ||
    { kdb_warn "$srv failed, see $KDB_LOG_DIR/valkey.log"; return 1; }
  kdb_wait_until "$WAIT_SECS" valkey_ping || { kdb_warn "valkey did not answer PING"; return 1; }
}

up_mongo() {
  local data="$KDB_TEST_HOME/mongo"
  mkdir -p "$data" || return 1
  mongod --dbpath "$data" --port "$KDB_MONGO_PORT" --bind_ip 127.0.0.1 --fork \
    --logpath "$KDB_LOG_DIR/mongo.log" --pidfilepath "$KDB_PID_DIR/mongo.pid" \
    >"$KDB_LOG_DIR/mongo-fork.out" 2>&1 ||
    { kdb_warn "mongod failed, see $KDB_LOG_DIR/mongo.log"; return 1; }
}

up_qdrant() {
  local bin storage="$KDB_TEST_HOME/qdrant"
  bin="$(kdb_qdrant_bin)"
  mkdir -p "$storage" || return 1
  env QDRANT__SERVICE__HOST=127.0.0.1 \
    QDRANT__SERVICE__HTTP_PORT="$KDB_QDRANT_PORT" \
    QDRANT__SERVICE__GRPC_PORT="$KDB_QDRANT_GRPC_PORT" \
    QDRANT__STORAGE__STORAGE_PATH="$storage" \
    nohup "$bin" >>"$KDB_LOG_DIR/qdrant.log" 2>&1 &
  echo $! >"$KDB_PID_DIR/qdrant.pid"
  kdb_wait_until "$WAIT_SECS" kdb_http_ok "$KALEIDB_TEST_QDRANT/healthz" ||
    { kdb_warn "qdrant did not become healthy, see $KDB_LOG_DIR/qdrant.log"; return 1; }
}

chroma_ready() {
  kdb_http_ok "$KALEIDB_TEST_CHROMA/api/v2/heartbeat" ||
    kdb_http_ok "$KALEIDB_TEST_CHROMA/api/v1/heartbeat"
}

up_chroma() {
  local data="$KDB_TEST_HOME/chroma"
  mkdir -p "$data" || return 1
  nohup chroma run --path "$data" --port "$KDB_CHROMA_PORT" --host 127.0.0.1 \
    >>"$KDB_LOG_DIR/chroma.log" 2>&1 &
  echo $! >"$KDB_PID_DIR/chroma.pid"
  kdb_wait_until 60 chroma_ready ||
    { kdb_warn "chroma did not become ready, see $KDB_LOG_DIR/chroma.log"; return 1; }
}

kdb_ensure_dirs

if [ "$#" -eq 0 ]; then
  # Word splitting on the engine list is intended.
  # shellcheck disable=SC2086
  set -- $KDB_ENGINES
fi

failed=0
for arg in "$@"; do
  eng="$(kdb_canonical "$arg")" || kdb_die "unknown engine: $arg (valid: $KDB_ENGINES)"
  missing="$(kdb_missing_bins "$eng")"
  if [ -n "$missing" ]; then
    kdb_log "skipped: $eng not installed (install with: $(kdb_install_hint "$eng"))"
    continue
  fi
  port="$(kdb_port_of "$eng")"
  if kdb_port_open "$port"; then
    kdb_log "$eng: already running on port $port"
    continue
  fi
  if "up_$eng"; then
    kdb_log "$eng: started on port $port"
  else
    kdb_warn "$eng failed to start"
    failed=1
  fi
done

exit "$failed"

#!/usr/bin/env bash
# Stop test engines. Usage: scripts/testdb/down.sh [engine...] [--wipe]
#   no engines   stop everything that is running
#   --wipe       stop everything, then delete $KDB_TEST_HOME (all data)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=env.sh
. "$SCRIPT_DIR/env.sh"

# Delete a pid file's process (first line of the file holds the pid).
kill_pid_file() {
  local f="$1" pid
  [ -f "$f" ] || return 0
  pid="$(head -n1 "$f" 2>/dev/null || true)"
  case "$pid" in
    '' | *[!0-9]*) return 0 ;;
  esac
  kill -TERM "$pid" 2>/dev/null || true
}

stop_engine() {
  local eng="$1" port pidf=""
  port="$(kdb_port_of "$eng")"
  if ! kdb_port_open "$port"; then
    kdb_log "$eng: not running"
    return 0
  fi
  case "$eng" in
    postgres)
      if kdb_have pg_ctl; then
        pg_ctl -D "$KDB_TEST_HOME/pg" stop -m fast -w >/dev/null 2>&1 || true
      fi
      pidf="$KDB_TEST_HOME/pg/postmaster.pid"
      ;;
    mariadb)
      mariadb-admin --no-defaults --protocol=socket --socket="$KDB_MARIADB_SOCKET" -uroot \
        shutdown >/dev/null 2>&1 || true
      pidf="$KDB_PID_DIR/mariadb.pid"
      ;;
    valkey)
      local cli
      cli="$(kdb_valkey_cli_bin)"
      if [ -n "$cli" ]; then
        "$cli" -h 127.0.0.1 -p "$port" shutdown nosave >/dev/null 2>&1 || true
      fi
      pidf="$KDB_PID_DIR/valkey.pid"
      ;;
    mongo)
      if kdb_have mongod; then
        mongod --dbpath "$KDB_TEST_HOME/mongo" --shutdown >/dev/null 2>&1 || true
      fi
      pidf="$KDB_PID_DIR/mongo.pid"
      ;;
    qdrant | chroma)
      pidf="$KDB_PID_DIR/$eng.pid"
      kill_pid_file "$pidf"
      ;;
  esac

  if ! kdb_wait_port_closed "$port" 15; then
    kdb_warn "$eng still listening on $port, sending SIGTERM"
    kill_pid_file "$pidf"
    if ! kdb_wait_port_closed "$port" 10; then
      kdb_warn "$eng is still running on port $port"
      return 1
    fi
  fi
  rm -f "$pidf"
  kdb_log "$eng: stopped"
}

wipe=0
targets=()
for arg in "$@"; do
  case "$arg" in
    --wipe) wipe=1 ;;
    -h | --help)
      sed -n '2,4p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *)
      canon="$(kdb_canonical "$arg")" || kdb_die "unknown engine: $arg (valid: $KDB_ENGINES)"
      targets+=("$canon")
      ;;
  esac
done

if [ "$wipe" -eq 1 ] || [ "${#targets[@]}" -eq 0 ]; then
  # --wipe removes all data, so every engine has to stop first.
  targets=()
  for eng in $KDB_ENGINES; do
    targets+=("$eng")
  done
fi

failed=0
for eng in "${targets[@]}"; do
  stop_engine "$eng" || failed=1
done

if [ "$wipe" -eq 1 ]; then
  case "$KDB_TEST_HOME" in
    '' | / | "$HOME") kdb_die "refusing to wipe '$KDB_TEST_HOME'" ;;
  esac
  if [ "$failed" -ne 0 ]; then
    kdb_die "some engines are still running; not deleting $KDB_TEST_HOME"
  fi
  rm -rf -- "$KDB_TEST_HOME"
  kdb_log "wiped $KDB_TEST_HOME"
fi

exit "$failed"

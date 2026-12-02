#!/usr/bin/env bash
# One line per test engine: whether its binaries are installed, whether it is running, and its port.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=env.sh
. "$SCRIPT_DIR/env.sh"

for eng in $KDB_ENGINES; do
  missing="$(kdb_missing_bins "$eng")"
  if [ -z "$missing" ]; then
    inst="yes"
  else
    inst="no (missing: $missing)"
  fi
  port="$(kdb_port_of "$eng")"
  if kdb_port_open "$port"; then
    run="yes"
  else
    run="no"
  fi
  printf '%-9s installed: %-28s running: %-3s port: %s\n' "$eng" "$inst" "$run" "$port"
done

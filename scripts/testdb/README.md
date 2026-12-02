# Throwaway test databases

Local database servers for kaleidb's `#[ignore]` integration tests. Everything runs
as your user (no sudo, systemd or docker), and all data lives under one directory:
`$KDB_TEST_HOME` (default `~/.cache/kaleidb-testdb`).

| Engine   | Port  | Server binaries needed                 |
|----------|-------|----------------------------------------|
| postgres | 55432 | `initdb pg_ctl psql`                   |
| mariadb  | 53306 | `mariadb-install-db mariadbd mariadb`  |
| valkey   | 56379 | `valkey-server valkey-cli` (or redis)  |
| mongo    | 57017 | `mongod` (seed also needs `mongosh`)   |
| qdrant   | 56333 | `qdrant` in PATH or `$KDB_TEST_HOME/bin` |
| chroma   | 58000 | `chroma`                               |

## Install

Only install what you want to test; missing engines are skipped.

- Arch: `sudo pacman -S postgresql mariadb valkey`
- Debian/Ubuntu: `sudo apt install postgresql mariadb-server valkey-server`
  (Debian keeps `initdb` and `pg_ctl` under `/usr/lib/postgresql/<ver>/bin`; `env.sh` adds that to PATH.)
- macOS: `brew install postgresql mariadb valkey`
- Qdrant: download the official release binary into `$KDB_TEST_HOME/bin/qdrant`
  (`github.com/qdrant/qdrant/releases`). The scripts never download anything.
- Chroma: `uv tool install chromadb`
- MongoDB: MongoDB Community Server plus `mongosh` (Arch AUR: `mongodb-bin`, `mongosh-bin`).

## Usage

```sh
scripts/testdb/up.sh              # start every installed engine
scripts/testdb/up.sh postgres     # or only some (aliases: pg, mysql, redis, mongodb)
scripts/testdb/seed.sh            # load the dataset into every running engine (drops and recreates)
scripts/testdb/status.sh          # installed / running / port, one line per engine
scripts/testdb/down.sh            # stop everything running
scripts/testdb/down.sh --wipe     # stop everything and delete $KDB_TEST_HOME
```

Every script is safe to re-run: `up.sh` reports engines that are already running and
`seed.sh` rebuilds its data from scratch.

## Running the integration tests

```sh
scripts/testdb/up.sh && scripts/testdb/seed.sh
source scripts/testdb/env.sh
cargo test -p kaleidb-core -- --ignored
```

`env.sh` exports the `KALEIDB_TEST_*` variables the ignored tests read:
`KALEIDB_TEST_PG_URL`, `KALEIDB_TEST_MYSQL_URL`, `KALEIDB_TEST_REDIS`,
`KALEIDB_TEST_MONGO`, `KALEIDB_TEST_QDRANT`, `KALEIDB_TEST_CHROMA`.

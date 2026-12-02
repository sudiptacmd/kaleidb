# kaleidb-mcp

A stdio [Model Context Protocol](https://modelcontextprotocol.io) server that lets AI agents (Claude Code, Claude Desktop, Cursor, ...) explore and edit your databases through the **same saved connections** as the Kaleidb desktop app. It shares Kaleidb's local store and OS keychain, so there is nothing to configure twice and no passwords in agent config files.

## Build

```sh
cargo build --release -p kaleidb-mcp   # binary: target/release/kaleidb-mcp
```

## Setup

**Claude Code**

```sh
claude mcp add kaleidb -- /path/to/kaleidb-mcp
# restrict to one connection, or force read-only:
claude mcp add kaleidb -- /path/to/kaleidb-mcp --connection "Local Postgres" --read-only
```

**Claude Desktop** (`claude_desktop_config.json`) and **Cursor** (`~/.cursor/mcp.json`):

```json
{
  "mcpServers": {
    "kaleidb": {
      "command": "/path/to/kaleidb-mcp",
      "args": []
    }
  }
}
```

### Options

| Flag | Meaning |
|---|---|
| `--home <dir>` | Use this Kaleidb data directory instead of the default (or `$KALEIDB_HOME`). |
| `--connection <id-or-name>` | Expose only this connection to the agent. |
| `--read-only` | Disable all writes, whatever the connection settings say. |

The store is opened lazily on the first tool call, so startup is instant. Logs go to stderr; stdout is the protocol only.

## Tools

| Tool | Purpose |
|---|---|
| `list_connections` | Connections you may use: name, kind, env, access level, read-only. |
| `list_objects` | One level of the object tree (schemas, tables, collections, keys). |
| `describe_table` | Columns, types, PK/FK, indexes, DDL. |
| `describe_schema` | Compact ER-style overview of all tables with foreign keys. |
| `search_schema` | Find tables/columns by name. |
| `sample_rows` | Rows with structured filters and sorting (no SQL needed). |
| `run_query` | Read-only query (SQL, Mongo JSON command, Redis read command), up to 1000 rows fetched, 200 shown. |
| `execute_write` | Writes and DDL. May require approval in the app; waits up to 5 minutes. |
| `apply_row_changes` | Insert/update/delete rows by key in one transaction, with `dry_run`. |
| `explain_query` | `EXPLAIN` for SQL engines. |
| `redis_inspect_key` | Type, TTL, size and value of a Redis key. |
| `vector_search` | Nearest-neighbour search in Qdrant/Chroma by vector or point id. |

Resources: `kaleidb://connections` and `kaleidb://{connection}/schema`.

Connection arguments accept the id or the name (case-insensitive). Results are markdown tables capped at about 200 rows / 30 KB with a note when truncated. Errors are returned as tool errors (`isError: true`) with readable text.

## Access levels and safety

Each connection has an **AI access** setting in the Kaleidb app:

| Level | Agent can |
|---|---|
| `off` | Nothing. The connection is invisible to agents. |
| `read` | Browse schema and run read-only queries. |
| `approve` | Also request writes; each one appears in the Kaleidb app and runs only after you approve it. |
| `write` | Run writes directly (destructive statements still need an explicit `confirm_destructive`). |

Layered on top: a connection's `read-only` flag, and the `--read-only` / `--connection` flags above. All rules are enforced by `kaleidb-core`'s manager, not by this binary alone, and every agent query is recorded in the query history tagged with the MCP client's name. `run_query` rejects statements classified as writes, so intent is explicit: reads use `run_query`, writes use `execute_write` (which approval UIs can recognise). The `raw` filter operator is never available to agents.

Recommended: use `read` for production connections, `approve` for staging, and keep `off` for anything you do not want an agent to know about.

### opencode

opencode (tested with v2.4.3) reads local MCP servers from `opencode.json` (project) or `~/.config/opencode/opencode.json` (global). `command` is a single array that includes the arguments:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "kaleidb": {
      "type": "local",
      "command": ["/path/to/kaleidb-mcp", "--home", "/optional/kaleidb/data/dir"],
      "enabled": true
    }
  }
}
```

Check with `opencode mcp list` (should print `kaleidb  connected`). Notes:

- opencode exposes MCP tools to the model through a code-execution wrapper (`tools.kaleidb.run_query({...})`); the tools behave the same.
- A write on an `approve` connection (or a destructive statement on `write`) blocks the tool call until you approve or deny it in the Kaleidb app, for up to 5 minutes. opencode waited the full 5 minutes in testing (no earlier client timeout); after that the call fails with "Timed out waiting for approval in Kaleidb (5 minutes)".
- After rebuilding the binary, restart opencode (it may keep the MCP process alive in its background service; `opencode run --standalone` starts a private one).
- `run_query`, `execute_write` and `explain_query` also accept `sql` or `statement` as an alias for `query`, since some models guess that name.

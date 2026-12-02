<p align="center">
  <img src="design/logo-256.png" width="128" height="128" alt="Kaleidb logo">
</p>

<h1 align="center">Kaleidb</h1>

<p align="center"><em>Another data visualizing tool.</em> See every database you use in one fast, beautiful window.</p>

Kaleidb is a free, open-source database viewer for **SQL, document, key-value and vector** databases. It's a small native app (Tauri + Rust) that starts instantly. It's easy enough for your first query and fast enough for your thousandth. It also ships a built-in **MCP server**, so AI agents can explore and edit your databases under rules you control.

## Why another one?

| Pain in other tools | What Kaleidb does instead |
|---|---|
| Heavy Java/Electron apps with slow startups that use hundreds of MB of RAM | A Rust core in a native webview with a virtualized grid that stays smooth at 100k+ rows |
| Cluttered menus and "perspectives" | One window, a command palette (`Ctrl/⌘ K`), and advanced options only when you need them |
| Driver downloads and long connection forms | Drivers are built in. Paste a connection URL and the form fills itself in. |
| Edits that are easy to lose, and confusing transactions | A pending-changes tray shows the exact SQL before you apply it, with undo and redo |
| Accidentally running a destructive query on prod | Color-coded environments, read-only prod by default, and a confirmation for `DELETE`/`UPDATE` without `WHERE` |
| NoSQL support locked behind paid editions | Postgres, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant and Chroma are all free (SQL Server, DuckDB and ClickHouse are next) |

## Features

- **Browse:** a schema tree for every engine, lazy loading, and type-aware cells (JSON, NULL, binary, ObjectId).
- **Edit:** inline cell editing, add or delete rows, import CSV/JSON, and review the SQL before you apply it.
- **Query by typing:** a CodeMirror editor with schema-aware autocomplete, multiple result sets, query cancellation, EXPLAIN plans, history, and a saved-query book.
- **Query by clicking:** a visual builder with filter chips and one-click joins from foreign keys.
- **Visualize:** auto-laid-out ER diagrams, one-click charts of any result, and workbook dashboards.
- **NoSQL views:** a MongoDB document tree, a Redis key browser with type-aware editors and a console, and a 2D vector-space map with similarity search.
- **AI:** natural language to SQL, explain this query, and fix this error. Works with Anthropic, OpenAI, Gemini or a local model through Ollama.
- **MCP:** `kaleidb-mcp` lets Claude Code, Claude Desktop, Cursor and other MCP clients use your saved connections. You set each connection's access level: off, read-only, ask before writes, or full. See [crates/kaleidb-mcp](crates/kaleidb-mcp/README.md).

## Development

Requirements: Node 20+ with pnpm, and Rust stable. On Linux you also need the Tauri system dependencies:

```bash
# Arch
sudo pacman -S --needed webkit2gtk-4.1 libappindicator-gtk3 librsvg
# Debian/Ubuntu
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev
```

```bash
pnpm install
pnpm dev            # UI only, in a browser, with the built-in demo data
pnpm tauri dev      # the desktop app
cargo test -p kaleidb-core
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for how the pieces fit together, and [DESIGN.md](DESIGN.md) for the design system.

## License

Apache-2.0

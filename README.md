<p align="center">
  <img src="design/logo-256.png" width="128" height="128" alt="Kaleidb logo">
</p>

<h1 align="center">Kaleidb</h1>

<p align="center"><strong>The fast, free database viewer for SQL, NoSQL, Redis and vector databases</strong></p>

<p align="center">
  <a href="https://github.com/sudiptacmd/kaleidb/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/sudiptacmd/kaleidb?include_prereleases&label=release"></a>
  <a href="https://github.com/sudiptacmd/kaleidb/actions/workflows/ci.yml"><img alt="CI status" src="https://github.com/sudiptacmd/kaleidb/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: Apache-2.0" src="https://img.shields.io/github/license/sudiptacmd/kaleidb"></a>
  <img alt="Platforms: macOS, Windows, Linux" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-informational">
  <a href="https://sudiptacmd.github.io/kaleidb/"><img alt="Website" src="https://img.shields.io/badge/website-sudiptacmd.github.io%2Fkaleidb-3DDC97"></a>
</p>

<p align="center">
  <a href="https://sudiptacmd.github.io/kaleidb/">Website</a> ·
  <a href="https://sudiptacmd.github.io/kaleidb/demo/">Live demo</a> ·
  <a href="https://github.com/sudiptacmd/kaleidb/releases">Download</a> ·
  <a href="crates/kaleidb-mcp/README.md">MCP docs</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-dark.png">
    <img src="docs/assets/hero-light.png" alt="Kaleidb showing a table grid, a pending-changes SQL tray and an ER diagram" width="900">
  </picture>
</p>

Kaleidb is a free, open-source desktop app for browsing and editing your databases. It opens SQL, document, key-value and vector databases in one quick native window, and it has a built-in MCP server so AI agents can explore and change your data under rules you set. It is built with a Rust core, Tauri 2 and Svelte 5, and it uses the system webview instead of bundling a browser.

**Key facts**

- **Databases:** PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis (and Valkey), Qdrant and Chroma. SQL Server, DuckDB and ClickHouse are planned.
- **Platforms:** Windows, macOS (Apple Silicon and Intel) and Linux.
- **License:** Apache-2.0, open source.
- **Price:** free, with no paid tier, trial or locked feature.
- **AI agents:** a built-in MCP server (`kaleidb-mcp`) for Claude Code, Claude Desktop, Cursor and opencode, with an access level per connection: off, read, approve or write.
- **Version:** 0.1.0, a pre-release. The installers are not code-signed yet (see [Install](#install)).

## Features at a glance

[![Kaleidb feature poster](docs/assets/poster.png)](docs/assets/poster.png)

- **Browse:** a schema tree for every engine, lazy loading, a virtualized grid for 100k+ rows, and type-aware cells (JSON, NULL, binary, ObjectId).
- **Edit safely:** inline cell editing, add and delete rows, CSV and JSON import, and a pending-changes tray that shows the exact SQL before anything runs.
- **Query by typing:** a CodeMirror editor with schema-aware autocomplete, EXPLAIN plans, multiple result sets, cancellation, history and a saved-query book.
- **Query by clicking:** a visual builder with filter chips and one-click joins from foreign keys.
- **Visualize:** auto-laid-out ER diagrams, one-click charts of any result, and workbook dashboards.
- **NoSQL and vector views:** a MongoDB document tree, a Redis key browser with type-aware editors and a console, and a 2D vector map with similarity search.
- **Ask AI:** natural language to SQL, explain a query, and fix an error, using your own key for Anthropic, OpenAI or Gemini, or a local Ollama model.
- **Production safety:** color-coded environments, read-only prod by default, and a confirmation for `DELETE` or `UPDATE` without `WHERE`.

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/02-table-grid.png"><img src="docs/assets/screenshots/light/02-table-grid.png" width="460" alt="Table grid with the row detail drawer open"></picture><br>
      <sub>Table grid with row details</sub>
    </td>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/03-inline-edit-pending.png"><img src="docs/assets/screenshots/light/03-inline-edit-pending.png" width="460" alt="Two inline edits with the pending SQL tray open"></picture><br>
      <sub>Inline edits and the pending SQL</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/04-query-editor.png"><img src="docs/assets/screenshots/light/04-query-editor.png" width="460" alt="Query editor with a JOIN and GROUP BY and its results"></picture><br>
      <sub>Query editor with results</sub>
    </td>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/05-chart.png"><img src="docs/assets/screenshots/light/05-chart.png" width="460" alt="Chart of daily revenue from a query result"></picture><br>
      <sub>One-click chart of a result</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/06-er-diagram.png"><img src="docs/assets/screenshots/light/06-er-diagram.png" width="460" alt="ER diagram with foreign-key relationships"></picture><br>
      <sub>ER diagram from the live schema</sub>
    </td>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/07-query-builder.png"><img src="docs/assets/screenshots/light/07-query-builder.png" width="460" alt="Visual query builder with a join and a filter"></picture><br>
      <sub>Visual query builder</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/08-mongo-documents.png"><img src="docs/assets/screenshots/light/08-mongo-documents.png" width="460" alt="MongoDB collection shown as a filtered document tree"></picture><br>
      <sub>MongoDB document tree</sub>
    </td>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/09-redis-key.png"><img src="docs/assets/screenshots/light/09-redis-key.png" width="460" alt="Redis sorted set in the key editor"></picture><br>
      <sub>Redis key editor</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/10-vector-map.png"><img src="docs/assets/screenshots/light/10-vector-map.png" width="460" alt="Vector collection as a 2D map with a selected point and similar results"></picture><br>
      <sub>Vector map and similarity search</sub>
    </td>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/13-mcp.png"><img src="docs/assets/screenshots/light/13-mcp.png" width="460" alt="MCP tab with per-connection AI access levels and a pending approval"></picture><br>
      <sub>MCP access levels and approvals</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/12-connection-dialog.png"><img src="docs/assets/screenshots/light/12-connection-dialog.png" width="460" alt="Connection dialog with a pasted URL filling in the fields"></picture><br>
      <sub>Connect by pasting a URL</sub>
    </td>
    <td align="center" width="50%">
      <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/screenshots/dark/14-prod-safety.png"><img src="docs/assets/screenshots/light/14-prod-safety.png" width="460" alt="Production connection with a red strip and a confirmation for a DELETE without WHERE"></picture><br>
      <sub>Production safety guards</sub>
    </td>
  </tr>
</table>

## Install

Download the installer for your system from the [releases page](https://github.com/sudiptacmd/kaleidb/releases). Version 0.1.0 is a pre-release, so it may not appear under "latest".

The 0.1.0 installers are **unsigned**. Your OS shows a warning the first time you open the app. The full guide, with troubleshooting and checksum verification, is in [docs/INSTALL.md](docs/INSTALL.md).

### Windows

1. Download the `-setup.exe` installer and run it.
2. If SmartScreen says "Windows protected your PC", choose **More info**, then **Run anyway**.

Or install with [Scoop](https://scoop.sh):

```powershell
scoop bucket add kaleidb https://github.com/sudiptacmd/kaleidb
scoop install kaleidb
```

### macOS

1. Download the `.dmg` for Apple Silicon (`aarch64`) or Intel (`x64`), open it and drag Kaleidb to Applications.
2. On first launch, right-click Kaleidb, choose **Open**, then **Open** again. Or clear the quarantine flag:

   ```sh
   xattr -dr com.apple.quarantine /Applications/Kaleidb.app
   ```

Or install with [Homebrew](https://brew.sh):

```sh
brew tap sudiptacmd/kaleidb https://github.com/sudiptacmd/kaleidb
brew install --cask kaleidb
```

### Linux

- **AppImage:** `chmod +x Kaleidb_*.AppImage`, then run it.
- **Debian and Ubuntu:** `sudo apt install ./Kaleidb_*.deb`
- **Fedora and RHEL:** `sudo dnf install ./Kaleidb-*.rpm`

Installed apps check for updates when they start and can install them in place. To check now, or to turn off the automatic check, open **Settings**.

## Why another one?

| Pain in other tools | What Kaleidb does instead |
|---|---|
| Heavy Java or Electron apps with slow startups and hundreds of MB of RAM | A Rust core in a native webview, with a virtualized grid that stays smooth at 100k+ rows |
| Cluttered menus and "perspectives" | One window, a command palette (`Ctrl/⌘ K`), and advanced options only when you need them |
| Driver downloads and long connection forms | Drivers are built in. Paste a connection URL and the form fills itself in. |
| Edits that are easy to lose, and confusing transactions | A pending-changes tray shows the exact SQL before you apply it, with undo and redo |
| Accidentally running a destructive query on prod | Color-coded environments, read-only prod by default, and a confirmation for `DELETE` or `UPDATE` without `WHERE` |
| NoSQL support locked behind paid editions | Postgres, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant and Chroma are all free |

## Use it with AI agents (MCP)

Kaleidb ships `kaleidb-mcp`, a stdio [Model Context Protocol](https://modelcontextprotocol.io) server. It uses the same saved connections, passwords and history as the desktop app, so there is nothing to configure twice and no passwords in agent config files.

Each connection has an **AI access** level, set in the MCP tab (`Ctrl/⌘ Shift M`):

| Level | Agent can |
|---|---|
| `off` | Nothing. The connection is invisible to agents. |
| `read` | Browse the schema and run read-only queries. |
| `approve` | Also request writes. Each one appears in Kaleidb and runs only after you approve it. |
| `write` | Run writes directly. Destructive statements still need an explicit confirmation. |

We recommend `read` for production connections and `approve` for staging.

Set up Claude Code:

```sh
# 1. In Kaleidb's MCP tab, set a connection's AI access to read
# 2. Register the server (copy the exact path from the MCP tab)
claude mcp add kaleidb -- /path/to/kaleidb-mcp
# 3. In Claude Code, ask: "which tables reference orders?"
```

For Claude Desktop, Cursor and opencode, see the [MCP setup guide](crates/kaleidb-mcp/README.md). It also lists the tools the server exposes and the `--connection`, `--read-only` and `--home` options.

## Build from source

**Prerequisites**

- Node.js 22 and pnpm 10 (the versions CI uses). `corepack enable` provides pnpm.
- Rust stable, 1.85 or newer (the workspace uses edition 2024).
- On Linux, the Tauri system libraries:

  ```sh
  # Arch
  sudo pacman -S --needed webkit2gtk-4.1 libappindicator-gtk3 librsvg patchelf
  # Debian and Ubuntu
  sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
  ```

**Common commands**

```sh
pnpm install
pnpm dev             # the UI in a browser, with built-in demo data (no Rust needed)
pnpm tauri dev       # the desktop app with hot reload
pnpm tauri:release   # a release build; installers appear under target/release/bundle/
pnpm check           # svelte-check and TypeScript
cargo test -p kaleidb-core
```

**Live database tests**

The `#[ignore]`d integration tests run against real servers. [scripts/testdb](scripts/testdb/README.md) starts throwaway local servers for PostgreSQL, MariaDB, Valkey, MongoDB, Qdrant and Chroma, and seeds them:

```sh
scripts/testdb/up.sh && scripts/testdb/seed.sh
source scripts/testdb/env.sh
cargo test -p kaleidb-core -- --ignored
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for how the pieces fit together and [DESIGN.md](DESIGN.md) for the design system.

## Project layout

| Path | What |
|---|---|
| `crates/kaleidb-core` | Engine drivers, query safety rules, the local store and the connection manager (Rust) |
| `crates/kaleidb-mcp` | The stdio MCP server for AI agents |
| `src-tauri` | The Tauri app shell: thin command layer over `kaleidb-core` |
| `src` | The Svelte 5 UI. `src/lib/api` uses the Tauri backend in the app and a mock backend in the browser |
| `website` | The Astro site published to GitHub Pages, including the live demo |
| `scripts` | Test database scripts, screenshot generation and release helpers |
| `docs/assets` | Screenshots, hero images and the poster |
| `design` | Logo and poster sources |

## Contributing

Bug reports, feature ideas and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for the dev setup, code style and PR checklist, and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) for how we work together. To report a security issue, follow [SECURITY.md](SECURITY.md) and do not open a public issue.

## License

Kaleidb is licensed under the [Apache License 2.0](LICENSE).

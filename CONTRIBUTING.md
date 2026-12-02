# Contributing to Kaleidb

Thanks for your interest in Kaleidb. Bug reports, feature ideas, documentation fixes and code are all welcome. This guide covers setup, the workflow, code style and tests. Please also read the [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

- **Bugs and feature ideas:** search the [issues](https://github.com/sudiptacmd/kaleidb/issues) first. If nothing matches, open one with the issue form.
- **Security problems:** do not open a public issue. Follow [SECURITY.md](SECURITY.md).
- **Larger changes:** open an issue to discuss the approach before writing a lot of code. This saves rework, especially for new database drivers and changes to the MCP tools.

## Development setup

Kaleidb is a Tauri 2 app with a Rust core and a Svelte 5 UI. Full prerequisites and platform packages are in the [README](README.md#build-from-source). In short:

```sh
git clone https://github.com/sudiptacmd/kaleidb.git
cd kaleidb
pnpm install
pnpm dev          # the UI in a browser, with built-in demo data. No Rust needed.
pnpm tauri dev    # the desktop app
```

Tooling used by CI: Node 22, pnpm 10 and the Rust stable toolchain (edition 2024, so Rust 1.85 or newer).

`pnpm dev` runs the UI against a mock backend (`src/lib/api/mock/`), so most UI work does not need Rust or a database. Use `pnpm tauri dev` when you change anything that talks to the core.

To test against real database servers, use the scripts in [scripts/testdb](scripts/testdb/README.md).

## Where things live

[ARCHITECTURE.md](ARCHITECTURE.md) explains the layers and the module ownership table. In brief:

| To change | Look in |
|---|---|
| A database engine's behavior | `crates/kaleidb-core/src/drivers/<engine>.rs`, the `Driver` trait in `driver.rs` |
| Query safety rules (reads vs writes, destructive statements) | `crates/kaleidb-core/src/safety.rs` |
| Saved connections, history, secrets | `crates/kaleidb-core/src/store.rs` and `manager.rs` |
| Tauri commands | `src-tauri/src/` (one command per `Backend` method) |
| AI agent tools | `crates/kaleidb-mcp/` ([its README](crates/kaleidb-mcp/README.md)) |
| Screens and components | `src/lib/` (grid, query, viz, nosql, shell, ui) |
| Colors, spacing, typography | `src/styles/tokens.css`, rules in [DESIGN.md](DESIGN.md) |

The data types exist in two places and must stay in sync: `src/lib/api/types.ts` (TypeScript) and `crates/kaleidb-core/src/model.rs` (Rust, serde camelCase). The same goes for the `Backend` interface in `src/lib/api/backend.ts` and the Tauri command layer. If you change one, change the others in the same pull request.

## Branches and pull requests

- Create a topic branch from `main`, for example `fix/postgres-null-sorting` or `feat/chroma-filters`.
- Keep pull requests focused. One behavior change per PR is easier to review than several mixed together.
- Fill in the [pull request template](.github/pull_request_template.md). Say what you tested and on which platform.
- Make sure CI passes. CI runs on every push and pull request to `main`.
- Add a note to the README or the docs when you change something a user would notice (install steps, keyboard shortcuts, MCP tools).

Maintainers merge pull requests after review. Please respond to review comments, or say if you are no longer working on a PR.

## Code style

**Frontend (Svelte and TypeScript)**

- Use Svelte 5 runes (`$state`, `$derived`, `$effect`, `$props`). Do not add a UI framework; the app uses plain Svelte, CodeMirror 6 and Lucide icons.
- Read colors, spacing and radii from the tokens in `src/styles/tokens.css`. Do not hard-code hex values in components. [DESIGN.md](DESIGN.md) lists the tokens and the interaction rules.
- Use sentence case for UI text, verb-first button labels, and no exclamation marks. Errors say what happened and what to do next.
- Give icon-only buttons an `aria-label`, and keep focus visible.
- Do not use emoji in the UI.

**Rust**

- Format with `cargo fmt` and check with `cargo clippy` before you push. CI runs the tests and type checks but does not yet enforce formatting or clippy, so please run them yourself.
- Keep the Tauri layer thin. Business logic belongs in `kaleidb-core`.
- Do not write passwords or secrets to logs, errors or history.

Run the frontend checks with:

```sh
pnpm check   # svelte-check and TypeScript
pnpm build   # production build
```

## Tests

| What | Command | Needs |
|---|---|---|
| Rust unit tests (core and MCP) | `cargo test --workspace --exclude kaleidb-app` | Rust |
| Core unit tests only | `cargo test -p kaleidb-core` | Rust |
| Type-check the desktop app crate | `cargo check -p kaleidb-app` | Tauri system libraries on Linux |
| Svelte and TypeScript | `pnpm check` | Node and pnpm |
| Live database tests (`#[ignore]`) | see below | Local test servers |

Live database tests need real servers. The `live` job in CI runs them against service containers, and it is currently allowed to fail while it matures. To run them locally:

```sh
scripts/testdb/up.sh && scripts/testdb/seed.sh
source scripts/testdb/env.sh
cargo test -p kaleidb-core -- --ignored
```

Add a unit test for any change to query classification (`safety.rs`), driver type mapping or the MCP tool contracts. If a bug involves a specific engine, add a live test for that engine where practical.

## Commit messages

Write short, imperative subject lines that say what changed, for example `fix: keep NULL sort order in the grid`. A body is welcome when the reason is not obvious.

## Licensing

Kaleidb is licensed under Apache-2.0. By submitting a contribution, you agree that it is licensed under the same terms, as described in the [LICENSE](LICENSE).

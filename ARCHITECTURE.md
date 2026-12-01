# Kaleidb architecture

```
┌──────────────────────── Tauri app (src-tauri) ────────────────────────┐
│  Svelte 5 UI (src/)  ──invoke──▶  commands.rs  ──▶  kaleidb-core       │
└───────────────────────────────────────────────────────┬───────────────┘
                                                        │ shared SQLite store (kaleidb.db, WAL)
AI agent ──stdio MCP──▶ kaleidb-mcp (crates/kaleidb-mcp) ┘   + OS keychain for passwords
```

- **kaleidb-core** (Rust): `Driver` trait + one module per engine, `safety` (query classification),
  `store` (connections, history, saved queries, workbooks, MCP approvals), `manager` (live connections,
  rules, cancellation, history).
- **src-tauri**: thin command layer. Command name = `Backend` method in snake_case
  (`listChildren` → `list_children`), args = one object with camelCase keys.
- **kaleidb-mcp**: stdio MCP server that agents launch. Uses the same store and keychain, so it sees the
  same connections. It obeys each connection's `aiAccess` (`off` / `read` / `approve` / `write`) and
  `readOnly`. In `approve` mode a write creates a pending approval that the desktop app shows. The MCP
  server waits for the user's decision.
- **Frontend** (`src/`): Svelte 5 runes, no UI framework, Lucide icons, CodeMirror 6.
  `src/lib/api` picks the Tauri backend inside the app or the mock backend in a plain browser
  (`pnpm dev`), so the whole UI can be developed and tested without Rust.

## Contracts (only the orchestrator edits these)

| File | What |
|---|---|
| `src/lib/api/types.ts` ↔ `crates/kaleidb-core/src/model.rs` | Data types (serde camelCase) |
| `src/lib/api/backend.ts` | Backend interface |
| `crates/kaleidb-core/src/driver.rs` | Driver trait and path conventions |
| `src/lib/state/*.svelte.ts` | Workspace (tabs, connections, settings), command registry and toasts, confirm dialog |
| `src/styles/tokens.css`, `src/styles/base.css`, `DESIGN.md` | Design system |

## Module ownership

| Area | Files |
|---|---|
| SQL drivers and safety | `crates/kaleidb-core/src/drivers/{sql_common,postgres,mysql,sqlite}.rs`, `safety.rs` |
| NoSQL and vector drivers | `crates/kaleidb-core/src/drivers/{mongo,redis,qdrant,chroma}.rs` |
| Platform | `crates/kaleidb-core/src/{store,manager}.rs`, `src-tauri/**`, `src/lib/api/tauri.ts` |
| MCP | `crates/kaleidb-mcp/**` |
| Mock backend | `src/lib/api/mock/**` |
| Shell | `src/App.svelte`, `src/lib/shell/**`, `src/lib/ui/**` |
| Grid | `src/lib/grid/**` |
| Query | `src/lib/query/**` |
| Visualization | `src/lib/viz/**` |
| NoSQL views | `src/lib/nosql/**` |

## Tab kinds → views

| `Tab.kind` | Component | Props |
|---|---|---|
| `welcome`, `settings`, `mcp`, `structure` | `src/lib/shell/*` | `{ tab }` |
| `table` | `src/lib/grid/TableView.svelte` | `{ tab }` (tab.connectionId, tab.path) |
| `query` | `src/lib/query/QueryView.svelte` | `{ tab }` (tab.state.text) |
| `er` | `src/lib/viz/ErView.svelte` | `{ tab }` (tab.path = schema) |
| `workbook` | `src/lib/viz/WorkbookView.svelte` | `{ tab }` (tab.state.workbookId) |
| `key` | `src/lib/nosql/KeyView.svelte` | `{ tab }` (Redis key path) |
| `collection` | `src/lib/nosql/CollectionView.svelte` | `{ tab }` (Mongo collection path) |
| `vector` | `src/lib/nosql/VectorView.svelte` | `{ tab }` (vector collection path) |

Shared components that cross module lines:
- `src/lib/grid/ResultGrid.svelte` `{ result: QueryResult; onPin?: () => void }`: a read-only grid
  with a Table / Chart / JSON toggle, copy, and export. Used by Query, Workbook, Collection and MCP views.
- `src/lib/viz/ChartView.svelte` `{ result; x?; y?; kind? }`: a dependency-free SVG chart that picks
  sensible axes automatically.

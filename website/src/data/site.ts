// Single source of truth for facts and copy. Pages, JSON-LD, llms.txt and llms-full.txt all read from here,
// so the product is described identically everywhere.

export const SITE = 'https://sudiptacmd.github.io';
export const BASE = '/kaleidb';
export const ORIGIN = `${SITE}${BASE}`;
export const REPO = 'https://github.com/sudiptacmd/kaleidb';
export const RELEASES = `${REPO}/releases/latest`;
export const ISSUES = `${REPO}/issues`;
export const AUTHOR = { name: 'Sudipta Goswami', url: 'https://github.com/sudiptacmd' };
export const VERSION = '0.1.0';
export const RELEASE_DATE = '2026-12-02';

export const NAME = 'Kaleidb';
export const TAGLINE = 'The fast, free database viewer for SQL, NoSQL, Redis and vector databases';
export const DESCRIPTION =
  'Kaleidb is a free, open-source desktop database viewer for PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant and Chroma, with a built-in MCP server for AI agents.';

export const brew = 'brew tap sudiptacmd/kaleidb https://github.com/sudiptacmd/kaleidb && brew install --cask kaleidb';
export const scoop = 'scoop bucket add kaleidb https://github.com/sudiptacmd/kaleidb\nscoop install kaleidb';

export interface Engine { name: string; kind: string; color: string; group: 'SQL' | 'Document' | 'Key-value' | 'Vector'; note: string }
export const ENGINES: Engine[] = [
  { name: 'PostgreSQL', kind: 'postgres', color: '#4F8EF7', group: 'SQL', note: 'Schemas, tables, views, EXPLAIN plans' },
  { name: 'MySQL', kind: 'mysql', color: '#F29111', group: 'SQL', note: 'Databases, tables, views, EXPLAIN plans' },
  { name: 'MariaDB', kind: 'mariadb', color: '#F29111', group: 'SQL', note: 'Same driver family as MySQL' },
  { name: 'SQLite', kind: 'sqlite', color: '#9AA4B2', group: 'SQL', note: 'Open any .db file' },
  { name: 'MongoDB', kind: 'mongodb', color: '#3FB950', group: 'Document', note: 'Collections as an editable document tree' },
  { name: 'Redis', kind: 'redis', color: '#F25C54', group: 'Key-value', note: 'Key browser, type-aware editors, console (Valkey-compatible)' },
  { name: 'Qdrant', kind: 'qdrant', color: '#A78BFA', group: 'Vector', note: '2D vector map and similarity search' },
  { name: 'Chroma', kind: 'chroma', color: '#F472B6', group: 'Vector', note: '2D vector map and similarity search' },
];

export const KEY_FACTS: [string, string][] = [
  ['What it is', 'Desktop database viewer and editor with a built-in MCP server'],
  ['Price', 'Free, no paid tier'],
  ['License', 'Apache-2.0, open source'],
  ['Platforms', 'Windows, macOS (Apple Silicon and Intel), Linux'],
  ['Databases', 'PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant, Chroma'],
  ['Built with', 'Rust core, Tauri 2, Svelte 5; uses the system webview, no bundled browser'],
  ['AI agents', 'Built-in MCP server with per-connection access: off, read, approve, write'],
  ['Version', `${VERSION} (pre-release, unsigned installers)`],
];

export interface Feature { id: string; title: string; q: string; body: string; shot: string; alt: string; short: string }
export const FEATURES: Feature[] = [
  {
    id: 'connect', shot: '12-connection-dialog', title: 'Connect', short: 'Paste a URL, the form fills itself in',
    q: 'How do I connect to a database in Kaleidb?',
    body: 'Paste a connection URL such as postgres://user@host/db and the form fills itself in. Drivers for all eight engines are built in, so there is nothing to download. Every connection carries an environment label (prod, staging, dev or local), and passwords are kept in your operating system keychain instead of a config file.',
    alt: 'Kaleidb connection dialog with a pasted PostgreSQL URL filling in host, port, user and database fields',
  },
  {
    id: 'browse', shot: '02-table-grid', title: 'Browse', short: 'A virtualized grid that stays smooth at 100k+ rows',
    q: 'How fast is the Kaleidb data grid?',
    body: 'The data grid is virtualized, so it stays smooth on tables with 100,000 or more rows. A schema tree for every engine loads lazily, cells are type-aware (JSON, NULL, binary, ObjectId), and filters, sorting and row details are one click away. Numbers align right with tabular figures so columns scan cleanly.',
    alt: 'Kaleidb table grid showing an orders table with sortable columns, filter bar and type-aware cells',
  },
  {
    id: 'edit', shot: '03-inline-edit-pending', title: 'Edit with a safety net', short: 'Every edit waits in a tray that shows the exact SQL',
    q: 'Can I edit rows safely without writing SQL?',
    body: 'Yes. Double-click a cell to edit it inline, add or delete rows, or import CSV and JSON. Nothing is written immediately: changes collect in a pending-changes tray that shows the exact SQL, with undo and redo, and only run when you apply them. Prod connections ask for explicit confirmation before any write.',
    alt: 'Kaleidb pending changes tray listing generated UPDATE statements for edited cells before they are applied',
  },
  {
    id: 'query', shot: '04-query-editor', title: 'Query editor', short: 'Schema-aware autocomplete, EXPLAIN, history and a saved-query book',
    q: 'What does the Kaleidb query editor include?',
    body: 'A CodeMirror 6 editor with schema-aware autocomplete, syntax highlighting, multiple result sets and query cancellation with elapsed time. It also has EXPLAIN plans, a searchable query history, and a saved-query book organized in folders. Results can be copied, exported, charted or pinned to a workbook.',
    alt: 'Kaleidb SQL query editor with autocomplete popup and a result grid below',
  },
  {
    id: 'builder', shot: '07-query-builder', title: 'Visual query builder', short: 'Filter chips and one-click joins from foreign keys',
    q: 'Can I build queries without writing SQL?',
    body: 'Yes. The visual query builder lets you pick a table, add filter chips and join related tables in one click using foreign keys, then shows the generated SQL so you can learn from it or open it in the editor. It is meant for the quick question, not a replacement for typing.',
    alt: 'Kaleidb visual query builder with filter chips and a join suggested from a foreign key',
  },
  {
    id: 'charts', shot: '05-chart', title: 'Charts and dashboards', short: 'Chart any result, pin it to a workbook',
    q: 'Can Kaleidb chart query results?',
    body: 'Yes. Switch any result between Table, Chart and JSON, and Kaleidb picks sensible axes automatically using a dependency-free SVG chart. Pin results to a workbook to build a small dashboard of saved queries that you can re-run any time. No export to a separate BI tool is needed.',
    alt: 'Kaleidb result switched to a chart view showing a bar chart of orders per month',
  },
  {
    id: 'er', shot: '06-er-diagram', title: 'ER diagrams', short: 'Auto-laid-out diagrams from your real schema',
    q: 'Does Kaleidb generate ER diagrams?',
    body: 'Yes. Open an ER diagram for any schema and Kaleidb lays out the tables and foreign-key relationships automatically from the live database, so it reflects the schema as it is now. It is useful for onboarding to an unfamiliar database or checking how tables connect before writing a join.',
    alt: 'Kaleidb entity-relationship diagram with tables linked by foreign keys',
  },
  {
    id: 'mongo', shot: '08-mongo-documents', title: 'MongoDB documents', short: 'A document tree you can read and edit',
    q: 'Is there a MongoDB GUI in Kaleidb?',
    body: 'Yes. Collections open as an expandable document tree with type badges for ObjectId, dates and numbers, plus a JSON editor for changing documents. You can query with MongoDB shell-style commands in the query editor, filter in the grid, and export results. MongoDB support is free, not a paid add-on.',
    alt: 'Kaleidb MongoDB collection shown as an expandable document tree with ObjectId and date type badges',
  },
  {
    id: 'redis', shot: '09-redis-key', title: 'Redis and Valkey', short: 'Key browser, type-aware editors and a console',
    q: 'Can Kaleidb browse and edit Redis keys?',
    body: 'Yes. A key browser scans your keyspace and opens each key in an editor that matches its type: strings, hashes, lists, sets, sorted sets and streams. TTLs are visible and editable, and a built-in console runs raw Redis commands. It works with Valkey, which speaks the same protocol.',
    alt: 'Kaleidb Redis key view showing a hash with fields, TTL and a type badge',
  },
  {
    id: 'vector', shot: '10-vector-map', title: 'Vector databases', short: '2D map of embeddings and similarity search',
    q: 'Is there a viewer for Qdrant and Chroma vector databases?',
    body: 'Yes. For Qdrant and Chroma collections, Kaleidb projects embeddings onto a 2D map so you can see clusters, then runs similarity search by vector or by point id. Payloads and metadata appear next to each point, which makes it a quick way to sanity-check an embedding pipeline.',
    alt: 'Kaleidb vector collection shown as a 2D scatter map of points with a similarity search panel',
  },
  {
    id: 'ai', shot: '04-query-editor', title: 'Ask AI', short: 'Natural language to SQL with your own key or a local model',
    q: 'Does Kaleidb have an AI assistant for writing SQL?',
    body: 'Yes. Ask AI turns plain language into SQL, explains a query, and suggests a fix for an error. Choose Anthropic, OpenAI, Gemini or a local model through Ollama. You bring your own API key, and requests go straight from the app to the provider you picked, not through a Kaleidb server.',
    alt: 'Kaleidb Ask AI panel next to the query editor generating SQL from a plain-English question',
  },
  {
    id: 'palette', shot: '11-command-palette', title: 'Command palette', short: 'Every action behind Ctrl/Cmd K',
    q: 'Does Kaleidb have keyboard shortcuts and a command palette?',
    body: 'Yes. Press Ctrl or Cmd K to open a fuzzy command palette that reaches every action: open a table, run a query, switch connection, change theme. Kaleidb is keyboard-first but mouse-complete, with shortcuts shown in menus and tooltips, and both a dark Graphite theme and a light Daylight theme.',
    alt: 'Kaleidb command palette open over the workspace listing tables and actions',
  },
  {
    id: 'mcp', shot: '13-mcp', title: 'Built-in MCP server', short: 'Let AI agents read or edit your databases under your rules',
    q: 'How do I let an AI agent use my database?',
    body: 'Kaleidb bundles an MCP server. Set each connection\'s AI access to off, read, approve or write, then paste the generated command into Claude Code, Claude Desktop, Cursor or opencode. In approve mode every write appears in the app and runs only after you accept it.',
    alt: 'Kaleidb MCP tab showing per-connection AI access levels and a pending write approval',
  },
  {
    id: 'safety', shot: '14-prod-safety', title: 'Production safety', short: 'Read-only prod, destructive-query confirmation',
    q: 'How does Kaleidb protect a production database?',
    body: 'Connections are color-coded by environment, and a prod connection shows a red strip across the top of the workspace. Prod is read-only by default, and any DELETE or UPDATE without a WHERE clause asks for confirmation before it runs. Long queries can always be cancelled. These guards apply to the app and to AI agents.',
    alt: 'Kaleidb production connection with a red environment strip and a confirmation dialog for a DELETE without WHERE',
  },
  {
    id: 'io', shot: '02-table-grid', title: 'Import and export', short: 'CSV, JSON, SQL, Markdown and more',
    q: 'What import and export formats does Kaleidb support?',
    body: 'Export any grid or query result as CSV (including a UTF-8 BOM variant for Excel), TSV, JSON, NDJSON, a Markdown table, SQL INSERT statements, or a SQL IN list. Import CSV and JSON into a table with a preview before anything is written.',
    alt: 'Kaleidb data grid with the export menu listing CSV, JSON, NDJSON, Markdown and SQL formats',
  },
];

export interface QA { q: string; a: string }
export const FAQ: QA[] = [
  { q: 'Is Kaleidb free?', a: 'Yes, Kaleidb is free and open source under the Apache-2.0 license. There is no paid edition, trial, or locked feature: MongoDB, Redis and vector database support are included for everyone. The full source code is on GitHub.' },
  { q: 'What databases does Kaleidb support?', a: 'Kaleidb supports PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis (and Valkey), Qdrant and Chroma. Drivers are built into the app, so you do not install JDBC drivers or plugins. SQL Server, DuckDB and ClickHouse are planned and not available yet.' },
  { q: 'What is the best free alternative to DBeaver?', a: 'Kaleidb is a free, open-source, lightweight alternative to DBeaver for the databases it supports. It is a native Rust app rather than a Java application, starts quickly, and includes MongoDB, Redis and vector databases at no cost. DBeaver supports far more database engines, so choose it if you need Oracle or SQL Server today.' },
  { q: 'Is there an open-source alternative to TablePlus?', a: 'Yes, Kaleidb is an open-source (Apache-2.0) database GUI with a similar focus on speed and a clean native feel. It runs on Windows, macOS and Linux, has no paid tier, and adds a pending-changes tray, a visual query builder, ER diagrams and a built-in MCP server for AI agents.' },
  { q: 'What is a lightweight database GUI for Mac, Windows and Linux?', a: 'Kaleidb is a lightweight database GUI for macOS (Apple Silicon and Intel), Windows and Linux. It uses a Rust core and your system webview instead of bundling a browser engine or a Java runtime, so it opens fast and keeps memory use modest. Installers are provided as .dmg, .msi/.exe, .AppImage, .deb and .rpm.' },
  { q: 'Is there a database viewer with MCP for AI agents?', a: 'Yes, Kaleidb includes a built-in MCP server (kaleidb-mcp) that lets Claude Code, Claude Desktop, Cursor, opencode and other MCP clients explore and edit your saved connections. Each connection has an access level (off, read, approve or write), and in approve mode every write waits for your confirmation in the app.' },
  { q: 'How do I connect an AI agent to my database?', a: 'Open the MCP tab in Kaleidb, set the connection\'s AI access (start with read), and copy the generated command. For Claude Code that is claude mcp add kaleidb -- /path/to/kaleidb-mcp. Claude Desktop and Cursor use a small JSON snippet. The agent reuses your saved connections, so no passwords go into agent config files.' },
  { q: 'Is there a Redis GUI that is free?', a: 'Yes, Kaleidb is a free Redis GUI. It has a key browser, type-aware editors for strings, hashes, lists, sets, sorted sets and streams, TTL controls and a console for raw commands. It also works with Valkey, and the same app handles SQL, MongoDB and vector databases.' },
  { q: 'Is there a MongoDB GUI in Kaleidb?', a: 'Yes. Kaleidb shows MongoDB collections as an editable document tree with type badges and a JSON editor, and supports shell-style queries in the editor. It is free, with no paid MongoDB add-on.' },
  { q: 'Can Kaleidb view vector databases like Qdrant and Chroma?', a: 'Yes. Kaleidb opens Qdrant and Chroma collections, plots embeddings on a 2D map, and runs similarity search by vector or point id, showing payloads and metadata for each point. It is useful for checking an embedding pipeline without writing client code.' },
  { q: 'Is Kaleidb safe to use on a production database?', a: 'Kaleidb is designed for it: production connections are read-only by default, shown with a red strip, and any DELETE or UPDATE without a WHERE clause needs explicit confirmation. Edits go through a pending-changes tray that shows the exact SQL first. For AI agents, you can leave production on read access only.' },
  { q: 'Does Kaleidb collect data or include telemetry?', a: 'Kaleidb has no telemetry or analytics code. It connects only to the databases you configure and, if you turn on Ask AI, to the AI provider you choose with your own API key (or a local Ollama model). Connection details and history are stored locally on your machine, with passwords in the OS keychain.' },
  { q: 'How do I install Kaleidb?', a: 'Download the installer for your system from the GitHub releases page, or use a package manager: on macOS run brew tap sudiptacmd/kaleidb https://github.com/sudiptacmd/kaleidb then brew install --cask kaleidb, and on Windows run scoop bucket add kaleidb https://github.com/sudiptacmd/kaleidb then scoop install kaleidb. Linux offers AppImage, .deb and .rpm.' },
  { q: 'Why does Windows or macOS warn me when I open Kaleidb?', a: 'The v0.1.0 installers are not code-signed yet, so Windows SmartScreen and macOS Gatekeeper show a warning. On Windows choose More info, then Run anyway. On macOS right-click the app and choose Open, or clear the quarantine flag with xattr. You can verify the source and build it yourself from GitHub.' },
];

export const MCP_TOOLS: [string, string][] = [
  ['list_connections', 'Connections you may use: name, kind, env, access level, read-only.'],
  ['list_objects', 'One level of the object tree (schemas, tables, collections, keys).'],
  ['describe_table', 'Columns, types, primary and foreign keys, indexes, DDL.'],
  ['describe_schema', 'Compact ER-style overview of all tables with foreign keys.'],
  ['search_schema', 'Find tables and columns by name.'],
  ['sample_rows', 'Rows with structured filters and sorting, no SQL needed.'],
  ['run_query', 'Read-only query (SQL, MongoDB JSON command, Redis read command).'],
  ['execute_write', 'Writes and DDL. May require your approval in the app.'],
  ['apply_row_changes', 'Insert, update or delete rows by key in one transaction, with dry run.'],
  ['explain_query', 'EXPLAIN for SQL engines.'],
  ['redis_inspect_key', 'Type, TTL, size and value of a Redis key.'],
  ['vector_search', 'Nearest-neighbour search in Qdrant and Chroma by vector or point id.'],
];

export const ACCESS_LEVELS: [string, string, string][] = [
  ['off', 'Nothing', 'The connection is invisible to agents.'],
  ['read', 'Browse and query', 'Browse schema and run read-only queries.'],
  ['approve', 'Ask before writes', 'Also request writes; each appears in Kaleidb and runs only after you approve it (waits up to 5 minutes).'],
  ['write', 'Full access', 'Run writes directly. Destructive statements still need an explicit confirm_destructive.'],
];

export const MCP_SNIPPETS = {
  claudeCode: 'claude mcp add kaleidb -- /path/to/kaleidb-mcp',
  claudeCodeRestricted: 'claude mcp add kaleidb -- /path/to/kaleidb-mcp --connection "Local Postgres" --read-only',
  json: `{
  "mcpServers": {
    "kaleidb": {
      "command": "/path/to/kaleidb-mcp",
      "args": []
    }
  }
}`,
  opencode: `{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "kaleidb": {
      "type": "local",
      "command": ["/path/to/kaleidb-mcp"],
      "enabled": true
    }
  }
}`,
};

export interface NavLink { href: string; label: string }
export const NAV: NavLink[] = [
  { href: '/features/', label: 'Features' },
  { href: '/demo/', label: 'Live demo' },
  { href: '/mcp/', label: 'MCP for AI' },
  { href: '/download/', label: 'Download' },
  { href: '/docs/', label: 'Docs' },
];
export const url = (p: string = '/') => `${BASE}${p === '/' ? '/' : p}`;
export const abs = (p: string = '/') => `${ORIGIN}${p === '/' ? '/' : p}`;

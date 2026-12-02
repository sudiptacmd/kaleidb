export interface Release { version: string; date: string; title: string; summary: string; items: string[] }
export const RELEASES_LOG: Release[] = [
  {
    version: '0.1.0', date: '2026-12-02', title: 'Kaleidb 0.1.0: first public pre-release',
    summary: 'The first public pre-release of Kaleidb, a free, open-source database viewer for SQL, document, key-value and vector databases with a built-in MCP server.',
    items: [
      'Engines: PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis (and Valkey), Qdrant and Chroma, with drivers built in.',
      'Data grid: virtualized and smooth at 100k+ rows, with inline cell editing, row add and delete, and type-aware cells.',
      'Pending-changes tray that shows the exact SQL before you apply it, with undo and redo.',
      'Query editor: schema-aware autocomplete, multiple result sets, cancellation, EXPLAIN plans, history and a saved-query SQL book.',
      'Visual query builder with filter chips and one-click joins from foreign keys.',
      'ER diagrams, one-click charts of any result, and workbook dashboards.',
      'MongoDB document tree, Redis key browser with type-aware editors and a console, and a 2D vector map with similarity search.',
      'Ask AI: natural language to SQL, explain this query, and fix this error, using Anthropic, OpenAI, Gemini or a local Ollama model.',
      'Built-in MCP server (kaleidb-mcp) with per-connection access levels: off, read, approve and write.',
      'Safety: color-coded environments, read-only prod by default, and confirmation for DELETE or UPDATE without WHERE.',
      'Import CSV and JSON; export CSV, TSV, JSON, NDJSON, Markdown and SQL.',
      'Command palette (Ctrl/Cmd K), Graphite dark and Daylight light themes.',
      'Installers for Windows (.msi, .exe), macOS (.dmg, Apple Silicon and Intel) and Linux (.AppImage, .deb, .rpm), plus Homebrew and Scoop. Installers are unsigned in this release.',
    ],
  },
];

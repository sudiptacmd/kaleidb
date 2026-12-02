export interface Row { k: string; us: string; them: string; us_s?: 'yes' | 'no' | 'part'; them_s?: 'yes' | 'no' | 'part' }
export interface Comparison {
  slug: string; name: string; vendor: string; vendorUrl: string; title: string; description: string; h1: string; short: string; answer: string;
  rows: Row[]; themBetter: string[]; usBetter: string[]; chooseThem: string; chooseUs: string;
  faq: { q: string; a: string }[];
}
export const ASOF = 'December 2026';
const US = {
  price: 'Free. No paid edition.', license: 'Open source, Apache-2.0', rt: 'Native Rust core with the system webview (Tauri); no Java runtime, no bundled browser engine',
  engines: 'PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant, Chroma (SQL Server, DuckDB, ClickHouse planned)',
  nosql: 'Included free: MongoDB document tree, Redis key browser and console', vec: 'Qdrant and Chroma: 2D vector map and similarity search', mcp: 'Built in (kaleidb-mcp), with off, read, approve and write levels per connection',
  plat: 'Windows, macOS (Apple Silicon and Intel), Linux',
};

export const COMPARISONS: Comparison[] = [
  {
    slug: 'dbeaver', name: 'DBeaver', vendor: 'DBeaver Corp.', vendorUrl: 'https://dbeaver.io/',
    title: 'Kaleidb vs DBeaver: free, lightweight alternative compared',
    description: 'Kaleidb vs DBeaver: a fact-based comparison of price, runtime, database coverage, NoSQL, vector database and MCP support. Where each one is the better choice.',
    h1: 'Kaleidb vs DBeaver: which free database tool should you use?',
    short: 'Free and open source on both sides. DBeaver is far broader; Kaleidb is a lighter native app with NoSQL, vector and MCP included.',
    answer: 'Kaleidb is a lightweight, free, open-source alternative to DBeaver for PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant and Chroma. DBeaver supports many more database engines and has years of maturity, while Kaleidb is a native app (not Java) that includes NoSQL, vector databases and a built-in MCP server for free.',
    rows: [
      { k: 'Price', us: US.price, them: 'Community Edition is free; paid editions (Pro, Enterprise, Ultimate) add features', us_s: 'yes', them_s: 'part' },
      { k: 'License', us: US.license, them: 'Community Edition is open source (Apache-2.0); paid editions are proprietary', us_s: 'yes', them_s: 'part' },
      { k: 'Runtime', us: US.rt, them: 'Java application (Eclipse platform)', us_s: 'yes', them_s: 'part' },
      { k: 'Platforms', us: US.plat, them: 'Windows, macOS, Linux', us_s: 'yes', them_s: 'yes' },
      { k: 'Database coverage', us: US.engines, them: 'Very wide: many SQL databases through JDBC drivers', us_s: 'part', them_s: 'yes' },
      { k: 'NoSQL (MongoDB, Redis)', us: US.nosql, them: 'Offered in paid editions at the time of writing; check the edition comparison on dbeaver.com', us_s: 'yes', them_s: 'part' },
      { k: 'Vector databases (Qdrant, Chroma)', us: US.vec, them: 'Not a documented feature that we could find', us_s: 'yes', them_s: 'no' },
      { k: 'MCP server for AI agents', us: US.mcp, them: 'Not a documented built-in feature that we could find', us_s: 'yes', them_s: 'no' },
      { k: 'Maturity', us: 'v0.1.0 pre-release, unsigned installers', them: 'Long-established, large community and plugin ecosystem', us_s: 'part', them_s: 'yes' },
    ],
    themBetter: ['Supports far more database engines, including Oracle and SQL Server', 'Mature, with a large community, plugins and documentation', 'Rich data transfer, schema compare and administration tools'],
    usBetter: ['Native, fast to start, and light on memory compared with a Java IDE', 'MongoDB, Redis and vector databases are free', 'Built-in MCP server with per-connection access levels', 'A pending-changes tray that shows the SQL before anything is written', 'A command palette and a deliberately small interface'],
    chooseThem: 'You need an engine Kaleidb does not support yet (such as Oracle or SQL Server), advanced admin or schema-compare tools, or a long-established tool for a team.',
    chooseUs: 'You mainly use PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant or Chroma, want something lighter and quicker, or want AI agents to use your databases under rules you control.',
    faq: [
      { q: 'Is Kaleidb a good DBeaver alternative?', a: 'Yes, if you use the engines Kaleidb supports. It is free, open source and lighter than a Java app, and it includes MongoDB, Redis and vector databases. If you rely on engines such as Oracle or SQL Server, DBeaver covers more today.' },
      { q: 'Is Kaleidb lighter than DBeaver?', a: 'Kaleidb is built on a Rust core and the system webview, so it does not need a Java runtime or a bundled browser engine. It is designed to start instantly and stay smooth on 100,000-row tables. We have not published benchmark numbers for v0.1.0.' },
    ],
  },
  {
    slug: 'tableplus', name: 'TablePlus', vendor: 'TablePlus Inc.', vendorUrl: 'https://tableplus.com/',
    title: 'Kaleidb vs TablePlus: open-source alternative compared',
    description: 'Kaleidb vs TablePlus: both are fast native database clients. Compare price, open source, NoSQL and vector support, AI agent (MCP) access and platform coverage.',
    h1: 'Kaleidb vs TablePlus: an open-source alternative',
    short: 'Both are quick and native-feeling. Kaleidb is open source with no paid tier; TablePlus is polished and more established.',
    answer: 'Kaleidb is a free, open-source alternative to TablePlus with a similar focus on speed and a clean interface. TablePlus is a closed-source commercial app with a limited free tier. Kaleidb has no paid edition and adds a pending-SQL tray, ER diagrams, vector database views and a built-in MCP server for AI agents.',
    rows: [
      { k: 'Price', us: US.price, them: 'Free tier with limits; a paid license unlocks the rest', us_s: 'yes', them_s: 'part' },
      { k: 'License', us: US.license, them: 'Proprietary, closed source', us_s: 'yes', them_s: 'no' },
      { k: 'Runtime', us: US.rt, them: 'Native app (not Electron), according to the vendor', us_s: 'yes', them_s: 'yes' },
      { k: 'Platforms', us: US.plat, them: 'Windows, macOS, Linux, plus iOS', us_s: 'yes', them_s: 'yes' },
      { k: 'Database coverage', us: US.engines, them: 'Broad: many SQL databases plus Redis and MongoDB, among others', us_s: 'part', them_s: 'yes' },
      { k: 'Vector databases (Qdrant, Chroma)', us: US.vec, them: 'Not a documented feature that we could find', us_s: 'yes', them_s: 'no' },
      { k: 'MCP server for AI agents', us: US.mcp, them: 'Not a documented built-in feature that we could find', us_s: 'yes', them_s: 'no' },
      { k: 'Maturity', us: 'v0.1.0 pre-release, unsigned installers', them: 'Established product with signed installers and a long track record', us_s: 'part', them_s: 'yes' },
    ],
    themBetter: ['More engines, and a long track record', 'Signed installers and a mobile companion app', 'A polished native UI refined over many releases'],
    usBetter: ['Free and open source, with no tab or connection limits from a paywall', 'Built-in MCP server with off, read, approve and write levels', 'Qdrant and Chroma vector views', 'A pending-changes tray that shows the exact SQL, with undo and redo', 'ER diagrams, charts and workbooks included'],
    chooseThem: 'You need a database Kaleidb does not support yet, want signed installers today, or already own a license and like the workflow.',
    chooseUs: 'You want an open-source tool you can audit and build yourself, no license limits, and AI-agent access to your databases that you can control per connection.',
    faq: [
      { q: 'Is Kaleidb a free alternative to TablePlus?', a: 'Yes. Kaleidb is free and open source under Apache-2.0, with no paid edition or usage limits. TablePlus has a limited free tier and a paid license. TablePlus supports more database engines today.' },
    ],
  },
  {
    slug: 'datagrip', name: 'DataGrip', vendor: 'JetBrains', vendorUrl: 'https://www.jetbrains.com/datagrip/',
    title: 'Kaleidb vs DataGrip: lightweight alternative compared',
    description: 'Kaleidb vs DataGrip: a lightweight, free, open-source database viewer compared with JetBrains\' database IDE on price, footprint, NoSQL, vector and MCP support.',
    h1: 'Kaleidb vs DataGrip: lightweight viewer or full database IDE?',
    short: 'DataGrip is a full IDE with deep SQL tooling. Kaleidb is a small, free viewer and editor with NoSQL, vector and MCP built in.',
    answer: 'Kaleidb is a lightweight, free, open-source alternative to DataGrip for people who want to browse, edit and query databases quickly rather than work in a full IDE. DataGrip, from JetBrains, is a commercial database IDE with deep SQL refactoring and code analysis; Kaleidb adds vector database views and a built-in MCP server.',
    rows: [
      { k: 'Price', us: US.price, them: 'Commercial subscription; JetBrains also offers free licensing for some non-commercial use (check jetbrains.com)', us_s: 'yes', them_s: 'part' },
      { k: 'License', us: US.license, them: 'Proprietary', us_s: 'yes', them_s: 'no' },
      { k: 'Runtime', us: US.rt, them: 'JVM-based IDE built on the IntelliJ platform', us_s: 'yes', them_s: 'part' },
      { k: 'Platforms', us: US.plat, them: 'Windows, macOS, Linux', us_s: 'yes', them_s: 'yes' },
      { k: 'Database coverage', us: US.engines, them: 'Wide: many SQL databases, with NoSQL support varying by version', us_s: 'part', them_s: 'yes' },
      { k: 'Code intelligence', us: 'Schema-aware autocomplete, formatting, EXPLAIN, Ask AI', them: 'Deep: refactoring, inspections, code analysis, version-control integration', us_s: 'part', them_s: 'yes' },
      { k: 'Vector databases (Qdrant, Chroma)', us: US.vec, them: 'Not a documented feature that we could find', us_s: 'yes', them_s: 'no' },
      { k: 'MCP server for AI agents', us: US.mcp, them: 'Not a documented database-specific MCP server that we could find', us_s: 'yes', them_s: 'no' },
      { k: 'Maturity', us: 'v0.1.0 pre-release, unsigned installers', them: 'Long-established, backed by a large vendor', us_s: 'part', them_s: 'yes' },
    ],
    themBetter: ['Best-in-class SQL code intelligence, refactoring and inspections', 'Many more database engines and tight IDE integration', 'Mature, supported, and signed'],
    usBetter: ['Opens instantly and stays small, with no IDE to load', 'Free and open source for everyone, including commercial use', 'Vector database views and a built-in MCP server', 'A calmer interface with a command palette'],
    chooseThem: 'You write a lot of SQL in a project and want refactoring, inspections and version-control integration, or you need engines Kaleidb lacks.',
    chooseUs: 'You want a quick, free viewer and editor for day-to-day inspection, edits and queries, without an IDE, or you want to give AI agents controlled access.',
    faq: [
      { q: 'Is Kaleidb a lightweight alternative to DataGrip?', a: 'Yes for browsing, editing and querying data. Kaleidb is a small native app, free and open source. DataGrip is a full IDE with deeper SQL refactoring and code analysis, so heavy SQL development may suit it better.' },
    ],
  },
];

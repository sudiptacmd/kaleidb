// First-run fixtures: connections, history, saved queries, workbooks, one pending MCP approval.
import type { ConnectionConfig, HistoryEntry, PendingApproval, SavedQuery, Workbook, WorkbookCard } from '../types';

const now = (): number => Date.now();
const ago = (ms: number): string => new Date(now() - ms).toISOString();
const MIN = 60_000, HOUR = 3_600_000, DAY = 86_400_000;

export function seedConnections(): ConnectionConfig[] {
  const created = ago(30 * DAY);
  const base = { createdAt: created };
  return [
    { ...base, id: 'conn-prod', name: 'Acme · production', kind: 'postgres', env: 'prod', host: 'db-prod.acme.internal', port: 5432, user: 'analyst', database: 'acme', ssl: true, readOnly: true, aiAccess: 'read', folder: 'Acme', lastUsedAt: ago(2 * HOUR) },
    { ...base, id: 'conn-staging', name: 'Acme · staging', kind: 'postgres', env: 'staging', host: 'db-staging.acme.internal', port: 5432, user: 'app', database: 'acme_staging', ssl: true, readOnly: false, aiAccess: 'approve', folder: 'Acme', lastUsedAt: ago(DAY) },
    { ...base, id: 'conn-analytics', name: 'Analytics', kind: 'mysql', env: 'dev', host: 'localhost', port: 3306, user: 'root', database: 'shop', readOnly: false, aiAccess: 'off' },
    { ...base, id: 'conn-local', name: 'local.db', kind: 'sqlite', env: 'local', file: '~/Documents/notes/local.db', readOnly: false, aiAccess: 'off' },
    { ...base, id: 'conn-events', name: 'Events', kind: 'mongodb', env: 'dev', host: 'localhost', port: 27017, database: 'app', readOnly: false, aiAccess: 'off' },
    { ...base, id: 'conn-cache', name: 'Cache', kind: 'redis', env: 'dev', host: 'localhost', port: 6379, readOnly: false, aiAccess: 'off', options: { db: '0' } },
    { ...base, id: 'conn-embeddings', name: 'Embeddings', kind: 'qdrant', env: 'dev', host: 'localhost', port: 6333, readOnly: false, aiAccess: 'approve' },
  ];
}

export function seedHistory(): HistoryEntry[] {
  const e = (n: number, connectionId: string, query: string, msAgo: number, durationMs: number, rowCount: number | null, source: 'user' | 'mcp' = 'user', error: string | null = null): HistoryEntry =>
    ({ id: `hist-seed-${n}`, connectionId, query, ranAt: ago(msAgo), durationMs, rowCount, error, source });
  return [
    e(1, 'conn-prod', 'SELECT plan, count(*) AS users FROM users GROUP BY plan ORDER BY users DESC', 12 * MIN, 41, 4),
    e(2, 'conn-prod', "SELECT id, email, created_at FROM users WHERE country = 'DE' AND is_active = true ORDER BY created_at DESC LIMIT 50", 48 * MIN, 63, 50),
    e(3, 'conn-prod', 'SELECT count(*) FROM orders WHERE status = \'refunded\'', 2 * HOUR, 28, 1, 'mcp'),
    e(4, 'conn-staging', 'SELECT * FROM users WHERE id = 42', 5 * HOUR, 19, 1),
    e(5, 'conn-prod', 'SELECT u.name, sum(o.total) AS spend FROM orders o JOIN users u ON o.user_id = u.id GROUP BY u.name ORDER BY spend DESC LIMIT 10', 9 * HOUR, 118, 10),
    e(6, 'conn-events', 'db.users.find({"plan": "pro"}).limit(20)', DAY, 34, 20),
    e(7, 'conn-cache', 'KEYS user:*', DAY + 2 * HOUR, 12, 80),
    e(8, 'conn-analytics', 'SELECT status, count(*) FROM orders GROUP BY status', 2 * DAY, 22, 5),
    e(9, 'conn-local', 'SELECT title, updated_at FROM notes WHERE pinned = 1 ORDER BY updated_at DESC', 2 * DAY + 3 * HOUR, 6, 8),
    e(10, 'conn-prod', 'SELEC * FORM users', 3 * DAY, 4, null, 'user', 'syntax error at or near "SELEC"'),
    e(11, 'conn-staging', "SELECT * FROM invoices WHERE status = 'overdue' LIMIT 100", 3 * DAY + 4 * HOUR, 52, 100, 'mcp'),
  ];
}

export function seedSaved(): SavedQuery[] {
  const q = (n: number, connectionId: string, name: string, query: string, folder: string | null, msAgo: number): SavedQuery =>
    ({ id: `saved-seed-${n}`, connectionId, name, query, folder, updatedAt: ago(msAgo) });
  return [
    q(1, 'conn-prod', 'Signups by country', "SELECT country, count(*) AS signups\nFROM users\nGROUP BY country\nORDER BY signups DESC\nLIMIT 15", 'Growth', 3 * DAY),
    q(2, 'conn-prod', 'Top customers by spend', 'SELECT u.name, u.email, count(o.id) AS orders, sum(o.total) AS spend\nFROM orders o\nJOIN users u ON o.user_id = u.id\nWHERE o.status <> \'cancelled\'\nGROUP BY u.name, u.email\nORDER BY spend DESC\nLIMIT 25', 'Revenue', 5 * DAY),
    q(3, 'conn-prod', 'Daily signups (last 90 days)', "SELECT date, signups, active_users\nFROM analytics.daily_metrics\nWHERE date > '2026-09-01'\nORDER BY date", 'Growth', 8 * DAY),
    q(4, 'conn-prod', 'Overdue invoices', "SELECT number, amount_due, due_at\nFROM invoices\nWHERE status = 'overdue'\nORDER BY due_at\nLIMIT 100", 'Revenue', 10 * DAY),
    q(5, 'conn-events', 'Recent audit events', 'db.audit_log.find({"action": "user.login"}).sort({"ts": -1}).limit(50)', null, 6 * DAY),
    q(6, 'conn-analytics', 'Slow requests', 'SELECT path, count(*) AS hits, avg(duration_ms) AS avg_ms\nFROM http_requests\nWHERE duration_ms > 500\nGROUP BY path\nORDER BY hits DESC\nLIMIT 20', null, 12 * DAY),
  ];
}

export function seedWorkbooks(): Workbook[] {
  const card = (id: string, title: string, query: string, view: WorkbookCard['view'], w: 1 | 2 | 3, h: 1 | 2, x?: string, y?: string[]): WorkbookCard =>
    ({ id, title, connectionId: 'conn-prod', query, view, w, h, x, y });
  return [{
    id: 'wb-growth',
    name: 'Growth overview',
    folder: null,
    updatedAt: ago(DAY),
    cards: [
      card('c1', 'Signups (Nov)', "SELECT sum(signups) AS signups FROM analytics.daily_metrics WHERE date >= '2026-11-01'", 'metric', 1, 1),
      card('c2', 'Active users', "SELECT date, active_users FROM analytics.daily_metrics WHERE date > '2026-08-01' ORDER BY date", 'line', 2, 1, 'date', ['active_users']),
      card('c3', 'Users by plan', 'SELECT plan, count(*) AS users FROM users GROUP BY plan ORDER BY users DESC', 'bar', 1, 1, 'plan', ['users']),
      card('c4', 'Orders by status', 'SELECT status, count(*) AS orders FROM orders GROUP BY status', 'pie', 1, 1, 'status', ['orders']),
      card('c5', 'Monthly revenue', 'SELECT month, revenue FROM analytics.mv_monthly_revenue ORDER BY month', 'area', 2, 2, 'month', ['revenue']),
      card('c6', 'Top countries', 'SELECT country, count(*) AS users FROM users GROUP BY country ORDER BY users DESC LIMIT 10', 'table', 1, 2),
    ],
  }];
}

export function seedApprovals(): PendingApproval[] {
  return [{
    id: 'approval-seed-1',
    connectionId: 'conn-staging',
    query: "UPDATE users SET plan = 'pro' WHERE id = 42",
    reasons: ['Modifies data: UPDATE on users', 'Requested by an AI agent over MCP'],
    requestedAt: ago(3 * MIN),
    client: 'Claude Code',
  }];
}

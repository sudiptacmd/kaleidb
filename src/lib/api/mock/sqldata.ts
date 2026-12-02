// Deterministic demo datasets for the SQL engines: Postgres (Acme), MySQL (shop/logs), SQLite (notes app).
// Rows are generated lazily the first time a table is read.
import type { ColumnInfo, Value } from '../types';
import type { Dialect, MTable, Row, SqlDb } from './model';
import { CITIES, COMPANY_A, COMPANY_B, COUNTRIES, COUNTRY_NAMES, DAY, DOMAINS, FIRST, LAST, REF_NOW, Rand, growthTimes, iso, isoDate, money, mysqlDate, slug } from './rand';

interface CO { pk?: boolean; null?: boolean; def?: string; fk?: [string[], string]; cm?: string }
const c = (name: string, dataType: string, o: CO = {}): ColumnInfo => ({
  name, dataType, nullable: !!o.null, isPrimaryKey: !!o.pk, defaultValue: o.def ?? null,
  foreignKey: o.fk ? { path: o.fk[0], column: o.fk[1] } : null, comment: o.cm ?? null,
});

interface TSpec {
  schema: string; name: string; cols: ColumnInfo[]; count: number; gen?: () => Row[]; serial?: string;
  idx?: [string, string[], boolean?][]; kind?: MTable['kind']; viewQuery?: string; comment?: string;
}
function mk(dialect: Dialect, s: TSpec): MTable {
  const pk = s.cols.filter((x) => x.isPrimaryKey).map((x) => x.name);
  const indexes: MTable['indexes'] = [];
  if (pk.length) indexes.push({ name: dialect === 'mysql' ? 'PRIMARY' : dialect === 'sqlite' ? `sqlite_autoindex_${s.name}_1` : `${s.name}_pkey`, columns: pk, unique: true, primary: true });
  for (const [name, columns, unique] of s.idx ?? []) indexes.push({ name, columns, unique: !!unique, primary: false });
  const cols = s.cols.map((x) => (s.serial === x.name && dialect === 'postgres' ? { ...x, defaultValue: `nextval('${s.name}_id_seq'::regclass)` } : x));
  return { schema: s.schema, name: s.name, kind: s.kind ?? 'table', columns: cols, indexes, count: s.count, gen: s.gen, serial: s.serial, nextId: s.count + 1, viewQuery: s.viewQuery, comment: s.comment };
}
const gen = (n: number, f: (i: number) => Row): Row[] => { const out: Row[] = new Array(n); for (let i = 0; i < n; i++) out[i] = f(i); return out; };
const memo = <T>(f: () => T): (() => T) => { let v: T | undefined; return () => (v ??= f()); };

const CATEGORIES: Record<string, string[]> = {
  Lighting: ['Desk Lamp', 'Floor Lamp', 'LED Strip', 'Pendant Light'],
  Furniture: ['Standing Desk', 'Ergonomic Chair', 'Bookshelf', 'Monitor Riser'],
  Audio: ['Wireless Headphones', 'Bluetooth Speaker', 'Studio Microphone', 'Soundbar'],
  Accessories: ['Laptop Sleeve', 'Cable Organizer', 'USB-C Hub', 'Mouse Pad'],
  Kitchen: ['Pour-over Kettle', 'Burr Grinder', 'Cast Iron Pan', 'Chef Knife'],
};
const ADJ = ['Compact', 'Pro', 'Classic', 'Nordic', 'Ergonomic', 'Smart', 'Minimal', 'Travel', 'Studio', 'Essential'];
const COLORS = ['Black', 'White', 'Oak', 'Sage', 'Slate', 'Sand'];

function productRows(n: number, seed: number, mysql: boolean): Row[] {
  const r = new Rand(seed);
  const cats = Object.keys(CATEGORIES);
  return gen(n, (i) => {
    const cat = cats[i % cats.length];
    const name = `${r.pick(ADJ)} ${r.pick(CATEGORIES[cat])} – ${r.pick(COLORS)}`;
    const price = Math.round(r.float(9, 340)) - 0.01;
    return mysql
      ? [i + 1, `SKU-${1000 + i}`, name, money(price), cat, r.int(0, 400)]
      : [i + 1, `SKU-${1000 + i}`, name, cat, money(price), r.int(0, 400), r.bool(0.93)];
  });
}

/** Sum quantity * price per order; shared by pg and mysql builders. */
function commerce(nOrders: number, products: () => Row[], priceIdx: number, seed: number) {
  return memo(() => {
    const r = new Rand(seed);
    const prods = products();
    const items: Row[] = [];
    const totals: number[] = new Array(nOrders);
    let id = 1;
    for (let o = 1; o <= nOrders; o++) {
      const n = r.weighted([[1, 0.5], [2, 0.3], [3, 0.15], [4, 0.05]]);
      let total = 0;
      for (let k = 0; k < n; k++) {
        const pid = r.int(1, prods.length);
        const qty = r.weighted([[1, 0.65], [2, 0.2], [3, 0.1], [4, 0.05]]);
        const price = Number(prods[pid - 1][priceIdx]);
        items.push([id++, o, pid, qty, money(price)]);
        total += qty * price;
      }
      totals[o - 1] = total;
    }
    return { items, totals };
  });
}

// ---------------------------------------------------------------------------------------------
// PostgreSQL: public + analytics
// ---------------------------------------------------------------------------------------------
export function buildPostgres(): SqlDb {
  const D: Dialect = 'postgres';
  const U = ['public', 'users'], T = ['public', 'teams'], P = ['public', 'products'], O = ['public', 'orders'];
  const NUSERS = 5000, NTEAMS = 400, NORD = 20000, NINV = 6000, NEV = 4000;
  const PLANS: [string, number][] = [['free', 0.55], ['pro', 0.28], ['team', 0.12], ['enterprise', 0.05]];
  const THEMES = ['dark', 'light', 'system'];
  const REFERRERS = ['google', 'twitter', 'friend', 'hn', 'newsletter', 'direct', 'producthunt'];

  const users = memo(() => {
    const r = new Rand(11);
    const times = growthTimes(r, NUSERS, REF_NOW - 3 * 365 * DAY, REF_NOW - DAY);
    const used = new Set<string>();
    return gen(NUSERS, (i): Row => {
      const first = r.pick(FIRST), last = r.pick(LAST);
      const domain = r.weighted(DOMAINS);
      let base = slug(first + ' ' + last);
      let email = `${base}@${domain}`;
      while (used.has(email)) { base = slug(first + ' ' + last) + r.int(1, 99); email = `${base}@${domain}`; }
      used.add(email);
      const country = r.weighted(COUNTRIES);
      const created = times[i];
      const lastSeenMs = r.bool(0.12) ? null : created + (REF_NOW - created) * Math.pow(r.next(), 0.25);
      const active = lastSeenMs !== null && REF_NOW - lastSeenMs < 120 * DAY && r.bool(0.96);
      const meta: Record<string, Value> = { theme: r.pick(THEMES), locale: country === 'US' ? 'en-US' : country === 'GB' ? 'en-GB' : country.toLowerCase(), referrer: r.pick(REFERRERS), marketing_opt_in: r.bool(0.4) };
      if (r.bool(0.15)) meta.beta = true;
      if (r.bool(0.5)) meta.devices = r.sample(['ios', 'android', 'web', 'cli'], r.int(1, 3));
      return [i + 1, email, `${first} ${last}`, country, r.weighted(PLANS), active, iso(created), lastSeenMs === null ? null : iso(lastSeenMs), meta];
    });
  });
  const teams = memo(() => {
    const r = new Rand(12);
    const times = growthTimes(r, NTEAMS, REF_NOW - 3 * 365 * DAY, REF_NOW - 10 * DAY);
    const used = new Set<string>();
    return gen(NTEAMS, (i): Row => {
      let name = `${r.pick(COMPANY_A)} ${r.pick(COMPANY_B)}`;
      while (used.has(name)) name = `${r.pick(COMPANY_A)} ${r.pick(COMPANY_B)} ${r.int(2, 9)}`;
      used.add(name);
      return [i + 1, name, r.int(1, NUSERS), iso(times[i]), r.weighted([[5, 0.4], [10, 0.3], [25, 0.2], [100, 0.1]])];
    });
  });
  const members = memo(() => {
    const r = new Rand(13);
    const rows: Row[] = [];
    for (let t = 1; t <= NTEAMS; t++) {
      const n = r.int(2, 6);
      const seen = new Set<number>();
      while (seen.size < n) seen.add(r.int(1, NUSERS));
      let first = true;
      for (const u of seen) { rows.push([t, u, first ? 'owner' : r.weighted([['admin', 0.2], ['member', 0.65], ['viewer', 0.15]]), iso(REF_NOW - r.int(1, 900) * DAY)]); first = false; }
    }
    return rows;
  });
  const products = memo(() => productRows(200, 14, false));
  const com = commerce(NORD, products, 4, 15);
  const orders = memo(() => {
    const r = new Rand(16);
    const times = growthTimes(r, NORD, REF_NOW - 2 * 365 * DAY, REF_NOW - 3_600_000, 0.7);
    const { totals } = com();
    return gen(NORD, (i): Row => {
      const age = (REF_NOW - times[i]) / DAY;
      const status = age > 14 ? r.weighted([['paid', 0.62], ['shipped', 0.2], ['refunded', 0.08], ['cancelled', 0.1]]) : r.weighted([['pending', 0.3], ['paid', 0.4], ['shipped', 0.25], ['cancelled', 0.05]]);
      return [i + 1, Math.floor(NUSERS * Math.pow(r.next(), 1.35)) + 1, money(totals[i]), r.weighted([['USD', 0.6], ['EUR', 0.2], ['GBP', 0.1], ['CAD', 0.05], ['AUD', 0.05]]), status, iso(times[i])];
    });
  });
  const invoices = memo(() => {
    const r = new Rand(17);
    const ord = orders();
    return gen(NINV, (i): Row => {
      const o = ord[i * 3];
      const issued = Date.parse(o[5] as string) + r.int(1, 48) * 3_600_000;
      const due = issued + 30 * DAY;
      const st = o[4] as string;
      let status: string, paid: string | null = null;
      if (st === 'paid' || st === 'shipped') { status = 'paid'; paid = iso(Math.min(REF_NOW, issued + r.int(1, 28) * DAY)); }
      else if (st === 'pending') status = due < REF_NOW ? 'overdue' : 'open';
      else status = 'void';
      return [i + 1, o[0], `INV-${String(i + 1).padStart(6, '0')}`, o[2], iso(issued), iso(due), paid, status];
    });
  });
  const events = memo(() => {
    const r = new Rand(18);
    const times = growthTimes(r, NEV, REF_NOW - 30 * DAY, REF_NOW, 0.8);
    const names = ['page_view', 'page_view', 'page_view', 'login', 'signup', 'feature_used', 'checkout_started', 'purchase', 'export_csv', 'invite_sent'];
    const base = 9007199254740993n; // 2^53 + 1
    return gen(NEV, (i): Row => {
      const name = r.pick(names);
      const props: Record<string, Value> = { path: r.pick(['/', '/pricing', '/docs', '/app', '/settings', '/billing']), session: r.hex(8) };
      if (name === 'purchase') props.amount = money(r.float(9, 400));
      if (name === 'feature_used') props.feature = r.pick(['dashboards', 'alerts', 'sql_editor', 'api_keys']);
      return [(base + BigInt(i) * 7919n + BigInt(r.int(0, 500))).toString(), r.bool(0.8) ? r.int(1, NUSERS) : null, name, props, iso(times[i])];
    });
  });
  const metrics = memo(() => {
    const r = new Rand(19);
    const wk = [0.72, 1.0, 1.06, 1.05, 1.0, 0.93, 0.76];
    const end = Math.floor(REF_NOW / DAY) * DAY;
    return gen(731, (t): Row => {
      const day = end - (730 - t) * DAY;
      const w = wk[new Date(day).getUTCDay()];
      const spike = r.bool(0.012) ? 1.8 : 1;
      const signups = Math.round((38 + t * 0.09) * w * spike * (1 + r.gauss() * 0.08));
      const active = Math.round((1800 + t * 5.2) * (0.88 + 0.12 * w) * (1 + r.gauss() * 0.02));
      const revenue = (3200 + t * 15) * w * (1 + r.gauss() * 0.06) * (spike > 1 ? 1.15 : 1);
      return [isoDate(day), signups, money(revenue), active];
    });
  });

  const uref = { fk: [U, 'id'] as [string[], string] };
  const tables: MTable[] = [
    mk(D, { schema: 'public', name: 'users', serial: 'id', count: NUSERS, gen: users, comment: 'Registered accounts',
      cols: [c('id', 'integer', { pk: true }), c('email', 'character varying(255)'), c('name', 'text'), c('country', 'character(2)'), c('plan', 'plan_tier', { def: "'free'::plan_tier" }),
        c('is_active', 'boolean', { def: 'true' }), c('created_at', 'timestamp with time zone', { def: 'now()' }), c('last_seen_at', 'timestamp with time zone', { null: true }),
        c('meta', 'jsonb', { def: "'{}'::jsonb", cm: 'Client-supplied profile data' })],
      idx: [['users_email_key', ['email'], true], ['users_country_idx', ['country']], ['users_created_at_idx', ['created_at']]] }),
    mk(D, { schema: 'public', name: 'teams', serial: 'id', count: NTEAMS, gen: teams,
      cols: [c('id', 'integer', { pk: true }), c('name', 'text'), c('owner_id', 'integer', uref), c('created_at', 'timestamp with time zone', { def: 'now()' }), c('seats', 'integer', { def: '5' })],
      idx: [['teams_owner_id_idx', ['owner_id']]] }),
    mk(D, { schema: 'public', name: 'team_members', count: 1600, gen: members,
      cols: [c('team_id', 'integer', { pk: true, fk: [T, 'id'] }), c('user_id', 'integer', { pk: true, ...uref }), c('role', 'text', { def: "'member'" }), c('joined_at', 'timestamp with time zone', { def: 'now()' })],
      idx: [['team_members_user_id_idx', ['user_id']]] }),
    mk(D, { schema: 'public', name: 'products', serial: 'id', count: 200, gen: products,
      cols: [c('id', 'integer', { pk: true }), c('sku', 'character varying(32)'), c('name', 'text'), c('category', 'text'), c('price', 'numeric(10,2)'), c('stock', 'integer', { def: '0' }), c('is_active', 'boolean', { def: 'true' })],
      idx: [['products_sku_key', ['sku'], true]] }),
    mk(D, { schema: 'public', name: 'orders', serial: 'id', count: NORD, gen: orders,
      cols: [c('id', 'integer', { pk: true }), c('user_id', 'integer', uref), c('total', 'numeric(12,2)'), c('currency', 'character(3)', { def: "'USD'" }),
        c('status', 'order_status', { def: "'pending'::order_status" }), c('created_at', 'timestamp with time zone', { def: 'now()' })],
      idx: [['orders_user_id_idx', ['user_id']], ['orders_status_created_at_idx', ['status', 'created_at']]] }),
    mk(D, { schema: 'public', name: 'order_items', serial: 'id', count: 35000, gen: () => com().items,
      cols: [c('id', 'integer', { pk: true }), c('order_id', 'integer', { fk: [O, 'id'] }), c('product_id', 'integer', { fk: [P, 'id'] }), c('quantity', 'integer', { def: '1' }), c('unit_price', 'numeric(10,2)')],
      idx: [['order_items_order_id_idx', ['order_id']], ['order_items_product_id_idx', ['product_id']]] }),
    mk(D, { schema: 'public', name: 'invoices', serial: 'id', count: NINV, gen: invoices,
      cols: [c('id', 'integer', { pk: true }), c('order_id', 'integer', { fk: [O, 'id'] }), c('number', 'text'), c('amount_due', 'numeric(12,2)'), c('issued_at', 'timestamp with time zone'),
        c('due_at', 'timestamp with time zone'), c('paid_at', 'timestamp with time zone', { null: true }), c('status', 'text', { def: "'open'" })],
      idx: [['invoices_number_key', ['number'], true], ['invoices_status_idx', ['status']]] }),
    mk(D, { schema: 'public', name: 'events', serial: 'id', count: NEV, gen: events, comment: 'Product analytics events (bigint ids exceed 2^53)',
      cols: [c('id', 'bigint', { pk: true }), c('user_id', 'integer', { null: true, ...uref }), c('name', 'text'), c('properties', 'jsonb', { def: "'{}'::jsonb" }), c('occurred_at', 'timestamp with time zone', { def: 'now()' })],
      idx: [['events_user_id_idx', ['user_id']], ['events_occurred_at_idx', ['occurred_at']]] }),
    mk(D, { schema: 'public', name: 'v_active_users', kind: 'view', count: 4000, viewQuery: 'SELECT id, email, name, plan, last_seen_at FROM users WHERE is_active = true',
      cols: [c('id', 'integer'), c('email', 'character varying(255)'), c('name', 'text'), c('plan', 'plan_tier'), c('last_seen_at', 'timestamp with time zone', { null: true })] }),
    mk(D, { schema: 'analytics', name: 'daily_metrics', count: 731, gen: metrics, comment: 'One row per day',
      cols: [c('date', 'date', { pk: true }), c('signups', 'integer'), c('revenue', 'numeric(12,2)'), c('active_users', 'integer')] }),
    mk(D, { schema: 'analytics', name: 'mv_monthly_revenue', kind: 'materialized_view', count: 25,
      viewQuery: "SELECT date_trunc('month', date) AS month, sum(revenue) AS revenue, sum(signups) AS signups, max(active_users) AS peak_active FROM analytics.daily_metrics GROUP BY month ORDER BY month",
      cols: [c('month', 'date'), c('revenue', 'numeric'), c('signups', 'bigint'), c('peak_active', 'integer')] }),
  ];
  return groupTables('postgres', 'public', false, tables);
}

function groupTables(dialect: Dialect, defaultSchema: string, flat: boolean, tables: MTable[]): SqlDb {
  const schemas = new Map<string, MTable[]>();
  for (const t of tables) { if (!schemas.has(t.schema)) schemas.set(t.schema, []); schemas.get(t.schema)!.push(t); }
  return { dialect, defaultSchema, flat, schemas };
}

// ---------------------------------------------------------------------------------------------
// MySQL: shop + logs
// ---------------------------------------------------------------------------------------------
export function buildMysql(): SqlDb {
  const D: Dialect = 'mysql';
  const NCUST = 800, NORD = 3000;
  const customers = memo(() => {
    const r = new Rand(41);
    const times = growthTimes(r, NCUST, REF_NOW - 2 * 365 * DAY, REF_NOW - DAY);
    return gen(NCUST, (i): Row => {
      const first = r.pick(FIRST), last = r.pick(LAST), country = r.weighted(COUNTRIES);
      return [i + 1, `${slug(first + ' ' + last)}${i % 7 === 0 ? i : ''}@${r.weighted(DOMAINS)}`, `${first} ${last}`, r.pick(CITIES[country]), COUNTRY_NAMES[country], mysqlDate(times[i])];
    });
  });
  const products = memo(() => productRows(60, 42, true));
  const com = commerce(NORD, products, 3, 43);
  const orders = memo(() => {
    const r = new Rand(44);
    const times = growthTimes(r, NORD, REF_NOW - 365 * DAY, REF_NOW - 3_600_000, 0.75);
    const { totals } = com();
    return gen(NORD, (i): Row => [i + 1, r.int(1, NCUST), r.weighted([['pending', 0.1], ['paid', 0.5], ['shipped', 0.3], ['cancelled', 0.1]]), money(totals[i]), mysqlDate(times[i])]);
  });
  const requests = memo(() => {
    const r = new Rand(45);
    const times = growthTimes(r, 5000, REF_NOW - 2 * DAY, REF_NOW, 1);
    const paths = ['/api/v1/users', '/api/v1/orders', '/api/v1/search', '/health', '/login', '/static/app.js', '/api/v1/cart', '/checkout'];
    const agents = ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15', 'Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/124.0', 'curl/8.4.0', 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X)', 'python-requests/2.31.0'];
    return gen(5000, (i): Row => {
      const status = r.weighted([[200, 0.82], [201, 0.04], [304, 0.05], [404, 0.04], [429, 0.01], [500, 0.02], [503, 0.02]]);
      const slow = r.bool(0.08);
      return [String(48200000 + i), mysqlDate(times[i]), r.weighted([['GET', 0.7], ['POST', 0.2], ['PUT', 0.05], ['DELETE', 0.05]]), r.pick(paths), status,
        Math.round(slow ? r.float(500, 4000) : Math.exp(r.gauss() * 0.6 + 4.2)), `${r.int(11, 203)}.${r.int(0, 255)}.${r.int(0, 255)}.${r.int(1, 254)}`, r.pick(agents)];
    });
  });
  const errors = memo(() => {
    const r = new Rand(46);
    const times = growthTimes(r, 800, REF_NOW - 7 * DAY, REF_NOW, 1);
    const msgs = ['connection pool exhausted', 'timeout waiting for upstream', 'invalid session token', 'failed to send email: 421 try again later', 'unhandled rejection in worker', 'disk usage above 90%', 'payment provider returned 502', 'cache miss storm detected'];
    return gen(800, (i): Row => [i + 1, mysqlDate(times[i]), r.weighted([['warn', 0.6], ['error', 0.35], ['fatal', 0.05]]), r.pick(['api', 'worker', 'billing', 'mailer', 'gateway']), r.pick(msgs)]);
  });
  const tables: MTable[] = [
    mk(D, { schema: 'shop', name: 'customers', serial: 'id', count: NCUST, gen: customers,
      cols: [c('id', 'int', { pk: true }), c('email', 'varchar(255)'), c('full_name', 'varchar(255)'), c('city', 'varchar(120)', { null: true }), c('country', 'varchar(80)'), c('created_at', 'datetime', { def: 'CURRENT_TIMESTAMP' })],
      idx: [['uq_customers_email', ['email'], true]] }),
    mk(D, { schema: 'shop', name: 'products', serial: 'id', count: 60, gen: products,
      cols: [c('id', 'int', { pk: true }), c('sku', 'varchar(32)'), c('title', 'varchar(255)'), c('price', 'decimal(10,2)'), c('category', 'varchar(64)'), c('stock', 'int', { def: '0' })],
      idx: [['uq_products_sku', ['sku'], true]] }),
    mk(D, { schema: 'shop', name: 'orders', serial: 'id', count: NORD, gen: orders,
      cols: [c('id', 'int', { pk: true }), c('customer_id', 'int', { fk: [['shop', 'customers'], 'id'] }), c('status', "enum('pending','paid','shipped','cancelled')", { def: 'pending' }),
        c('total', 'decimal(10,2)'), c('placed_at', 'datetime', { def: 'CURRENT_TIMESTAMP' })],
      idx: [['idx_orders_customer', ['customer_id']], ['idx_orders_placed_at', ['placed_at']]] }),
    mk(D, { schema: 'shop', name: 'order_lines', serial: 'id', count: 5200, gen: () => com().items,
      cols: [c('id', 'int', { pk: true }), c('order_id', 'int', { fk: [['shop', 'orders'], 'id'] }), c('product_id', 'int', { fk: [['shop', 'products'], 'id'] }), c('qty', 'int', { def: '1' }), c('price', 'decimal(10,2)')],
      idx: [['idx_lines_order', ['order_id']]] }),
    mk(D, { schema: 'logs', name: 'http_requests', serial: 'id', count: 5000, gen: requests,
      cols: [c('id', 'bigint', { pk: true }), c('ts', 'datetime'), c('method', 'varchar(8)'), c('path', 'varchar(255)'), c('status', 'smallint'), c('duration_ms', 'int'), c('ip', 'varchar(45)'), c('user_agent', 'varchar(255)', { null: true })],
      idx: [['idx_requests_ts', ['ts']], ['idx_requests_status', ['status']]] }),
    mk(D, { schema: 'logs', name: 'error_logs', serial: 'id', count: 800, gen: errors,
      cols: [c('id', 'int', { pk: true }), c('ts', 'datetime'), c('level', "enum('warn','error','fatal')"), c('service', 'varchar(64)'), c('message', 'text')],
      idx: [['idx_errors_service', ['service']]] }),
  ];
  return groupTables('mysql', 'shop', false, tables);
}

// ---------------------------------------------------------------------------------------------
// SQLite: a small notes app
// ---------------------------------------------------------------------------------------------
export function buildSqlite(): SqlDb {
  const D: Dialect = 'sqlite';
  const NOTES = 120;
  const notebooks: Row[] = [[1, 'Inbox', '#8b8b8b'], [2, 'Work', '#3b82f6'], [3, 'Ideas', '#f59e0b'], [4, 'Recipes', '#ef4444'], [5, 'Reading', '#10b981'], [6, 'Journal', '#8b5cf6']];
  const tagNames = ['todo', 'meeting', 'idea', 'draft', 'personal', 'urgent', 'book', 'dinner', 'travel', 'finance', 'health', 'project'];
  const titles = ['Weekly planning', 'Meeting notes: roadmap', 'Pasta carbonara', 'Book: Designing Data-Intensive Apps', 'Trip to Lisbon', 'Gift ideas', 'Refactor auth module', 'Budget review', 'Morning pages',
    'Sourdough starter', 'Interview questions', 'Home server setup', 'Reading list 2026', 'Startup idea: tiny CRM', 'Gym routine', 'Taxes checklist', 'Standup notes', 'Learning Rust', 'Movie recommendations', 'Garden plan'];
  const words = 'the quick plan review draft ship test notes later remember check update follow call write fix idea simple small first next maybe tomorrow done blocked'.split(' ');
  const noteRows = memo(() => {
    const r = new Rand(51);
    const times = growthTimes(r, NOTES, REF_NOW - 400 * DAY, REF_NOW - 3_600_000, 0.8);
    return gen(NOTES, (i): Row => {
      const sentence = () => { const w = Array.from({ length: r.int(6, 14) }, () => r.pick(words)); w[0] = w[0][0].toUpperCase() + w[0].slice(1); return w.join(' ') + '.'; };
      const created = times[i];
      return [i + 1, r.int(1, 6), `${r.pick(titles)}${r.bool(0.3) ? ' #' + r.int(2, 9) : ''}`, Array.from({ length: r.int(1, 4) }, sentence).join(' '), r.bool(0.1) ? 1 : 0, iso(created), iso(created + r.int(0, 20) * DAY * (r.bool(0.5) ? 1 : 0))];
    });
  });
  const noteTags = memo(() => {
    const r = new Rand(52);
    const rows: Row[] = [];
    for (let n = 1; n <= NOTES; n++) for (const t of r.sample([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], r.int(0, 3))) rows.push([n, t]);
    return rows;
  });
  const attachments = memo(() => {
    const r = new Rand(53);
    return gen(40, (i): Row => {
      const [ext, mime] = r.pick([['png', 'image/png'], ['pdf', 'application/pdf'], ['jpg', 'image/jpeg'], ['csv', 'text/csv']]);
      return [i + 1, r.int(1, NOTES), `${r.pick(['scan', 'receipt', 'diagram', 'photo', 'export'])}-${r.int(1, 99)}.${ext}`, mime, r.int(2_000, 4_000_000)];
    });
  });
  const tables: MTable[] = [
    mk(D, { schema: 'main', name: 'notebooks', count: 6, gen: () => notebooks, serial: 'id', cols: [c('id', 'INTEGER', { pk: true }), c('name', 'TEXT'), c('color', 'TEXT', { null: true })] }),
    mk(D, { schema: 'main', name: 'notes', count: NOTES, gen: noteRows, serial: 'id',
      cols: [c('id', 'INTEGER', { pk: true }), c('notebook_id', 'INTEGER', { fk: [['notebooks'], 'id'] }), c('title', 'TEXT'), c('body', 'TEXT', { null: true }), c('pinned', 'INTEGER', { def: '0' }), c('created_at', 'TEXT'), c('updated_at', 'TEXT')],
      idx: [['idx_notes_notebook', ['notebook_id']], ['idx_notes_updated', ['updated_at']]] }),
    mk(D, { schema: 'main', name: 'tags', count: tagNames.length, gen: () => tagNames.map((n, i): Row => [i + 1, n]), serial: 'id', cols: [c('id', 'INTEGER', { pk: true }), c('name', 'TEXT')], idx: [['idx_tags_name', ['name'], true]] }),
    mk(D, { schema: 'main', name: 'note_tags', count: 180, gen: noteTags, cols: [c('note_id', 'INTEGER', { pk: true, fk: [['notes'], 'id'] }), c('tag_id', 'INTEGER', { pk: true, fk: [['tags'], 'id'] })] }),
    mk(D, { schema: 'main', name: 'attachments', count: 40, gen: attachments, serial: 'id',
      cols: [c('id', 'INTEGER', { pk: true }), c('note_id', 'INTEGER', { fk: [['notes'], 'id'] }), c('filename', 'TEXT'), c('mime', 'TEXT'), c('size_bytes', 'INTEGER')] }),
  ];
  return groupTables('sqlite', 'main', true, tables);
}

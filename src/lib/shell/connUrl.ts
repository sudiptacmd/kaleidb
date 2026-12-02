import { DEFAULT_PORT, type DbKind } from '../api';

export interface ParsedConnection {
  kind: DbKind;
  host?: string;
  port?: number;
  user?: string;
  password?: string;
  database?: string;
  file?: string;
  ssl?: boolean;
  options?: Record<string, string>;
}

const SCHEMES: Record<string, DbKind> = {
  postgres: 'postgres', postgresql: 'postgres', mysql: 'mysql', mariadb: 'mariadb',
  mongodb: 'mongodb', 'mongodb+srv': 'mongodb', redis: 'redis', rediss: 'redis',
  sqlite: 'sqlite', sqlite3: 'sqlite', file: 'sqlite',
};

const dec = (s?: string) => { if (s == null) return undefined; try { return decodeURIComponent(s); } catch { return s; } };

/** Detects the database kind from a pasted URL or file path and extracts every field it can. Returns null when it is not recognisable. */
export function parseConnectionUrl(input: string): ParsedConnection | null {
  const s = input.trim().replace(/^["']|["']$/g, '');
  if (!s) return null;

  // File paths: sqlite
  if (/^(~|\.{1,2})?[\\/]/.test(s) || /^[a-zA-Z]:[\\/]/.test(s) || /\.(db|sqlite3?|db3)$/i.test(s) && !/:\/\//.test(s)) {
    return { kind: 'sqlite', file: s };
  }

  const m = /^([a-z][a-z0-9+.-]*):\/\/(?:([^:@/]*)(?::([^@/]*))?@)?(\[[^\]]+\]|[^/?#:,]*)(?::(\d+))?[^/?#]*(?:\/([^?#]*))?(?:\?([^#]*))?/i.exec(s);
  if (!m) {
    const sq = /^sqlite3?:(.+)$/i.exec(s);
    return sq ? { kind: 'sqlite', file: sq[1].replace(/^\/\//, '') } : null;
  }
  const scheme = m[1].toLowerCase();
  const [, , userRaw, passRaw, hostRaw, portRaw, pathRaw, queryRaw] = m;
  const params = new URLSearchParams(queryRaw ?? '');

  if (scheme === 'sqlite' || scheme === 'sqlite3' || scheme === 'file') {
    const rest = s.replace(/^[a-z0-9]+:\/\//i, '').replace(/\?.*$/, '');
    return { kind: 'sqlite', file: dec(rest.startsWith('/') && /^\/[a-zA-Z]:/.test(rest) ? rest.slice(1) : rest) };
  }

  let kind: DbKind | undefined = SCHEMES[scheme];
  const port = portRaw ? Number(portRaw) : undefined;
  const host = dec(hostRaw);
  if (!kind && (scheme === 'http' || scheme === 'https')) {
    const h = (host ?? '').toLowerCase();
    if (port === 6333 || port === 6334 || h.includes('qdrant')) kind = 'qdrant';
    else if (port === 8000 || h.includes('chroma')) kind = 'chroma';
    else if (port === 8123 || h.includes('clickhouse')) kind = 'clickhouse';
  }
  if (!kind) return null;

  const out: ParsedConnection = { kind, host: host || undefined, port };
  if (userRaw) out.user = dec(userRaw);
  if (passRaw) out.password = dec(passRaw);
  const path = dec(pathRaw)?.replace(/\/+$/, '');
  if (path) {
    if (kind === 'redis') out.options = { db: path };
    else out.database = path;
  }
  // Redis URLs can be redis://:password@host with no user.
  if (kind === 'redis' && !out.user && passRaw == null && userRaw) {
    out.password = dec(userRaw);
    out.user = undefined;
  }

  const ssl = params.get('sslmode') ?? params.get('ssl') ?? params.get('tls') ?? params.get('sslMode');
  if (ssl != null) out.ssl = !/^(disable|false|0|off)$/i.test(ssl);
  if (scheme === 'rediss' || scheme === 'https' || scheme === 'mongodb+srv') out.ssl = true;

  for (const key of ['authSource', 'replicaSet', 'appName', 'readPreference']) {
    const v = params.get(key);
    if (v) out.options = { ...out.options, [key]: v };
  }
  if (!out.port && scheme !== 'mongodb+srv' && kind !== 'sqlite') out.port = (scheme === 'https' && (kind === 'qdrant' || kind === 'chroma') && !portRaw) ? 443 : DEFAULT_PORT[kind];
  return out;
}

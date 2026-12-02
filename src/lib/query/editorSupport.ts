import { EditorView } from '@codemirror/view';
import { HighlightStyle, StreamLanguage, syntaxHighlighting, type StringStream } from '@codemirror/language';
import { snippetCompletion, type Completion, type CompletionContext, type CompletionResult, type CompletionSource } from '@codemirror/autocomplete';
import { sql, PostgreSQL, MySQL, SQLite, MSSQL, MariaSQL, StandardSQL, keywordCompletionSource, type SQLDialect } from '@codemirror/lang-sql';
import { tags as t } from '@lezer/highlight';
import type { Extension } from '@codemirror/state';
import type { DbKind, TableInfo } from '../api';
import { formatCount } from './schemaCache';

// ---------- theme (tokens only) ----------

export const kaleidbTheme: Extension = EditorView.theme({
  '&': { color: 'var(--text)', backgroundColor: 'transparent', height: '100%', fontSize: 'var(--fs-mono)' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--font-mono)', lineHeight: '1.6', overflow: 'auto' },
  '.cm-content': { caretColor: 'var(--accent)', padding: '8px 0' },
  '.cm-line': { padding: '0 12px 0 8px' },
  '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--accent)', borderLeftWidth: '2px' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection': { background: 'var(--accent-soft)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground': { background: 'color-mix(in srgb, var(--accent) 22%, transparent)' },
  '.cm-activeLine': { backgroundColor: 'color-mix(in srgb, var(--text) 4%, transparent)' },
  '.cm-gutters': { backgroundColor: 'transparent', color: 'var(--faint)', border: 'none', fontFamily: 'var(--font-mono)' },
  '.cm-lineNumbers .cm-gutterElement': { padding: '0 8px 0 12px', minWidth: '32px', fontVariantNumeric: 'tabular-nums' },
  '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--text-2)' },
  '.cm-matchingBracket': { backgroundColor: 'var(--accent-soft)', outline: '1px solid var(--accent)', borderRadius: '2px' },
  '.cm-nonmatchingBracket': { backgroundColor: 'var(--danger-soft)', outline: '1px solid var(--danger)' },
  '.cm-selectionMatch': { backgroundColor: 'color-mix(in srgb, var(--accent) 14%, transparent)' },
  '.cm-searchMatch': { backgroundColor: 'var(--warning-soft)', outline: '1px solid var(--warning)', borderRadius: '2px' },
  '.cm-searchMatch.cm-searchMatch-selected': { backgroundColor: 'color-mix(in srgb, var(--warning) 35%, transparent)' },
  '.cm-placeholder': { color: 'var(--faint)' },
  '.cm-active-stmt': { backgroundColor: 'color-mix(in srgb, var(--accent) 5%, transparent)' },
  '.cm-error-range': { textDecoration: 'underline wavy var(--danger)', textUnderlineOffset: '3px', backgroundColor: 'var(--danger-soft)' },
  // panels (search)
  '.cm-panels': { backgroundColor: 'var(--surface-3)', color: 'var(--text)', borderColor: 'var(--line-strong)' },
  '.cm-panels.cm-panels-top': { borderBottom: '1px solid var(--line-strong)' },
  '.cm-panel.cm-search': { padding: '6px 28px 6px 8px', fontFamily: 'var(--font-ui)', fontSize: 'var(--fs-sm)', display: 'flex', flexWrap: 'wrap', gap: '4px 6px', alignItems: 'center' },
  '.cm-panel.cm-search br': { display: 'none' },
  '.cm-panel.cm-search label': { color: 'var(--text-2)', display: 'inline-flex', alignItems: 'center', gap: '4px' },
  '.cm-textfield': { height: '24px', background: 'var(--surface-2)', border: '1px solid var(--line-strong)', borderRadius: 'var(--r-sm)', color: 'var(--text)', padding: '0 8px', fontFamily: 'var(--font-ui)', outline: 'none' },
  '.cm-textfield:focus': { borderColor: 'var(--accent)' },
  '.cm-button': { height: '24px', background: 'var(--hover)', backgroundImage: 'none', border: '1px solid var(--line-strong)', borderRadius: 'var(--r-sm)', color: 'var(--text)', padding: '0 8px', cursor: 'pointer' },
  '.cm-button:hover': { background: 'var(--surface-1)' },
  '.cm-panel.cm-search [name=close]': { color: 'var(--muted)', background: 'transparent', border: 0, top: '4px', right: '6px', fontSize: '16px' },
  // tooltips / autocomplete
  '.cm-tooltip': { background: 'var(--surface-3)', border: '1px solid var(--line-strong)', borderRadius: 'var(--r-lg)', boxShadow: 'var(--shadow-pop)', color: 'var(--text)', overflow: 'hidden' },
  '.cm-tooltip.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--font-mono)', fontSize: 'var(--fs-mono)', maxHeight: '260px', minWidth: '220px', padding: '4px' },
  '.cm-tooltip-autocomplete ul li': { padding: '2px 8px', borderRadius: 'var(--r-sm)', display: 'flex', alignItems: 'baseline', gap: '12px', lineHeight: '1.7' },
  '.cm-tooltip-autocomplete ul li[aria-selected]': { background: 'var(--accent-soft)', color: 'var(--text)' },
  '.cm-completionLabel': { flex: '1' },
  '.cm-completionDetail': { marginLeft: 'auto', color: 'var(--faint)', fontStyle: 'normal', fontSize: 'var(--fs-micro)', fontFamily: 'var(--font-ui)', fontVariantNumeric: 'tabular-nums' },
  '.cm-completionMatchedText': { textDecoration: 'none', color: 'var(--accent)', fontWeight: '500' },
  '.cm-completionIcon': { display: 'none' },
  '.cm-tooltip.cm-completionInfo': { padding: '6px 10px', fontFamily: 'var(--font-ui)', fontSize: 'var(--fs-sm)', color: 'var(--text-2)' },
});

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.typeName, t.operatorKeyword, t.controlKeyword, t.definitionKeyword], color: 'var(--syn-kw)' },
  { tag: [t.number, t.bool, t.null, t.atom], color: 'var(--syn-num)' },
  { tag: [t.string, t.special(t.string), t.regexp], color: 'var(--syn-str)' },
  { tag: [t.function(t.variableName), t.standard(t.name), t.function(t.propertyName), t.propertyName, t.className], color: 'var(--syn-fn)' },
  { tag: [t.lineComment, t.blockComment, t.comment], color: 'var(--syn-comment)', fontStyle: 'italic' },
  { tag: [t.operator, t.punctuation, t.separator, t.paren, t.brace, t.squareBracket], color: 'var(--text-2)' },
  { tag: t.invalid, color: 'var(--danger)' },
]);
export const kaleidbHighlight = syntaxHighlighting(highlight);

// ---------- languages ----------

export function sqlDialect(kind: DbKind | undefined): SQLDialect {
  switch (kind) {
    case 'postgres': case 'duckdb': return PostgreSQL;
    case 'mysql': return MySQL;
    case 'mariadb': case 'clickhouse': return MariaSQL;
    case 'sqlite': return SQLite;
    case 'mssql': return MSSQL;
    default: return StandardSQL;
  }
}

const MONGO_KW = new Set(['db', 'true', 'false', 'null', 'ObjectId', 'ISODate', 'NumberLong', 'NumberInt', 'Date', 'new', 'undefined']);
const mongoLang = StreamLanguage.define<{}>({
  startState: () => ({}),
  token(stream: StringStream) {
    if (stream.eatSpace()) return null;
    if (stream.match('//')) { stream.skipToEnd(); return 'comment'; }
    const q = stream.peek();
    if (q === '"' || q === "'") {
      stream.next();
      let esc = false, c: string | void;
      while ((c = stream.next()) != null) { if (c === q && !esc) break; esc = !esc && c === '\\'; }
      // keys followed by ':' read as property names
      return /^\s*:/.test(stream.string.slice(stream.pos)) ? 'propertyName' : 'string';
    }
    if (stream.match(/^-?\d+(\.\d+)?([eE][+-]?\d+)?/)) return 'number';
    if (stream.match(/^\$[A-Za-z]+/)) return 'keyword';
    if (stream.match(/^[A-Za-z_][\w]*/)) {
      const w = stream.current();
      if (MONGO_KW.has(w)) return 'atom';
      if (/^\s*\(/.test(stream.string.slice(stream.pos))) return 'variableName.function';
      if (/^\s*:/.test(stream.string.slice(stream.pos))) return 'propertyName';
      return 'variableName';
    }
    stream.next();
    return 'punctuation';
  },
  languageData: { commentTokens: { line: '//' }, closeBrackets: { brackets: ['(', '[', '{', '"', "'"] } },
});

const redisLang = StreamLanguage.define<{ first: boolean }>({
  startState: () => ({ first: true }),
  token(stream, state) {
    if (stream.sol()) state.first = true;
    if (stream.eatSpace()) return null;
    if (stream.peek() === '#' && state.first) { stream.skipToEnd(); return 'comment'; }
    const q = stream.peek();
    if (q === '"' || q === "'") {
      stream.next(); let esc = false, c: string | void;
      while ((c = stream.next()) != null) { if (c === q && !esc) break; esc = !esc && c === '\\'; }
      state.first = false; return 'string';
    }
    if (stream.match(/^-?\d+(\.\d+)?\b/)) { state.first = false; return 'number'; }
    stream.match(/^\S+/);
    if (state.first) { state.first = false; return 'keyword'; }
    return /^(NX|XX|EX|PX|EXAT|PXAT|KEEPTTL|GET|MATCH|COUNT|TYPE|WITHSCORES|LIMIT|BYSCORE|BYLEX|REV|ASC|DESC|STORE|AGGREGATE|WEIGHTS)$/i.test(stream.current()) ? 'atom' : null;
  },
  languageData: { commentTokens: { line: '#' } },
});

export function languageFor(kind: DbKind | undefined): { ext: Extension; label: string } {
  if (kind === 'mongodb') return { ext: mongoLang, label: 'mongo' };
  if (kind === 'redis') return { ext: redisLang, label: 'redis' };
  const d = sqlDialect(kind);
  return { ext: sql({ dialect: d, upperCaseKeywords: true }), label: 'sql' };
}

// ---------- schema index ----------

export interface SchemaIndex {
  tables: TableInfo[];
  /** lowercase table name -> info */
  byName: Map<string, TableInfo>;
  context: string;
}

export function buildIndex(tables: TableInfo[], context: string): SchemaIndex {
  const byName = new Map<string, TableInfo>();
  for (const tb of tables) byName.set(tb.path[tb.path.length - 1].toLowerCase(), tb);
  return { tables, byName, context };
}

export const tableName = (t: TableInfo) => t.path[t.path.length - 1];

// ---------- completion ----------

const SQL_FUNCTIONS = ['COUNT', 'SUM', 'AVG', 'MIN', 'MAX', 'COALESCE', 'NULLIF', 'LOWER', 'UPPER', 'LENGTH', 'TRIM', 'SUBSTRING', 'ROUND', 'ABS', 'CONCAT',
  'NOW', 'CURRENT_DATE', 'DATE_TRUNC', 'EXTRACT', 'CAST', 'ROW_NUMBER', 'RANK', 'LAG', 'LEAD', 'STRING_AGG', 'ARRAY_AGG', 'GREATEST', 'LEAST'];

const IDENT = String.raw`(?:"[^"]+"|` + '`[^`]+`' + String.raw`|\[[^\]]+\]|[\w$]+)`;
const stripQ = (s: string) => s.replace(/^["`\[]|["`\]]$/g, '');

/** Resolves aliases defined in FROM / JOIN clauses of the statement around the cursor. */
function aliasMap(stmt: string): Map<string, string> {
  const map = new Map<string, string>();
  const re = new RegExp(String.raw`\b(?:from|join|update|into)\s+((?:${IDENT}\.)*${IDENT})(?:\s+(?:as\s+)?(${IDENT}))?`, 'gi');
  const stop = new Set(['where', 'on', 'join', 'inner', 'left', 'right', 'full', 'cross', 'group', 'order', 'limit', 'set', 'using', 'having', 'union', 'select', 'values', 'natural', 'outer', 'returning']);
  let m: RegExpExecArray | null;
  while ((m = re.exec(stmt))) {
    const table = stripQ(m[1].split('.').pop()!).toLowerCase();
    map.set(table, table);
    if (m[2] && !stop.has(m[2].toLowerCase())) map.set(stripQ(m[2]).toLowerCase(), table);
  }
  return map;
}

function currentStatement(ctx: CompletionContext): string {
  const doc = ctx.state.doc.toString();
  const pos = ctx.pos;
  const start = doc.lastIndexOf(';', pos - 1) + 1;
  const e = doc.indexOf(';', pos);
  return doc.slice(start, e < 0 ? doc.length : e);
}

export function sqlCompletionSource(getIndex: () => SchemaIndex | null, kind: () => DbKind | undefined): CompletionSource {
  const dialect = () => sqlDialect(kind());
  return (ctx: CompletionContext): CompletionResult | null => {
    const idx = getIndex();
    const before = ctx.state.doc.sliceString(Math.max(0, ctx.pos - 200), ctx.pos);
    const dotted = new RegExp(String.raw`(${IDENT})\.([\w$]*)$`).exec(before);
    if (dotted) {
      if (!idx) return null;
      const q = stripQ(dotted[1]).toLowerCase();
      const aliases = aliasMap(currentStatement(ctx));
      const tbl = idx.byName.get(aliases.get(q) ?? q);
      const from = ctx.pos - dotted[2].length;
      if (tbl) {
        return {
          from, validFor: /^[\w$]*$/,
          options: tbl.columns.map((c, i): Completion => ({
            label: c.name, type: 'property', detail: c.dataType + (c.isPrimaryKey ? ' · pk' : ''), boost: 99 - i / 1000,
          })),
        };
      }
      if (q === idx.context.toLowerCase()) {
        return { from, validFor: /^[\w$]*$/, options: idx.tables.map((tb) => ({ label: tableName(tb), type: 'class', detail: formatCount(tb.rowEstimate) })) };
      }
      return null;
    }
    const word = ctx.matchBefore(/[\w$]+/);
    if (!word && !ctx.explicit) return null;
    const from = word ? word.from : ctx.pos;
    const prevWord = /(\w+)\s+[\w$]*$/.exec(before)?.[1]?.toLowerCase();
    const tableCtx = !!prevWord && /^(from|join|into|update|table|truncate|describe|desc|analyze)$/.test(prevWord);
    const options: Completion[] = [];
    if (idx) {
      for (const tb of idx.tables) {
        options.push({ label: tableName(tb), type: 'class', detail: tb.rowEstimate != null ? formatCount(tb.rowEstimate) + ' rows' : tb.kind === 'view' ? 'view' : '', boost: tableCtx ? 90 : 20 });
      }
      if (!tableCtx) {
        const stmt = currentStatement(ctx);
        const used = new Set(aliasMap(stmt).values());
        const seen = new Set<string>();
        const multi = used.size > 1;
        for (const name of used) {
          const tb = idx.byName.get(name);
          if (!tb) continue;
          for (const c of tb.columns) {
            if (seen.has(c.name)) continue;
            seen.add(c.name);
            options.push({ label: c.name, type: 'property', detail: c.dataType + (multi ? ' · ' + tableName(tb) : ''), boost: 60 });
          }
        }
        if (!used.size) {
          // no FROM yet: still offer a few common column names across the schema
          const names = new Map<string, string>();
          for (const tb of idx.tables) for (const c of tb.columns) if (!names.has(c.name)) names.set(c.name, c.dataType);
          for (const [n, dt] of [...names].slice(0, 200)) options.push({ label: n, type: 'property', detail: dt, boost: 5 });
        }
      }
    }
    if (!tableCtx) for (const f of SQL_FUNCTIONS) options.push({ label: f, type: 'function', apply: f + '(', boost: 10 });
    // keywords from the dialect
    const kw = keywordCompletionSource(dialect(), true)(ctx);
    const kwOpts = kw && !(kw instanceof Promise) ? kw.options : [];
    return { from, options: [...options, ...kwOpts], validFor: /^[\w$]*$/ };
  };
}

const MONGO_METHODS = ['find', 'findOne', 'aggregate', 'countDocuments', 'estimatedDocumentCount', 'distinct', 'insertOne', 'insertMany', 'updateOne', 'updateMany',
  'replaceOne', 'deleteOne', 'deleteMany', 'createIndex', 'getIndexes', 'explain'];
const MONGO_OPS = ['$match', '$group', '$project', '$sort', '$limit', '$skip', '$lookup', '$unwind', '$count', '$addFields', '$set', '$unset', '$sum', '$avg', '$min', '$max',
  '$push', '$first', '$last', '$gt', '$gte', '$lt', '$lte', '$eq', '$ne', '$in', '$nin', '$and', '$or', '$not', '$exists', '$regex', '$options', '$expr', '$inc', '$setOnInsert'];

export function mongoCompletionSource(getIndex: () => SchemaIndex | null): CompletionSource {
  return (ctx) => {
    const line = ctx.state.doc.lineAt(ctx.pos);
    const before = line.text.slice(0, ctx.pos - line.from);
    let m = /db\.([\w$]*)$/.exec(before);
    if (m) {
      const idx = getIndex();
      return {
        from: ctx.pos - m[1].length, validFor: /^[\w$]*$/,
        options: (idx?.tables ?? []).map((tb) => ({ label: tableName(tb), type: 'class', detail: tb.rowEstimate != null ? formatCount(tb.rowEstimate) + ' docs' : '' })),
      };
    }
    m = /db\.[\w$]+\.([\w$]*)$/.exec(before);
    if (m) {
      return {
        from: ctx.pos - m[1].length, validFor: /^[\w$]*$/,
        options: [
          snippetCompletion('find({${}}).limit(${50})', { label: 'find', type: 'method', detail: 'filter' }),
          snippetCompletion('aggregate([\n  { $match: { ${} } },\n  { $limit: ${50} }\n])', { label: 'aggregate', type: 'method', detail: 'pipeline' }),
          ...MONGO_METHODS.filter((x) => x !== 'find' && x !== 'aggregate').map((x) => ({ label: x, type: 'method', apply: x + '(' })),
        ],
      };
    }
    const w = ctx.matchBefore(/\$?[\w$]*/);
    if (!w || (w.from === w.to && !ctx.explicit)) return null;
    // field names from the collection named on this statement
    const idx = getIndex();
    const doc = ctx.state.doc.toString();
    const coll = /db\.([\w$]+)\./.exec(doc.slice(Math.max(0, ctx.pos - 400), ctx.pos).split(/\n\s*\n/).pop() ?? '');
    const fields = coll ? idx?.byName.get(coll[1].toLowerCase())?.columns ?? [] : [];
    return {
      from: w.from, validFor: /^\$?[\w$]*$/,
      options: [
        ...fields.map((c) => ({ label: c.name, type: 'property', detail: c.dataType, boost: 50 })),
        ...MONGO_OPS.map((o) => ({ label: o, type: 'keyword' })),
        snippetCompletion('db.${collection}.find({${}}).limit(${50})', { label: 'db.find', type: 'snippet', detail: 'snippet' }),
        snippetCompletion('db.${collection}.aggregate([\n  { $match: { ${} } },\n  { $group: { _id: "$${field}", n: { $sum: 1 } } },\n  { $sort: { n: -1 } }\n])', { label: 'db.aggregate', type: 'snippet', detail: 'snippet' }),
        snippetCompletion('db.${collection}.countDocuments({${}})', { label: 'db.count', type: 'snippet', detail: 'snippet' }),
      ],
    };
  };
}

const REDIS_COMMANDS = ('GET SET DEL EXISTS EXPIRE TTL PTTL PERSIST KEYS SCAN TYPE RENAME INCR DECR INCRBY APPEND STRLEN MGET MSET SETNX SETEX GETSET '
  + 'HGET HSET HGETALL HDEL HEXISTS HKEYS HVALS HLEN HMGET HMSET HINCRBY LPUSH RPUSH LPOP RPOP LRANGE LLEN LINDEX LSET LREM SADD SREM SMEMBERS SISMEMBER SCARD '
  + 'SUNION SINTER SDIFF ZADD ZREM ZRANGE ZRANGEBYSCORE ZREVRANGE ZSCORE ZCARD ZRANK ZINCRBY XADD XRANGE XLEN XREAD PUBLISH SUBSCRIBE INFO DBSIZE FLUSHDB FLUSHALL '
  + 'SELECT PING ECHO CONFIG CLIENT SLOWLOG MEMORY OBJECT DUMP TYPE JSON.GET JSON.SET').split(/\s+/);

export function redisCompletionSource(): CompletionSource {
  return (ctx) => {
    const line = ctx.state.doc.lineAt(ctx.pos);
    const before = line.text.slice(0, ctx.pos - line.from);
    if (/\s/.test(before.trimStart())) return null;
    const w = ctx.matchBefore(/[\w.]*/);
    if (!w || (w.from === w.to && !ctx.explicit)) return null;
    return { from: w.from, validFor: /^[\w.]*$/, options: REDIS_COMMANDS.map((c) => ({ label: c, type: 'keyword', boost: ['GET', 'SET', 'SCAN', 'KEYS', 'HGETALL', 'INFO'].includes(c) ? 5 : 0 })) };
  };
}

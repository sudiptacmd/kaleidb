import { PARADIGM, type DbKind, type Paradigm } from '../api';

export interface Stmt { from: number; to: number; text: string }

function trimRange(src: string, a: number, b: number): [number, number] {
  while (a < b && /\s/.test(src[a])) a++;
  while (b > a && /\s/.test(src[b - 1])) b--;
  return [a, b];
}

function onlyComments(text: string): boolean {
  return text.replace(/--[^\n]*/g, '').replace(/\/\*[\s\S]*?\*\//g, '').trim() === '';
}

/** Splits editor text into runnable statements, honouring quotes, comments and $$ blocks. */
export function splitStatements(src: string, paradigm: Paradigm = 'sql'): Stmt[] {
  const out: Stmt[] = [];
  const push = (a: number, b: number) => {
    [a, b] = trimRange(src, a, b);
    if (b <= a) return;
    const text = src.slice(a, b);
    if (paradigm === 'keyvalue' && text.startsWith('#')) return;
    if (paradigm === 'sql' && onlyComments(text)) return;
    out.push({ from: a, to: b, text });
  };
  if (paradigm === 'keyvalue') {
    let pos = 0;
    for (const line of src.split('\n')) { push(pos, pos + line.length); pos += line.length + 1; }
    return out;
  }
  if (paradigm !== 'sql') {
    const re = /\n[ \t]*\n+/g;
    let start = 0, m: RegExpExecArray | null;
    while ((m = re.exec(src))) { push(start, m.index); start = m.index + m[0].length; }
    push(start, src.length);
    return out;
  }
  const n = src.length;
  let i = 0, start = 0;
  while (i < n) {
    const c = src[i], d = src[i + 1];
    if (c === '-' && d === '-') { while (i < n && src[i] !== '\n') i++; continue; }
    if (c === '/' && d === '*') { const e = src.indexOf('*/', i + 2); i = e < 0 ? n : e + 2; continue; }
    if (c === "'" || c === '"' || c === '`') {
      i++;
      while (i < n) {
        if (src[i] === c) { if (src[i + 1] === c) { i += 2; continue; } break; }
        i++;
      }
      i++; continue;
    }
    if (c === '$') {
      const m = /^\$([A-Za-z_]\w*)?\$/.exec(src.slice(i, i + 40));
      if (m) { const e = src.indexOf(m[0], i + m[0].length); i = e < 0 ? n : e + m[0].length; continue; }
    }
    if (c === ';') { push(start, i); i++; start = i; continue; }
    i++;
  }
  push(start, n);
  return out;
}

export function statementAt(stmts: Stmt[], pos: number): Stmt | null {
  if (!stmts.length) return null;
  const hit = stmts.find((s) => pos >= s.from && pos <= s.to + 1);
  if (hit) return hit;
  const prev = [...stmts].reverse().find((s) => s.to < pos);
  return prev ?? stmts[0];
}

export function paradigmOf(kind: DbKind | undefined): Paradigm {
  return kind ? PARADIGM[kind] : 'sql';
}

// ---------- identifiers ----------

const RESERVED = new Set(('user,order,group,table,select,from,where,index,key,limit,offset,column,check,default,desc,asc,'
  + 'primary,references,constraint,union,all,end,case,when,then,else,join,left,right,inner,outer,on,as,in,is,not,null,'
  + 'and,or,like,between,exists,having,by,to,with,values,update,delete,insert,into,set,create,drop,alter,grant,true,false,'
  + 'level,type,rank,row,rows,range,partition,window,schema,database,view,trigger,timestamp,date,time').split(','));

export function quoteIdent(kind: DbKind | undefined, name: string): string {
  if (/^[a-z_][a-z0-9_]*$/.test(name) && !RESERVED.has(name)) return name;
  if (kind === 'mysql' || kind === 'mariadb' || kind === 'clickhouse') return '`' + name.replace(/`/g, '``') + '`';
  if (kind === 'mssql') return '[' + name.replace(/]/g, ']]') + ']';
  return '"' + name.replace(/"/g, '""') + '"';
}

/** schema.table (or db.table) depending on engine; sqlite/duckdb tables are bare. */
export function qualifiedTable(kind: DbKind | undefined, schema: string | undefined, table: string): string {
  const useSchema = schema && kind !== 'sqlite' && kind !== 'duckdb';
  return (useSchema ? quoteIdent(kind, schema!) + '.' : '') + quoteIdent(kind, table);
}

export function sqlString(v: string): string {
  return "'" + v.replace(/'/g, "''") + "'";
}

// ---------- statement helpers ----------

export function stripLeadingComments(sql: string): string {
  let s = sql.trimStart();
  for (;;) {
    if (s.startsWith('--')) s = s.replace(/^--[^\n]*\n?/, '').trimStart();
    else if (s.startsWith('/*')) { const e = s.indexOf('*/'); s = (e < 0 ? '' : s.slice(e + 2)).trimStart(); }
    else return s;
  }
}

export function verbOf(sql: string): string {
  const m = /^[A-Za-z]+/.exec(stripLeadingComments(sql));
  return m ? m[0].toUpperCase() : 'QUERY';
}

/** The table named by a DROP / TRUNCATE, for the type-to-confirm prompt. */
export function dropTarget(sql: string): string | null {
  const m = /\b(?:drop|truncate)\s+(?:table|view|index|schema|database|materialized\s+view)?\s*(?:if\s+exists\s+)?((?:[`"\[]?[\w$ ]+[`"\]]?\.)*[`"\[]?[\w$]+[`"\]]?)/i.exec(stripLeadingComments(sql));
  if (!m) return null;
  const last = m[1].split('.').pop()!;
  return last.replace(/^[`"\[]|[`"\]]$/g, '');
}

export function isDropOrTruncate(sql: string): boolean {
  return /^(drop|truncate)\b/i.test(stripLeadingComments(sql));
}

/** Absolute editor range for the spot a database error points at. */
export function locateError(message: string, stmtText: string, stmtFrom: number): { from: number; to: number } | null {
  const wordEnd = (i: number) => { const m = /^[\w$]+/.exec(stmtText.slice(i)); return i + (m ? m[0].length : 1); };
  let m = /position:?\s*(\d+)/i.exec(message);
  if (m) { const i = Math.min(Math.max(+m[1] - 1, 0), stmtText.length - 1); return { from: stmtFrom + i, to: stmtFrom + wordEnd(i) }; }
  m = /near\s+["'`\[]([^"'`\]]+)["'`\]]/i.exec(message);
  if (m) {
    const i = stmtText.toLowerCase().indexOf(m[1].toLowerCase().trim());
    if (i >= 0) return { from: stmtFrom + i, to: stmtFrom + i + m[1].trim().length };
  }
  m = /line\s+(\d+)(?:[,:\s]+(?:column|col)\s+(\d+))?/i.exec(message);
  if (m) {
    const lines = stmtText.split('\n');
    const ln = Math.min(Math.max(+m[1] - 1, 0), lines.length - 1);
    let off = 0;
    for (let k = 0; k < ln; k++) off += lines[k].length + 1;
    const col = m[2] ? Math.max(+m[2] - 1, 0) : 0;
    const i = Math.min(off + col, stmtText.length - 1);
    return { from: stmtFrom + i, to: stmtFrom + wordEnd(i) };
  }
  return null;
}

// ---------- formatter ----------

const KEYWORDS = new Set(('select,from,where,group,by,order,having,limit,offset,union,all,intersect,except,insert,into,values,update,set,delete,'
  + 'with,recursive,returning,join,inner,left,right,full,outer,cross,natural,on,using,as,and,or,not,in,is,null,like,ilike,between,exists,'
  + 'case,when,then,else,end,distinct,asc,desc,create,table,drop,alter,add,column,index,unique,primary,key,foreign,references,default,'
  + 'if,view,truncate,begin,commit,rollback,transaction,explain,analyze,top,fetch,next,only,rows,row,over,partition,window,filter,'
  + 'true,false,cast,conflict,do,nothing,lateral,any,some,escape,collate,similar,to,tablespace,temporary,temp,cascade,restrict,'
  + 'database,schema,grant,revoke,pragma,vacuum,replace,ignore,duplicate').split(','));
const FUNCTIONS = new Set(('count,sum,avg,min,max,coalesce,nullif,now,lower,upper,length,substr,substring,trim,round,floor,ceil,abs,concat,'
  + 'date_trunc,extract,row_number,rank,dense_rank,lag,lead,array_agg,string_agg,json_agg,ifnull,isnull,date,strftime,to_char,greatest,least').split(','));

type Tok = { t: 'word' | 'str' | 'ident' | 'num' | 'op' | 'punct' | 'lc' | 'bc'; v: string };

function tokenize(src: string): Tok[] {
  const toks: Tok[] = [];
  let i = 0;
  const n = src.length;
  while (i < n) {
    const c = src[i], d = src[i + 1];
    if (/\s/.test(c)) { i++; continue; }
    if (c === '-' && d === '-') { let j = i; while (j < n && src[j] !== '\n') j++; toks.push({ t: 'lc', v: src.slice(i, j).trimEnd() }); i = j; continue; }
    if (c === '/' && d === '*') { const e = src.indexOf('*/', i + 2); const j = e < 0 ? n : e + 2; toks.push({ t: 'bc', v: src.slice(i, j) }); i = j; continue; }
    if (c === "'" || c === '"' || c === '`') {
      let j = i + 1;
      while (j < n) { if (src[j] === c) { if (src[j + 1] === c) { j += 2; continue; } break; } j++; }
      toks.push({ t: c === "'" ? 'str' : 'ident', v: src.slice(i, j + 1) }); i = j + 1; continue;
    }
    if (c === '$') {
      const m = /^\$([A-Za-z_]\w*)?\$/.exec(src.slice(i, i + 40));
      if (m) { const e = src.indexOf(m[0], i + m[0].length); const j = e < 0 ? n : e + m[0].length; toks.push({ t: 'str', v: src.slice(i, j) }); i = j; continue; }
    }
    const num = /^\d+(\.\d+)?([eE][+-]?\d+)?/.exec(src.slice(i, i + 40));
    if (num && !/[\w$]/.test(src[i - 1] ?? ' ')) { toks.push({ t: 'num', v: num[0] }); i += num[0].length; continue; }
    const w = /^[A-Za-z_ -￿][\w$ -￿]*/.exec(src.slice(i));
    if (w) { toks.push({ t: 'word', v: w[0] }); i += w[0].length; continue; }
    const op = /^(<=>|<>|<=|>=|!=|\|\||::|->>|->|=>|:=|[=<>+\-*\/%&|^~!@#?:])/.exec(src.slice(i, i + 3));
    if (op) { toks.push({ t: 'op', v: op[0] }); i += op[0].length; continue; }
    toks.push({ t: 'punct', v: c }); i++;
  }
  return toks;
}

const JOIN_MODS = new Set(['INNER', 'LEFT', 'RIGHT', 'FULL', 'CROSS', 'NATURAL', 'OUTER']);

/** Small, readable SQL formatter: uppercase keywords, a line per clause, indented lists and subqueries. */
export function formatSql(src: string): string {
  const raw = tokenize(src);
  // merge multi-word keywords
  const toks: Tok[] = [];
  for (let i = 0; i < raw.length; i++) {
    const a = raw[i], U = a.v.toUpperCase();
    const nx = raw[i + 1], nU = nx?.t === 'word' ? nx.v.toUpperCase() : '';
    if (a.t === 'word') {
      if ((U === 'GROUP' || U === 'ORDER') && nU === 'BY') { toks.push({ t: 'word', v: U + ' BY' }); i++; continue; }
      if (U === 'INSERT' && nU === 'INTO') { toks.push({ t: 'word', v: 'INSERT INTO' }); i++; continue; }
      if (U === 'DELETE' && nU === 'FROM') { toks.push({ t: 'word', v: 'DELETE FROM' }); i++; continue; }
      if (U === 'ON' && nU === 'CONFLICT') { toks.push({ t: 'word', v: 'ON CONFLICT' }); i++; continue; }
      if ((U === 'UNION' || U === 'INTERSECT' || U === 'EXCEPT') && nU === 'ALL') { toks.push({ t: 'word', v: U + ' ALL' }); i++; continue; }
      if (JOIN_MODS.has(U)) {
        let j = i, s = U;
        while (raw[j + 1]?.t === 'word' && (JOIN_MODS.has(raw[j + 1].v.toUpperCase()))) { j++; s += ' ' + raw[j].v.toUpperCase(); }
        if (raw[j + 1]?.t === 'word' && raw[j + 1].v.toUpperCase() === 'JOIN') { toks.push({ t: 'word', v: s + ' JOIN' }); i = j + 1; continue; }
      }
      if (U === 'JOIN') { toks.push({ t: 'word', v: 'JOIN' }); continue; }
    }
    toks.push(a);
  }

  const CLAUSE = new Set(['SELECT', 'FROM', 'WHERE', 'GROUP BY', 'ORDER BY', 'HAVING', 'LIMIT', 'OFFSET', 'UNION', 'UNION ALL', 'INTERSECT', 'INTERSECT ALL',
    'EXCEPT', 'EXCEPT ALL', 'INSERT INTO', 'VALUES', 'UPDATE', 'SET', 'DELETE FROM', 'WITH', 'RETURNING', 'ON CONFLICT']);
  const isJoin = (v: string) => v === 'JOIN' || v.endsWith(' JOIN');

  type Level = { sub: boolean; base: number; clause: string };
  const stack: Level[] = [];
  let base = 0, clause = '';
  let out = '';
  let lineStart = true;
  let prev: Tok | null = null;
  const nl = (ind: number) => { out = out.replace(/[ \t]+$/, '') + '\n' + '  '.repeat(Math.max(ind, 0)); lineStart = true; };
  const write = (s: string, space: boolean) => { if (!lineStart && space && !out.endsWith('(')) out += ' '; out += s; lineStart = false; };
  const listClause = () => clause === 'SELECT' || clause === 'SET' || clause === 'RETURNING';

  for (let i = 0; i < toks.length; i++) {
    const t = toks[i];
    const next = toks[i + 1];
    if (t.t === 'lc') { write(t.v, true); nl(base + (listClause() ? 1 : 0)); prev = t; continue; }
    if (t.t === 'bc') { write(t.v, true); prev = t; continue; }
    if (t.t === 'punct') {
      if (t.v === '(') {
        const sub = next?.t === 'word' && /^(SELECT|WITH)$/i.test(next.v);
        const noSpace = prev && ((prev.t === 'word' && (!KEYWORDS.has(prev.v.toLowerCase()) || /^(IF|VALUES)$/i.test(prev.v) && false)) || prev.t === 'ident' || prev.v === '(')
          && !(clause === 'INSERT INTO' && prev.t !== 'op' && stack.length === 0) && !(prev.t === 'word' && /^(IN|AS|ON|AND|OR|NOT|EXISTS|USING|OVER|VALUES|ANY|ALL|FROM|JOIN|WHERE|BY)$/i.test(prev.v));
        write('(', !noSpace && prev?.v !== '(' && prev?.v !== '::');
        stack.push({ sub, base, clause });
        if (sub) { base += 1; clause = ''; nl(base); }
        prev = t; continue;
      }
      if (t.v === ')') {
        const top = stack.pop();
        if (top?.sub) { base = top.base; nl(base); }
        if (top) clause = top.clause;
        write(')', false); prev = t; continue;
      }
      if (t.v === ',') {
        write(',', false);
        const atLevel = stack.length === 0 || stack[stack.length - 1].sub;
        if (atLevel && listClause()) nl(base + 1);
        prev = t; continue;
      }
      if (t.v === ';') { write(';', false); out += '\n'; nl(0); base = 0; clause = ''; stack.length = 0; prev = null; continue; }
      if (t.v === '.') { write('.', false); prev = t; continue; }
      write(t.v, true); prev = t; continue;
    }
    if (t.t === 'op') {
      if (t.v === '::') { write('::', false); prev = t; continue; }
      write(t.v, true); prev = t; continue;
    }
    if (t.t === 'word') {
      const U = t.v.toUpperCase();
      const afterDot = prev?.v === '.' || prev?.v === '::';
      const atLevel = stack.length === 0 || stack[stack.length - 1].sub;
      if (!afterDot && atLevel && CLAUSE.has(U)) {
        if (U === 'SET' && clause !== 'UPDATE') { write(t.v, true); prev = t; continue; }
        if (U === 'VALUES' && clause === 'INSERT INTO') { nl(base); } else if (!lineStart) nl(base);
        clause = U;
        write(U, false);
        if (U === 'SELECT' || U === 'SET' || U === 'RETURNING') {
          // keep DISTINCT / TOP n on the clause line
          while (next && false) break;
          nl(base + 1);
        }
        prev = t; continue;
      }
      if (!afterDot && atLevel && isJoin(U)) { nl(base); write(U, false); prev = t; continue; }
      if (!afterDot && atLevel && (U === 'AND' || U === 'OR') && (clause === 'WHERE' || clause === 'HAVING' || clause === 'ON')) {
        nl(base + 1); write(U, false); prev = t; continue;
      }
      if (!afterDot && atLevel && U === 'ON') { clause = 'ON'; write('ON', true); prev = t; continue; }
      if (!afterDot && (U === 'DISTINCT' || U === 'TOP') && prev?.v.toUpperCase() === 'SELECT') {
        // pull onto the SELECT line
        out = out.replace(/\n\s*$/, ' '); lineStart = false; write(U, false); prev = t; continue;
      }
      const isKw = !afterDot && KEYWORDS.has(t.v.toLowerCase());
      const isFn = !afterDot && next?.v === '(' && FUNCTIONS.has(t.v.toLowerCase());
      write(isKw || isFn ? U : t.v, !afterDot);
      prev = t; continue;
    }
    write(t.v, true);
    prev = t;
  }
  return out.replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim() + '\n';
}

export function sqlDialectName(kind: DbKind | undefined): string {
  return kind === 'mssql' ? 'T-SQL' : kind === 'postgres' ? 'PostgreSQL' : kind === 'mysql' ? 'MySQL' : kind === 'mariadb' ? 'MariaDB'
    : kind === 'sqlite' ? 'SQLite' : kind === 'duckdb' ? 'DuckDB' : kind === 'clickhouse' ? 'ClickHouse SQL' : kind === 'mongodb' ? 'MongoDB shell' : kind === 'redis' ? 'Redis' : 'SQL';
}

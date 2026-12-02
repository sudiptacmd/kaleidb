// A small SQL interpreter over the in-memory tables. Good enough for demos:
// SELECT (joins, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT), INSERT, UPDATE, DELETE, DROP/TRUNCATE, SHOW, DESCRIBE.
import { BackendError } from '../types';
import type { ColumnInfo, QueryResult, ResultColumn, SafetyReport, Value } from '../types';
import type { Dialect, MTable, Row, SqlDb } from './model';
import { rowsOf } from './model';
import { DAY, REF_NOW, iso, isoDate, mysqlDate } from './rand';
import { cmp, coerce, eq, errNoColumn, errNoTable, isObj, toNum, unsupported } from './sqlval';

// ---------------------------------------------------------------------------------------------
// Tokenizer
// ---------------------------------------------------------------------------------------------
type TT = 'id' | 'qid' | 'str' | 'num' | 'op' | 'eof';
interface Tok { t: TT; v: string; pos: number; end: number }
const IDENT = /[A-Za-z_][A-Za-z0-9_$]*/y;
const NUM = /\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\.\d+/y;

function tokenize(src: string, d: Dialect): Tok[] {
  const out: Tok[] = [];
  const n = src.length;
  let i = 0;
  const fail = (pos: number): never => { throw syntaxError(src.slice(pos, pos + 12).split(/\s/)[0] || src.slice(pos, pos + 1), d); };
  while (i < n) {
    const ch = src[i];
    if (/\s/.test(ch)) { i++; continue; }
    if (ch === '-' && src[i + 1] === '-') { while (i < n && src[i] !== '\n') i++; continue; }
    if (ch === '/' && src[i + 1] === '*') { const e = src.indexOf('*/', i + 2); i = e < 0 ? n : e + 2; continue; }
    if (ch === "'") {
      let j = i + 1, s = '';
      for (; j < n; j++) {
        if (src[j] === "'") { if (src[j + 1] === "'") { s += "'"; j++; continue; } break; }
        s += src[j];
      }
      if (j >= n) throw new BackendError('query', 'unterminated quoted string at or near "\'"');
      out.push({ t: 'str', v: s, pos: i, end: j + 1 }); i = j + 1; continue;
    }
    if (ch === '"' || ch === '`') {
      const e = src.indexOf(ch, i + 1);
      if (e < 0) fail(i);
      out.push({ t: 'qid', v: src.slice(i + 1, e), pos: i, end: e + 1 }); i = e + 1; continue;
    }
    if (/\d/.test(ch) || (ch === '.' && /\d/.test(src[i + 1] ?? ''))) {
      NUM.lastIndex = i; const m = NUM.exec(src)!;
      out.push({ t: 'num', v: m[0], pos: i, end: i + m[0].length }); i += m[0].length; continue;
    }
    if (/[A-Za-z_]/.test(ch)) {
      IDENT.lastIndex = i; const m = IDENT.exec(src)!;
      out.push({ t: 'id', v: m[0], pos: i, end: i + m[0].length }); i += m[0].length; continue;
    }
    const three = src.slice(i, i + 3), two = src.slice(i, i + 2);
    if (three === '->>') { out.push({ t: 'op', v: three, pos: i, end: i + 3 }); i += 3; continue; }
    if (['<>', '!=', '<=', '>=', '||', '::', '->'].includes(two)) { out.push({ t: 'op', v: two, pos: i, end: i + 2 }); i += 2; continue; }
    if ('=<>+-*/%,().;'.includes(ch)) { out.push({ t: 'op', v: ch, pos: i, end: i + 1 }); i++; continue; }
    fail(i);
  }
  out.push({ t: 'eof', v: '', pos: n, end: n });
  return out;
}

export function syntaxError(near: string, d: Dialect): BackendError {
  return new BackendError('query', d === 'postgres' ? `syntax error at or near "${near}"` : d === 'mysql'
    ? `You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near '${near}' at line 1` : `near "${near}": syntax error`);
}

/** Splits on top-level semicolons, respecting quotes and comments. */
export function splitStatements(text: string): string[] {
  const out: string[] = [];
  let cur = '', i = 0;
  const n = text.length;
  while (i < n) {
    const ch = text[i];
    if (ch === "'" || ch === '"' || ch === '`') {
      let j = i + 1;
      while (j < n && !(text[j] === ch && text[j + 1] !== ch)) j += text[j] === ch ? 2 : 1;
      cur += text.slice(i, j + 1); i = j + 1; continue;
    }
    if (ch === '-' && text[i + 1] === '-') { while (i < n && text[i] !== '\n') i++; continue; }
    if (ch === '/' && text[i + 1] === '*') { const e = text.indexOf('*/', i + 2); i = e < 0 ? n : e + 2; cur += ' '; continue; }
    if (ch === ';') { if (cur.trim()) out.push(cur.trim()); cur = ''; i++; continue; }
    cur += ch; i++;
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

// ---------------------------------------------------------------------------------------------
// AST + parser
// ---------------------------------------------------------------------------------------------
type Expr =
  | { k: 'lit'; v: Value }
  | { k: 'col'; q?: string; name: string; idx: number }
  | { k: 'fn'; name: string; args: Expr[]; star?: boolean; distinct?: boolean }
  | { k: 'bin'; op: string; l: Expr; r: Expr; re?: RegExp }
  | { k: 'not'; e: Expr }
  | { k: 'neg'; e: Expr }
  | { k: 'in'; e: Expr; list: Expr[]; neg: boolean }
  | { k: 'isnull'; e: Expr; neg: boolean }
  | { k: 'between'; e: Expr; lo: Expr; hi: Expr; neg: boolean }
  | { k: 'case'; operand?: Expr; whens: [Expr, Expr][]; els?: Expr };

interface SelItem { e?: Expr; star?: { q?: string }; alias?: string; text: string }
interface TableRef { schema?: string; name: string; alias: string }
interface Join { type: 'inner' | 'left' | 'cross'; ref: TableRef; on?: Expr }
interface Sel {
  distinct: boolean; items: SelItem[]; from?: TableRef; joins: Join[]; where?: Expr; groupBy: Expr[]; having?: Expr;
  orderBy: { e: Expr; desc: boolean; nullsFirst?: boolean }[]; limit?: number; offset?: number;
}

const RESERVED = new Set(['FROM', 'WHERE', 'GROUP', 'ORDER', 'LIMIT', 'OFFSET', 'JOIN', 'INNER', 'LEFT', 'RIGHT', 'FULL', 'CROSS', 'ON', 'HAVING', 'UNION', 'AND', 'OR', 'NOT', 'AS', 'SET', 'VALUES',
  'USING', 'NATURAL', 'OUTER', 'WHEN', 'THEN', 'ELSE', 'END', 'IN', 'IS', 'LIKE', 'ILIKE', 'BETWEEN', 'RETURNING', 'INTERSECT', 'EXCEPT', 'FETCH', 'FOR', 'ASC', 'DESC', 'NULLS', 'SELECT']);
const AGGS = new Set(['count', 'sum', 'avg', 'min', 'max', 'string_agg', 'group_concat', 'array_agg']);
const UNIT_MS: Record<string, number> = { second: 1000, minute: 60_000, hour: 3_600_000, day: DAY, week: 7 * DAY, month: 30 * DAY, year: 365 * DAY };

class Parser {
  i = 0;
  constructor(readonly toks: Tok[], readonly src: string, readonly d: Dialect) {}
  peek(o = 0): Tok { return this.toks[Math.min(this.i + o, this.toks.length - 1)]; }
  next(): Tok { return this.toks[this.i < this.toks.length - 1 ? this.i++ : this.i]; }
  isKw(kw: string, o = 0): boolean { const t = this.peek(o); return t.t === 'id' && t.v.toUpperCase() === kw; }
  isOp(op: string, o = 0): boolean { const t = this.peek(o); return t.t === 'op' && t.v === op; }
  acceptKw(kw: string): boolean { if (this.isKw(kw)) { this.i++; return true; } return false; }
  acceptOp(op: string): boolean { if (this.isOp(op)) { this.i++; return true; } return false; }
  err(): never { const t = this.peek(); throw syntaxError(t.t === 'eof' ? 'end of input' : this.src.slice(t.pos, t.end), this.d); }
  expectKw(kw: string): void { if (!this.acceptKw(kw)) this.err(); }
  expectOp(op: string): void { if (!this.acceptOp(op)) this.err(); }
  ident(): string { const t = this.peek(); if (t.t === 'id' || t.t === 'qid') { this.i++; return t.v; } return this.err(); }
  atEnd(): boolean { return this.peek().t === 'eof' || this.isOp(';'); }
  optAlias(): string | undefined {
    if (this.acceptKw('AS')) { const t = this.next(); if (t.t === 'id' || t.t === 'qid' || t.t === 'str') return t.v; return this.err(); }
    const t = this.peek();
    if (t.t === 'qid' || (t.t === 'id' && !RESERVED.has(t.v.toUpperCase()))) { this.i++; return t.v; }
    return undefined;
  }

  // ---- expressions ----
  expr(): Expr { return this.or(); }
  or(): Expr { let l = this.and(); while (this.acceptKw('OR')) l = { k: 'bin', op: 'or', l, r: this.and() }; return l; }
  and(): Expr { let l = this.not(); while (this.acceptKw('AND')) l = { k: 'bin', op: 'and', l, r: this.not() }; return l; }
  not(): Expr { if (this.isKw('NOT') && !this.isKw('EXISTS', 1)) { this.i++; return { k: 'not', e: this.not() }; } return this.cmp(); }
  cmp(): Expr {
    let l = this.add();
    for (;;) {
      const t = this.peek();
      if (t.t === 'op' && ['=', '<>', '!=', '<', '>', '<=', '>='].includes(t.v)) { this.i++; l = { k: 'bin', op: t.v === '!=' ? '<>' : t.v, l, r: this.add() }; continue; }
      if (this.isKw('IS')) {
        this.i++;
        const neg = this.acceptKw('NOT');
        if (this.acceptKw('NULL')) { l = { k: 'isnull', e: l, neg }; continue; }
        if (this.isKw('TRUE') || this.isKw('FALSE')) { const v = this.next().v.toUpperCase() === 'TRUE'; const eqx: Expr = { k: 'bin', op: '=', l, r: { k: 'lit', v } }; l = neg ? { k: 'not', e: eqx } : eqx; continue; }
        this.err();
      }
      let neg = false;
      if (this.isKw('NOT') && (this.isKw('IN', 1) || this.isKw('LIKE', 1) || this.isKw('ILIKE', 1) || this.isKw('BETWEEN', 1))) { this.i++; neg = true; }
      if (this.acceptKw('IN')) {
        this.expectOp('(');
        if (this.isKw('SELECT')) throw unsupported('subqueries');
        const list: Expr[] = [];
        do list.push(this.expr()); while (this.acceptOp(','));
        this.expectOp(')');
        l = { k: 'in', e: l, list, neg }; continue;
      }
      if (this.isKw('LIKE') || this.isKw('ILIKE')) { const op = this.next().v.toLowerCase(); l = { k: 'bin', op: neg ? 'not ' + op : op, l, r: this.add() }; continue; }
      if (this.acceptKw('BETWEEN')) { const lo = this.add(); this.expectKw('AND'); l = { k: 'between', e: l, lo, hi: this.add(), neg }; continue; }
      return l;
    }
  }
  add(): Expr {
    let l = this.mul();
    for (;;) {
      const t = this.peek();
      if (t.t === 'op' && (t.v === '+' || t.v === '-' || t.v === '||')) { this.i++; l = { k: 'bin', op: t.v, l, r: this.mul() }; } else return l;
    }
  }
  mul(): Expr {
    let l = this.unary();
    for (;;) {
      const t = this.peek();
      if (t.t === 'op' && (t.v === '*' || t.v === '/' || t.v === '%')) { this.i++; l = { k: 'bin', op: t.v, l, r: this.unary() }; } else return l;
    }
  }
  unary(): Expr {
    if (this.acceptOp('-')) return { k: 'neg', e: this.unary() };
    this.acceptOp('+');
    return this.postfix();
  }
  postfix(): Expr {
    let e = this.primary();
    for (;;) {
      if (this.acceptOp('::')) { const type = this.typeName(); e = { k: 'fn', name: 'cast', args: [e, { k: 'lit', v: type }] }; continue; }
      if (this.isOp('->') || this.isOp('->>')) { const op = this.next().v; e = { k: 'bin', op, l: e, r: this.primary() }; continue; }
      return e;
    }
  }
  typeName(): string {
    let t = this.ident().toLowerCase();
    if (this.isOp('(')) { while (!this.acceptOp(')')) this.i++; }
    if (t === 'double' && this.isKw('PRECISION')) this.i++;
    return t;
  }
  primary(): Expr {
    const t = this.next();
    if (t.t === 'num') return { k: 'lit', v: Number(t.v) };
    if (t.t === 'str') return { k: 'lit', v: t.v };
    if (t.t === 'op' && t.v === '(') {
      if (this.isKw('SELECT')) throw unsupported('subqueries');
      const e = this.expr(); this.expectOp(')'); return e;
    }
    if (t.t === 'op' && t.v === '*') this.err();
    if (t.t === 'id' || t.t === 'qid') {
      const up = t.t === 'id' ? t.v.toUpperCase() : '';
      if (up === 'NULL') return { k: 'lit', v: null };
      if (up === 'TRUE') return { k: 'lit', v: true };
      if (up === 'FALSE') return { k: 'lit', v: false };
      if (up === 'EXISTS') throw unsupported('subqueries');
      if (up === 'CASE') return this.caseExpr();
      if (up === 'INTERVAL') return this.interval();
      if (up === 'CAST' && this.isOp('(')) {
        this.i++; const e = this.expr(); this.expectKw('AS'); const type = this.typeName(); this.expectOp(')');
        return { k: 'fn', name: 'cast', args: [e, { k: 'lit', v: type }] };
      }
      if (up === 'EXTRACT' && this.isOp('(')) {
        this.i++; const unit = this.ident().toLowerCase(); this.expectKw('FROM'); const e = this.expr(); this.expectOp(')');
        return { k: 'fn', name: 'extract', args: [{ k: 'lit', v: unit }, e] };
      }
      if (t.t === 'id' && this.isOp('(')) return this.call(t.v.toLowerCase());
      if (up === 'CURRENT_DATE' || up === 'CURRENT_TIMESTAMP') return { k: 'fn', name: up.toLowerCase(), args: [] };
      // identifier chain
      const parts = [t.v];
      while (this.isOp('.') && (this.peek(1).t === 'id' || this.peek(1).t === 'qid')) { this.i++; parts.push(this.ident()); }
      const name = parts[parts.length - 1];
      return { k: 'col', q: parts.length > 1 ? parts[parts.length - 2] : undefined, name, idx: -1 };
    }
    this.i--; return this.err();
  }
  call(name: string): Expr {
    this.expectOp('(');
    const fn: Expr = { k: 'fn', name, args: [] };
    if (this.acceptOp(')')) return fn;
    if (this.isOp('*')) { this.i++; fn.star = true; this.expectOp(')'); return fn; }
    if (this.acceptKw('DISTINCT')) fn.distinct = true;
    do fn.args.push(this.expr()); while (this.acceptOp(','));
    if (this.isKw('ORDER') || this.isKw('SEPARATOR')) { if (this.acceptKw('SEPARATOR')) fn.args.push(this.primary()); else this.err(); }
    this.expectOp(')');
    if (this.isKw('OVER')) throw unsupported('window functions');
    return fn;
  }
  caseExpr(): Expr {
    const c: Expr = { k: 'case', whens: [] };
    if (!this.isKw('WHEN')) c.operand = this.expr();
    while (this.acceptKw('WHEN')) { const w = this.expr(); this.expectKw('THEN'); c.whens.push([w, this.expr()]); }
    if (this.acceptKw('ELSE')) c.els = this.expr();
    this.expectKw('END');
    return c;
  }
  interval(): Expr {
    let amount: number, unit: string;
    if (this.peek().t === 'str') {
      const m = /^\s*(-?\d+(?:\.\d+)?)\s*([a-z]+?)s?\s*$/i.exec(this.next().v);
      if (!m) this.err();
      amount = Number(m![1]); unit = m![2].toLowerCase();
    } else {
      amount = Number(this.next().v); unit = this.ident().toLowerCase().replace(/s$/, '');
    }
    const ms = UNIT_MS[unit];
    if (!ms) this.err();
    return { k: 'lit', v: { $interval: amount * ms } };
  }

  // ---- statements ----
  tableRef(): TableRef {
    if (this.isOp('(')) throw unsupported('subqueries');
    const first = this.ident();
    let schema: string | undefined, name = first;
    if (this.acceptOp('.')) { schema = first; name = this.ident(); }
    const alias = this.optAlias() ?? name;
    return { schema, name, alias };
  }
  select(): Sel {
    this.expectKw('SELECT');
    const s: Sel = { distinct: false, items: [], joins: [], groupBy: [], orderBy: [] };
    if (this.acceptKw('DISTINCT')) s.distinct = true; else this.acceptKw('ALL');
    do {
      const start = this.peek().pos;
      if (this.isOp('*')) { this.i++; s.items.push({ star: {}, text: '*' }); continue; }
      if ((this.peek().t === 'id' || this.peek().t === 'qid') && this.isOp('.', 1) && this.isOp('*', 2)) {
        const q = this.ident(); this.i += 2; s.items.push({ star: { q }, text: q + '.*' }); continue;
      }
      const e = this.expr();
      const end = this.toks[this.i - 1].end;
      s.items.push({ e, alias: this.optAlias(), text: this.src.slice(start, end) });
    } while (this.acceptOp(','));
    if (this.acceptKw('FROM')) {
      s.from = this.tableRef();
      for (;;) {
        let type: Join['type'] | null = null;
        if (this.acceptOp(',')) type = 'cross';
        else if (this.isKw('JOIN') || this.isKw('INNER')) { this.acceptKw('INNER'); this.expectKw('JOIN'); type = 'inner'; }
        else if (this.isKw('LEFT')) { this.i++; this.acceptKw('OUTER'); this.expectKw('JOIN'); type = 'left'; }
        else if (this.isKw('CROSS')) { this.i++; this.expectKw('JOIN'); type = 'cross'; }
        else if (this.isKw('RIGHT') || this.isKw('FULL') || this.isKw('NATURAL')) throw unsupported(this.peek().v.toUpperCase() + ' joins');
        if (!type) break;
        const ref = this.tableRef();
        let on: Expr | undefined;
        if (type !== 'cross') { if (this.isKw('USING')) throw unsupported('JOIN … USING'); this.expectKw('ON'); on = this.expr(); }
        s.joins.push({ type, ref, on });
      }
    }
    if (this.acceptKw('WHERE')) s.where = this.expr();
    if (this.acceptKw('GROUP')) { this.expectKw('BY'); do s.groupBy.push(this.expr()); while (this.acceptOp(',')); }
    if (this.acceptKw('HAVING')) s.having = this.expr();
    if (this.isKw('UNION') || this.isKw('INTERSECT') || this.isKw('EXCEPT')) throw unsupported(this.peek().v.toUpperCase());
    if (this.acceptKw('ORDER')) {
      this.expectKw('BY');
      do {
        const e = this.expr();
        const desc = this.acceptKw('DESC'); if (!desc) this.acceptKw('ASC');
        let nullsFirst: boolean | undefined;
        if (this.acceptKw('NULLS')) nullsFirst = this.acceptKw('FIRST') ? true : (this.expectKw('LAST'), false);
        s.orderBy.push({ e, desc, nullsFirst });
      } while (this.acceptOp(','));
    }
    for (;;) {
      if (this.acceptKw('LIMIT')) {
        if (this.acceptKw('ALL')) continue;
        const a = Number(this.next().v);
        if (this.acceptOp(',')) { s.offset = a; s.limit = Number(this.next().v); } else s.limit = a;
        if (isNaN(s.limit)) this.err();
      } else if (this.acceptKw('OFFSET')) { s.offset = Number(this.next().v); this.acceptKw('ROWS'); this.acceptKw('ROW'); } else break;
    }
    if (!this.atEnd()) this.err();
    return s;
  }
}

// ---------------------------------------------------------------------------------------------
// Binding and evaluation
// ---------------------------------------------------------------------------------------------
interface ScopeCol { q: string; name: string; type: string }
let D: Dialect = 'postgres';

function children(e: Expr): Expr[] {
  switch (e.k) {
    case 'fn': return e.args;
    case 'bin': return [e.l, e.r];
    case 'not': case 'neg': case 'isnull': return [e.e];
    case 'in': return [e.e, ...e.list];
    case 'between': return [e.e, e.lo, e.hi];
    case 'case': return [...(e.operand ? [e.operand] : []), ...e.whens.flat(), ...(e.els ? [e.els] : [])];
    default: return [];
  }
}
const containsAgg = (e: Expr): boolean => (e.k === 'fn' && AGGS.has(e.name)) || children(e).some(containsAgg);

function bind(e: Expr, scope: ScopeCol[]): void {
  if (e.k === 'col') {
    const lname = e.name.toLowerCase(), lq = e.q?.toLowerCase();
    const hits: number[] = [];
    scope.forEach((c, i) => { if (c.name.toLowerCase() === lname && (!lq || c.q.toLowerCase() === lq)) hits.push(i); });
    if (!hits.length) throw errNoColumn(D, e.q ? `${e.q}.${e.name}` : e.name);
    if (hits.length > 1 && !lq) throw new BackendError('query', D === 'postgres' ? `column reference "${e.name}" is ambiguous` : `Column '${e.name}' in field list is ambiguous`);
    e.idx = hits[0];
    return;
  }
  for (const c of children(e)) bind(c, scope);
}

const DATE_RE = /^\d{4}-\d\d-\d\d/;
const toMs = (s: string): number => Date.parse(s.length === 10 ? s + 'T00:00:00Z' : s.includes('T') ? (/[Zz]|[+-]\d\d:?\d\d$/.test(s) ? s : s + 'Z') : s.replace(' ', 'T') + 'Z');
const fmtLike = (orig: string, ms: number): string => (orig.length === 10 ? isoDate(ms) : orig.includes('T') ? iso(ms) : mysqlDate(ms));

function truthy(v: Value): boolean { return v === true || (typeof v === 'number' && v !== 0 && D !== 'postgres'); }
const isInterval = (v: Value): v is { $interval: number } => isObj(v) && typeof v.$interval === 'number';

function likeRe(pat: string, ci: boolean): RegExp {
  let re = '';
  for (const ch of pat) re += ch === '%' ? '.*' : ch === '_' ? '.' : ch.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp('^' + re + '$', 's' + (ci ? 'i' : ''));
}

function arith(op: string, a: Value, b: Value): Value {
  if (a === null || b === null) return null;
  if (typeof a === 'string' && DATE_RE.test(a) && isInterval(b) && (op === '+' || op === '-')) return fmtLike(a, toMs(a) + (op === '+' ? 1 : -1) * b.$interval);
  if (typeof a === 'string' && DATE_RE.test(a) && typeof b === 'string' && DATE_RE.test(b) && op === '-') return Math.round((toMs(a) - toMs(b)) / DAY);
  const x = toNum(a), y = toNum(b);
  const bothInt = Number.isInteger(x) && Number.isInteger(y) && typeof a === 'number' && typeof b === 'number';
  let r: number;
  switch (op) {
    case '+': r = x + y; break;
    case '-': r = x - y; break;
    case '*': r = x * y; break;
    case '/': if (y === 0) { if (D === 'postgres') throw new BackendError('query', 'division by zero'); return null; } r = x / y; if (bothInt && D !== 'mysql') r = Math.trunc(r); break;
    default: if (y === 0) return null; r = x % y;
  }
  // numeric (string) in -> numeric (string) out
  if ((typeof a === 'string' || typeof b === 'string') && op !== '/') return r.toFixed(2);
  return Math.round(r * 1e9) / 1e9;
}

function jsonGet(v: Value, key: Value, text: boolean): Value {
  let doc: Value = v;
  if (typeof doc === 'string') { try { doc = JSON.parse(doc) as Value; } catch { return null; } }
  let out: Value | undefined;
  if (Array.isArray(doc) && typeof key === 'number') out = doc[key];
  else if (isObj(doc) && typeof key === 'string') out = doc[key];
  if (out === undefined || out === null) return null;
  return text && typeof out === 'object' ? JSON.stringify(out) : text ? String(out) : out;
}

function truncDate(unit: string, s: string): string {
  const ms = toMs(s), d = new Date(ms);
  let out: number;
  switch (unit) {
    case 'year': out = Date.UTC(d.getUTCFullYear(), 0, 1); break;
    case 'month': out = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1); break;
    case 'week': { const dow = (d.getUTCDay() + 6) % 7; out = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() - dow); break; }
    case 'day': out = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()); break;
    case 'hour': out = Math.floor(ms / 3_600_000) * 3_600_000; break;
    default: out = ms;
  }
  return fmtLike(s, out);
}

function fmtDate(s: string, fmt: string): string {
  const d = new Date(toMs(s)), p = (n: number, w = 2): string => String(n).padStart(w, '0');
  const f = fmt.replace(/YYYY/g, '%Y').replace(/HH24/g, '%H').replace(/MM/g, '%m').replace(/DD/g, '%d').replace(/MI/g, '%M').replace(/SS/g, '%S');
  return f.replace(/%([YmdHMSy])/g, (_m, c: string) => ({ Y: p(d.getUTCFullYear(), 4), y: p(d.getUTCFullYear() % 100), m: p(d.getUTCMonth() + 1), d: p(d.getUTCDate()), H: p(d.getUTCHours()), M: p(d.getUTCMinutes()), S: p(d.getUTCSeconds()) })[c] ?? '');
}

function castTo(v: Value, type: string): Value {
  if (v === null) return null;
  if (/^(int|integer|bigint|smallint|signed|unsigned)/.test(type)) return Math.trunc(toNum(v));
  if (/^(numeric|decimal)/.test(type)) return toNum(v).toFixed(2);
  if (/^(float|double|real)/.test(type)) return toNum(v);
  if (/^(text|varchar|char|string)/.test(type)) return typeof v === 'string' ? v : typeof v === 'object' ? JSON.stringify(v) : String(v);
  if (/^bool/.test(type)) return typeof v === 'string' ? /^(t|true|1|yes)$/i.test(v) : Boolean(v);
  if (/^(date|timestamp|timestamptz|datetime)/.test(type)) return typeof v === 'string' ? (type === 'date' ? v.slice(0, 10) : v) : v;
  if (/^json/.test(type)) { if (typeof v === 'string') { try { return JSON.parse(v) as Value; } catch { return v; } } return v; }
  return v;
}

function ev(e: Expr, row: Row, grp?: Row[]): Value {
  switch (e.k) {
    case 'lit': return e.v;
    case 'col': return row[e.idx] ?? null;
    case 'neg': { const v = ev(e.e, row, grp); return v === null ? null : -toNum(v); }
    case 'not': { const v = ev(e.e, row, grp); return v === null ? null : !truthy(v); }
    case 'isnull': { const v = ev(e.e, row, grp); return e.neg ? v !== null : v === null; }
    case 'between': {
      const v = ev(e.e, row, grp), lo = ev(e.lo, row, grp), hi = ev(e.hi, row, grp);
      if (v === null || lo === null || hi === null) return null;
      const r = cmp(v, lo) >= 0 && cmp(v, hi) <= 0;
      return e.neg ? !r : r;
    }
    case 'in': {
      const v = ev(e.e, row, grp);
      if (v === null) return null;
      let sawNull = false, hit = false;
      for (const x of e.list) { const w = ev(x, row, grp); if (w === null) sawNull = true; else if (eq(v, w)) { hit = true; break; } }
      if (hit) return !e.neg;
      return sawNull ? null : e.neg;
    }
    case 'case': {
      const base = e.operand ? ev(e.operand, row, grp) : undefined;
      for (const [w, t] of e.whens) {
        const wv = ev(w, row, grp);
        if (base !== undefined ? wv !== null && base !== null && eq(base, wv) : truthy(wv)) return ev(t, row, grp);
      }
      return e.els ? ev(e.els, row, grp) : null;
    }
    case 'bin': return evBin(e, row, grp);
    case 'fn': return evFn(e, row, grp);
  }
}

function evBin(e: Extract<Expr, { k: 'bin' }>, row: Row, grp?: Row[]): Value {
  const op = e.op;
  if (op === 'and') {
    const a = ev(e.l, row, grp);
    if (a !== null && !truthy(a)) return false;
    const b = ev(e.r, row, grp);
    if (b !== null && !truthy(b)) return false;
    return a === null || b === null ? null : true;
  }
  if (op === 'or') {
    const a = ev(e.l, row, grp);
    if (a !== null && truthy(a)) return true;
    const b = ev(e.r, row, grp);
    if (b !== null && truthy(b)) return true;
    return a === null || b === null ? null : false;
  }
  const a = ev(e.l, row, grp), b = ev(e.r, row, grp);
  if (op === '->' || op === '->>') return a === null ? null : jsonGet(a, b, op === '->>');
  if (a === null || b === null) return null;
  switch (op) {
    case '=': return eq(a, b);
    case '<>': return !eq(a, b);
    case '<': return cmp(a, b) < 0;
    case '>': return cmp(a, b) > 0;
    case '<=': return cmp(a, b) <= 0;
    case '>=': return cmp(a, b) >= 0;
    case '||': return (typeof a === 'string' ? a : JSON.stringify(a)) + (typeof b === 'string' ? b : JSON.stringify(b));
    case 'like': case 'ilike': case 'not like': case 'not ilike': {
      const ci = op.endsWith('ilike') || D !== 'postgres';
      const re = e.re ?? (e.r.k === 'lit' ? (e.re = likeRe(String(b), ci)) : likeRe(String(b), ci));
      const m = re.test(typeof a === 'string' ? a : JSON.stringify(a));
      return op.startsWith('not') ? !m : m;
    }
    default: return arith(op, a, b);
  }
}

function aggregate(e: Extract<Expr, { k: 'fn' }>, grp: Row[]): Value {
  if (e.name === 'count' && e.star) return grp.length;
  if (!e.args.length) throw new BackendError('query', `function ${e.name}() requires an argument`);
  let vals = grp.map((r) => ev(e.args[0], r)).filter((v) => v !== null);
  if (e.distinct) { const seen = new Set<string>(); vals = vals.filter((v) => { const k = JSON.stringify(v); if (seen.has(k)) return false; seen.add(k); return true; }); }
  switch (e.name) {
    case 'count': return vals.length;
    case 'sum': case 'avg': {
      if (!vals.length) return null;
      const total = vals.reduce<number>((s, v) => s + toNum(v), 0);
      const isStr = typeof vals[0] === 'string';
      if (e.name === 'sum') return isStr ? total.toFixed(2) : Math.round(total * 1e6) / 1e6;
      return isStr ? (total / vals.length).toFixed(4) : Math.round((total / vals.length) * 1e4) / 1e4;
    }
    case 'min': return vals.length ? vals.reduce((a, b) => (cmp(b, a) < 0 ? b : a)) : null;
    case 'max': return vals.length ? vals.reduce((a, b) => (cmp(b, a) > 0 ? b : a)) : null;
    case 'array_agg': return vals;
    default: { // string_agg / group_concat
      if (!vals.length) return null;
      const sepE = e.args[1];
      const sep = sepE ? String(ev(sepE, [], undefined) ?? ',') : ',';
      return vals.map((v) => (typeof v === 'string' ? v : JSON.stringify(v))).join(sep);
    }
  }
}

function evFn(e: Extract<Expr, { k: 'fn' }>, row: Row, grp?: Row[]): Value {
  const n = e.name;
  if (AGGS.has(n)) {
    if (!grp) throw new BackendError('query', D === 'postgres' ? `aggregate functions are not allowed in WHERE` : 'Invalid use of group function');
    return aggregate(e, grp);
  }
  const a = e.args.map((x) => ev(x, row, grp));
  const s = (i: number): string | null => (a[i] === null || a[i] === undefined ? null : typeof a[i] === 'string' ? (a[i] as string) : JSON.stringify(a[i]));
  switch (n) {
    case 'now': case 'current_timestamp': return D === 'postgres' ? iso(REF_NOW) : mysqlDate(REF_NOW);
    case 'current_date': return isoDate(REF_NOW);
    case 'version': return D === 'postgres' ? 'PostgreSQL 16.3 (demo) on x86_64-pc-linux-gnu' : D === 'mysql' ? '8.0.36-demo' : '3.45.1';
    case 'sqlite_version': return '3.45.1';
    case 'current_database': case 'database': return D === 'mysql' ? 'shop' : 'acme';
    case 'pg_sleep': case 'sleep': return null;
    case 'random': return Math.random();
    case 'rand': return Math.random();
    case 'lower': case 'lcase': return s(0)?.toLowerCase() ?? null;
    case 'upper': case 'ucase': return s(0)?.toUpperCase() ?? null;
    case 'length': case 'char_length': case 'len': return s(0)?.length ?? null;
    case 'trim': return s(0)?.trim() ?? null;
    case 'substr': case 'substring': { const x = s(0); if (x === null) return null; const from = Math.max(1, toNum(a[1])); return a[2] != null ? x.substr(from - 1, toNum(a[2])) : x.slice(from - 1); }
    case 'left': return s(0)?.slice(0, toNum(a[1])) ?? null;
    case 'right': return s(0)?.slice(-toNum(a[1])) ?? null;
    case 'replace': return s(0) === null ? null : s(0)!.split(s(1) ?? '').join(s(2) ?? '');
    case 'concat': return a.map((v) => (v === null ? '' : typeof v === 'string' ? v : JSON.stringify(v))).join('');
    case 'coalesce': case 'ifnull': case 'isnull': return a.find((v) => v !== null) ?? null;
    case 'nullif': return a[0] !== null && a[1] !== null && eq(a[0], a[1]) ? null : a[0];
    case 'greatest': return a.filter((v) => v !== null).reduce<Value>((x, y) => (x === null || cmp(y, x) > 0 ? y : x), null);
    case 'least': return a.filter((v) => v !== null).reduce<Value>((x, y) => (x === null || cmp(y, x) < 0 ? y : x), null);
    case 'abs': return a[0] === null ? null : typeof a[0] === 'string' ? Math.abs(toNum(a[0])).toFixed(2) : Math.abs(toNum(a[0]));
    case 'floor': return a[0] === null ? null : Math.floor(toNum(a[0]));
    case 'ceil': case 'ceiling': return a[0] === null ? null : Math.ceil(toNum(a[0]));
    case 'sqrt': return a[0] === null ? null : Math.sqrt(toNum(a[0]));
    case 'power': case 'pow': return a[0] === null || a[1] === null ? null : Math.pow(toNum(a[0]), toNum(a[1]));
    case 'round': {
      if (a[0] === null) return null;
      const digits = a[1] == null ? 0 : toNum(a[1]), x = toNum(a[0]);
      const r = Math.round(x * 10 ** digits) / 10 ** digits;
      return typeof a[0] === 'string' ? r.toFixed(Math.max(digits, 0)) : r;
    }
    case 'cast': return castTo(a[0], String(a[1]));
    case 'date_trunc': return typeof a[1] === 'string' ? truncDate(String(a[0]).toLowerCase(), a[1]) : null;
    case 'date': return typeof a[0] === 'string' ? a[0].slice(0, 10) : null;
    case 'to_char': return typeof a[0] === 'string' ? fmtDate(a[0], String(a[1])) : null;
    case 'strftime': return typeof a[1] === 'string' ? fmtDate(a[1], String(a[0])) : null;
    case 'date_format': return typeof a[0] === 'string' ? fmtDate(a[0], String(a[1])) : null;
    case 'year': case 'month': case 'day': case 'hour': return typeof a[0] === 'string' ? Number(fmtDate(a[0], n === 'year' ? '%Y' : n === 'month' ? '%m' : n === 'day' ? '%d' : '%H')) : null;
    case 'extract': return typeof a[1] === 'string' ? Number(fmtDate(a[1], ({ year: '%Y', month: '%m', day: '%d', hour: '%H', minute: '%M' } as Record<string, string>)[String(a[0])] ?? '%Y')) : null;
    case 'json_extract': return a[0] === null ? null : jsonGet(a[0], String(a[1]).replace(/^\$\./, ''), false);
    default: throw new BackendError('query', D === 'postgres' ? `function ${n}() does not exist` : D === 'mysql' ? `FUNCTION ${n} does not exist` : `no such function: ${n}`);
  }
}

// ---------------------------------------------------------------------------------------------
// Tables: resolution, virtual tables, constraints
// ---------------------------------------------------------------------------------------------
const col = (name: string, dataType = 'text'): ColumnInfo => ({ name, dataType, nullable: true, isPrimaryKey: false });
function virtual(schema: string, name: string, columns: ColumnInfo[], rows: Row[]): MTable {
  return { schema, name, kind: 'table', columns, indexes: [], count: rows.length, rows, nextId: 1 };
}

export function allTables(db: SqlDb): MTable[] { return [...db.schemas.values()].flat(); }

export function findTable(db: SqlDb, schema: string | undefined, name: string): MTable | undefined {
  const ln = name.toLowerCase(), ls = schema?.toLowerCase();
  if (ls === 'information_schema' || (ls === 'main' && ln === 'sqlite_master') || ln === 'sqlite_master') {
    if (ln === 'tables') return virtual('information_schema', 'tables', [col('table_schema'), col('table_name'), col('table_type')],
      allTables(db).map((t) => [t.schema, t.name, t.kind === 'table' ? 'BASE TABLE' : 'VIEW']));
    if (ln === 'columns') return virtual('information_schema', 'columns', [col('table_schema'), col('table_name'), col('column_name'), col('data_type'), col('is_nullable'), col('ordinal_position', 'integer')],
      allTables(db).flatMap((t) => t.columns.map((c, i): Row => [t.schema, t.name, c.name, c.dataType, c.nullable ? 'YES' : 'NO', i + 1])));
    if (ln === 'sqlite_master') return virtual('main', 'sqlite_master', [col('type'), col('name'), col('tbl_name'), col('sql')],
      allTables(db).map((t) => [t.kind === 'table' ? 'table' : 'view', t.name, t.name, `CREATE TABLE ${t.name} (…)`]));
  }
  if (ls !== undefined && !db.flat || (ls !== undefined && db.flat && ls !== 'main')) {
    return db.schemas.get([...db.schemas.keys()].find((k) => k.toLowerCase() === ls) ?? '')?.find((t) => t.name.toLowerCase() === ln);
  }
  const order = [db.defaultSchema, ...[...db.schemas.keys()].filter((k) => k !== db.defaultSchema)];
  for (const s of order) { const t = db.schemas.get(s)?.find((x) => x.name.toLowerCase() === ln); if (t) return t; }
  return undefined;
}

export function tableRows(db: SqlDb, t: MTable): Row[] {
  if (!t.viewQuery) return rowsOf(t);
  if (t.kind === 'materialized_view' && t.rows) return t.rows;
  const prev = D;
  const rows = runSelectText(db, t.viewQuery, Number.MAX_SAFE_INTEGER).rows as Row[];
  D = prev;
  if (t.kind === 'materialized_view') { t.rows = rows; t.count = rows.length; }
  return rows;
}

const needTable = (db: SqlDb, ref: { schema?: string; name: string }): MTable => {
  const t = findTable(db, ref.schema, ref.name);
  if (!t) throw errNoTable(db.dialect, ref.name, ref.schema);
  return t;
};
const needBase = (db: SqlDb, ref: { schema?: string; name: string }): MTable => {
  const t = needTable(db, ref);
  if (t.kind !== 'table' || t.schema === 'information_schema') throw new BackendError('query', `cannot modify ${t.kind === 'table' ? 'system table' : 'view'} "${t.name}"`);
  return t;
};

function constraintError(d: Dialect, kind: 'null' | 'unique', t: MTable, columns: string[], indexName: string, values: Value[]): BackendError {
  if (kind === 'null') {
    return new BackendError('query', d === 'postgres' ? `null value in column "${columns[0]}" of relation "${t.name}" violates not-null constraint`
      : d === 'mysql' ? `Column '${columns[0]}' cannot be null` : `NOT NULL constraint failed: ${t.name}.${columns[0]}`);
  }
  return new BackendError('query', d === 'postgres' ? `duplicate key value violates unique constraint "${indexName}"`
    : d === 'mysql' ? `Duplicate entry '${values.join('-')}' for key '${t.name}.${indexName}'` : `UNIQUE constraint failed: ${columns.map((c) => t.name + '.' + c).join(', ')}`);
}

/** Validates NOT NULL and uniqueness of a row about to be stored (excluding the row being replaced). */
export function checkRow(db: SqlDb, t: MTable, row: Row, replacing?: Row): void {
  t.columns.forEach((c, i) => { if (row[i] === null && !c.nullable) throw constraintError(db.dialect, 'null', t, [c.name], '', []); });
  const rows = tableRows(db, t);
  for (const ix of t.indexes) {
    if (!ix.unique) continue;
    const idxs = ix.columns.map((cn) => t.columns.findIndex((c) => c.name === cn));
    if (idxs.some((i) => row[i] === null)) continue;
    for (const other of rows) {
      if (other === replacing || other === row) continue;
      if (idxs.every((i) => eq(other[i] as Value, row[i]))) throw constraintError(db.dialect, 'unique', t, ix.columns, ix.name, idxs.map((i) => row[i]));
    }
  }
}

function defaultValue(db: SqlDb, t: MTable, c: ColumnInfo): Value {
  if (t.serial === c.name) return t.nextId++;
  if (c.defaultValue == null) return null;
  try {
    const p = new Parser(tokenize(c.defaultValue, db.dialect), c.defaultValue, db.dialect);
    const prev = D; D = db.dialect;
    try { return coerce(db.dialect, c, ev(p.expr(), [])); } finally { D = prev; }
  } catch { return null; }
}

/** Builds a full row from a column->value map, applying defaults and coercion. */
export function buildRow(db: SqlDb, t: MTable, values: Record<string, Value>): Row {
  for (const k of Object.keys(values)) if (!t.columns.some((c) => c.name.toLowerCase() === k.toLowerCase())) throw errNoColumn(db.dialect, k);
  const row = t.columns.map((c) => {
    const key = Object.keys(values).find((k) => k.toLowerCase() === c.name.toLowerCase());
    if (key === undefined || (values[key] === null && t.serial === c.name)) return defaultValue(db, t, c);
    const v = coerce(db.dialect, c, values[key]);
    if (t.serial === c.name && typeof v === 'number' && v >= t.nextId) t.nextId = v + 1;
    return v;
  });
  checkRow(db, t, row);
  return row;
}

// ---------------------------------------------------------------------------------------------
// SELECT execution
// ---------------------------------------------------------------------------------------------
interface Source { scope: ScopeCol[]; rows: Row[] }

function sourceOf(db: SqlDb, ref: TableRef): Source {
  const t = needTable(db, ref);
  return { scope: t.columns.map((c) => ({ q: ref.alias, name: c.name, type: c.dataType })), rows: tableRows(db, t) };
}

const keyOf = (v: Value): string => (typeof v === 'number' ? String(v) : typeof v === 'string' ? v : JSON.stringify(v));

function conjuncts(e: Expr): Expr[] { return e.k === 'bin' && e.op === 'and' ? [...conjuncts(e.l), ...conjuncts(e.r)] : [e]; }

function joinRows(left: Source, right: Source, j: Join): Source {
  const scope = [...left.scope, ...right.scope];
  const lw = left.scope.length;
  if (j.on) bind(j.on, scope);
  const nulls = new Array<Value>(right.scope.length).fill(null);
  const rows: Row[] = [];
  let hashL = -1, hashR = -1;
  let residual: Expr[] = j.on ? conjuncts(j.on) : [];
  if (j.on) {
    const k = residual.findIndex((c) => c.k === 'bin' && c.op === '=' && c.l.k === 'col' && c.r.k === 'col' && (c.l.idx < lw) !== (c.r.idx < lw));
    if (k >= 0) {
      const c = residual[k] as Extract<Expr, { k: 'bin' }>;
      const a = (c.l as Extract<Expr, { k: 'col' }>).idx, b = (c.r as Extract<Expr, { k: 'col' }>).idx;
      hashL = a < lw ? a : b; hashR = (a < lw ? b : a) - lw;
      residual = residual.filter((_x, i) => i !== k);
    }
  }
  const test = (row: Row): boolean => residual.every((c) => truthy(ev(c, row)));
  if (hashL >= 0) {
    const map = new Map<string, Row[]>();
    for (const r of right.rows) { const v = r[hashR]; if (v === null) continue; const k = keyOf(v); const arr = map.get(k); if (arr) arr.push(r); else map.set(k, [r]); }
    for (const l of left.rows) {
      const v = l[hashL];
      let matched = false;
      if (v !== null) for (const r of map.get(keyOf(v)) ?? []) { const row = l.concat(r); if (test(row)) { rows.push(row); matched = true; } }
      if (!matched && j.type === 'left') rows.push(l.concat(nulls));
    }
  } else {
    for (const l of left.rows) {
      let matched = false;
      for (const r of right.rows) { const row = l.concat(r); if (!j.on || test(row)) { rows.push(row); matched = true; } }
      if (!matched && j.type === 'left') rows.push(l.concat(nulls));
    }
  }
  return { scope, rows };
}

function typeOfValue(v: Value): string {
  return typeof v === 'number' ? (Number.isInteger(v) ? 'integer' : 'double precision') : typeof v === 'boolean' ? 'boolean' : typeof v === 'string' ? 'text' : v === null ? 'text' : 'jsonb';
}
function staticType(e: Expr, scope: ScopeCol[]): string | null {
  if (e.k === 'col') return scope[e.idx]?.type ?? null;
  if (e.k === 'fn') {
    if (e.name === 'count') return 'bigint';
    if (e.name === 'avg') return 'numeric';
    if (['sum', 'min', 'max', 'round', 'abs', 'coalesce'].includes(e.name)) return e.args[0] ? staticType(e.args[0], scope) : null;
    if (e.name === 'date_trunc') return 'timestamp';
    if (['lower', 'upper', 'concat', 'substr', 'to_char'].includes(e.name)) return 'text';
  }
  return null;
}

function compare(a: Value, b: Value, desc: boolean, nullsFirst?: boolean): number {
  if (a === null || b === null) {
    if (a === b) return 0;
    const nullFirst = nullsFirst ?? desc; // postgres: NULLs are "largest"
    return (a === null ? -1 : 1) * (nullFirst ? 1 : -1);
  }
  return desc ? cmp(b, a) : cmp(a, b);
}

function runSelect(db: SqlDb, s: Sel, limit: number, src: string): QueryResult {
  const t0 = performance.now();
  // sources
  let source: Source = s.from ? sourceOf(db, s.from) : { scope: [], rows: [[]] };
  for (const j of s.joins) source = joinRows(source, sourceOf(db, j.ref), j);
  const scope = source.scope;

  // expand stars, bind items
  const items: { e: Expr; name: string; text: string; alias?: string }[] = [];
  for (const it of s.items) {
    if (it.star) {
      const cols = scope.map((c, i) => ({ c, i })).filter(({ c }) => !it.star!.q || c.q.toLowerCase() === it.star!.q.toLowerCase());
      if (!cols.length) throw it.star.q ? errNoTable(db.dialect, it.star.q) : syntaxError('*', db.dialect);
      for (const { c, i } of cols) items.push({ e: { k: 'col', q: c.q, name: c.name, idx: i }, name: c.name, text: c.name });
    } else {
      const e = it.e!;
      bind(e, scope);
      const name = it.alias ?? (e.k === 'col' ? e.name : e.k === 'fn' && db.dialect === 'postgres' ? e.name : db.dialect === 'postgres' ? '?column?' : it.text);
      items.push({ e, name, text: it.text, alias: it.alias });
    }
  }

  if (s.where) { bind(s.where, scope); }
  const where = s.where;
  let rows = where ? source.rows.filter((r) => truthy(ev(where, r))) : source.rows;

  // GROUP BY / aggregate resolution
  const resolveGroup = (e: Expr): Expr => {
    if (e.k === 'lit' && typeof e.v === 'number') { const it = items[e.v - 1]; if (!it) throw new BackendError('query', `GROUP BY position ${e.v} is not in select list`); return it.e; }
    if (e.k === 'col' && !e.q) {
      try { bind(e, scope); return e; } catch (err) {
        const it = items.find((x) => x.alias?.toLowerCase() === e.name.toLowerCase());
        if (it) return it.e;
        throw err;
      }
    }
    bind(e, scope); return e;
  };
  const groupExprs = s.groupBy.map(resolveGroup);
  if (s.having) bind(s.having, scope);
  const aggregated = groupExprs.length > 0 || items.some((i) => containsAgg(i.e)) || (s.having && containsAgg(s.having)) || s.orderBy.some((o) => containsAgg(o.e));

  // ORDER BY resolution: output alias / ordinal, else source expression
  type OrderKey = { out: number } | { e: Expr };
  const orderKeys: OrderKey[] = s.orderBy.map((o) => {
    const e = o.e;
    if (e.k === 'lit' && typeof e.v === 'number') { if (!items[e.v - 1]) throw new BackendError('query', `ORDER BY position ${e.v} is not in select list`); return { out: e.v - 1 }; }
    if (e.k === 'col' && !e.q) {
      const k = items.findIndex((x) => x.alias?.toLowerCase() === e.name.toLowerCase());
      if (k >= 0) return { out: k };
      const k2 = items.findIndex((x) => x.e.k === 'col' && x.e.name.toLowerCase() === e.name.toLowerCase());
      if (k2 >= 0 && items[k2].alias === undefined) return { out: k2 };
    }
    bind(e, scope);
    return { e };
  });

  interface Out { row: Row; keys: Value[] }
  const outs: Out[] = [];
  const emit = (rep: Row, grp?: Row[]): void => {
    const row = items.map((i) => ev(i.e, rep, grp));
    const keys = orderKeys.map((k) => ('out' in k ? row[k.out] : ev(k.e, rep, grp)));
    outs.push({ row, keys });
  };
  if (aggregated) {
    const groups = new Map<string, Row[]>();
    if (!groupExprs.length) groups.set('', rows);
    else for (const r of rows) { const k = JSON.stringify(groupExprs.map((g) => ev(g, r))); const a = groups.get(k); if (a) a.push(r); else groups.set(k, [r]); }
    for (const grp of groups.values()) {
      const rep = grp[0] ?? [];
      if (s.having && !truthy(ev(s.having, rep, grp))) continue;
      emit(rep, grp);
    }
  } else {
    if (s.having) throw new BackendError('query', 'HAVING requires GROUP BY or aggregate functions');
    for (const r of rows) emit(r);
  }

  let result = outs;
  if (s.distinct) { const seen = new Set<string>(); result = result.filter((o) => { const k = JSON.stringify(o.row); if (seen.has(k)) return false; seen.add(k); return true; }); }
  if (s.orderBy.length) {
    result = result.slice().sort((a, b) => {
      for (let i = 0; i < s.orderBy.length; i++) { const c = compare(a.keys[i], b.keys[i], s.orderBy[i].desc, s.orderBy[i].nullsFirst); if (c) return c; }
      return 0;
    });
  }
  const off = s.offset ?? 0;
  if (off || s.limit !== undefined) result = result.slice(off, s.limit !== undefined ? off + s.limit : undefined);
  const truncated = result.length > limit;
  const finalRows = (truncated ? result.slice(0, limit) : result).map((o) => o.row);

  const columns: ResultColumn[] = items.map((i, k) => ({
    name: i.name,
    dataType: staticType(i.e, scope) ?? typeOfValue(finalRows.find((r) => r[k] !== null)?.[k] ?? null),
  }));
  return { columns, rows: finalRows, durationMs: Math.round((performance.now() - t0) * 10) / 10, truncated, statement: src };
}

function runSelectText(db: SqlDb, text: string, limit: number): QueryResult {
  D = db.dialect;
  const p = new Parser(tokenize(text, db.dialect), text, db.dialect);
  return runSelect(db, p.select(), limit, text);
}

// ---------------------------------------------------------------------------------------------
// Other statements
// ---------------------------------------------------------------------------------------------
const emptyResult = (statement: string, rowsAffected: number | null, notices?: string[]): QueryResult =>
  ({ columns: [], rows: [], rowsAffected, durationMs: 0, truncated: false, statement, notices });

function tableList(db: SqlDb, p: Parser, text: string): QueryResult {
  let schema: string | undefined;
  if (p.acceptKw('FROM') || p.acceptKw('IN')) schema = p.ident();
  const schemas = schema ? [schema] : db.dialect === 'postgres' ? [...db.schemas.keys()] : [db.defaultSchema];
  const rows: Row[] = [];
  for (const s of schemas) {
    const list = [...db.schemas.entries()].find(([k]) => k.toLowerCase() === s.toLowerCase())?.[1];
    if (!list) throw new BackendError('query', db.dialect === 'mysql' ? `Unknown database '${s}'` : `schema "${s}" does not exist`);
    for (const t of list) rows.push(db.dialect === 'postgres' ? [t.schema, t.name, t.kind === 'table' ? 'table' : 'view'] : [t.name]);
  }
  const columns = db.dialect === 'postgres' ? ['schema', 'name', 'type'] : [`Tables_in_${schema ?? db.defaultSchema}`];
  return { columns: columns.map((name) => ({ name, dataType: 'text' })), rows, durationMs: 0, truncated: false, statement: text };
}

function describeTable(db: SqlDb, ref: { schema?: string; name: string }, text: string): QueryResult {
  const t = needTable(db, ref);
  const rows = t.columns.map((c): Row => [c.name, c.dataType, c.nullable ? 'YES' : 'NO', c.isPrimaryKey ? 'PRI' : '', c.defaultValue ?? null]);
  return { columns: ['Field', 'Type', 'Null', 'Key', 'Default'].map((name) => ({ name, dataType: 'text' })), rows, durationMs: 0, truncated: false, statement: text };
}

function compileWhere(db: SqlDb, p: Parser, t: MTable): ((row: Row) => boolean) | null {
  if (!p.acceptKw('WHERE')) return null;
  const e = p.expr();
  bind(e, t.columns.map((c) => ({ q: t.name, name: c.name, type: c.dataType })));
  return (row) => truthy(ev(e, row));
}

/** Parse a bare WHERE fragment (used by the grid's raw filter). */
export function compileRawWhere(db: SqlDb, t: MTable, fragment: string): (row: Row) => boolean {
  D = db.dialect;
  const p = new Parser(tokenize(fragment, db.dialect), fragment, db.dialect);
  const e = p.expr();
  if (!p.atEnd()) p.err();
  bind(e, t.columns.map((c) => ({ q: t.name, name: c.name, type: c.dataType })));
  return (row) => truthy(ev(e, row));
}

function runInsert(db: SqlDb, p: Parser, text: string): QueryResult {
  p.expectKw('INSERT'); p.acceptKw('INTO');
  const ref = p.tableRef();
  const t = needBase(db, ref);
  let cols = t.columns.map((c) => c.name);
  if (p.acceptOp('(')) { cols = []; do cols.push(p.ident()); while (p.acceptOp(',')); p.expectOp(')'); }
  if (p.isKw('SELECT')) throw unsupported('INSERT … SELECT');
  p.expectKw('VALUES');
  const tuples: Value[][] = [];
  do {
    p.expectOp('(');
    const vals: Value[] = [];
    do vals.push(p.isKw('DEFAULT') ? (p.i++, null) : ev(p.expr(), [])); while (p.acceptOp(','));
    p.expectOp(')');
    if (vals.length !== cols.length) throw new BackendError('query', db.dialect === 'postgres' ? 'INSERT has more expressions than target columns' : `Column count doesn't match value count at row ${tuples.length + 1}`);
    tuples.push(vals);
  } while (p.acceptOp(','));
  if (p.isKw('RETURNING')) throw unsupported('RETURNING');
  if (!p.atEnd()) p.err();
  const rows = tableRows(db, t);
  const before = rows.length, nextId = t.nextId;
  try {
    for (const vals of tuples) {
      const row = buildRow(db, t, Object.fromEntries(cols.map((c, i) => [c, vals[i]])));
      rows.push(row);
    }
  } catch (err) { rows.length = before; t.nextId = nextId; throw err; }
  return emptyResult(text, tuples.length);
}

function runUpdate(db: SqlDb, p: Parser, text: string): QueryResult {
  p.expectKw('UPDATE');
  const ref = p.tableRef();
  const t = needBase(db, ref);
  p.expectKw('SET');
  const scope = t.columns.map((c) => ({ q: ref.alias, name: c.name, type: c.dataType }));
  const sets: { idx: number; e: Expr }[] = [];
  do {
    const name = p.ident();
    const idx = t.columns.findIndex((c) => c.name.toLowerCase() === name.toLowerCase());
    if (idx < 0) throw errNoColumn(db.dialect, name);
    p.expectOp('=');
    const e = p.expr(); bind(e, scope);
    sets.push({ idx, e });
  } while (p.acceptOp(','));
  const where = (() => { if (!p.acceptKw('WHERE')) return null; const e = p.expr(); bind(e, scope); return e; })();
  if (!p.atEnd()) p.err();
  const rows = tableRows(db, t);
  const updates: [number, Row][] = [];
  rows.forEach((row, i) => {
    if (where && !truthy(ev(where, row))) return;
    const next = row.slice();
    for (const s of sets) next[s.idx] = coerce(db.dialect, t.columns[s.idx], ev(s.e, row));
    updates.push([i, next]);
  });
  for (const [i, next] of updates) checkRow(db, t, next, rows[i]);
  for (const [i, next] of updates) rows[i] = next;
  return emptyResult(text, updates.length);
}

function runDelete(db: SqlDb, p: Parser, text: string): QueryResult {
  p.expectKw('DELETE'); p.expectKw('FROM');
  const ref = p.tableRef();
  const t = needBase(db, ref);
  const scope = t.columns.map((c) => ({ q: ref.alias, name: c.name, type: c.dataType }));
  let where: Expr | null = null;
  if (p.acceptKw('WHERE')) { where = p.expr(); bind(where, scope); }
  if (!p.atEnd()) p.err();
  const rows = tableRows(db, t);
  const keep = where ? rows.filter((r) => !truthy(ev(where!, r))) : [];
  const removed = rows.length - keep.length;
  t.rows = keep;
  return emptyResult(text, removed);
}

function runOne(db: SqlDb, text: string, limit: number): QueryResult {
  const d = db.dialect;
  D = d;
  const toks = tokenize(text, d);
  const p = new Parser(toks, text, d);
  const first = toks[0].t === 'id' ? toks[0].v.toUpperCase() : toks[0].v;
  switch (first) {
    case 'SELECT': return runSelect(db, p.select(), limit, text);
    case 'INSERT': return runInsert(db, p, text);
    case 'UPDATE': return runUpdate(db, p, text);
    case 'DELETE': return runDelete(db, p, text);
    case 'SHOW': {
      p.i++;
      if (p.acceptKw('TABLES')) return tableList(db, p, text);
      if (p.acceptKw('DATABASES') || p.acceptKw('SCHEMAS')) return { columns: [{ name: d === 'mysql' ? 'Database' : 'schema_name', dataType: 'text' }], rows: [...db.schemas.keys()].map((k) => [k]), durationMs: 0, truncated: false, statement: text };
      if (p.acceptKw('COLUMNS') || p.acceptKw('FIELDS')) { p.acceptKw('FROM') || p.acceptKw('IN'); const n = p.ident(); return describeTable(db, { name: n }, text); }
      throw unsupported('this SHOW command');
    }
    case 'DESCRIBE': case 'DESC': { p.i++; const a = p.ident(); const ref = p.acceptOp('.') ? { schema: a, name: p.ident() } : { name: a }; return describeTable(db, ref, text); }
    case 'USE': case 'SET': case 'BEGIN': case 'COMMIT': case 'ROLLBACK': case 'START': case 'PRAGMA':
      return emptyResult(text, null, ['Accepted. The demo engine runs every statement immediately (no real transactions).']);
    case 'DROP': {
      p.i++; if (!p.acceptKw('TABLE')) throw unsupported('this DROP statement');
      const ifExists = p.isKw('IF') ? (p.i += 2, true) : false;
      const a = p.ident(); const ref = p.acceptOp('.') ? { schema: a, name: p.ident() } : { name: a };
      const t = findTable(db, ref.schema, ref.name);
      if (!t) { if (ifExists) return emptyResult(text, null, [`table "${ref.name}" does not exist, skipping`]); throw errNoTable(d, ref.name, ref.schema); }
      const list = db.schemas.get(t.schema)!;
      list.splice(list.indexOf(t), 1);
      return emptyResult(text, null);
    }
    case 'TRUNCATE': {
      p.i++; p.acceptKw('TABLE');
      const a = p.ident(); const ref = p.acceptOp('.') ? { schema: a, name: p.ident() } : { name: a };
      const t = needBase(db, ref); t.rows = []; t.nextId = 1;
      return emptyResult(text, null);
    }
    default: throw unsupported();
  }
}

/** Runs every statement in `text`, one QueryResult each. */
export function runSql(db: SqlDb, text: string, limit: number): QueryResult[] {
  const stmts = splitStatements(text);
  if (!stmts.length) throw new BackendError('query', 'Empty query');
  return stmts.map((s) => runOne(db, s, limit));
}

/** Extracts a user-supplied sleep (pg_sleep / sleep) in ms so `execute` can simulate a slow, cancellable query. */
export function sleepMs(text: string): number {
  const m = /\b(?:pg_sleep|sleep)\s*\(\s*(\d+(?:\.\d+)?)\s*\)/i.exec(text);
  return m ? Math.min(30_000, Number(m[1]) * 1000) : 0;
}

// ---------------------------------------------------------------------------------------------
// Safety classification
// ---------------------------------------------------------------------------------------------
export function classifySql(text: string): SafetyReport {
  const reasons: string[] = [];
  let writes = false, destructive = false;
  for (const stmt of splitStatements(text)) {
    let toks: Tok[];
    try { toks = tokenize(stmt, 'postgres'); } catch { continue; }
    const words = toks.filter((t) => t.t === 'id').map((t) => t.v.toUpperCase());
    const first = words[0];
    const hasWhere = words.includes('WHERE');
    const target = (kw: string): string => { const i = words.indexOf(kw); return i >= 0 && words[i + 1] ? toks.filter((t) => t.t === 'id' || t.t === 'qid')[i + 1]?.v ?? '' : ''; };
    switch (first) {
      case 'INSERT': case 'REPLACE': case 'MERGE': case 'CREATE': case 'GRANT': case 'REVOKE': writes = true; break;
      case 'ALTER': writes = true; if (words.includes('DROP')) { destructive = true; reasons.push(`ALTER TABLE … DROP on ${target('TABLE') || 'table'}`); } break;
      case 'UPDATE': writes = true; if (!hasWhere) { destructive = true; reasons.push(`UPDATE without WHERE on ${toks[1]?.v ?? 'table'}`); } break;
      case 'DELETE': writes = true; if (!hasWhere) { destructive = true; reasons.push(`DELETE without WHERE on ${target('FROM') || 'table'}`); } break;
      case 'DROP': writes = true; destructive = true; reasons.push(`DROP ${words[1] ?? ''} ${target(words[1] ?? '')}`.trim()); break;
      case 'TRUNCATE': writes = true; destructive = true; reasons.push(`TRUNCATE ${words[1] === 'TABLE' ? target('TABLE') : toks[1]?.v ?? ''}`.trim()); break;
    }
  }
  return { destructive, writes, reasons };
}

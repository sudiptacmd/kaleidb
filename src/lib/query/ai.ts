import type { DbKind, TableInfo } from '../api';
import { ws } from '../state/workspace.svelte';
import { sqlDialectName } from './sqlutil';

export const aiConfigured = () => ws.settings.ai.provider !== 'none' && (ws.settings.ai.provider === 'ollama' || !!ws.settings.ai.apiKey);

const DEFAULT_MODEL: Record<string, string> = {
  anthropic: 'claude-sonnet-5-5', openai: 'gpt-4o-mini', gemini: 'gemini-2.0-flash', ollama: 'llama3.1',
};

async function readError(res: Response): Promise<string> {
  let body = '';
  try { body = await res.text(); } catch {}
  try { const j = JSON.parse(body); body = j?.error?.message ?? j?.error ?? j?.message ?? body; } catch {}
  return `${res.status} ${res.statusText}${body ? ': ' + String(body).slice(0, 300) : ''}`;
}

/** One non-streaming completion against the provider chosen in Settings. Throws Error with a readable message. */
export async function complete(system: string, user: string, signal?: AbortSignal): Promise<string> {
  const ai = ws.settings.ai;
  const model = ai.model?.trim() || DEFAULT_MODEL[ai.provider];
  const json = { 'content-type': 'application/json' };
  let res: Response;
  try {
    switch (ai.provider) {
      case 'anthropic': {
        res = await fetch((ai.baseUrl?.trim() || 'https://api.anthropic.com') + '/v1/messages', {
          method: 'POST', signal,
          headers: { ...json, 'x-api-key': ai.apiKey ?? '', 'anthropic-version': '2023-06-01', 'anthropic-dangerous-direct-browser-access': 'true' },
          body: JSON.stringify({ model, max_tokens: 2048, system, messages: [{ role: 'user', content: user }] }),
        });
        if (!res.ok) throw new Error(await readError(res));
        const j = await res.json();
        return (j.content ?? []).filter((b: any) => b.type === 'text').map((b: any) => b.text).join('');
      }
      case 'openai': {
        res = await fetch((ai.baseUrl?.trim() || 'https://api.openai.com/v1') + '/chat/completions', {
          method: 'POST', signal, headers: { ...json, authorization: `Bearer ${ai.apiKey ?? ''}` },
          body: JSON.stringify({ model, messages: [{ role: 'system', content: system }, { role: 'user', content: user }] }),
        });
        if (!res.ok) throw new Error(await readError(res));
        return (await res.json()).choices?.[0]?.message?.content ?? '';
      }
      case 'gemini': {
        res = await fetch(`${ai.baseUrl?.trim() || 'https://generativelanguage.googleapis.com/v1beta'}/models/${encodeURIComponent(model)}:generateContent`, {
          method: 'POST', signal, headers: { ...json, 'x-goog-api-key': ai.apiKey ?? '' },
          body: JSON.stringify({ systemInstruction: { parts: [{ text: system }] }, contents: [{ role: 'user', parts: [{ text: user }] }] }),
        });
        if (!res.ok) throw new Error(await readError(res));
        return ((await res.json()).candidates?.[0]?.content?.parts ?? []).map((p: any) => p.text ?? '').join('');
      }
      case 'ollama': {
        res = await fetch((ai.baseUrl?.trim() || 'http://localhost:11434') + '/api/chat', {
          method: 'POST', signal, headers: json,
          body: JSON.stringify({ model, stream: false, messages: [{ role: 'system', content: system }, { role: 'user', content: user }] }),
        });
        if (!res.ok) throw new Error(await readError(res));
        return (await res.json()).message?.content ?? '';
      }
      default:
        throw new Error('AI is not set up. Choose a provider in Settings.');
    }
  } catch (e: any) {
    if (e?.name === 'AbortError') throw e;
    if (e instanceof TypeError) {
      throw new Error(ai.provider === 'ollama' ? 'Could not reach Ollama. Check that it is running and the base URL in Settings is right.' : 'Could not reach the AI provider. Check your connection and API key in Settings.');
    }
    throw e;
  }
}

export function schemaPrompt(tables: TableInfo[], maxChars = 8000): string {
  const lines: string[] = [];
  let used = 0;
  for (const t of tables) {
    const name = t.path[t.path.length - 1];
    const cols = t.columns.map((c) => {
      let s = `${c.name} ${c.dataType}`;
      if (c.isPrimaryKey) s += ' pk';
      if (c.foreignKey) s += ` -> ${c.foreignKey.path[c.foreignKey.path.length - 1]}.${c.foreignKey.column}`;
      return s;
    });
    const line = `${name}(${cols.join(', ')})`;
    if (used + line.length > maxChars) { lines.push(`... ${tables.length - lines.length} more tables omitted`); break; }
    lines.push(line); used += line.length + 1;
  }
  return lines.join('\n');
}

function systemPrompt(kind: DbKind | undefined, tables: TableInfo[], context: string, extra: string): string {
  const dialect = sqlDialectName(kind);
  const schema = tables.length ? `\n\nSchema${context ? ` (${context})` : ''}, one object per line as name(column type, ...), pk = primary key, -> = foreign key:\n${schemaPrompt(tables)}` : '';
  return `You are a careful database assistant inside a database viewer. The user's database is ${dialect}. ${extra}${schema}`;
}

export function extractCode(text: string): string {
  const m = /```[a-zA-Z]*\n([\s\S]*?)```/.exec(text);
  if (m) return m[1].trim();
  const open = /```[a-zA-Z]*\n([\s\S]*)$/.exec(text);
  return (open ? open[1] : text).trim();
}

const QUERY_RULES = 'Reply with only the query in a single fenced code block, with no commentary. Prefer read-only queries unless the user clearly asks to change data. Use only tables and columns from the schema. Add a LIMIT to exploratory selects.';

export async function generateQuery(req: string, ctx: { kind?: DbKind; tables: TableInfo[]; context: string; current?: string }, signal?: AbortSignal) {
  const user = `${ctx.current?.trim() ? `Current query:\n\`\`\`\n${ctx.current}\n\`\`\`\n\n` : ''}Request: ${req}`;
  return extractCode(await complete(systemPrompt(ctx.kind, ctx.tables, ctx.context, QUERY_RULES), user, signal));
}

export async function fixQuery(query: string, error: string, ctx: { kind?: DbKind; tables: TableInfo[]; context: string }, signal?: AbortSignal) {
  const user = `This query failed.\n\nQuery:\n\`\`\`\n${query}\n\`\`\`\n\nError: ${error}\n\nFix it with the smallest change that works.`;
  return extractCode(await complete(systemPrompt(ctx.kind, ctx.tables, ctx.context, QUERY_RULES), user, signal));
}

export async function explainQueryText(query: string, ctx: { kind?: DbKind; tables: TableInfo[]; context: string }, signal?: AbortSignal) {
  const user = `Explain this query in plain language for someone who knows basic SQL. Say what it returns, then note anything slow or risky. Keep it under 150 words, no headings.\n\n\`\`\`\n${query}\n\`\`\``;
  return (await complete(systemPrompt(ctx.kind, ctx.tables, ctx.context, 'Answer in short plain paragraphs.'), user, signal)).trim();
}

// ---------- line diff ----------

export type DiffLine = { kind: 'same' | 'add' | 'del'; text: string };

export function lineDiff(a: string, b: string): DiffLine[] {
  const x = a.split('\n'), y = b.split('\n');
  const n = x.length, m = y.length;
  if (n * m > 250_000) return [...x.map((t) => ({ kind: 'del' as const, text: t })), ...y.map((t) => ({ kind: 'add' as const, text: t }))];
  const dp: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) dp[i][j] = x[i] === y[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const out: DiffLine[] = [];
  let i = 0, j = 0;
  while (i < n && j < m) {
    if (x[i] === y[j]) { out.push({ kind: 'same', text: x[i] }); i++; j++; }
    else if (dp[i + 1][j] >= dp[i][j + 1]) out.push({ kind: 'del', text: x[i++] });
    else out.push({ kind: 'add', text: y[j++] });
  }
  while (i < n) out.push({ kind: 'del', text: x[i++] });
  while (j < m) out.push({ kind: 'add', text: y[j++] });
  return out;
}

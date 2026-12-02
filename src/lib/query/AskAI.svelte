<script lang="ts">
  import { Sparkles, X, ArrowUp, Play, TextCursorInput, Replace, Settings as SettingsIcon, Wrench, BookOpen } from 'lucide-svelte';
  import type { DbKind, TableInfo } from '../api';
  import { ws } from '../state/workspace.svelte';
  import { aiConfigured, explainQueryText, fixQuery, generateQuery, lineDiff } from './ai';
  import { Spinner } from '../ui';

  interface Props {
    kind?: DbKind;
    tables: TableInfo[];
    context: string;
    getText: () => string;
    onInsert: (sql: string) => void;
    onReplace: (sql: string) => void;
    onRun: (sql: string) => void;
    onClose: () => void;
  }
  let { kind, tables, context, getText, onInsert, onReplace, onRun, onClose }: Props = $props();

  let prompt = $state('');
  let busy = $state<'generate' | 'fix' | 'explain' | null>(null);
  let error = $state('');
  let proposal = $state('');
  let explanation = $state('');
  let baseline = $state('');
  let view = $state<'diff' | 'proposed'>('diff');
  let input: HTMLTextAreaElement | undefined = $state();
  let abort: AbortController | null = null;

  const ready = $derived(aiConfigured());
  const diff = $derived(baseline.trim() && proposal ? lineDiff(baseline, proposal) : null);
  const changed = $derived(!!diff && diff.some((d) => d.kind !== 'same'));
  const providerName = $derived({ anthropic: 'Claude', openai: 'OpenAI', gemini: 'Gemini', ollama: 'Ollama', none: '' }[ws.settings.ai.provider]);

  async function run<T>(kindOfJob: 'generate' | 'fix' | 'explain', job: (s: AbortSignal) => Promise<T>): Promise<T | undefined> {
    abort?.abort();
    abort = new AbortController();
    busy = kindOfJob; error = '';
    try { return await job(abort.signal); }
    catch (e: any) { if (e?.name !== 'AbortError') error = e?.message ?? String(e); }
    finally { busy = null; }
  }

  export async function generate(text = prompt) {
    if (!text.trim()) return;
    prompt = text;
    baseline = getText();
    explanation = '';
    const out = await run('generate', (s) => generateQuery(text, { kind, tables, context, current: baseline }, s));
    if (out) { proposal = out; view = 'diff'; }
  }
  export async function fix(errorMessage: string) {
    baseline = getText();
    explanation = '';
    const out = await run('fix', (s) => fixQuery(baseline, errorMessage, { kind, tables, context }, s));
    if (out) { proposal = out; view = 'diff'; }
  }
  export async function explain() {
    const q = getText();
    if (!q.trim()) { error = 'Write or paste a query first, then ask for an explanation.'; return; }
    proposal = ''; baseline = q;
    const out = await run('explain', (s) => explainQueryText(q, { kind, tables, context }, s));
    if (out) explanation = out;
  }
  export function focus() { input?.focus(); }

  function submit(e?: Event) { e?.preventDefault(); void generate(); }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); submit(); }
    if (e.key === 'Escape') onClose();
  }
  const suggestions = ['Show the 10 most recent rows', 'Count rows by day for the last 30 days', 'Find duplicate values'];
  const dismiss = () => { proposal = ''; explanation = ''; error = ''; };
</script>

<div class="ai" role="region" aria-label="Ask AI">
  <div class="head">
    <Sparkles size={14} strokeWidth={1.75} />
    <span class="title">Ask AI</span>
    {#if ready}<span class="muted">{providerName} · proposals never run on their own</span>{/if}
    <span class="spacer"></span>
    <button class="btn btn-icon" aria-label="Close Ask AI" onclick={onClose}><X size={14} strokeWidth={1.75} /></button>
  </div>

  {#if !ready}
    <div class="setup">
      <p><strong>Set up AI to write and fix queries.</strong></p>
      <p class="muted">Add a provider and key in Settings. Your schema (table and column names only, never row data) is sent with each request. Ollama keeps everything on your machine.</p>
      <button class="btn btn-primary" onclick={() => ws.openTab({ kind: 'settings', title: 'Settings' })}><SettingsIcon size={14} strokeWidth={1.75} />Open settings</button>
    </div>
  {:else}
    <form class="compose" onsubmit={submit}>
      <textarea bind:this={input} rows="1" class="input" placeholder="Describe what you want, for example: orders per customer last month" bind:value={prompt} onkeydown={onKey} aria-label="Describe the query"></textarea>
      <button class="btn btn-primary" type="submit" disabled={!prompt.trim() || !!busy} aria-label="Generate query"><ArrowUp size={14} strokeWidth={2} />Generate</button>
      <button class="btn" type="button" onclick={explain} disabled={!!busy}><BookOpen size={14} strokeWidth={1.75} />Explain query</button>
    </form>
    {#if !proposal && !explanation && !busy && !error}
      <div class="chips">
        {#each suggestions as s}<button class="chip" onclick={() => generate(s)}>{s}</button>{/each}
      </div>
    {/if}
    {#if busy}
      <div class="status"><Spinner size={14} />{busy === 'fix' ? 'Looking for a fix…' : busy === 'explain' ? 'Reading the query…' : 'Writing the query…'}
        <button class="btn btn-ghost" onclick={() => abort?.abort()}>Cancel</button></div>
    {/if}
    {#if error}<div class="err" role="alert">{error}</div>{/if}
    {#if explanation}
      <div class="out">
        <div class="text selectable">{#each explanation.split(/\n{2,}/) as para}<p>{para}</p>{/each}</div>
        <div class="actions"><button class="btn btn-ghost" onclick={dismiss}>Dismiss</button></div>
      </div>
    {/if}
    {#if proposal}
      <div class="out">
        <div class="tabs">
          <span class="muted">Proposed query</span>
          {#if diff && changed}
            <span class="seg" role="group" aria-label="Preview">
              <button class:on={view === 'diff'} onclick={() => (view = 'diff')}>Changes</button>
              <button class:on={view === 'proposed'} onclick={() => (view = 'proposed')}>Proposed</button>
            </span>
          {/if}
        </div>
        <pre class="code mono selectable">{#if view === 'diff' && diff && changed}{#each diff as d}<span class="ln {d.kind}"><i>{d.kind === 'add' ? '+' : d.kind === 'del' ? '−' : ' '}</i>{d.text}
</span>{/each}{:else}{proposal}{/if}</pre>
        <div class="actions">
          <button class="btn btn-primary" onclick={() => onRun(proposal)}><Play size={13} strokeWidth={2} />Run</button>
          <button class="btn" onclick={() => onInsert(proposal)}><TextCursorInput size={14} strokeWidth={1.75} />Insert</button>
          <button class="btn" onclick={() => { onReplace(proposal); dismiss(); }}><Replace size={14} strokeWidth={1.75} />Replace</button>
          <span class="spacer"></span>
          <button class="btn btn-ghost" onclick={dismiss}>Discard</button>
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .ai { border-bottom: 1px solid var(--line); background: var(--surface-1); display: flex; flex-direction: column; gap: 8px; padding: 8px 12px 12px; max-height: 55%; overflow: auto; flex: none; }
  .head { display: flex; align-items: center; gap: 8px; color: var(--text-2); font-size: var(--fs-sm); }
  .title { color: var(--text); font-weight: 500; }
  .spacer { flex: 1; }
  .setup { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 4px 0 4px; }
  .setup p { margin: 0; max-width: 60ch; }
  .compose { display: flex; gap: 8px; align-items: flex-start; }
  textarea.input { flex: 1; height: auto; min-height: var(--h-control); padding: 5px 9px; resize: none; line-height: 1.5; field-sizing: content; max-height: 120px; }
  .chips { display: flex; gap: 6px; flex-wrap: wrap; }
  .chips .chip { border: 0; cursor: pointer; }
  .chips .chip:hover { background: var(--accent-soft); color: var(--accent); }
  .status { display: flex; align-items: center; gap: 8px; color: var(--text-2); }
  .err { color: var(--danger); background: var(--danger-soft); border-radius: var(--r); padding: 8px 10px; font-size: var(--fs-sm); user-select: text; }
  .out { border: 1px solid var(--line-strong); border-radius: var(--r-lg); background: var(--surface-2); overflow: hidden; }
  .tabs { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--line); font-size: var(--fs-sm); }
  .seg { display: inline-flex; margin-left: auto; border: 1px solid var(--line-strong); border-radius: var(--r); overflow: hidden; }
  .seg button { height: 20px; padding: 0 8px; border: 0; background: none; color: var(--muted); font-size: var(--fs-micro); cursor: pointer; }
  .seg button.on { background: var(--accent-soft); color: var(--accent); }
  .code { margin: 0; padding: 8px 0; overflow: auto; max-height: 220px; white-space: pre-wrap; }
  .ln { display: block; padding: 0 12px 0 0; }
  .ln i { display: inline-block; width: 22px; text-align: center; font-style: normal; color: var(--faint); }
  .ln.add { background: color-mix(in srgb, var(--accent) 14%, transparent); }
  .ln.add i { color: var(--accent); }
  .ln.del { background: var(--danger-soft); color: var(--text-2); text-decoration: line-through; text-decoration-color: color-mix(in srgb, var(--danger) 50%, transparent); }
  .ln.del i { color: var(--danger); }
  .code:not(:has(.ln)) { padding: 8px 12px; }
  .text { padding: 10px 12px; color: var(--text-2); max-width: 75ch; }
  .text p { margin: 0 0 8px; }
  .text p:last-child { margin: 0; }
  .actions { display: flex; gap: 6px; padding: 8px 10px; border-top: 1px solid var(--line); }
</style>

<script lang="ts">
  import { tick } from 'svelte';
  import { api, uid, type QueryResult } from '../../api';
  import { X, CornerDownLeft } from 'lucide-svelte';
  import { humanError } from '../util';

  let { connectionId, db, history = $bindable([]), onclose }: { connectionId: string; db: string; history: string[]; onclose: () => void } = $props();

  interface Entry { cmd: string; out: string; error?: boolean; ms?: number }
  let log = $state<Entry[]>([]);
  let text = $state('');
  let busy = $state(false);
  let hIdx = $state(-1);
  let scroller: HTMLElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();

  function format(rs: QueryResult[]): string {
    return rs.map((r) => {
      if (r.rows.length === 0) return r.rowsAffected != null ? `(${r.rowsAffected} affected)` : '(empty)';
      if (r.columns.length <= 1) return r.rows.map((row, i) => `${r.rows.length > 1 ? `${i + 1}) ` : ''}${fmt(row[0])}`).join('\n');
      return r.rows.map((row) => row.map(fmt).join('  ')).join('\n');
    }).join('\n');
  }
  const fmt = (v: unknown) => (v === null ? '(nil)' : typeof v === 'string' ? v : JSON.stringify(v));

  async function run() {
    const cmd = text.trim();
    if (!cmd || busy) return;
    text = ''; hIdx = -1;
    history = [cmd, ...history.filter((h) => h !== cmd)].slice(0, 100);
    busy = true;
    const t0 = performance.now();
    try {
      const rs = await api.execute({ connectionId, query: cmd, options: { queryId: uid('q'), limit: 500, context: db } });
      log.push({ cmd, out: format(rs), ms: performance.now() - t0 });
    } catch (e) {
      log.push({ cmd, out: humanError(e), error: true });
    } finally {
      busy = false;
      await tick();
      scroller?.scrollTo({ top: scroller.scrollHeight });
      input?.focus();
    }
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Enter') { e.preventDefault(); run(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); if (hIdx < history.length - 1) text = history[++hIdx]; }
    else if (e.key === 'ArrowDown') { e.preventDefault(); if (hIdx > 0) text = history[--hIdx]; else { hIdx = -1; text = ''; } }
    else if (e.key === 'Escape') onclose();
  }
  $effect(() => { input?.focus(); });
</script>

<section class="con" aria-label="Redis console">
  <header><span class="t">Console</span><span class="muted mono">db {db}</span><span class="sp"></span>
    <button class="btn btn-ghost btn-icon sm" aria-label="Close console" onclick={onclose}><X size={14} /></button>
  </header>
  <div class="log mono selectable" bind:this={scroller}>
    {#if log.length === 0}<div class="hint muted">Type a Redis command and press Enter. Use ↑ and ↓ for history. Writes follow this connection's safety rules.</div>{/if}
    {#each log as e}
      <div class="cmd"><span class="pr">&gt;</span> {e.cmd}{#if e.ms != null}<span class="ms">{Math.round(e.ms)} ms</span>{/if}</div>
      <pre class="out" class:bad={e.error}>{e.out}</pre>
    {/each}
  </div>
  <div class="in">
    <span class="pr mono">&gt;</span>
    <input class="mono" bind:this={input} bind:value={text} onkeydown={onkey} placeholder="GET user:1" spellcheck="false" autocomplete="off" aria-label="Redis command" disabled={busy} />
    <button class="btn btn-ghost btn-icon sm" aria-label="Run command" onclick={run} disabled={busy || !text.trim()}><CornerDownLeft size={14} /></button>
  </div>
</section>

<style>
  .con { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-1); border-top: 1px solid var(--line-strong); }
  header { display: flex; align-items: center; gap: 8px; padding: 2px 8px 2px 12px; height: 28px; border-bottom: 1px solid var(--line); }
  .t { font-size: var(--fs-sm); font-weight: 500; }
  .sp { flex: 1; }
  .sm { width: 22px; height: 22px; }
  .log { flex: 1; min-height: 0; overflow: auto; padding: 8px 12px; }
  .hint { font-family: var(--font-ui); font-size: var(--fs-sm); }
  .cmd { color: var(--text); margin-top: 6px; }
  .pr { color: var(--accent); }
  .ms { color: var(--faint); margin-left: 10px; font-size: var(--fs-micro); }
  .out { margin: 0; color: var(--syn-str); white-space: pre-wrap; word-break: break-all; font: inherit; }
  .out.bad { color: var(--danger); }
  .in { display: flex; align-items: center; gap: 6px; padding: 2px 8px 2px 12px; border-top: 1px solid var(--line); }
  .in input { flex: 1; height: 28px; background: transparent; border: 0; outline: none; color: var(--text); font-size: var(--fs-mono); }
</style>

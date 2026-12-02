<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { api, type SchemaNode } from '../api';
  import type { Tab } from '../state/workspace.svelte';
  import { Search, RefreshCw, KeyRound } from 'lucide-svelte';
  import TypeBadge from './parts/TypeBadge.svelte';
  import Skeleton from './parts/Skeleton.svelte';
  import ErrorState from './parts/ErrorState.svelte';
  import EmptyState from './parts/EmptyState.svelte';
  import KeyDetail from './KeyDetail.svelte';
  import { fmtNum, humanError } from './util';

  let { tab, refreshToken = 0 }: { tab: Tab; refreshToken?: number } = $props();

  const connectionId = $derived(tab.connectionId ?? '');
  const db = $derived(tab.path?.[0] ?? '0');

  let pattern = $state<string>(tab.state.pattern ?? '');
  let typeFilter = $state<string>(tab.state.typeFilter ?? '');
  let selected = $state<string | null>(tab.state.selected ?? null);
  let listW = $state<number>(tab.state.listW ?? 340);
  $effect(() => { tab.state.pattern = pattern; tab.state.typeFilter = typeFilter; tab.state.selected = selected; tab.state.listW = listW; });

  let keys = $state<SchemaNode[]>([]);
  let cursor = $state('0');
  let done = $state(false);
  let loading = $state(true);
  let more = $state(false);
  let error = $state<string | null>(null);
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function scan(reset: boolean) {
    const my = ++seq;
    if (reset) { loading = true; keys = []; cursor = '0'; done = false; } else more = true;
    error = null;
    try {
      const r = await api.scanKeys({ connectionId, db, pattern: pattern.trim() || '*', cursor: reset ? '0' : cursor, count: 200 });
      if (my !== seq) return;
      keys = reset ? r.keys : [...keys, ...r.keys.filter((k) => !keys.some((x) => x.name === k.name))];
      cursor = r.cursor;
      done = r.cursor === '0';
    } catch (e) {
      if (my === seq) error = humanError(e);
    } finally {
      if (my === seq) { loading = false; more = false; }
    }
  }

  $effect(() => {
    void [connectionId, db, refreshToken];
    untrack(() => scan(true));
  });
  function onPattern() {
    clearTimeout(timer);
    timer = setTimeout(() => scan(true), 300);
  }
  onDestroy(() => clearTimeout(timer));

  const types = $derived([...new Set(keys.map((k) => k.subtype).filter(Boolean) as string[])].sort());
  const shown = $derived(typeFilter ? keys.filter((k) => k.subtype === typeFilter) : keys);

  // Windowed list: only the visible rows are in the DOM.
  const ROW = 32;
  let scrollTop = $state(0);
  let viewH = $state(400);
  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 6));
  const end = $derived(Math.min(shown.length, Math.ceil((scrollTop + viewH) / ROW) + 6));
  const slice = $derived(shown.slice(start, end));

  function keyOf(n: SchemaNode) { return n.path[1] ?? n.name; }

  let dragging = false;
  function dragStart(e: PointerEvent) {
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function dragMove(e: PointerEvent) {
    if (!dragging) return;
    const rect = (e.currentTarget as HTMLElement).parentElement!.getBoundingClientRect();
    listW = Math.min(Math.max(240, e.clientX - rect.left), rect.width - 320);
  }
  function onDeleted() {
    keys = keys.filter((k) => keyOf(k) !== selected);
    selected = null;
  }
</script>

<div class="kb">
  <aside class="list" style:width="{listW}px">
    <div class="sb">
      <label class="search"><Search size={13} />
        <input class="input mono" placeholder="Pattern, e.g. user:*" bind:value={pattern} oninput={onPattern} onkeydown={(e) => { if (e.key === 'Enter') { clearTimeout(timer); scan(true); } }} aria-label="Key pattern" spellcheck="false" />
      </label>
      <button class="btn btn-ghost btn-icon" aria-label="Rescan keys" title="Rescan" onclick={() => scan(true)}><RefreshCw size={14} /></button>
    </div>
    {#if types.length > 1}
      <div class="chips" role="group" aria-label="Filter by type">
        <button class="chip tc" class:chip-accent={typeFilter === ''} onclick={() => (typeFilter = '')}>All</button>
        {#each types as t}<button class="chip tc" class:chip-accent={typeFilter === t} onclick={() => (typeFilter = typeFilter === t ? '' : t)}>{t}</button>{/each}
      </div>
    {/if}

    {#if error}
      <ErrorState message={error} onretry={() => scan(true)} compact />
    {:else if loading}
      <Skeleton rows={9} height={16} gap={12} />
    {:else if shown.length === 0}
      <EmptyState title={pattern ? 'No keys match' : 'No keys in this database'} hint={pattern ? 'Try a broader pattern. * matches anything, ? one character.' : `Database ${db} is empty. Create a key from the console.`} action={pattern ? 'Clear pattern' : undefined} onaction={() => { pattern = ''; scan(true); }}>
        {#snippet icon()}<KeyRound size={26} strokeWidth={1.5} />{/snippet}
      </EmptyState>
    {:else}
      <div class="vp" bind:clientHeight={viewH} onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)} role="listbox" aria-label="Keys">
        <div style:height="{shown.length * ROW}px" style:position="relative">
          <div style:transform="translateY({start * ROW}px)">
            {#each slice as k (k.name)}
              <button class="krow" class:sel={selected === keyOf(k)} style:height="{ROW}px" role="option" aria-selected={selected === keyOf(k)} onclick={() => (selected = keyOf(k))} title={k.name}>
                <span class="tcol">{#if k.subtype}<TypeBadge type={k.subtype} />{/if}</span>
                <span class="kname mono">{k.name}</span>
                {#if k.detail}<span class="kd">{k.detail}</span>{/if}
              </button>
            {/each}
          </div>
        </div>
      </div>
      <div class="foot">
        <span class="muted num">{fmtNum(shown.length)}{typeFilter ? ` ${typeFilter}` : ''} key{shown.length === 1 ? '' : 's'}{done ? '' : ' so far'}</span>
        <span class="sp"></span>
        {#if !done}<button class="btn" disabled={more} onclick={() => scan(false)}>{more ? 'Loading…' : 'Load more'}</button>{/if}
      </div>
    {/if}
  </aside>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="split" onpointerdown={dragStart} onpointermove={dragMove} onpointerup={() => (dragging = false)} title="Drag to resize"></div>

  <section class="detail">
    {#if selected}
      {#key selected}
        <KeyDetail {connectionId} path={[db, selected]} {refreshToken} ondeleted={onDeleted} />
      {/key}
    {:else}
      <EmptyState title="Select a key" hint="Pick a key on the left to inspect and edit its value, TTL and size.">
        {#snippet icon()}<KeyRound size={28} strokeWidth={1.5} />{/snippet}
      </EmptyState>
    {/if}
  </section>
</div>

<style>
  .kb { display: flex; height: 100%; min-height: 0; background: var(--surface-2); }
  .list { display: flex; flex-direction: column; min-width: 0; flex: none; background: var(--surface-1); }
  .sb { display: flex; align-items: center; gap: 4px; padding: 8px 8px 6px; }
  .search { position: relative; flex: 1; display: flex; align-items: center; }
  .search :global(svg) { position: absolute; left: 8px; color: var(--muted); }
  .search .input { width: 100%; padding-left: 28px; }
  .chips { display: flex; gap: 4px; padding: 0 8px 6px; flex-wrap: wrap; }
  .tc { border: 0; cursor: pointer; height: 20px; font-size: var(--fs-micro); }
  .vp { flex: 1; min-height: 0; overflow: auto; }
  .krow { display: flex; align-items: center; gap: 8px; width: 100%; border: 0; border-left: 2px solid transparent; background: transparent; padding: 0 10px 0 8px; cursor: pointer; text-align: left; color: var(--text); }
  .krow:hover { background: var(--hover); }
  .krow.sel { background: var(--accent-soft); border-left-color: var(--accent); }
  .tcol { width: 44px; flex: none; display: flex; }
  .kname { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kd { flex: none; color: var(--faint); font-size: var(--fs-micro); }
  .foot { display: flex; align-items: center; padding: 6px 8px; border-top: 1px solid var(--line); font-size: var(--fs-sm); }
  .sp { flex: 1; }
  .split { width: 5px; margin: 0 -2px; cursor: col-resize; background: var(--line); flex: none; z-index: 1; background-clip: content-box; padding: 0 2px; touch-action: none; }
  .split:hover { background-color: var(--accent); }
  .detail { flex: 1; min-width: 0; min-height: 0; }
</style>

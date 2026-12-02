<script lang="ts">
  import { Plus, X, Search } from 'lucide-svelte';
  import EmptyState from '../parts/EmptyState.svelte';

  let { value = $bindable([]), original, readOnly = false }: { value: string[]; original: string[]; readOnly?: boolean } = $props();
  let q = $state(''), nv = $state(''), err = $state(''), limit = $state(300);
  const orig = $derived(new Set(original));
  const shown = $derived(value.filter((m) => !q || m.toLowerCase().includes(q.toLowerCase())));

  function add() {
    const m = nv;
    if (m === '') { err = 'Enter a member'; return; }
    if (value.includes(m)) { err = 'Already a member'; return; }
    value = [m, ...value]; nv = ''; err = '';
  }
</script>

<div class="se">
  <div class="tools">
    <label class="search"><Search size={13} /><input class="input" placeholder="Search members" bind:value={q} aria-label="Search members" /></label>
    <span class="muted n">{value.length.toLocaleString()} members</span>
  </div>
  {#if !readOnly}
    <div class="add">
      <input class="input mono" placeholder="New member" bind:value={nv} onkeydown={(e) => e.key === 'Enter' && add()} aria-label="New member" />
      <button class="btn" onclick={add}><Plus size={14} />Add member</button>
      {#if err}<span class="err">{err}</span>{/if}
    </div>
  {/if}
  {#if value.length === 0}
    <EmptyState title="This set is empty" hint="Add a member above. Saving an empty set deletes the key." />
  {:else}
    <div class="grid">
      {#each shown.slice(0, limit) as m (m)}
        <span class="mem mono" class:new={!orig.has(m)}>
          <span class="t selectable" title={m}>{m}</span>
          {#if !readOnly}<button aria-label={`Remove ${m}`} onclick={() => (value = value.filter((x) => x !== m))}><X size={12} /></button>{/if}
        </span>
      {/each}
    </div>
    {#if shown.length > limit}<button class="more" onclick={() => (limit += 300)}>Show 300 more · {(shown.length - limit).toLocaleString()} left</button>{/if}
    {#if shown.length === 0}<div class="muted none">No members match “{q}”.</div>{/if}
  {/if}
</div>

<style>
  .se { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; overflow: auto; }
  .tools { display: flex; align-items: center; gap: 8px; }
  .search { position: relative; flex: 1; display: flex; align-items: center; }
  .search :global(svg) { position: absolute; left: 8px; color: var(--muted); }
  .search .input { width: 100%; padding-left: 28px; }
  .n { font-size: var(--fs-sm); }
  .add { display: flex; gap: 6px; align-items: center; }
  .add .input { flex: 1; }
  .err { color: var(--danger); font-size: var(--fs-sm); }
  .grid { display: flex; flex-wrap: wrap; gap: 6px; align-content: flex-start; }
  .mem { display: inline-flex; align-items: center; gap: 4px; max-width: 100%; height: 24px; padding: 0 4px 0 8px; border-radius: var(--r-sm); background: var(--hover); color: var(--syn-str); border: 1px solid transparent; }
  .mem.new { border-color: var(--accent); background: var(--accent-soft); }
  .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mem button { display: inline-flex; border: 0; background: transparent; color: var(--muted); cursor: pointer; padding: 2px; border-radius: var(--r-sm); }
  .mem button:hover { color: var(--danger); }
  .more { height: 28px; border: 0; background: transparent; color: var(--accent); cursor: pointer; }
  .none { padding: 16px; text-align: center; }
</style>

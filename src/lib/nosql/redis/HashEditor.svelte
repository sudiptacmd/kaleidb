<script lang="ts">
  import { Plus, X, Search } from 'lucide-svelte';
  import EmptyState from '../parts/EmptyState.svelte';

  let { value = $bindable({}), original, readOnly = false }: { value: Record<string, string>; original: Record<string, string>; readOnly?: boolean } = $props();
  let q = $state('');
  let limit = $state(200);
  let nf = $state(''), nv = $state(''), nerr = $state('');

  const fields = $derived(Object.keys(value).filter((f) => !q || f.toLowerCase().includes(q.toLowerCase()) || String(value[f]).toLowerCase().includes(q.toLowerCase())));
  function add() {
    const f = nf.trim();
    if (!f) { nerr = 'Enter a field name'; return; }
    if (f in value) { nerr = 'That field already exists'; return; }
    value = { [f]: nv, ...value };
    nf = ''; nv = ''; nerr = '';
  }
  function remove(f: string) { const { [f]: _, ...rest } = value; value = rest; }
</script>

<div class="he">
  <div class="tools">
    <label class="search"><Search size={13} /><input class="input" placeholder="Search fields and values" bind:value={q} aria-label="Search fields" /></label>
    <span class="muted n">{Object.keys(value).length.toLocaleString()} fields</span>
  </div>
  {#if !readOnly}
    <div class="add">
      <input class="input mono" placeholder="New field" bind:value={nf} onkeydown={(e) => e.key === 'Enter' && add()} aria-label="New field name" />
      <input class="input mono" placeholder="Value" bind:value={nv} onkeydown={(e) => e.key === 'Enter' && add()} aria-label="New field value" />
      <button class="btn" onclick={add}><Plus size={14} />Add field</button>
      {#if nerr}<span class="err">{nerr}</span>{/if}
    </div>
  {/if}
  {#if Object.keys(value).length === 0}
    <EmptyState title="This hash has no fields" hint="Add a field above. Saving a hash with no fields deletes the key." />
  {:else}
    <div class="tbl">
      <div class="hd"><span>Field</span><span>Value</span><span></span></div>
      {#each fields.slice(0, limit) as f (f)}
        <div class="r" class:chg={!(f in original) || original[f] !== value[f]}>
          <span class="f mono selectable" title={f}>{f}</span>
          <input class="cell mono" bind:value={value[f]} readonly={readOnly} aria-label={`Value of ${f}`} />
          {#if !readOnly}<button class="btn btn-ghost btn-icon x" aria-label={`Remove ${f}`} onclick={() => remove(f)}><X size={13} /></button>{:else}<span></span>{/if}
        </div>
      {/each}
      {#if fields.length > limit}
        <button class="more" onclick={() => (limit += 200)}>Show 200 more · {(fields.length - limit).toLocaleString()} left</button>
      {/if}
      {#if fields.length === 0}<div class="muted none">No fields match “{q}”.</div>{/if}
    </div>
  {/if}
</div>

<style>
  .he { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .tools { display: flex; align-items: center; gap: 8px; }
  .search { position: relative; flex: 1; display: flex; align-items: center; }
  .search :global(svg) { position: absolute; left: 8px; color: var(--muted); }
  .search .input { width: 100%; padding-left: 28px; }
  .n { font-size: var(--fs-sm); }
  .add { display: flex; gap: 6px; align-items: center; }
  .add .input { flex: 1; }
  .err { color: var(--danger); font-size: var(--fs-sm); }
  .tbl { flex: 1; min-height: 0; overflow: auto; border: 1px solid var(--line); border-radius: var(--r-lg); }
  .hd, .r { display: grid; grid-template-columns: minmax(120px, 30%) 1fr 32px; align-items: center; }
  .hd { position: sticky; top: 0; background: var(--surface-1); color: var(--muted); font-size: var(--fs-sm); padding: 0 10px; height: 26px; border-bottom: 1px solid var(--line); z-index: 1; }
  .r { min-height: var(--row-h); border-bottom: 1px solid var(--line); padding: 0 4px 0 10px; border-left: 2px solid transparent; }
  .r:hover { background: var(--hover); }
  .r.chg { border-left-color: var(--accent); background: var(--accent-soft); }
  .f { color: var(--syn-fn); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-right: 8px; }
  .cell { background: transparent; border: 1px solid transparent; border-radius: var(--r-sm); height: 24px; padding: 0 6px; color: var(--syn-str); outline: none; min-width: 0; user-select: text; }
  .cell:focus { border-color: var(--accent); background: var(--surface-1); }
  .x { width: 24px; height: 24px; }
  .x:hover { color: var(--danger); }
  .more { display: block; width: 100%; height: 28px; border: 0; background: transparent; color: var(--accent); cursor: pointer; }
  .none { padding: 16px; text-align: center; }
</style>

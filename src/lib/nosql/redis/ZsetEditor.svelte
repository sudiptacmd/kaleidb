<script lang="ts">
  import { Plus, X, Search } from 'lucide-svelte';
  import EmptyState from '../parts/EmptyState.svelte';

  let { value = $bindable([]), original, readOnly = false }: { value: [string, number][]; original: [string, number][]; readOnly?: boolean } = $props();
  let q = $state(''), nm = $state(''), ns = $state('0'), err = $state(''), limit = $state(200);
  const orig = $derived(new Map(original));
  const sorted = $derived([...value].sort((a, b) => a[1] - b[1] || a[0].localeCompare(b[0])));
  const lo = $derived(sorted.length ? sorted[0][1] : 0);
  const hi = $derived(sorted.length ? sorted[sorted.length - 1][1] : 0);
  const shown = $derived(sorted.filter(([m]) => !q || m.toLowerCase().includes(q.toLowerCase())));
  const bar = (s: number) => (hi === lo ? 100 : 6 + ((s - lo) / (hi - lo)) * 94);

  function add() {
    const s = Number(ns);
    if (nm === '') { err = 'Enter a member'; return; }
    if (!Number.isFinite(s)) { err = 'Score must be a number'; return; }
    if (value.some(([m]) => m === nm)) { err = 'Already a member. Edit its score below.'; return; }
    value = [...value, [nm, s]]; nm = ''; ns = '0'; err = '';
  }
  function setScore(m: string, text: string, el: HTMLInputElement) {
    const s = Number(text);
    if (text.trim() === '' || !Number.isFinite(s)) { el.value = String(value.find(([x]) => x === m)?.[1] ?? 0); return; }
    value = value.map(([x, y]) => (x === m ? [x, s] : [x, y]));
  }
</script>

<div class="ze">
  <div class="tools">
    <label class="search"><Search size={13} /><input class="input" placeholder="Search members" bind:value={q} aria-label="Search members" /></label>
    <span class="muted n">{value.length.toLocaleString()} members</span>
  </div>
  {#if !readOnly}
    <div class="add">
      <input class="input mono" placeholder="Member" bind:value={nm} onkeydown={(e) => e.key === 'Enter' && add()} aria-label="New member" />
      <input class="input mono sc" placeholder="Score" bind:value={ns} onkeydown={(e) => e.key === 'Enter' && add()} aria-label="New score" />
      <button class="btn" onclick={add}><Plus size={14} />Add member</button>
      {#if err}<span class="err">{err}</span>{/if}
    </div>
  {/if}
  {#if value.length === 0}
    <EmptyState title="This sorted set is empty" hint="Add a member with a score. Saving an empty set deletes the key." />
  {:else}
    <div class="tbl">
      <div class="hd"><span>Member</span><span>Score</span><span></span><span></span></div>
      {#each shown.slice(0, limit) as [m, s] (m)}
        <div class="r" class:chg={!orig.has(m) || orig.get(m) !== s}>
          <span class="m mono selectable" title={m}>{m}</span>
          <input class="cell mono num" value={s} readonly={readOnly} onchange={(e) => setScore(m, e.currentTarget.value, e.currentTarget)} aria-label={`Score of ${m}`} />
          <span class="track" aria-hidden="true"><span class="fill" style:width="{bar(s)}%"></span></span>
          {#if !readOnly}<button class="btn btn-ghost btn-icon x" aria-label={`Remove ${m}`} onclick={() => (value = value.filter(([x]) => x !== m))}><X size={13} /></button>{:else}<span></span>{/if}
        </div>
      {/each}
      {#if shown.length > limit}<button class="more" onclick={() => (limit += 200)}>Show 200 more · {(shown.length - limit).toLocaleString()} left</button>{/if}
      {#if shown.length === 0}<div class="muted none">No members match “{q}”.</div>{/if}
    </div>
  {/if}
</div>

<style>
  .ze { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .tools { display: flex; align-items: center; gap: 8px; }
  .search { position: relative; flex: 1; display: flex; align-items: center; }
  .search :global(svg) { position: absolute; left: 8px; color: var(--muted); }
  .search .input { width: 100%; padding-left: 28px; }
  .n { font-size: var(--fs-sm); }
  .add { display: flex; gap: 6px; align-items: center; }
  .add .input { flex: 1; }
  .add .sc { flex: 0 0 110px; }
  .err { color: var(--danger); font-size: var(--fs-sm); }
  .tbl { flex: 1; min-height: 0; overflow: auto; border: 1px solid var(--line); border-radius: var(--r-lg); }
  .hd, .r { display: grid; grid-template-columns: minmax(120px, 35%) 110px 1fr 32px; align-items: center; gap: 8px; }
  .hd { position: sticky; top: 0; background: var(--surface-1); color: var(--muted); font-size: var(--fs-sm); padding: 0 10px; height: 26px; border-bottom: 1px solid var(--line); z-index: 1; }
  .r { min-height: var(--row-h); border-bottom: 1px solid var(--line); padding: 0 4px 0 10px; border-left: 2px solid transparent; }
  .r:hover { background: var(--hover); }
  .r.chg { border-left-color: var(--accent); background: var(--accent-soft); }
  .m { color: var(--syn-str); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cell { background: transparent; border: 1px solid transparent; border-radius: var(--r-sm); height: 24px; padding: 0 6px; color: var(--syn-num); outline: none; min-width: 0; text-align: right; user-select: text; }
  .cell:focus { border-color: var(--accent); background: var(--surface-1); }
  .track { height: 6px; border-radius: 3px; background: var(--hover); overflow: hidden; }
  .fill { display: block; height: 100%; background: var(--warning); border-radius: 3px; opacity: 0.8; }
  .x { width: 24px; height: 24px; }
  .x:hover { color: var(--danger); }
  .more { display: block; width: 100%; height: 28px; border: 0; background: transparent; color: var(--accent); cursor: pointer; }
  .none { padding: 16px; text-align: center; }
</style>

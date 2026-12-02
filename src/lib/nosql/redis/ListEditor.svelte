<script lang="ts">
  import { Plus, X, ArrowDownToLine, ArrowUpFromLine, CornerDownRight } from 'lucide-svelte';
  import EmptyState from '../parts/EmptyState.svelte';

  let { value = $bindable([]), original, readOnly = false }: { value: string[]; original: string[]; readOnly?: boolean } = $props();
  let limit = $state(200);
  let nv = $state('');

  function push() { value = [...value, nv]; nv = ''; }
  function unshift() { value = [nv, ...value]; nv = ''; }
  function pop() { value = value.slice(0, -1); }
  function insertAfter(i: number) { value = [...value.slice(0, i + 1), '', ...value.slice(i + 1)]; }
  function remove(i: number) { value = value.filter((_, j) => j !== i); }
</script>

<div class="le">
  {#if !readOnly}
    <div class="add">
      <input class="input mono" placeholder="Value to push" bind:value={nv} onkeydown={(e) => e.key === 'Enter' && push()} aria-label="Value to push" />
      <button class="btn" onclick={push} title="Append to the tail (RPUSH)"><ArrowDownToLine size={14} />Push tail</button>
      <button class="btn" onclick={unshift} title="Prepend to the head (LPUSH)"><ArrowUpFromLine size={14} />Push head</button>
      <button class="btn" onclick={pop} disabled={value.length === 0} title="Remove the last item (RPOP)"><X size={14} />Pop tail</button>
    </div>
  {/if}
  {#if value.length === 0}
    <EmptyState title="This list is empty" hint="Push a value to add the first item. Saving an empty list deletes the key." />
  {:else}
    <div class="tbl">
      <div class="hd"><span>Index</span><span>Value</span><span></span></div>
      {#each value.slice(0, limit) as _, i (i)}
        <div class="r" class:chg={i >= original.length || original[i] !== value[i]}>
          <span class="idx num">{i}</span>
          <input class="cell mono" bind:value={value[i]} readonly={readOnly} aria-label={`Item ${i}`} />
          {#if !readOnly}
            <span class="acts">
              <button class="btn btn-ghost btn-icon x" aria-label={`Insert after ${i}`} title="Insert after" onclick={() => insertAfter(i)}><CornerDownRight size={13} /></button>
              <button class="btn btn-ghost btn-icon x rm" aria-label={`Remove item ${i}`} title="Remove" onclick={() => remove(i)}><X size={13} /></button>
            </span>
          {/if}
        </div>
      {/each}
      {#if value.length > limit}<button class="more" onclick={() => (limit += 200)}>Show 200 more · {(value.length - limit).toLocaleString()} left</button>{/if}
    </div>
  {/if}
</div>

<style>
  .le { display: flex; flex-direction: column; gap: 8px; height: 100%; min-height: 0; }
  .add { display: flex; gap: 6px; }
  .add .input { flex: 1; }
  .tbl { flex: 1; min-height: 0; overflow: auto; border: 1px solid var(--line); border-radius: var(--r-lg); }
  .hd, .r { display: grid; grid-template-columns: 56px 1fr 60px; align-items: center; }
  .hd { position: sticky; top: 0; background: var(--surface-1); color: var(--muted); font-size: var(--fs-sm); padding: 0 10px; height: 26px; border-bottom: 1px solid var(--line); z-index: 1; }
  .r { min-height: var(--row-h); border-bottom: 1px solid var(--line); padding: 0 4px 0 10px; border-left: 2px solid transparent; }
  .r:hover { background: var(--hover); }
  .r.chg { border-left-color: var(--accent); background: var(--accent-soft); }
  .idx { color: var(--faint); font-size: var(--fs-sm); }
  .cell { background: transparent; border: 1px solid transparent; border-radius: var(--r-sm); height: 24px; padding: 0 6px; color: var(--syn-str); outline: none; min-width: 0; user-select: text; }
  .cell:focus { border-color: var(--accent); background: var(--surface-1); }
  .acts { display: flex; opacity: 0; }
  .r:hover .acts, .r:focus-within .acts { opacity: 1; }
  .x { width: 24px; height: 24px; }
  .rm:hover { color: var(--danger); }
  .more { display: block; width: 100%; height: 28px; border: 0; background: transparent; color: var(--accent); cursor: pointer; }
</style>

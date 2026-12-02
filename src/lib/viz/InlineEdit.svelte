<script lang="ts">
  let { value, onsave, label = 'Rename', class: cls = '' }: { value: string; onsave: (v: string) => void; label?: string; class?: string } = $props();
  let editing = $state(false);
  let draft = $state('');
  function start() { draft = value; editing = true; }
  function commit() {
    if (!editing) return;
    editing = false;
    const v = draft.trim();
    if (v && v !== value) onsave(v);
  }
  function focusSel(el: HTMLInputElement) { el.focus(); el.select(); }
</script>

{#if editing}
  <input class="input ie {cls}" aria-label={label} bind:value={draft} use:focusSel onblur={commit}
    onkeydown={(e) => { if (e.key === 'Enter') commit(); else if (e.key === 'Escape') editing = false; }} />
{:else}
  <button class="ie-t {cls}" title="{label} (double-click)" ondblclick={start} onkeydown={(e) => { if (e.key === 'F2' || e.key === 'Enter') start(); }}>{value}</button>
{/if}

<style>
  .ie-t { border: 0; background: transparent; padding: 0 4px; margin: 0 -4px; height: 24px; border-radius: var(--r-sm); color: inherit; font: inherit; cursor: text; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; }
  .ie-t:hover { background: var(--hover); }
  .ie { height: 24px; font: inherit; width: 100%; min-width: 120px; }
</style>

<script lang="ts">
  import { TriangleAlert } from 'lucide-svelte';
  import { confirmState, settleConfirm } from '../state/dialogs.svelte';
  import { Dialog } from '../ui';

  const req = $derived(confirmState.req);
  let typed = $state('');
  $effect(() => { if (req) typed = ''; });
  const ok = $derived(!req?.typeToConfirm || typed === req.typeToConfirm);

  function confirm() { if (ok) settleConfirm(true); }
</script>

<Dialog open={!!req} width={480} onclose={() => settleConfirm(false)} initialFocus={req?.typeToConfirm ? 'input' : '[data-cancel]'}>
  {#snippet titleSnippet()}
    {#if req?.danger}<span class="warn"><TriangleAlert size={16} strokeWidth={1.75} /></span>{/if}{req?.title}
  {/snippet}
  {#if req}
    {#if req.body}<p class="body">{req.body}</p>{/if}
    {#if req.code}<pre class="mono code selectable">{req.code}</pre>{/if}
    {#if req.typeToConfirm}
      <div class="type">
        <label class="label" for="cf-t">Type <strong class="mono">{req.typeToConfirm}</strong> to confirm</label>
        <input id="cf-t" class="input input-lg" bind:value={typed} spellcheck="false" autocomplete="off"
          onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); confirm(); } }} />
      </div>
    {/if}
  {/if}
  {#snippet footer()}
    <button class="btn btn-lg" data-cancel onclick={() => settleConfirm(false)}>Cancel</button>
    <button class="btn btn-lg {req?.danger ? 'btn-danger' : 'btn-primary'}" disabled={!ok} onclick={confirm}>{req?.confirmLabel ?? 'Confirm'}</button>
  {/snippet}
</Dialog>

<style>
  .warn { color: var(--danger); display: inline-flex; }
  .body { margin: 0 0 12px; color: var(--text-2); text-wrap: pretty; }
  .code { margin: 0 0 12px; padding: 10px 12px; background: var(--bg); border: 1px solid var(--line); border-radius: var(--r); max-height: 240px; overflow: auto; white-space: pre-wrap; word-break: break-word; color: var(--text); }
  .type { display: flex; flex-direction: column; gap: 6px; }
</style>

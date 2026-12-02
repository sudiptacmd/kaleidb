<script lang="ts">
  import { normalizeStream, streamTime } from './diff';
  import EmptyState from '../parts/EmptyState.svelte';

  let { value }: { value: unknown } = $props();
  const entries = $derived(normalizeStream(value));
  let limit = $state(100);
</script>

{#if entries.length === 0}
  <EmptyState title="No entries in this stream" hint="Entries added with XADD appear here, newest last." />
{:else}
  <div class="st">
    <p class="muted note">Streams are read-only here. Use the console to XADD or XDEL.</p>
    <ol class="tl">
      {#each entries.slice(0, limit) as e (e.id)}
        {@const t = streamTime(e.id)}
        <li>
          <span class="dotl"></span>
          <div class="hd"><span class="id mono selectable">{e.id}</span>{#if t}<span class="muted when">{t.toLocaleString()}</span>{/if}</div>
          <dl class="mono">
            {#each e.fields as [k, v]}<dt>{k}</dt><dd class="selectable">{v}</dd>{/each}
          </dl>
        </li>
      {/each}
    </ol>
    {#if entries.length > limit}<button class="more" onclick={() => (limit += 100)}>Show 100 more · {entries.length - limit} left</button>{/if}
  </div>
{/if}

<style>
  .st { height: 100%; overflow: auto; }
  .note { margin: 0 0 12px; font-size: var(--fs-sm); }
  .tl { list-style: none; margin: 0; padding: 0 0 0 14px; border-left: 1px solid var(--line-strong); display: flex; flex-direction: column; gap: 12px; }
  li { position: relative; }
  .dotl { position: absolute; left: -19px; top: 5px; width: 9px; height: 9px; border-radius: 50%; background: var(--accent); border: 2px solid var(--surface-2); }
  .hd { display: flex; gap: 10px; align-items: baseline; margin-bottom: 4px; }
  .id { color: var(--syn-fn); }
  .when { font-size: var(--fs-sm); }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 2px 12px; margin: 0; padding: 6px 10px; background: var(--surface-1); border-radius: var(--r); border: 1px solid var(--line); }
  dt { color: var(--text-2); }
  dd { margin: 0; color: var(--syn-str); word-break: break-all; }
  .more { height: 28px; margin-top: 8px; border: 0; background: transparent; color: var(--accent); cursor: pointer; }
</style>

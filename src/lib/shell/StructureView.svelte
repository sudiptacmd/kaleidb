<script lang="ts">
  import { Check, Copy, Link as LinkIcon } from 'lucide-svelte';
  import { api, type TableInfo } from '../api';
  import type { Tab } from '../state/workspace.svelte';
  import { EmptyState } from '../ui';
  import { copyText, openObject } from './actions';

  let { tab }: { tab: Tab } = $props();

  let info = $state<TableInfo | null>(null);
  let error = $state('');
  let loading = $state(true);
  let copied = $state(false);

  $effect(() => {
    const cid = tab.connectionId, path = tab.path;
    if (!cid || !path) return;
    loading = true; error = ''; info = null;
    let live = true;
    api.describe({ connectionId: cid, path })
      .then((r) => { if (live) info = r; })
      .catch((e) => { if (live) error = e?.message ?? String(e); })
      .finally(() => { if (live) loading = false; });
    return () => { live = false; };
  });

  function openFk(path: string[]) {
    if (tab.connectionId) openObject(tab.connectionId, { kind: 'table', name: path.at(-1) ?? '', path }, true);
  }
  async function copyDdl() {
    if (!info?.ddl) return;
    await copyText(info.ddl, 'DDL copied');
    copied = true; setTimeout(() => (copied = false), 1500);
  }
</script>

<div class="wrap">
  {#if loading}
    <div class="col">
      <div class="skeleton" style="height:20px;width:200px"></div>
      {#each Array(6) as _}<div class="skeleton" style="height:22px"></div>{/each}
    </div>
  {:else if error}
    <EmptyState title="Couldn't load the structure" text={error} />
  {:else if info}
    <div class="col">
      <header>
        <h1 class="mono">{info.path.join('.')}</h1>
        <span class="muted">{info.columns.length} columns{#if info.rowEstimate != null} · about {info.rowEstimate.toLocaleString()} rows{/if}</span>
      </header>

      <section>
        <h2>Columns</h2>
        <div class="tbl">
          <table>
            <thead><tr><th>Name</th><th>Type</th><th>Nullable</th><th>Default</th><th>Keys</th></tr></thead>
            <tbody>
              {#each info.columns as c (c.name)}
                <tr>
                  <td class="mono nm">{c.name}</td>
                  <td class="mono ty">{c.dataType}</td>
                  <td class="muted">{c.nullable ? 'yes' : 'no'}</td>
                  <td class="mono df">{#if c.defaultValue != null && c.defaultValue !== ''}{c.defaultValue}{:else}<span class="faint">none</span>{/if}</td>
                  <td class="keys">
                    {#if c.isPrimaryKey}<span class="badge badge-dev">PK</span>{/if}
                    {#if c.foreignKey}
                      <button class="fk badge badge-staging" onclick={() => openFk(c.foreignKey!.path)} title="Open {c.foreignKey.path.join('.')}">
                        <LinkIcon size={10} strokeWidth={2} /> FK {c.foreignKey.path.at(-1)}.{c.foreignKey.column}
                      </button>
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>

      <section>
        <h2>Indexes</h2>
        {#if info.indexes.length}
          <div class="tbl">
            <table>
              <thead><tr><th>Name</th><th>Columns</th><th>Kind</th></tr></thead>
              <tbody>
                {#each info.indexes as ix (ix.name)}
                  <tr><td class="mono nm">{ix.name}</td><td class="mono">{ix.columns.join(', ')}</td>
                    <td>{#if ix.primary}<span class="badge badge-dev">primary</span>{:else if ix.unique}<span class="badge badge-local">unique</span>{:else}<span class="muted">index</span>{/if}</td></tr>
                {/each}
              </tbody>
            </table>
          </div>
        {:else}<p class="muted">No indexes.</p>{/if}
      </section>

      {#if info.ddl}
        <section>
          <h2>DDL</h2>
          <div class="ddl">
            <pre class="mono selectable">{info.ddl}</pre>
            <button class="btn cp" onclick={copyDdl}>{#if copied}<Check size={13} strokeWidth={2} /> Copied{:else}<Copy size={13} strokeWidth={1.75} /> Copy{/if}</button>
          </div>
        </section>
      {/if}
    </div>
  {/if}
</div>

<style>
  .wrap { height: 100%; overflow: auto; padding: 24px; }
  .col { max-width: 920px; margin: 0 auto; display: flex; flex-direction: column; gap: 20px; }
  header { display: flex; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  h1 { margin: 0; font-size: var(--fs-title); font-weight: 500; }
  h2 { margin: 0 0 8px; font-size: var(--fs-sm); font-weight: 500; color: var(--muted); }
  .tbl { border: 1px solid var(--line); border-radius: var(--r-lg); overflow: auto; }
  table { width: 100%; border-collapse: collapse; }
  th { text-align: left; font-size: var(--fs-sm); font-weight: 500; color: var(--muted); padding: 0 12px; height: 28px; background: var(--surface-1); border-bottom: 1px solid var(--line); white-space: nowrap; }
  td { padding: 0 12px; height: var(--row-h); border-bottom: 1px solid var(--line); white-space: nowrap; }
  tr:last-child td { border-bottom: 0; }
  tbody tr:hover { background: var(--hover); }
  .ty { color: var(--syn-kw); }
  .df { color: var(--syn-str); max-width: 260px; overflow: hidden; text-overflow: ellipsis; }
  .faint { color: var(--faint); font-family: var(--font-ui); }
  .keys { display: flex; gap: 4px; align-items: center; height: var(--row-h); }
  .fk { border: 0; cursor: pointer; gap: 3px; transition: filter var(--dur-fast) var(--ease); }
  .fk:hover { filter: brightness(1.25); text-decoration: underline; }
  .ddl { position: relative; }
  .ddl pre { margin: 0; padding: 14px; background: var(--bg); border: 1px solid var(--line); border-radius: var(--r-lg); overflow: auto; max-height: 420px; white-space: pre; }
  .cp { position: absolute; top: 8px; right: 8px; height: 24px; background: var(--surface-2); }
</style>

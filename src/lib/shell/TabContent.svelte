<script lang="ts">
  import { SquareTerminal, Plug } from 'lucide-svelte';
  import { ws } from '../state/workspace.svelte';
  import { EmptyState } from '../ui';
  import TableView from '../grid/TableView.svelte';
  import QueryView from '../query/QueryView.svelte';
  import ErView from '../viz/ErView.svelte';
  import WorkbookView from '../viz/WorkbookView.svelte';
  import KeyView from '../nosql/KeyView.svelte';
  import CollectionView from '../nosql/CollectionView.svelte';
  import VectorView from '../nosql/VectorView.svelte';
  import Welcome from './Welcome.svelte';
  import Settings from './Settings.svelte';
  import McpView from './McpView.svelte';
  import StructureView from './StructureView.svelte';
  import { newQuery } from './actions';
</script>

<div class="content" role="tabpanel">
  {#each ws.activeTab ? [ws.activeTab] : [] as tab (tab.id)}
    <svelte:boundary>
      {#if tab.kind === 'welcome'}<Welcome {tab} />
      {:else if tab.kind === 'settings'}<Settings {tab} />
      {:else if tab.kind === 'mcp'}<McpView {tab} />
      {:else if tab.kind === 'structure'}<StructureView {tab} />
      {:else if tab.kind === 'table'}<TableView {tab} />
      {:else if tab.kind === 'query'}<QueryView {tab} />
      {:else if tab.kind === 'er'}<ErView {tab} />
      {:else if tab.kind === 'workbook'}<WorkbookView {tab} />
      {:else if tab.kind === 'key'}<KeyView {tab} />
      {:else if tab.kind === 'collection'}<CollectionView {tab} />
      {:else if tab.kind === 'vector'}<VectorView {tab} />
      {/if}
      {#snippet failed(error, reset)}
        <EmptyState title="This view hit an error" text={error instanceof Error ? error.message : String(error)}>
          {#snippet action()}<button class="btn" onclick={reset}>Try again</button>{/snippet}
        </EmptyState>
      {/snippet}
    </svelte:boundary>
  {:else}
    <EmptyState icon={SquareTerminal} title="Nothing open" text="Pick a table in the sidebar, or start a query.">
      {#snippet action()}
        <button class="btn btn-primary" onclick={() => newQuery()}><SquareTerminal size={14} strokeWidth={1.75} /> New query</button>
        <button class="btn" onclick={() => (ws.connectionDialog = { open: true, editing: null })}><Plug size={14} strokeWidth={1.75} /> New connection</button>
      {/snippet}
    </EmptyState>
  {/each}
</div>

<style>
  .content { flex: 1; min-height: 0; min-width: 0; display: flex; flex-direction: column; background: var(--surface-2); position: relative; overflow: hidden; }
  .content > :global(*) { min-height: 0; }
</style>

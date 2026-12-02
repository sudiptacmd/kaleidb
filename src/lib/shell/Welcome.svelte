<script lang="ts">
  import { Plus, Play, Bot, ArrowUpRight } from 'lucide-svelte';
  import type { Tab } from '../state/workspace.svelte';
  import { ws } from '../state/workspace.svelte';
  import { DbIcon, EnvBadge, Kbd } from '../ui';
  import { focusConnection, openMcp } from './actions';

  let { tab }: { tab: Tab } = $props();

  const recent = $derived(
    [...ws.connections].sort((a, b) => (b.lastUsedAt ?? '').localeCompare(a.lastUsedAt ?? '')).slice(0, 5),
  );

  async function demo() {
    const c = ws.connections[0];
    if (!c) { ws.connectionDialog = { open: true, editing: null }; return; }
    await focusConnection(c.id);
  }
</script>

<div class="wrap">
  <div class="col">
    <div class="brand"><span class="mark"></span> kaleidb</div>
    <h1>See every database you use, in one fast window.</h1>
    <p class="sub">Postgres, MySQL, SQLite, MongoDB, Redis and vector stores. Paste a connection URL and you are looking at data in seconds.</p>
    <div class="cta">
      <button class="btn btn-lg btn-primary" onclick={() => (ws.connectionDialog = { open: true, editing: null })}><Plus size={15} strokeWidth={1.75} /> New connection</button>
      {#if ws.connections.length}<button class="btn btn-lg" onclick={demo}><Play size={14} strokeWidth={1.75} /> Explore demo data</button>{/if}
    </div>

    {#if recent.length}
      <section>
        <h2>Recent connections</h2>
        <ul>
          {#each recent as c (c.id)}
            <li>
              <button class="rc" onclick={() => focusConnection(c.id)}>
                <DbIcon kind={c.kind} color={c.color} />
                <span class="nm">{c.name}</span>
                <EnvBadge env={c.env} riskyOnly />
                <span class="host mono">{c.file ?? `${c.host ?? ''}${c.port ? ':' + c.port : ''}`}</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section>
      <h2>Keyboard</h2>
      <dl>
        <div><dt>Search everything</dt><dd><Kbd keys="Mod+K" /></dd></div>
        <div><dt>Go to a table</dt><dd><Kbd keys="Mod+P" /></dd></div>
        <div><dt>New query</dt><dd><Kbd keys="Mod+T" /></dd></div>
        <div><dt>Run query</dt><dd><Kbd keys="Mod+Enter" /></dd></div>
        <div><dt>Toggle sidebar</dt><dd><Kbd keys="Mod+B" /></dd></div>
      </dl>
    </section>

    <button class="mcp" onclick={openMcp}>
      <Bot size={16} strokeWidth={1.75} />
      <span><strong>Let AI agents use your databases, safely.</strong> Set up MCP and choose exactly what they may do.</span>
      <ArrowUpRight size={14} strokeWidth={1.75} />
    </button>
  </div>
</div>

<style>
  .wrap { height: 100%; overflow: auto; display: flex; justify-content: center; padding: 8vh 24px 32px; }
  .col { width: min(560px, 100%); display: flex; flex-direction: column; gap: 16px; }
  .brand { display: flex; align-items: center; gap: 8px; font-weight: 600; font-size: 14px; color: var(--text-2); }
  .mark { width: 9px; height: 9px; border-radius: 2px; background: var(--accent); transform: rotate(45deg); }
  h1 { margin: 0; font-size: 28px; line-height: 1.2; font-weight: 500; letter-spacing: -0.02em; text-wrap: balance; }
  .sub { margin: 0; color: var(--muted); max-width: 52ch; text-wrap: pretty; }
  .cta { display: flex; gap: 8px; flex-wrap: wrap; margin: 4px 0 8px; }
  h2 { margin: 0 0 6px; font-size: var(--fs-sm); font-weight: 500; color: var(--muted); }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .rc { display: flex; align-items: center; gap: 8px; width: 100%; height: 34px; padding: 0 10px; border: 0; border-radius: var(--r); background: transparent; color: var(--text); cursor: pointer; text-align: left; transition: background var(--dur-fast) var(--ease); }
  .rc:hover { background: var(--hover); }
  .nm { font-weight: 500; }
  .host { margin-left: auto; color: var(--faint); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  dl { margin: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 2px 24px; }
  dl > div { display: flex; justify-content: space-between; align-items: center; height: 30px; border-bottom: 1px solid var(--line); }
  dt { color: var(--text-2); }
  dd { margin: 0; }
  .mcp { display: flex; align-items: center; gap: 12px; text-align: left; padding: 12px 14px; border: 1px solid var(--line-strong); border-radius: var(--r-lg); background: var(--surface-1); color: var(--text-2); cursor: pointer; transition: border-color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease); }
  .mcp:hover { border-color: var(--accent); background: var(--hover); }
  .mcp strong { color: var(--text); font-weight: 500; }
  .mcp > :global(svg:first-child) { color: var(--accent); flex: none; }
  .mcp span { flex: 1; }
</style>

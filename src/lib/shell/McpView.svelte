<script lang="ts">
  import { Check, Copy, ShieldCheck, X } from 'lucide-svelte';
  import { api, type AiAccess, type ConnectionConfig, type McpStatus } from '../api';
  import type { Tab } from '../state/workspace.svelte';
  import { ws } from '../state/workspace.svelte';
  import { toast } from '../state/commands.svelte';
  import { DbIcon, EmptyState, EnvBadge, Segmented, Select, Spinner } from '../ui';
  import { mcp, pollNow, startMcpPolling } from './mcp.svelte';
  import { copyText } from './actions';

  let { tab }: { tab: Tab } = $props();

  let status = $state<McpStatus | null>(null);
  let failed = $state('');
  let client = $state<'claude-code' | 'claude-desktop' | 'cursor'>('claude-code');
  let busyId = $state<string | null>(null);
  let copied = $state('');

  $effect(() => {
    startMcpPolling();
    api.mcpStatus().then((s) => (status = s)).catch((e) => (failed = e?.message ?? String(e)));
    pollNow();
  });

  const AI: { value: AiAccess; label: string }[] = [
    { value: 'off', label: 'Off' }, { value: 'read', label: 'Read only' }, { value: 'approve', label: 'Ask me before writes' }, { value: 'write', label: 'Full access' },
  ];

  const cmdLine = $derived(status ? [status.command, ...status.args].map((s) => (/\s/.test(s) ? JSON.stringify(s) : s)).join(' ') : '');
  const snippet = $derived.by(() => {
    if (!status) return '';
    if (client === 'claude-code') return `claude mcp add kaleidb -- ${cmdLine}`;
    return status.configSnippet;
  });
  const where = $derived(
    client === 'claude-code' ? 'Run this once in your terminal.'
    : client === 'claude-desktop' ? 'Add this to claude_desktop_config.json, then restart Claude Desktop.'
    : 'Add this to ~/.cursor/mcp.json (or .cursor/mcp.json in a project), then reload Cursor.',
  );

  async function copy(text: string, key: string) {
    await copyText(text, 'Copied');
    copied = key;
    setTimeout(() => { if (copied === key) copied = ''; }, 1500);
  }

  async function setAccess(c: ConnectionConfig, v: AiAccess) {
    try {
      await api.saveConnection({ config: { ...c, aiAccess: v }, password: undefined });
      await ws.loadConnections();
    } catch (e: any) { toast('error', `Couldn't change AI access. ${e?.message ?? ''}`.trim()); }
  }

  async function resolve(id: string, approve: boolean) {
    busyId = id;
    try {
      await api.resolveApproval({ id, approve });
      await pollNow();
      toast(approve ? 'success' : 'info', approve ? 'Approved. The agent can continue.' : 'Denied.');
    } catch (e: any) { toast('error', `Couldn't send your decision. ${e?.message ?? ''}`.trim()); }
    finally { busyId = null; }
  }

  const ago = (iso: string) => {
    const s = Math.max(0, (Date.now() - new Date(iso).getTime()) / 1000);
    return s < 60 ? 'just now' : s < 3600 ? `${Math.floor(s / 60)} min ago` : `${Math.floor(s / 3600)} h ago`;
  };
</script>

<div class="wrap">
  <div class="col">
    <h1>MCP and AI access</h1>
    <p class="lead">MCP lets AI tools such as Claude, Cursor or your own agents work with the databases you add here. They can read schemas and run queries without you pasting anything. You decide, per connection, how far they can go, and anything that changes data can wait for your approval.</p>

    {#if mcp.approvals.length}
      <section class="approvals" aria-live="polite">
        <h2>Waiting for your approval <span class="badge badge-staging">{mcp.approvals.length}</span></h2>
        {#each mcp.approvals as a (a.id)}
          {@const c = ws.connection(a.connectionId)}
          <div class="ap panel">
            <div class="aph">
              {#if c}<DbIcon kind={c.kind} color={c.color} /><strong>{c.name}</strong><EnvBadge env={c.env} riskyOnly />{:else}<strong>Unknown connection</strong>{/if}
              <span class="muted">{a.client ?? 'An agent'} · {ago(a.requestedAt)}</span>
            </div>
            <pre class="mono code selectable">{a.query}</pre>
            {#if a.reasons.length}<ul class="why">{#each a.reasons as r}<li>{r}</li>{/each}</ul>{/if}
            <div class="apb">
              <button class="btn btn-primary" disabled={busyId === a.id} onclick={() => resolve(a.id, true)}><Check size={14} strokeWidth={2} /> Approve</button>
              <button class="btn" disabled={busyId === a.id} onclick={() => resolve(a.id, false)}><X size={14} strokeWidth={2} /> Deny</button>
            </div>
          </div>
        {/each}
      </section>
    {/if}

    <section>
      <h2>1. Connect your AI tool</h2>
      <Segmented label="Client" bind:value={client} options={[{ value: 'claude-code', label: 'Claude Code' }, { value: 'claude-desktop', label: 'Claude Desktop' }, { value: 'cursor', label: 'Cursor' }]} />
      {#if status}
        <p class="muted small">{where}</p>
        <div class="codebox">
          <pre class="mono selectable">{snippet}</pre>
          <button class="btn copy" onclick={() => copy(snippet, 'snip')}>{#if copied === 'snip'}<Check size={13} strokeWidth={2} /> Copied{:else}<Copy size={13} strokeWidth={1.75} /> Copy{/if}</button>
        </div>
        <div class="cmd"><span class="muted small">Server command</span><code class="mono selectable">{cmdLine}</code>
          <button class="btn btn-ghost" aria-label="Copy server command" onclick={() => copy(cmdLine, 'cmd')}>{#if copied === 'cmd'}<Check size={13} strokeWidth={2} />{:else}<Copy size={13} strokeWidth={1.75} />{/if}</button></div>
      {:else if failed}
        <p class="err">Couldn't load the MCP setup. {failed}</p>
      {:else}
        <div class="skeleton" style="height:84px;margin-top:8px"></div>
      {/if}
    </section>

    <section>
      <h2>2. Choose what agents can do</h2>
      {#if !ws.connections.length}
        <EmptyState compact icon={ShieldCheck} title="No connections yet" text="Add a connection, then decide what agents may do with it." />
      {:else}
        <div class="list panel">
          {#each ws.connections as c (c.id)}
            <div class="cr">
              <DbIcon kind={c.kind} color={c.color} />
              <span class="nm">{c.name}</span>
              <EnvBadge env={c.env} riskyOnly />
              {#if c.readOnly}<span class="chip">read-only</span>{/if}
              <span class="sp"></span>
              <Select label="AI access for {c.name}" size="sm" width="190px" value={c.aiAccess} options={AI} onchange={(v) => setAccess(c, v)} />
            </div>
          {/each}
        </div>
        <p class="muted small">Read-only connections stay read-only for agents too, even with full access. Production connections should rarely be above "Ask me before writes".</p>
      {/if}
    </section>
  </div>
</div>

<style>
  .wrap { height: 100%; overflow: auto; display: flex; justify-content: center; padding: 32px 24px; }
  .col { width: min(720px, 100%); display: flex; flex-direction: column; gap: 24px; min-width: 0; }
  h1 { margin: 0; font-size: var(--fs-hero); font-weight: 500; letter-spacing: -0.01em; }
  h2 { margin: 0 0 8px; font-size: var(--fs); font-weight: 500; display: flex; align-items: center; gap: 8px; }
  .lead { margin: -12px 0 0; color: var(--text-2); max-width: 66ch; text-wrap: pretty; }
  .small { font-size: var(--fs-sm); margin: 8px 0; }
  .err { color: var(--danger); }
  .codebox { position: relative; }
  .codebox pre, .code { margin: 0; padding: 12px; background: var(--bg); border: 1px solid var(--line); border-radius: var(--r); overflow: auto; white-space: pre-wrap; word-break: break-word; max-height: 260px; }
  .copy { position: absolute; top: 6px; right: 6px; height: 24px; background: var(--surface-2); }
  .cmd { display: flex; align-items: center; gap: 8px; margin-top: 8px; min-width: 0; }
  .cmd code { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .list { display: flex; flex-direction: column; }
  .cr { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--line); min-height: 44px; }
  .cr:last-child { border-bottom: 0; }
  .nm { font-weight: 500; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sp { flex: 1; }
  .approvals { border: 1px solid var(--warning); background: var(--warning-soft); border-radius: var(--r-lg); padding: 12px; }
  .ap { padding: 12px; margin-top: 8px; display: flex; flex-direction: column; gap: 8px; }
  .aph { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .aph .muted { margin-left: auto; font-size: var(--fs-sm); }
  .why { margin: 0; padding-left: 18px; color: var(--warning); font-size: var(--fs-sm); }
  .apb { display: flex; gap: 8px; }
</style>

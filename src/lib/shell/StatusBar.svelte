<script lang="ts">
  import { onMount } from 'svelte';
  import { Sun, Moon, Rows3, X, Download } from 'lucide-svelte';
  import { ws, type Density } from '../state/workspace.svelte';
  import { DbIcon, Dialog, EnvBadge, IconButton, Menu, Spinner, tooltip, type MenuItem } from '../ui';
  import { resolvedTheme, toggleTheme } from './coreCommands';
  import { initUpdater, installUpdate, updater } from './updater.svelte';

  onMount(() => { void initUpdater(); });

  let now = $state(Date.now());
  let densityBtn = $state<HTMLElement>();
  let menu = $state<MenuItem[] | null>(null);

  $effect(() => {
    if (!ws.busy) return;
    now = Date.now();
    const t = setInterval(() => (now = Date.now()), 100);
    return () => clearInterval(t);
  });

  const conn = $derived(ws.activeConnection);
  const version = $derived(conn ? ws.statusInfo[conn.id]?.serverVersion : undefined);
  const st = $derived(conn ? (ws.status[conn.id] ?? 'idle') : 'idle');
  const elapsed = $derived(ws.busy ? Math.max(0, now - ws.busy.startedAt) : 0);
  const fmt = (ms: number) => (ms < 1000 ? `${Math.round(ms / 100) * 100} ms` : `${(ms / 1000).toFixed(1)} s`);
  const dark = $derived(ws.settings.theme === 'system' ? resolvedTheme() === 'dark' : ws.settings.theme === 'dark');

  function densityMenu() {
    const opts: Density[] = ['compact', 'default', 'comfortable'];
    menu = opts.map((d) => ({ label: d[0].toUpperCase() + d.slice(1), checked: ws.settings.density === d, run: () => { ws.settings.density = d; } }));
  }
</script>

<footer class="bar">
  <div class="left">
    {#if conn}
      <span class="conn" use:tooltip={st === 'connected' ? 'Connected' : st === 'error' ? (ws.statusInfo[conn.id]?.error ?? 'Connection failed') : st === 'connecting' ? 'Connecting' : 'Not connected'}>
        <DbIcon kind={conn.kind} color={conn.color} size={12} />
        <span class="n">{conn.name}</span>
        {#if version}<span class="v">{version}</span>{/if}
        <span class="dot" class:ok={st === 'connected'} class:err={st === 'error'}></span>
      </span>
      <EnvBadge env={conn.env} />
      {#if conn.readOnly}<span class="ro">read-only</span>{/if}
    {:else}
      <span class="v">No connection</span>
    {/if}
    {#if ws.statusText}<span class="sep"></span><span class="txt num">{ws.statusText}</span>{/if}
  </div>
  <div class="mid">
    {#if ws.busy}
      <Spinner size={11} />
      <span class="lbl">{ws.busy.label}</span>
      <span class="num">{fmt(elapsed)}</span>
      {#if ws.busy.cancel}<button class="cancel" onclick={() => ws.busy?.cancel?.()}><X size={11} strokeWidth={2} /> Cancel</button>{/if}
    {/if}
  </div>
  <div class="right">
    {#if updater.available}
      <button class="upd" onclick={() => (updater.dialogOpen = true)}><Download size={11} strokeWidth={2} /> Update available · v{updater.available.version}</button>
    {/if}
    <span bind:this={densityBtn} style="display:inline-flex">
      <IconButton icon={Rows3} label="Density: {ws.settings.density}" size={13} onclick={densityMenu} />
    </span>
    <IconButton icon={dark ? Sun : Moon} label={dark ? 'Switch to light theme' : 'Switch to dark theme'} shortcut="Mod+Shift+L" size={13} onclick={toggleTheme} />
    <span class="ver">Kaleidb 0.1</span>
  </div>
</footer>

<Dialog bind:open={updater.dialogOpen} title="Kaleidb {updater.available ? 'v' + updater.available.version : ''} is available" width={520} dismissable={!updater.installing}>
  {#if updater.available}
    <p class="cur">You have v{updater.currentVersion}. Your connections and settings are kept.</p>
    {#if updater.available.notes}<pre class="notes selectable">{updater.available.notes}</pre>{/if}
    {#if updater.installing}
      <div class="prog" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={updater.progress >= 0 ? Math.round(updater.progress * 100) : undefined}>
        <span style:width={updater.progress >= 0 ? `${updater.progress * 100}%` : '100%'} class:ind={updater.progress < 0}></span>
      </div>
      <p class="cur">Downloading and installing. Kaleidb restarts when it's done.</p>
    {/if}
    {#if updater.error}<p class="uerr">{updater.error}</p>{/if}
  {/if}
  {#snippet footer()}
    <button class="btn btn-lg" disabled={updater.installing} onclick={() => (updater.dialogOpen = false)}>Later</button>
    <button class="btn btn-lg btn-primary" disabled={updater.installing} onclick={installUpdate}>{updater.installing ? 'Installing' : 'Install and restart'}</button>
  {/snippet}
</Dialog>

{#if menu}<Menu items={menu} anchor={densityBtn} align="end" onclose={() => (menu = null)} />{/if}

<style>
  .bar { display: flex; align-items: center; justify-content: space-between; gap: 12px; height: 24px; flex: none; padding: 0 6px 0 12px; background: var(--surface-1); border-top: 1px solid var(--line); font-size: var(--fs-micro); color: var(--muted); }
  .left, .mid, .right { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .left { flex: 1; }
  .mid { flex: none; }
  .right { flex: none; gap: 2px; }
  .right :global(.ib) { width: 22px; height: 20px; }
  .conn { display: inline-flex; align-items: center; gap: 6px; min-width: 0; color: var(--text-2); }
  .n { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 22ch; }
  .v { color: var(--faint); white-space: nowrap; }
  .dot { width: 6px; height: 6px; border-radius: 50%; box-shadow: inset 0 0 0 1.5px var(--faint); }
  .dot.ok { background: var(--accent); box-shadow: none; }
  .dot.err { background: var(--danger); box-shadow: none; }
  .bar :global(.badge) { height: 16px; }
  .ro { color: var(--warning); }
  .sep { width: 1px; height: 12px; background: var(--line-strong); }
  .txt { color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .lbl { color: var(--text-2); max-width: 28ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cancel { display: inline-flex; align-items: center; gap: 3px; height: 18px; padding: 0 6px; border: 1px solid var(--line-strong); border-radius: var(--r-sm); background: transparent; color: var(--text-2); cursor: pointer; font-size: var(--fs-micro); }
  .cancel:hover { background: var(--hover); color: var(--text); }
  .ver { padding: 0 6px; color: var(--faint); white-space: nowrap; }
  .upd { display: inline-flex; align-items: center; gap: 4px; height: 18px; padding: 0 8px; margin-right: 4px; border: 1px solid var(--accent); border-radius: var(--r-sm); background: var(--accent-soft); color: var(--accent); cursor: pointer; font-size: var(--fs-micro); white-space: nowrap; }
  .upd:hover { filter: brightness(1.1); }
  .cur { margin: 0 0 12px; color: var(--text-2); }
  .notes { margin: 0 0 12px; padding: 10px 12px; background: var(--bg); border: 1px solid var(--line); border-radius: var(--r); max-height: 240px; overflow: auto; white-space: pre-wrap; word-break: break-word; font: inherit; color: var(--text); }
  .prog { height: 4px; border-radius: 2px; background: var(--line); overflow: hidden; margin-bottom: 8px; }
  .prog span { display: block; height: 100%; background: var(--accent); transition: width var(--dur) var(--ease); }
  .prog span.ind { opacity: 0.6; }
  .uerr { margin: 0; color: var(--danger); }
  @media (max-width: 900px) { .ver, .v { display: none; } }
</style>

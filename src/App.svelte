<script lang="ts">
  import { onMount } from 'svelte';
  import { PanelLeftOpen, ShieldAlert } from 'lucide-svelte';
  import { initBackend } from './lib/api';
  import { dispatchShortcut } from './lib/state/commands.svelte';
  import { ws } from './lib/state/workspace.svelte';
  import { IconButton, Splitter, Spinner } from './lib/ui';
  import Sidebar from './lib/shell/Sidebar.svelte';
  import TabBar from './lib/shell/TabBar.svelte';
  import TabContent from './lib/shell/TabContent.svelte';
  import StatusBar from './lib/shell/StatusBar.svelte';
  import ConnectionDialog from './lib/shell/ConnectionDialog.svelte';
  import CommandPalette from './lib/shell/CommandPalette.svelte';
  import ConfirmDialog from './lib/shell/ConfirmDialog.svelte';
  import Toasts from './lib/shell/Toasts.svelte';
  import { cycleTab, registerCoreCommands } from './lib/shell/coreCommands';
  import { registerVizCommands } from './lib/viz/commands';
  import { startMcpPolling } from './lib/shell/mcp.svelte';

  let ready = $state(false);
  let loadError = $state('');
  let systemDark = $state(true);

  registerCoreCommands();
  registerVizCommands();

  onMount(() => {
    const mq = matchMedia('(prefers-color-scheme: dark)');
    systemDark = mq.matches;
    const onMq = (e: MediaQueryListEvent) => (systemDark = e.matches);
    mq.addEventListener('change', onMq);
    initBackend()
      .then(() => ws.loadConnections())
      .then(() => {
        ready = true;
        if (!ws.tabs.length) ws.openTab({ kind: 'welcome', title: 'Welcome' });
        startMcpPolling();
      })
      .catch((e) => (loadError = e?.message ?? String(e)));
    return () => mq.removeEventListener('change', onMq);
  });

  // Theme and density on <html>.
  $effect(() => {
    const t = ws.settings.theme;
    document.documentElement.dataset.theme = t === 'system' ? (systemDark ? 'dark' : 'light') : t;
  });
  $effect(() => { document.documentElement.dataset.density = ws.settings.density; });
  // Persist settings whenever any of them change.
  $effect(() => { ws.saveSettings(); });
  $effect(() => { document.title = ws.activeTab ? `${ws.activeTab.title} · Kaleidb` : 'Kaleidb'; });

  function onkeydown(e: KeyboardEvent) {
    if (dispatchShortcut(e)) return;
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === 'Tab' && e.ctrlKey && !e.altKey) { e.preventDefault(); cycleTab(e.shiftKey ? -1 : 1); return; }
    if (mod && !e.shiftKey && !e.altKey && /^[1-9]$/.test(e.key)) {
      const t = e.key === '9' ? ws.tabs.at(-1) : ws.tabs[Number(e.key) - 1];
      if (t) { e.preventDefault(); ws.activeTabId = t.id; if (t.connectionId) ws.activeConnectionId = t.connectionId; }
    }
  }

  const prod = $derived(ws.activeConnection?.env === 'prod' ? ws.activeConnection : undefined);
</script>

<svelte:window {onkeydown} />

{#if !ready}
  <div class="boot">
    {#if loadError}
      <p class="err">Couldn't start Kaleidb. {loadError}</p>
      <button class="btn" onclick={() => location.reload()}>Reload</button>
    {:else}<Spinner size={18} />{/if}
  </div>
{:else}
  <div class="app">
    <div class="body">
      <Splitter bind:size={ws.sidebarWidth} min={200} max={460} storageKey="sidebar" collapsed={ws.sidebarCollapsed} label="Resize sidebar">
        {#snippet first()}<Sidebar />{/snippet}
        {#snippet second()}
          <main class="main">
            {#if prod}
              <div class="prod" role="alert">
                <ShieldAlert size={13} strokeWidth={2} />
                <strong>Production</strong> · {prod.name} · {prod.readOnly ? 'read-only' : 'writes need confirmation'}
              </div>
            {/if}
            <div class="tabrow">
              {#if ws.sidebarCollapsed}
                <div class="reveal"><IconButton icon={PanelLeftOpen} label="Show sidebar" shortcut="Mod+B" onclick={() => (ws.sidebarCollapsed = false)} /></div>
              {/if}
              <div class="tabs"><TabBar /></div>
            </div>
            <TabContent />
          </main>
        {/snippet}
      </Splitter>
    </div>
    <StatusBar />
  </div>

  <ConnectionDialog />
  <CommandPalette />
  <ConfirmDialog />
  <Toasts />
{/if}

<style>
  .boot { height: 100%; display: grid; place-content: center; justify-items: center; gap: 12px; color: var(--muted); }
  .err { color: var(--danger); margin: 0; }
  .app { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  .body { flex: 1; min-height: 0; display: flex; }
  .main { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; background: var(--surface-2); }
  .prod { display: flex; align-items: center; gap: 6px; height: 22px; flex: none; padding: 0 12px; background: var(--danger-soft); color: var(--danger); border-top: 2px solid var(--danger); font-size: var(--fs-sm); }
  .prod strong { font-weight: 600; }
  .tabrow { display: flex; align-items: stretch; flex: none; background: var(--surface-1); border-bottom: 1px solid var(--line); min-width: 0; }
  .tabrow :global(.bar) { border-bottom: 0; }
  .tabs { flex: 1; min-width: 0; }
  .reveal { display: flex; align-items: center; padding: 0 4px 0 6px; }
</style>

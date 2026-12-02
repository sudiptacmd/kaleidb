<script lang="ts">
  import { onMount } from 'svelte';
  import type { Tab } from '../state/workspace.svelte';
  import { SquareTerminal } from 'lucide-svelte';
  import KeyBrowser from './KeyBrowser.svelte';
  import KeyDetail from './KeyDetail.svelte';
  import RedisConsole from './redis/RedisConsole.svelte';
  import { listen, registerNosqlCommands } from './bus';

  let { tab }: { tab: Tab } = $props();
  registerNosqlCommands();

  const connectionId = $derived(tab.connectionId ?? '');
  const path = $derived(tab.path ?? []);
  const db = $derived(path[0] ?? '0');

  let consoleOpen = $state<boolean>(tab.state.consoleOpen ?? false);
  let history = $state<string[]>(tab.state.history ?? []);
  let refreshToken = $state(0);
  $effect(() => { tab.state.consoleOpen = consoleOpen; tab.state.history = history; });

  onMount(() => listen(() => tab.id, (cmd) => {
    if (cmd === 'redis.console') consoleOpen = !consoleOpen;
    if (cmd === 'redis.refresh') refreshToken++;
  }));
</script>

<div class="kv">
  <div class="main">
    {#if path.length >= 2}
      <KeyDetail {connectionId} {path} {refreshToken} />
    {:else}
      <KeyBrowser {tab} {refreshToken} />
    {/if}
  </div>
  {#if consoleOpen}
    <div class="drawer"><RedisConsole {connectionId} {db} bind:history onclose={() => (consoleOpen = false)} /></div>
  {/if}
  <div class="strip">
    <button class="btn btn-ghost tg" class:on={consoleOpen} aria-pressed={consoleOpen} onclick={() => (consoleOpen = !consoleOpen)}>
      <SquareTerminal size={14} strokeWidth={1.75} />Console
    </button>
  </div>
</div>

<style>
  .kv { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-2); }
  .main { flex: 1; min-height: 0; }
  .drawer { height: 240px; flex: none; }
  .strip { display: flex; padding: 2px 8px; border-top: 1px solid var(--line); background: var(--surface-1); }
  .tg { height: 22px; font-size: var(--fs-sm); padding: 0 8px; }
  .tg.on { color: var(--accent); }
</style>

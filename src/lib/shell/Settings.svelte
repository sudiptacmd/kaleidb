<script lang="ts">
  import type { Tab } from '../state/workspace.svelte';
  import { ws } from '../state/workspace.svelte';
  import { Segmented, Select, Toggle } from '../ui';
  import { checkForUpdates, setAutoUpdate, updater } from './updater.svelte';

  let { tab }: { tab: Tab } = $props();

  const providers = [
    { value: 'none', label: 'None' }, { value: 'anthropic', label: 'Anthropic' }, { value: 'openai', label: 'OpenAI' },
    { value: 'gemini', label: 'Google Gemini' }, { value: 'ollama', label: 'Ollama (local)' },
  ] as const;
  const MODEL_HINT: Record<string, string> = { anthropic: 'claude-sonnet-4-5', openai: 'gpt-4o', gemini: 'gemini-2.0-flash', ollama: 'llama3.1' };
  const limits = [100, 500, 1000, 5000, 10000].map((n) => ({ value: n, label: n.toLocaleString() + ' rows' }));
  const ai = $derived(ws.settings.ai);
</script>

<div class="wrap">
  <div class="col">
    <h1>Settings</h1>

    <section>
      <h2>Appearance</h2>
      <div class="r"><div class="t"><span>Theme</span><em>System follows your operating system.</em></div>
        <Segmented label="Theme" bind:value={ws.settings.theme} options={[{ value: 'dark', label: 'Graphite' }, { value: 'light', label: 'Daylight' }, { value: 'system', label: 'System' }]} /></div>
      <div class="r"><div class="t"><span>Density</span><em>Row height in grids and lists.</em></div>
        <Segmented label="Density" bind:value={ws.settings.density} options={[{ value: 'compact', label: 'Compact' }, { value: 'default', label: 'Default' }, { value: 'comfortable', label: 'Comfortable' }]} /></div>
    </section>

    <section>
      <h2>Data</h2>
      <div class="r"><div class="t"><span>Row limit</span><em>Rows fetched per page and per query result.</em></div>
        <Select label="Row limit" bind:value={ws.settings.rowLimit} options={limits} width="140px" /></div>
      <div class="r"><div class="t"><span>Confirm writes on production</span><em>Ask before applying any change to a prod connection.</em></div>
        <Toggle label="Confirm writes on production" bind:checked={ws.settings.confirmWritesOnProd} /></div>
    </section>

    {#if updater.supported}
      <section>
        <h2>Updates</h2>
        <div class="r"><div class="t"><span>Kaleidb {updater.currentVersion ? 'v' + updater.currentVersion : ''}</span><em>{updater.available ? `Version ${updater.available.version} is available.` : 'Updates are signed and installed in place.'}</em></div>
          <button class="btn" disabled={updater.checking || updater.installing} onclick={() => checkForUpdates(true)}>{updater.checking ? 'Checking' : 'Check for updates'}</button></div>
        <div class="r"><div class="t"><span>Check automatically</span><em>Look for a new version when Kaleidb starts.</em></div>
          <Toggle label="Check for updates automatically" checked={updater.auto} onchange={setAutoUpdate} /></div>
      </section>
    {/if}

    <section>
      <h2>AI assistant</h2>
      <p class="note">Used for the query assistant. Your key is stored on this device only and is sent only to the provider you choose.</p>
      <div class="r"><div class="t"><span>Provider</span></div>
        <Select label="AI provider" bind:value={ws.settings.ai.provider} options={[...providers]} width="180px" /></div>
      {#if ai.provider !== 'none'}
        <div class="r"><div class="t"><label for="ai-model">Model</label></div>
          <input id="ai-model" class="input w" bind:value={ws.settings.ai.model} placeholder={MODEL_HINT[ai.provider]} spellcheck="false" autocomplete="off" /></div>
        {#if ai.provider !== 'ollama'}
          <div class="r"><div class="t"><label for="ai-key">API key</label></div>
            <input id="ai-key" class="input w" type="password" bind:value={ws.settings.ai.apiKey} placeholder="Paste your key" autocomplete="off" /></div>
        {/if}
        <div class="r"><div class="t"><label for="ai-url">Base URL</label><em>{ai.provider === 'ollama' ? 'Where Ollama is running.' : 'Optional. Use for a proxy or compatible gateway.'}</em></div>
          <input id="ai-url" class="input w mono" bind:value={ws.settings.ai.baseUrl} placeholder={ai.provider === 'ollama' ? 'http://localhost:11434' : 'Default'} spellcheck="false" autocomplete="off" /></div>
      {/if}
    </section>
  </div>
</div>

<style>
  .wrap { height: 100%; overflow: auto; display: flex; justify-content: center; padding: 32px 24px; }
  .col { width: min(640px, 100%); display: flex; flex-direction: column; gap: 24px; }
  h1 { margin: 0; font-size: var(--fs-hero); font-weight: 500; letter-spacing: -0.01em; }
  h2 { margin: 0 0 4px; font-size: var(--fs-sm); font-weight: 500; color: var(--muted); }
  section { display: flex; flex-direction: column; }
  .r { display: flex; align-items: center; justify-content: space-between; gap: 16px; min-height: 52px; padding: 8px 0; border-bottom: 1px solid var(--line); }
  .t { display: flex; flex-direction: column; min-width: 0; }
  .t em { font-style: normal; color: var(--muted); font-size: var(--fs-sm); }
  .w { width: min(260px, 50%); }
  .note { margin: 0 0 4px; color: var(--muted); font-size: var(--fs-sm); }
  @media (max-width: 640px) { .r { flex-wrap: wrap; } }
</style>

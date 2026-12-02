<script lang="ts">
  import { untrack } from 'svelte';
  import { ArrowLeft, Link2, Eye, EyeOff, ChevronRight, Check, CircleAlert, ShieldAlert, FolderOpen } from 'lucide-svelte';
  import {
    api, uid, DEFAULT_PORT, KIND_LABEL, PARADIGM, type AiAccess, type ConnectionConfig, type DbKind, type EnvTag, type Paradigm, type TestResult,
  } from '../api';
  import { ws } from '../state/workspace.svelte';
  import { toast } from '../state/commands.svelte';
  import { DbIcon, Dialog, Segmented, Select, Spinner, Toggle } from '../ui';
  import { parseConnectionUrl, type ParsedConnection } from './connUrl';
  import { focusConnection } from './actions';

  const ENGINES: { group: string; paradigm: Paradigm; items: { kind: DbKind; note: string }[] }[] = [
    { group: 'SQL', paradigm: 'sql', items: [
      { kind: 'postgres', note: 'Relational, extensible' },
      { kind: 'mysql', note: 'Relational, widely hosted' },
      { kind: 'mariadb', note: 'MySQL-compatible' },
      { kind: 'sqlite', note: 'A single local file' },
    ] },
    { group: 'Document', paradigm: 'document', items: [{ kind: 'mongodb', note: 'Collections of JSON documents' }] },
    { group: 'Key-value', paradigm: 'keyvalue', items: [{ kind: 'redis', note: 'In-memory keys and streams' }] },
    { group: 'Vector', paradigm: 'vector', items: [
      { kind: 'qdrant', note: 'Vector search engine' },
      { kind: 'chroma', note: 'Embeddings database' },
    ] },
  ];

  const ENVS: { value: EnvTag; label: string }[] = [
    { value: 'local', label: 'Local' }, { value: 'dev', label: 'Dev' }, { value: 'staging', label: 'Staging' }, { value: 'prod', label: 'Production' },
  ];
  const AI: { value: AiAccess; label: string; text: string }[] = [
    { value: 'off', label: 'Off', text: 'AI agents cannot see this connection.' },
    { value: 'read', label: 'Read only', text: 'Agents can look at schemas and run SELECT queries.' },
    { value: 'approve', label: 'Ask me before writes', text: 'Reads run freely. Every write waits for your approval.' },
    { value: 'write', label: 'Full access', text: 'Agents can read and write without asking. Avoid on production.' },
  ];
  const COLOR_TOKENS = ['--db-postgres', '--db-mongodb', '--db-mysql', '--db-redis', '--db-qdrant', '--db-chroma', '--db-duckdb'];

  const open = $derived(ws.connectionDialog.open);
  const editing = $derived(ws.connectionDialog.editing ?? null);

  let step = $state<'pick' | 'form'>('pick');
  let urlInput = $state('');
  let urlNote = $state('');
  let detected = $state<ParsedConnection | null>(null);

  let kind = $state<DbKind>('postgres');
  let name = $state('');
  let nameTouched = $state(false);
  let host = $state('localhost');
  let port = $state('');
  let user = $state('');
  let password = $state('');
  let showPw = $state(false);
  let savePw = $state(true);
  let database = $state('');
  let file = $state('');
  let ssl = $state(false);
  let env = $state<EnvTag>('local');
  let readOnly = $state(false);
  let roTouched = $state(false);
  let ai = $state<AiAccess>('read');
  let aiTouched = $state(false);
  let color = $state<string | undefined>(undefined);
  let folder = $state('');
  let options = $state<Record<string, string>>({});
  let sshOn = $state(false);
  let sshOpen = $state(false);
  let sshHost = $state('');
  let sshPort = $state('22');
  let sshUser = $state('');
  let sshKey = $state('');

  let testing = $state(false);
  let result = $state<TestResult | null>(null);
  let saving = $state(false);
  let swatches = $state<string[]>([]);
  let dialogOpen = $state(false);

  const paradigm = $derived(PARADIGM[kind]);
  const isFile = $derived(kind === 'sqlite' || kind === 'duckdb');
  const defaultPort = $derived(DEFAULT_PORT[kind]);

  function reset() {
    step = 'pick'; urlInput = ''; urlNote = ''; detected = null;
    kind = 'postgres'; name = ''; nameTouched = false; host = 'localhost'; port = ''; user = ''; password = ''; showPw = false; savePw = true;
    database = ''; file = ''; ssl = false; env = 'local'; readOnly = false; roTouched = false; ai = 'read'; aiTouched = false; color = undefined; folder = ''; options = {};
    sshOn = false; sshOpen = false; sshHost = ''; sshPort = '22'; sshUser = ''; sshKey = '';
    result = null; testing = false; saving = false;
  }

  function prefill(c: ConnectionConfig) {
    kind = c.kind; name = c.name; nameTouched = true; host = c.host ?? ''; port = c.port ? String(c.port) : ''; user = c.user ?? '';
    database = c.database ?? ''; file = c.file ?? ''; ssl = !!c.ssl; env = c.env; readOnly = c.readOnly; roTouched = true;
    ai = c.aiAccess; aiTouched = true; color = c.color; folder = c.folder ?? ''; options = { ...(c.options ?? {}) }; savePw = c.options?.passwordStorage !== 'session';
    if (c.ssh) { sshOn = true; sshOpen = true; sshHost = c.ssh.host; sshPort = String(c.ssh.port); sshUser = c.ssh.user; sshKey = c.ssh.keyPath ?? ''; }
    step = 'form';
  }

  // Reset or prefill each time the dialog opens.
  $effect(() => {
    const isOpen = open;
    untrack(() => {
      if (isOpen && !dialogOpen) {
        reset();
        const e = ws.connectionDialog.editing;
        if (e) prefill(e);
        swatches = COLOR_TOKENS.map((t) => getComputedStyle(document.documentElement).getPropertyValue(t).trim()).filter(Boolean);
      }
      dialogOpen = isOpen;
    });
  });
  function onclose() { ws.connectionDialog = { open: false }; }

  function suggestName() {
    if (isFile) return file ? file.split(/[\\/]/).pop()!.replace(/\.(db|sqlite3?|db3)$/i, '') : '';
    const h = host && host !== 'localhost' && host !== '127.0.0.1' ? host.split('.')[0] : '';
    return database ? (h ? `${database} on ${h}` : database) : h ? h : host ? `${KIND_LABEL[kind]} local` : '';
  }
  $effect(() => { if (step === 'form' && !nameTouched) name = suggestName(); });

  function applyEnv(e: EnvTag) {
    env = e;
    if (!roTouched) readOnly = e === 'prod';
    if (!aiTouched) ai = e === 'local' || e === 'dev' ? 'read' : 'off';
  }

  function chooseKind(k: DbKind) {
    kind = k; step = 'form';
    host = PARADIGM[k] === 'sql' && (k === 'sqlite') ? '' : 'localhost';
    port = ''; result = null;
  }

  function applyParsed(p: ParsedConnection) {
    kind = p.kind;
    host = p.host ?? (p.kind === 'sqlite' ? '' : 'localhost');
    port = p.port ? String(p.port) : '';
    user = p.user ?? ''; password = p.password ?? '';
    database = p.database ?? ''; file = p.file ?? ''; ssl = !!p.ssl; options = p.options ?? {};
    result = null; step = 'form';
  }

  function onUrlInput(auto: boolean) {
    const s = urlInput.trim();
    if (!s) { detected = null; urlNote = ''; return; }
    const p = parseConnectionUrl(s);
    detected = p;
    urlNote = p ? '' : /:\/\//.test(s) || s.length > 12 ? "Couldn't recognise that. Try postgres://user:pass@host:5432/db, a mongodb:// or redis:// URL, or a file path." : '';
    if (p && auto) applyParsed(p);
  }
  function onUrlPaste() {
    // Wait for the pasted value to land in the input.
    setTimeout(() => onUrlInput(true), 0);
  }

  function describe(p: ParsedConnection) {
    if (p.file) return p.file;
    return `${p.user ? p.user + '@' : ''}${p.host ?? ''}${p.port ? ':' + p.port : ''}${p.database ? '/' + p.database : ''}`;
  }

  function build(): ConnectionConfig {
    const c: ConnectionConfig = {
      id: editing?.id ?? uid('c_'),
      name: name.trim() || suggestName() || KIND_LABEL[kind],
      kind, env, readOnly, aiAccess: ai,
      color, folder: folder.trim() || undefined,
      options: Object.keys(options).length ? options : undefined,
      createdAt: editing?.createdAt, lastUsedAt: editing?.lastUsedAt,
    };
    if (isFile) c.file = file.trim();
    else {
      c.host = host.trim() || 'localhost';
      c.port = port ? Number(port) : defaultPort;
      if (user.trim()) c.user = user.trim();
      if (database.trim()) c.database = database.trim();
      c.ssl = ssl;
    }
    if (sshOn && sshHost.trim() && !isFile) c.ssh = { host: sshHost.trim(), port: Number(sshPort) || 22, user: sshUser.trim(), keyPath: sshKey.trim() || undefined };
    return c;
  }

  const portNum = $derived(port ? Number(port) : defaultPort);
  const valid = $derived(isFile ? !!file.trim() : !!host.trim() && (!port || (Number(port) > 0 && Number(port) < 65536)));

  function humanHint(err: string): string {
    const e = err.toLowerCase();
    const where = isFile ? file : `${host || 'localhost'}:${portNum ?? ''}`;
    if (/refused|econnrefused/.test(e)) return `Is the server running and reachable on port ${portNum ?? 'the configured port'}?`;
    if (/timed? ?out|timeout/.test(e)) return `${where} didn't answer in time. Check the host, firewall or VPN.`;
    if (/resolve|enotfound|getaddrinfo|dns|name or service/.test(e)) return `Couldn't find ${host}. Check the spelling of the host.`;
    if (/password|authenticat|access denied|auth/.test(e)) return 'The server rejected the login. Check the user name and password.';
    if (/does not exist|unknown database|no such database/.test(e)) return "That database doesn't exist on the server. Check its name.";
    if (/ssl|tls|certificate/.test(e)) return 'The SSL setting may not match the server. Try switching it.';
    if (/no such file|unable to open|not a database|enoent/.test(e)) return 'Check the file path and that it is a database file.';
    return 'Check the details above and try again.';
  }

  async function test() {
    if (!valid) return;
    testing = true; result = null;
    try {
      result = await api.testConnection({ config: build(), password: password || null });
    } catch (e: any) {
      result = { ok: false, error: e?.message ?? String(e) };
    } finally { testing = false; }
  }

  async function save() {
    if (!valid || saving) return;
    saving = true;
    try {
      const cfg = build();
      // Unticked "save": the backend keeps the password in memory for this session only.
      const opts = { ...(cfg.options ?? {}) };
      if (savePw) delete opts.passwordStorage;
      else opts.passwordStorage = 'session';
      cfg.options = Object.keys(opts).length ? opts : undefined;
      const pw = password ? password : editing ? undefined : null;
      const saved = await api.saveConnection({ config: cfg, password: pw });
      await ws.loadConnections();
      onclose();
      toast('success', editing ? `Saved ${saved.name}.` : `Added ${saved.name}.`);
      if (editing) {
        // Reconnect so new settings take effect.
        if (ws.status[saved.id] === 'connected') { await api.disconnect({ id: saved.id }).catch(() => {}); ws.status[saved.id] = 'idle'; }
      }
      await focusConnection(saved.id);
    } catch (e: any) {
      toast('error', `Couldn't save the connection. ${e?.message ?? ''}`.trim());
    } finally { saving = false; }
  }

  async function browseFile() {
    const f = await api.openFile({ extensions: ['db', 'sqlite', 'sqlite3'] }).catch(() => null);
    if (f) file = f.name;
  }

  function formKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void save(); }
    else if (e.key === 'Enter' && (e.target as HTMLElement).tagName === 'INPUT' && step === 'form') { e.preventDefault(); void save(); }
  }

  const aiText = $derived(AI.find((a) => a.value === ai)?.text ?? '');
</script>

<Dialog {open} {onclose} width={step === 'pick' ? 620 : 560} initialFocus={step === 'pick' ? '[data-url]' : '[data-first]'}>
  {#snippet titleSnippet()}
    {#if step === 'form' && !editing}
      <button class="back" aria-label="Back to engines" onclick={() => { step = 'pick'; result = null; }}><ArrowLeft size={15} strokeWidth={1.75} /></button>
    {/if}
    {#if step === 'pick'}Connect a database{:else}
      <DbIcon {kind} size={16} /> {editing ? `Edit ${editing.name}` : `New ${KIND_LABEL[kind]} connection`}
    {/if}
  {/snippet}

  {#if step === 'pick'}
    <div class="url">
      <label class="label" for="cx-url">Have a connection URL? Paste it and we'll fill in the rest.</label>
      <div class="urlbox">
        <Link2 size={14} strokeWidth={1.75} />
        <input
          id="cx-url" data-url class="input input-lg" placeholder="postgres://user:password@host:5432/dbname" spellcheck="false" autocomplete="off"
          bind:value={urlInput} oninput={() => onUrlInput(false)} onpaste={onUrlPaste}
          onkeydown={(e) => { if (e.key === 'Enter' && detected) { e.preventDefault(); applyParsed(detected); } }}
        />
      </div>
      {#if detected}
        <div class="detect" role="status">
          <DbIcon kind={detected.kind} />
          <span>Detected <strong>{KIND_LABEL[detected.kind]}</strong> <span class="muted mono">{describe(detected)}</span></span>
          <button class="btn btn-primary" onclick={() => applyParsed(detected!)}>Continue</button>
        </div>
      {:else if urlNote}
        <p class="hint err"><CircleAlert size={13} strokeWidth={1.75} /> {urlNote}</p>
      {/if}
    </div>

    <div class="or"><span>or choose an engine</span></div>

    {#each ENGINES as g}
      <section>
        <h3>{g.group}</h3>
        <div class="grid">
          {#each g.items as it}
            <button class="card" onclick={() => chooseKind(it.kind)}>
              <DbIcon kind={it.kind} tile size={16} />
              <span class="t"><strong>{KIND_LABEL[it.kind]}</strong><span>{it.note}</span></span>
            </button>
          {/each}
        </div>
      </section>
    {/each}
  {:else}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="form" onkeydown={formKey}>
      <div class="f">
        <label class="label" for="cx-name">Name</label>
        <input id="cx-name" class="input input-lg" bind:value={name} oninput={() => (nameTouched = true)} placeholder="Name this connection" autocomplete="off" />
      </div>

      {#if isFile}
        <div class="f">
          <label class="label" for="cx-file">Database file</label>
          <div class="row">
            <input id="cx-file" data-first class="input input-lg grow mono" bind:value={file} placeholder="/path/to/database.sqlite" spellcheck="false" autocomplete="off" />
            <button class="btn btn-lg" onclick={browseFile}><FolderOpen size={14} strokeWidth={1.75} /> Browse</button>
          </div>
        </div>
      {:else}
        <div class="row">
          <div class="f grow">
            <label class="label" for="cx-host">Host</label>
            <input id="cx-host" data-first class="input input-lg" bind:value={host} placeholder="localhost" spellcheck="false" autocomplete="off" />
          </div>
          <div class="f" style="width:96px">
            <label class="label" for="cx-port">Port</label>
            <input id="cx-port" class="input input-lg num" bind:value={port} inputmode="numeric" placeholder={String(defaultPort ?? '')} autocomplete="off" />
          </div>
        </div>
        <div class="row">
          <div class="f grow">
            <label class="label" for="cx-user">{kind === 'redis' ? 'User (optional)' : paradigm === 'vector' ? 'User (optional)' : 'User'}</label>
            <input id="cx-user" class="input input-lg" bind:value={user} spellcheck="false" autocomplete="off" placeholder={kind === 'postgres' ? 'postgres' : kind === 'mysql' ? 'root' : ''} />
          </div>
          <div class="f grow">
            <label class="label" for="cx-pw">{paradigm === 'vector' ? 'API key' : 'Password'}</label>
            <div class="pw">
              <input id="cx-pw" class="input input-lg" type={showPw ? 'text' : 'password'} bind:value={password} autocomplete="new-password" placeholder={editing ? 'Unchanged' : ''} />
              <button class="eye" type="button" aria-label={showPw ? 'Hide password' : 'Show password'} onclick={() => (showPw = !showPw)}>
                {#if showPw}<EyeOff size={14} strokeWidth={1.75} />{:else}<Eye size={14} strokeWidth={1.75} />{/if}
              </button>
            </div>
          </div>
        </div>
        {#if paradigm !== 'keyvalue' && paradigm !== 'vector'}
          <div class="f">
            <label class="label" for="cx-db">{kind === 'mongodb' ? 'Default database (optional)' : 'Database'}</label>
            <input id="cx-db" class="input input-lg" bind:value={database} spellcheck="false" autocomplete="off" placeholder={kind === 'postgres' ? 'postgres' : ''} />
          </div>
        {/if}
        <div class="switches">
          <div class="sw"><Toggle bind:checked={ssl} label="Use SSL" /><span>Use SSL / TLS</span></div>
          <div class="sw"><Toggle bind:checked={savePw} label="Save password in keychain" /><span>Save password in keychain <em>Stored by your OS, never in plain text</em></span></div>
        </div>

        <div class="ssh">
          <button class="disc" aria-expanded={sshOpen} onclick={() => (sshOpen = !sshOpen)}>
            <span class="c" class:open={sshOpen}><ChevronRight size={13} strokeWidth={2} /></span> SSH tunnel
            {#if sshOn}<span class="chip chip-accent">on</span>{/if}
          </button>
          {#if sshOpen}
            <div class="sshbody">
              <div class="sw"><Toggle bind:checked={sshOn} label="Connect through an SSH tunnel" /><span>Connect through an SSH tunnel</span></div>
              {#if sshOn}
                <div class="row">
                  <div class="f grow"><label class="label" for="ssh-h">SSH host</label><input id="ssh-h" class="input input-lg" bind:value={sshHost} spellcheck="false" placeholder="bastion.example.com" /></div>
                  <div class="f" style="width:80px"><label class="label" for="ssh-p">Port</label><input id="ssh-p" class="input input-lg num" bind:value={sshPort} /></div>
                </div>
                <div class="row">
                  <div class="f grow"><label class="label" for="ssh-u">SSH user</label><input id="ssh-u" class="input input-lg" bind:value={sshUser} spellcheck="false" /></div>
                  <div class="f grow"><label class="label" for="ssh-k">Private key file</label><input id="ssh-k" class="input input-lg mono" bind:value={sshKey} spellcheck="false" placeholder="~/.ssh/id_ed25519" /></div>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      <hr class="divider" />

      <div class="f">
        <span class="label" id="env-l">Environment</span>
        <Segmented options={ENVS} value={env} label="Environment" onchange={applyEnv} />
        {#if env === 'prod'}
          <p class="why prod" role="status"><ShieldAlert size={13} strokeWidth={1.75} /> Production opens read-only so a stray click can't change live data. Prod tabs get a red banner. You can allow writes below.</p>
        {:else if env === 'staging'}
          <p class="why">Staging shows an amber badge in the sidebar so you don't mistake it for dev.</p>
        {/if}
      </div>

      <div class="switches">
        <div class="sw"><Toggle bind:checked={readOnly} label="Read-only" onchange={() => (roTouched = true)} /><span>Read-only <em>Blocks every write from the app and from AI agents</em></span></div>
      </div>

      <div class="f">
        <label class="label" for="cx-ai">AI access (MCP)</label>
        <Select options={AI} bind:value={ai} label="AI access" size="lg" onchange={() => (aiTouched = true)} />
        <p class="why">{aiText}{readOnly && ai === 'write' ? ' Read-only still blocks writes.' : ''}</p>
      </div>

      <div class="f">
        <span class="label">Color</span>
        <div class="sw-row" role="radiogroup" aria-label="Connection color">
          <button type="button" class="swatch auto" class:on={!color} role="radio" aria-checked={!color} aria-label="Default color" onclick={() => (color = undefined)}>
            <DbIcon {kind} size={12} />
          </button>
          {#each swatches as s}
            <button type="button" class="swatch" class:on={color === s} role="radio" aria-checked={color === s} aria-label="Color {s}" style:--c={s} onclick={() => (color = s)}>
              {#if color === s}<Check size={12} strokeWidth={2.5} />{/if}
            </button>
          {/each}
        </div>
      </div>

      {#if result}
        <div class="result" class:ok={result.ok} role="status">
          {#if result.ok}
            <Check size={15} strokeWidth={2} />
            <div><strong>Connected</strong> in {result.latencyMs ?? '?'} ms{#if result.serverVersion} · <span class="mono">{result.serverVersion}</span>{/if}</div>
          {:else}
            <CircleAlert size={15} strokeWidth={1.75} />
            <div><strong>Couldn't connect.</strong> <span class="mono small">{result.error}</span><br />{humanHint(result.error ?? '')}</div>
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {#snippet footer()}
    {#if step === 'form'}
      <button class="btn btn-lg" onclick={test} disabled={!valid || testing}>
        {#if testing}<Spinner size={13} /> Testing{:else}Test connection{/if}
      </button>
      <span class="grow"></span>
      <button class="btn btn-lg btn-ghost" onclick={onclose}>Cancel</button>
      <button class="btn btn-lg btn-primary" onclick={save} disabled={!valid || saving}>
        {#if saving}<Spinner size={13} />{/if}{editing ? 'Save changes' : 'Save and connect'}
      </button>
    {:else}
      <button class="btn btn-lg btn-ghost" onclick={onclose}>Cancel</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .back { display: inline-grid; place-items: center; width: 24px; height: 24px; border: 0; background: transparent; color: var(--muted); border-radius: var(--r); cursor: pointer; margin-left: -6px; }
  .back:hover { background: var(--hover); color: var(--text); }
  .url { display: flex; flex-direction: column; gap: 8px; }
  .urlbox { position: relative; display: flex; align-items: center; color: var(--faint); }
  .urlbox > :global(svg) { position: absolute; left: 10px; pointer-events: none; }
  .urlbox .input { width: 100%; padding-left: 32px; font-family: var(--font-mono); font-size: var(--fs-mono); }
  .detect { display: flex; align-items: center; gap: 8px; padding: 8px 8px 8px 12px; border: 1px solid var(--line-strong); background: var(--accent-soft); border-radius: var(--r); }
  .detect > span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hint { margin: 0; display: flex; gap: 6px; align-items: flex-start; font-size: var(--fs-sm); }
  .hint.err { color: var(--warning); }
  .or { display: flex; align-items: center; gap: 12px; margin: 16px 0 12px; color: var(--muted); font-size: var(--fs-sm); }
  .or::before, .or::after { content: ''; flex: 1; height: 1px; background: var(--line); }
  section { margin-bottom: 12px; }
  h3 { margin: 0 0 6px; font-size: var(--fs-sm); font-weight: 500; color: var(--muted); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(176px, 1fr)); gap: 8px; }
  .card {
    display: flex; align-items: center; gap: 10px; padding: 10px; text-align: left; cursor: pointer;
    border: 1px solid var(--line-strong); border-radius: var(--r-lg); background: var(--surface-2); color: var(--text);
    transition: border-color var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease), transform var(--dur-fast) var(--ease);
  }
  .card:hover { border-color: var(--accent); background: var(--hover); }
  .card:active { transform: scale(0.985); }
  .t { display: flex; flex-direction: column; min-width: 0; }
  .t strong { font-weight: 500; }
  .t span { color: var(--muted); font-size: var(--fs-sm); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  .form { display: flex; flex-direction: column; gap: 12px; }
  .f { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .row { display: flex; gap: 8px; align-items: flex-end; }
  .grow { flex: 1; min-width: 0; }
  .pw { position: relative; display: flex; }
  .pw .input { width: 100%; padding-right: 32px; }
  .eye { position: absolute; right: 2px; top: 2px; width: 28px; height: 28px; border: 0; background: transparent; color: var(--muted); border-radius: var(--r); cursor: pointer; display: grid; place-items: center; }
  .eye:hover { color: var(--text); background: var(--hover); }
  .switches { display: flex; flex-direction: column; gap: 8px; }
  .sw { display: flex; align-items: flex-start; gap: 10px; }
  .sw :global(button) { margin-top: 1px; }
  .sw span { color: var(--text); }
  .sw em { display: block; font-style: normal; color: var(--muted); font-size: var(--fs-sm); }
  .disc { display: inline-flex; align-items: center; gap: 6px; border: 0; background: transparent; color: var(--text-2); cursor: pointer; padding: 2px 0; border-radius: var(--r-sm); }
  .disc:hover { color: var(--text); }
  .c { display: inline-flex; transition: transform var(--dur-fast) var(--ease); }
  .c.open { transform: rotate(90deg); }
  .sshbody { display: flex; flex-direction: column; gap: 10px; margin-top: 8px; padding: 12px; border: 1px solid var(--line); border-radius: var(--r-lg); background: var(--surface-1); }
  .why { margin: 4px 0 0; color: var(--muted); font-size: var(--fs-sm); display: flex; gap: 6px; align-items: flex-start; text-wrap: pretty; }
  .why.prod { color: var(--danger); background: var(--danger-soft); padding: 8px 10px; border-radius: var(--r); }
  .why :global(svg) { flex: none; margin-top: 2px; }
  .sw-row { display: flex; gap: 8px; flex-wrap: wrap; }
  .swatch { width: 24px; height: 24px; border-radius: 50%; border: 2px solid transparent; background: var(--c); color: var(--on-accent); display: grid; place-items: center; cursor: pointer; padding: 0; transition: transform var(--dur-fast) var(--ease); }
  .swatch:hover { transform: scale(1.1); }
  .swatch.on { box-shadow: 0 0 0 2px var(--surface-3), 0 0 0 4px var(--text-2); }
  .swatch.auto { background: var(--surface-1); border-color: var(--line-strong); }
  .result { display: flex; gap: 10px; align-items: flex-start; padding: 10px 12px; border-radius: var(--r); background: var(--danger-soft); color: var(--text); }
  .result :global(svg) { color: var(--danger); margin-top: 2px; flex: none; }
  .result.ok { background: var(--accent-soft); }
  .result.ok :global(svg) { color: var(--accent); }
  .small { font-size: var(--fs-sm); color: var(--muted); }
</style>

<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api, type KeyInspect } from '../api';
  import { ws } from '../state/workspace.svelte';
  import { confirmAction } from '../state/dialogs.svelte';
  import { toast } from '../state/commands.svelte';
  import { Copy, RefreshCw, Trash2, Clock, Save, Undo2, InfinityIcon } from 'lucide-svelte';
  import TypeBadge from './parts/TypeBadge.svelte';
  import Skeleton from './parts/Skeleton.svelte';
  import ErrorState from './parts/ErrorState.svelte';
  import EmptyState from './parts/EmptyState.svelte';
  import JsonTree from './JsonTree.svelte';
  import StringEditor from './redis/StringEditor.svelte';
  import HashEditor from './redis/HashEditor.svelte';
  import ListEditor from './redis/ListEditor.svelte';
  import SetEditor from './redis/SetEditor.svelte';
  import ZsetEditor from './redis/ZsetEditor.svelte';
  import StreamView from './redis/StreamView.svelte';
  import { describeChange } from './redis/diff';
  import { deepEqual, formatBytes } from './jsonutil';
  import { copyText, fmtDuration, fmtNum, humanError, parseDuration } from './util';

  let { connectionId, path, refreshToken = 0, ondeleted }: {
    connectionId: string; path: string[]; refreshToken?: number; ondeleted?: () => void;
  } = $props();

  const conn = $derived(ws.connection(connectionId));
  const readOnly = $derived(!!conn?.readOnly);
  const isProd = $derived(conn?.env === 'prod');
  const keyName = $derived(path[1] ?? '');

  let info = $state<KeyInspect | null>(null);
  let original = $state<any>(null);
  let draft = $state<any>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let fetchedAt = $state(Date.now());
  let now = $state(Date.now());
  let seq = 0;

  function norm(type: string, v: any): any {
    switch (type) {
      case 'string': return typeof v === 'string' ? v : v == null ? '' : JSON.stringify(v);
      case 'hash': return Object.fromEntries(Object.entries(v ?? {}).map(([k, x]) => [k, String(x)]));
      case 'list': case 'set': return (v ?? []).map(String);
      case 'zset': return (v ?? []).map((p: any) => [String(p[0]), Number(p[1])]);
      default: return v;
    }
  }

  async function load() {
    const my = ++seq;
    loading = true; error = null;
    try {
      const r = await api.inspectKey({ connectionId, path });
      if (my !== seq) return;
      info = r;
      const raw: any = r.value;
      original = norm(r.type, JSON.parse(JSON.stringify(raw ?? null)));
      draft = $state.snapshot(original);
      fetchedAt = Date.now(); now = fetchedAt;
    } catch (e) {
      if (my === seq) error = humanError(e);
    } finally {
      if (my === seq) loading = false;
    }
  }

  $effect(() => { void [connectionId, JSON.stringify(path), refreshToken]; untrack(load); });
  onMount(() => { const t = setInterval(() => (now = Date.now()), 1000); return () => clearInterval(t); });

  const remaining = $derived(info?.ttl != null && info.ttl >= 0 ? info.ttl - (now - fetchedAt) / 1000 : null);
  const changed = $derived(info ? !deepEqual(original, draft) : false);
  const editableType = $derived(info ? ['string', 'hash', 'list', 'set', 'zset', 'json'].includes(info.type) : false);

  let ttlEditing = $state(false);
  let ttlText = $state('');
  let ttlErr = $state('');

  async function applyTtl(seconds: number | null) {
    if (!info) return;
    const code = seconds === null ? `PERSIST ${keyName}` : `EXPIRE ${keyName} ${seconds}`;
    const ok = await confirmAction({ title: seconds === null ? 'Remove expiry?' : `Expire in ${fmtDuration(seconds)}?`, body: seconds === null ? 'The key will stay until you delete it.' : 'The key is deleted automatically when the time runs out.', code, confirmLabel: seconds === null ? 'Persist key' : 'Set expiry', danger: isProd });
    if (!ok) return;
    try {
      await api.setKey({ connectionId, path, value: { ...$state.snapshot(info), value: $state.snapshot(original), ttl: seconds } });
      ttlEditing = false;
      toast('success', seconds === null ? 'Expiry removed' : 'Expiry updated');
      load();
    } catch (e) { toast('error', humanError(e)); }
  }
  function submitTtl() {
    const s = parseDuration(ttlText);
    if (s === null || s <= 0) { ttlErr = 'Use seconds or a unit, like 90, 15m, 2h or 7d'; return; }
    ttlErr = '';
    applyTtl(s);
  }

  async function save() {
    if (!info || !changed) return;
    const lines = describeChange(info.type, keyName, original, draft);
    const empty = (info.type === 'hash' && !Object.keys(draft).length) || (['list', 'set', 'zset'].includes(info.type) && !draft.length);
    if (empty) lines.push(`# an empty ${info.type} deletes the key`);
    const ok = await confirmAction({
      title: isProd ? `Write to ${keyName} on production?` : `Save changes to ${keyName}?`,
      body: `${lines.length} command${lines.length === 1 ? '' : 's'} will run.`,
      code: lines.join('\n'), confirmLabel: 'Save changes', danger: isProd || empty,
    });
    if (!ok) return;
    saving = true;
    try {
      await api.setKey({ connectionId, path, value: { ...$state.snapshot(info), value: $state.snapshot(draft) } });
      toast('success', 'Key saved');
      await load();
    } catch (e) { toast('error', humanError(e)); }
    finally { saving = false; }
  }

  async function del() {
    const ok = await confirmAction({ title: `Delete ${keyName}?`, body: 'The key and its value are removed immediately. This cannot be undone.', code: `DEL ${keyName}`, danger: true, confirmLabel: 'Delete key', typeToConfirm: isProd ? keyName : undefined });
    if (!ok) return;
    try {
      await api.deleteKey({ connectionId, path });
      toast('success', 'Key deleted');
      ondeleted?.();
    } catch (e) { toast('error', humanError(e)); }
  }
</script>

<div class="kd">
  {#if error}
    <ErrorState message={error} onretry={load} />
  {:else if loading && !info}
    <Skeleton rows={7} height={18} />
  {:else if info}
    {#if info.type === 'none'}
      <EmptyState title="This key no longer exists" hint="It expired or was deleted by another client. Refresh the list to see what is left.">
        {#snippet icon()}<Clock size={28} strokeWidth={1.5} />{/snippet}
      </EmptyState>
    {:else}
      <header class="hd">
        <div class="l1">
          <h2 class="kn mono selectable" title={keyName}>{keyName}</h2>
          <button class="btn btn-ghost btn-icon" aria-label="Copy key name" title="Copy key name" onclick={() => copyText(keyName, 'Key name copied')}><Copy size={14} /></button>
          <TypeBadge type={info.type} />
          <span class="sp"></span>
          <button class="btn btn-ghost btn-icon" aria-label="Refresh key" title="Refresh" onclick={load}><RefreshCw size={14} class={loading ? 'spin' : ''} /></button>
          <button class="btn btn-ghost btn-icon del" aria-label="Delete key" title="Delete key" disabled={readOnly} onclick={del}><Trash2 size={14} /></button>
        </div>
        <div class="l2">
          <div class="meta ttl">
            <Clock size={13} />
            {#if ttlEditing}
              <input class="input mono" style="width:110px;height:22px" bind:value={ttlText} placeholder="e.g. 15m" aria-label="Time to live" onkeydown={(e) => { if (e.key === 'Enter') submitTtl(); if (e.key === 'Escape') ttlEditing = false; }} />
              <button class="btn" style="height:22px" onclick={submitTtl}>Set</button>
              <button class="btn btn-ghost" style="height:22px" onclick={() => (ttlEditing = false)}>Cancel</button>
              {#if ttlErr}<span class="err">{ttlErr}</span>{/if}
            {:else if remaining === null}
              <span class="muted">No expiry</span>
              {#if !readOnly}<button class="lnk" onclick={() => { ttlEditing = true; ttlText = ''; ttlErr = ''; }}>Set TTL</button>{/if}
            {:else}
              <span class="num" class:soon={remaining < 60}>{remaining > 0 ? `Expires in ${fmtDuration(remaining)}` : 'Expired. Refresh to confirm'}</span>
              {#if !readOnly}
                <button class="lnk" onclick={() => { ttlEditing = true; ttlText = String(Math.max(1, Math.round(remaining))); ttlErr = ''; }}>Edit</button>
                <button class="lnk" onclick={() => applyTtl(null)}><InfinityIcon size={12} />Persist</button>
              {/if}
            {/if}
          </div>
          {#if info.sizeBytes != null}<span class="meta"><span class="muted">Size</span> <span class="num">{formatBytes(info.sizeBytes)}</span></span>{/if}
          {#if info.length != null}<span class="meta"><span class="muted">{info.type === 'string' ? 'Length' : 'Items'}</span> <span class="num">{fmtNum(info.length)}</span></span>{/if}
        </div>
      </header>

      <div class="val">
        {#if info.type === 'string'}<StringEditor bind:value={draft} {readOnly} />
        {:else if info.type === 'hash'}<HashEditor bind:value={draft} {original} {readOnly} />
        {:else if info.type === 'list'}<ListEditor bind:value={draft} {original} {readOnly} />
        {:else if info.type === 'set'}<SetEditor bind:value={draft} {original} {readOnly} />
        {:else if info.type === 'zset'}<ZsetEditor bind:value={draft} {original} {readOnly} />
        {:else if info.type === 'stream'}<StreamView value={original} />
        {:else if info.type === 'json'}
          <div class="panel jt"><JsonTree value={draft} editable={!readOnly} onchange={(n) => (draft = n)} expandDepth={2} /></div>
        {/if}
      </div>

      {#if editableType && changed}
        <footer class="save">
          <span>Unsaved changes</span><span class="sp"></span>
          <button class="btn btn-ghost" onclick={() => (draft = $state.snapshot(original))}><Undo2 size={14} />Discard</button>
          <button class="btn btn-primary" disabled={saving} onclick={save}><Save size={14} />Review and save</button>
        </footer>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .kd { display: flex; flex-direction: column; height: 100%; min-height: 0; min-width: 0; background: var(--surface-2); }
  .hd { padding: 10px 14px 8px; border-bottom: 1px solid var(--line); display: flex; flex-direction: column; gap: 6px; }
  .l1, .l2 { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .kn { margin: 0; font-size: var(--fs-title); font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; user-select: text; }
  .sp { flex: 1; }
  .meta { display: inline-flex; align-items: center; gap: 6px; font-size: var(--fs-sm); color: var(--text-2); }
  .meta.ttl { color: var(--text-2); }
  .soon { color: var(--warning); }
  .lnk { display: inline-flex; align-items: center; gap: 3px; border: 0; background: transparent; color: var(--accent); cursor: pointer; font-size: var(--fs-sm); padding: 0 2px; }
  .lnk:hover { text-decoration: underline; }
  .err { color: var(--danger); font-size: var(--fs-sm); }
  .del:hover:not([disabled]) { color: var(--danger); }
  .val { flex: 1; min-height: 0; padding: 12px 14px; overflow: hidden; }
  .jt { height: 100%; overflow: hidden; display: flex; flex-direction: column; }
  .save { display: flex; align-items: center; gap: 8px; padding: 8px 14px; border-top: 1px solid var(--line); background: var(--accent-soft); color: var(--accent); font-size: var(--fs-sm); }
  :global(.spin) { animation: kspin 0.9s linear infinite; }
  @keyframes kspin { to { transform: rotate(360deg); } }
</style>

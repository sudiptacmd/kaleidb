<script lang="ts" module>
  import type { Path } from './jsonutil';
  export interface Ctx {
    editable: boolean;
    expandDepth: number;
    cmd: { n: number; open: boolean };
    hover(p: Path): void;
    set(p: Path, v: unknown): void;
    remove(p: Path): void;
    add(p: Path, key: string | null, v: unknown): void;
    copy(text: string, what: string): void;
  }

</script>

<script lang="ts">
  import JsonNode from './JsonNode.svelte';
  import { ChevronRight, Copy, Pencil, Plus, X, Link } from 'lucide-svelte';
  import { bsonKind, coerce, jtype, parseLoose, pathString, type JType } from './jsonutil';

  let { value, path, name, depth, ctx }: { value: any; path: Path; name: string | number | null; depth: number; ctx: Ctx } = $props();

  const CHUNK = 100;
  const t = $derived(jtype(value));
  const bson = $derived(bsonKind(value));
  const isContainer = $derived(!bson && (t === 'object' || t === 'array'));
  const keys = $derived(isContainer && t === 'object' ? Object.keys(value) : []);
  const count = $derived(isContainer ? (t === 'array' ? value.length : keys.length) : 0);

  let open = $state(ctx.cmd.n > 0 ? ctx.cmd.open : depth < ctx.expandDepth);
  let shown = $state(CHUNK);
  let longOpen = $state(false);

  let editing = $state(false);
  let editText = $state('');
  let editType = $state<JType>('string');
  let editError = $state('');

  let adding = $state(false);
  let addKey = $state('');
  let addVal = $state('');
  let addError = $state('');

  let lastCmd = ctx.cmd.n;
  $effect(() => {
    const n = ctx.cmd.n;
    if (n !== lastCmd) {
      lastCmd = n;
      open = ctx.cmd.open || depth === 0;
    }
  });

  const preview = $derived.by(() => {
    if (!isContainer) return '';
    if (t === 'array') return `${count} item${count === 1 ? '' : 's'}`;
    const first = keys.slice(0, 4).join(', ');
    return `${count} key${count === 1 ? '' : 's'}${first ? ` · ${first}${count > 4 ? ', …' : ''}` : ''}`;
  });

  function startEdit() {
    if (!ctx.editable) return;
    if (bson) {
      if (!bson.editable) return;
      editType = 'string';
      editText = bson.inner;
    } else {
      editType = t;
      editText = t === 'string' ? value : t === 'null' ? '' : JSON.stringify(value);
    }
    editError = '';
    editing = true;
  }

  function commitEdit() {
    if (bson) {
      ctx.set(path, { [bson.wrapper]: editText });
      editing = false;
      return;
    }
    const r = coerce(editText, editType);
    if (!r.ok) { editError = r.error; return; }
    ctx.set(path, r.value);
    editing = false;
  }

  function commitAdd() {
    if (t === 'object') {
      const k = addKey.trim();
      if (!k) { addError = 'Enter a key name'; return; }
      if (k in value) { addError = 'That key already exists'; return; }
      ctx.add(path, k, parseLoose(addVal));
    } else {
      ctx.add(path, null, parseLoose(addVal));
    }
    adding = false; addKey = ''; addVal = ''; addError = '';
    open = true;
  }

  function onKey(e: KeyboardEvent, ok: () => void, cancel: () => void) {
    if (e.key === 'Enter') { e.preventDefault(); ok(); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); cancel(); }
  }

  function focusIf(el: HTMLElement, c: boolean) { if (c) focus(el); }
  function focus(el: HTMLElement) { el.focus(); if (el instanceof HTMLInputElement) el.select(); }

  const rawText = $derived(t === 'string' ? (value as string) : '');
  const longStr = $derived(t === 'string' && rawText.length > 300);
  const copyVal = $derived(isContainer ? JSON.stringify(value, null, 2) : bson ? bson.inner : t === 'string' ? rawText : String(value));
</script>

<div class="node">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="row" class:editable={ctx.editable} style:padding-left="{depth * 14 + 6}px" onmouseenter={() => ctx.hover(path)}>
    {#if isContainer}
      <button class="caret" class:open aria-label={open ? 'Collapse' : 'Expand'} aria-expanded={open} onclick={() => (open = !open)}>
        <ChevronRight size={12} strokeWidth={2} />
      </button>
    {:else}<span class="caret sp"></span>{/if}

    {#if name !== null}
      <span class="k" class:idx={typeof name === 'number'}>{name}</span><span class="colon">:</span>
    {/if}

    {#if isContainer}
      <button class="brace" onclick={() => (open = !open)}>{t === 'array' ? '[' : '{'}</button>
      {#if !open}<span class="sum">{preview}</span><span class="brace">{t === 'array' ? ']' : '}'}</span>{:else}<span class="cnt">{count}</span>{/if}
    {:else if editing}
      <span class="editor">
        {#if bson}
          <input class="input mono ei" use:focus bind:value={editText} onkeydown={(e) => onKey(e, commitEdit, () => (editing = false))} aria-label="Edit value" />
        {:else}
          <select class="input es" bind:value={editType} aria-label="Value type">
            <option value="string">string</option><option value="number">number</option>
            <option value="boolean">boolean</option><option value="null">null</option>
          </select>
          {#if editType !== 'null'}
            <input class="input mono ei" use:focus bind:value={editText} onkeydown={(e) => onKey(e, commitEdit, () => (editing = false))} aria-label="Edit value" />
          {/if}
        {/if}
        <button class="btn btn-primary sm" onclick={commitEdit}>Apply</button>
        <button class="btn btn-ghost sm" onclick={() => (editing = false)}>Cancel</button>
        {#if editError}<span class="err">{editError}</span>{/if}
      </span>
    {:else if bson}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="chipv mono bs-{bson.kind}" ondblclick={startEdit} title={bson.kind}>{bson.label}</span>
    {:else if t === 'string'}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="v mono s" ondblclick={startEdit}>"{longStr && !longOpen ? rawText.slice(0, 300) : rawText}"{#if longStr}<button class="more" onclick={() => (longOpen = !longOpen)}>{longOpen ? 'less' : `+${(rawText.length - 300).toLocaleString()} chars`}</button>{/if}</span>
    {:else if t === 'number'}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="v mono n num" ondblclick={startEdit}>{value}</span>
    {:else if t === 'boolean'}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="v mono b" ondblclick={startEdit}>{String(value)}</span>
    {:else}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="v mono nul" ondblclick={startEdit}>null</span>
    {/if}

    {#if !editing}
      <span class="acts">
        <button class="ab" aria-label="Copy value" title="Copy value" onclick={() => ctx.copy(copyVal, 'Value copied')}><Copy size={12} /></button>
        <button class="ab" aria-label="Copy path" title="Copy path" onclick={() => ctx.copy(pathString(path), 'Path copied')}><Link size={12} /></button>
        {#if ctx.editable}
          {#if !isContainer && (!bson || bson.editable)}
            <button class="ab" aria-label="Edit value" title="Edit value (double-click)" onclick={startEdit}><Pencil size={12} /></button>
          {/if}
          {#if isContainer}
            <button class="ab" aria-label={t === 'array' ? 'Add item' : 'Add key'} title={t === 'array' ? 'Add item' : 'Add key'} onclick={() => { adding = true; open = true; }}><Plus size={12} /></button>
          {/if}
          {#if path.length > 0}
            <button class="ab del" aria-label="Remove" title="Remove" onclick={() => ctx.remove(path)}><X size={12} /></button>
          {/if}
        {/if}
      </span>
    {/if}
  </div>

  {#if isContainer && open}
    {#if t === 'array'}
      {#each value.slice(0, shown) as item, i (i)}
        <JsonNode value={item} path={[...path, i]} name={i} depth={depth + 1} {ctx} />
      {/each}
    {:else}
      {#each keys.slice(0, shown) as k (k)}
        <JsonNode value={value[k]} path={[...path, k]} name={k} depth={depth + 1} {ctx} />
      {/each}
    {/if}
    {#if count > shown}
      <button class="showmore" style:padding-left="{(depth + 1) * 14 + 24}px" onclick={() => (shown += CHUNK)}>
        Show {Math.min(CHUNK, count - shown)} more · {(count - shown).toLocaleString()} left
      </button>
    {/if}
    {#if adding}
      <div class="row adding" style:padding-left="{(depth + 1) * 14 + 24}px">
        {#if t === 'object'}
          <input class="input mono ei" placeholder="key" bind:value={addKey} use:focus onkeydown={(e) => onKey(e, commitAdd, () => (adding = false))} aria-label="New key" />
        {/if}
        <input class="input mono ei" placeholder={'value (JSON or text)'} bind:value={addVal} use:focusIf={t === 'array'} onkeydown={(e) => onKey(e, commitAdd, () => (adding = false))} aria-label="New value" />
        <button class="btn btn-primary sm" onclick={commitAdd}>Add</button>
        <button class="btn btn-ghost sm" onclick={() => { adding = false; addError = ''; }}>Cancel</button>
        {#if addError}<span class="err">{addError}</span>{/if}
      </div>
    {/if}
    <div class="row close" style:padding-left="{depth * 14 + 6}px"><span class="caret sp"></span><span class="brace">{t === 'array' ? ']' : '}'}</span></div>
  {/if}
</div>

<style>
  .row { display: flex; align-items: center; gap: 4px; min-height: 22px; padding-right: 8px; position: relative; white-space: nowrap; }
  .row:hover { background: var(--hover); }
  .row.close { min-height: 18px; }
  .caret { width: 16px; height: 16px; display: inline-flex; align-items: center; justify-content: center; border: 0; background: transparent; color: var(--muted); cursor: pointer; padding: 0; flex: none; border-radius: var(--r-sm); }
  .caret.sp { cursor: default; }
  .caret :global(svg) { transition: transform var(--dur-fast) var(--ease); }
  .caret.open :global(svg) { transform: rotate(90deg); }
  .k { font-family: var(--font-mono); font-size: var(--fs-mono); color: var(--text-2); }
  .k.idx { color: var(--faint); }
  .colon { color: var(--faint); margin-right: 2px; }
  .brace { font-family: var(--font-mono); font-size: var(--fs-mono); color: var(--muted); background: none; border: 0; padding: 0; cursor: pointer; }
  .sum { color: var(--faint); font-size: var(--fs-sm); margin: 0 2px; overflow: hidden; text-overflow: ellipsis; max-width: 60ch; }
  .cnt { color: var(--faint); font-size: var(--fs-micro); margin-left: 2px; }
  .v { user-select: text; white-space: pre-wrap; word-break: break-all; min-width: 0; }
  .v.s { color: var(--syn-str); }
  .v.n { color: var(--syn-num); }
  .v.b { color: var(--syn-kw); }
  .v.nul { color: var(--faint); font-style: italic; }
  .more { margin-left: 6px; border: 0; background: var(--hover); color: var(--muted); border-radius: var(--r-sm); font-size: var(--fs-micro); cursor: pointer; padding: 0 5px; }
  .chipv { padding: 0 6px; border-radius: var(--r-sm); background: color-mix(in srgb, var(--syn-fn) 14%, transparent); color: var(--syn-fn); user-select: text; }
  .chipv.bs-date { background: color-mix(in srgb, var(--syn-kw) 14%, transparent); color: var(--syn-kw); }
  .chipv.bs-binary { background: var(--hover); color: var(--text-2); }
  .chipv.bs-number { background: transparent; color: var(--syn-num); padding: 0; }
  .acts { display: inline-flex; gap: 0; margin-left: 6px; opacity: 0; transition: opacity var(--dur-fast) var(--ease); }
  .row:hover .acts, .row:focus-within .acts { opacity: 1; }
  .ab { width: 20px; height: 20px; display: inline-flex; align-items: center; justify-content: center; border: 0; border-radius: var(--r-sm); background: transparent; color: var(--muted); cursor: pointer; }
  .ab:hover { background: var(--line); color: var(--text); }
  .ab.del:hover { color: var(--danger); }
  .editor { display: inline-flex; align-items: center; gap: 6px; }
  .ei { height: 22px; min-width: 160px; padding: 0 6px; }
  .es { height: 22px; padding: 0 4px; }
  .sm { height: 22px; padding: 0 8px; font-size: var(--fs-sm); }
  .err { color: var(--danger); font-size: var(--fs-sm); }
  .showmore { display: block; width: 100%; text-align: left; border: 0; background: transparent; color: var(--accent); font-size: var(--fs-sm); height: 22px; cursor: pointer; }
  .showmore:hover { background: var(--hover); }
  .adding { gap: 6px; }
</style>

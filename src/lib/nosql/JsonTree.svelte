<script lang="ts">
  import JsonNode, { type Ctx } from './JsonNode.svelte';
  import { ChevronsDownUp, ChevronsUpDown, Copy } from 'lucide-svelte';
  import { addIn, pathString, removeIn, setIn, type Path } from './jsonutil';
  import { copyText } from './util';

  let {
    value,
    onchange,
    editable = false,
    expandDepth = 1,
    rootName = null,
    toolbar = true,
    breadcrumb = true,
    maxHeight,
  }: {
    value: any;
    /** Called with the whole new document after every edit. The tree stays controlled by `value`. */
    onchange?: (next: any) => void;
    editable?: boolean;
    /** Depth that starts expanded. 1 = the root's own keys are visible. */
    expandDepth?: number;
    rootName?: string | null;
    toolbar?: boolean;
    breadcrumb?: boolean;
    maxHeight?: string;
  } = $props();

  const cmd = $state({ n: 0, open: true });
  let hoverPath = $state<Path>([]);

  const ctx: Ctx = {
    get editable() { return editable && !!onchange; },
    get expandDepth() { return expandDepth; },
    cmd,
    hover: (p) => (hoverPath = p),
    set: (p, v) => onchange?.(setIn(value, p, v)),
    remove: (p) => onchange?.(removeIn(value, p)),
    add: (p, k, v) => onchange?.(addIn(value, p, k, v)),
    copy: (text, what) => copyText(text, what),
  };

  function expandAll() { cmd.open = true; cmd.n++; }
  function collapseAll() { cmd.open = false; cmd.n++; }

  const crumbs = $derived(['root', ...hoverPath.map(String)]);
</script>

<div class="jt" style:max-height={maxHeight}>
  {#if toolbar}
    <div class="bar">
      <button class="btn btn-ghost btn-icon" aria-label="Expand all" title="Expand all" onclick={expandAll}><ChevronsUpDown size={14} /></button>
      <button class="btn btn-ghost btn-icon" aria-label="Collapse all" title="Collapse all" onclick={collapseAll}><ChevronsDownUp size={14} /></button>
      <span class="sp"></span>
      <button class="btn btn-ghost btn-icon" aria-label="Copy as JSON" title="Copy as JSON" onclick={() => copyText(JSON.stringify(value, null, 2), 'JSON copied')}><Copy size={14} /></button>
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="body selectable" onmouseleave={() => (hoverPath = [])}>
    <JsonNode {value} path={[]} name={rootName} depth={0} {ctx} />
  </div>
  {#if breadcrumb}
    <div class="crumb mono" aria-live="off" title={pathString(hoverPath)}>
      {#each crumbs as c, i}
        {#if i > 0}<span class="sep">›</span>{/if}<span class:last={i === crumbs.length - 1}>{c}</span>
      {/each}
    </div>
  {/if}
</div>

<style>
  .jt { display: flex; flex-direction: column; min-height: 0; background: var(--surface-2); }
  .bar { display: flex; align-items: center; gap: 2px; padding: 2px 4px; border-bottom: 1px solid var(--line); }
  .bar .btn-icon { width: 24px; height: 24px; }
  .sp { flex: 1; }
  .body { overflow: auto; padding: 4px 0; flex: 1; min-height: 0; contain: content; }
  .crumb { border-top: 1px solid var(--line); padding: 3px 10px; height: 22px; color: var(--muted); font-size: var(--fs-micro); overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .sep { margin: 0 4px; color: var(--faint); }
  .last { color: var(--text-2); }
</style>

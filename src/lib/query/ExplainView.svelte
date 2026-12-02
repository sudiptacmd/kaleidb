<script lang="ts">
  import { ChevronRight, ChevronDown } from 'lucide-svelte';
  import type { DbKind, QueryResult } from '../api';
  import { parsePlan, rawPlanText, type Plan, type PlanNode } from './explain';

  let { result, kind }: { result: QueryResult; kind?: DbKind } = $props();

  const plan = $derived<Plan | null>(parsePlan(kind, result));
  const raw = $derived(rawPlanText(result));
  let collapsed = $state<Set<PlanNode>>(new Set());
  let showRaw = $state(false);

  type Row = { node: PlanNode; depth: number };
  const rows = $derived.by(() => {
    const out: Row[] = [];
    const walk = (n: PlanNode, d: number) => { out.push({ node: n, depth: d }); if (!collapsed.has(n)) n.children.forEach((c) => walk(c, d + 1)); };
    plan?.roots.forEach((r) => walk(r, 0));
    return out;
  });
  const maxSelf = $derived(plan ? Math.max(...rows.map((r) => r.node.self), 0.0001) : 1);
  const share = (n: PlanNode) => (plan && plan.total > 0 ? n.self / plan.total : 0);
  const heat = (n: PlanNode) => { const s = share(n); return s >= 0.5 ? 'hot' : s >= 0.25 ? 'warm' : ''; };
  const unit = $derived(plan?.basis === 'time' ? 'ms' : 'cost');
  const fmt = (v: number | undefined) => (v == null ? '' : v >= 1000 ? Math.round(v).toLocaleString() : v >= 10 ? v.toFixed(0) : v.toFixed(2));
  function toggle(n: PlanNode) {
    const s = new Set(collapsed);
    s.has(n) ? s.delete(n) : s.add(n);
    collapsed = s;
  }
</script>

<div class="plan">
  <div class="head">
    <span class="muted">{plan ? `Query plan · bars show ${plan.basis === 'time' ? 'actual time' : 'estimated cost'} spent in each step` : 'Query plan'}</span>
    {#if plan?.execution != null}<span class="chip num">Execution {fmt(plan.execution)} ms</span>{/if}
    {#if plan?.planning != null}<span class="chip num">Planning {fmt(plan.planning)} ms</span>{/if}
    <span class="spacer"></span>
    {#if plan}<button class="btn btn-ghost" onclick={() => (showRaw = !showRaw)}>{showRaw ? 'Show tree' : 'Show raw'}</button>{/if}
  </div>
  {#if plan && !showRaw}
    <div class="tree" role="tree">
      {#each rows as { node, depth } (node)}
        <div class="node {heat(node)}" role="treeitem" aria-expanded={node.children.length ? !collapsed.has(node) : undefined} aria-selected="false" style:--d={depth}>
          <div class="main">
            {#if node.children.length}
              <button class="tw" aria-label={collapsed.has(node) ? 'Expand' : 'Collapse'} onclick={() => toggle(node)}>
                {#if collapsed.has(node)}<ChevronRight size={13} strokeWidth={1.75} />{:else}<ChevronDown size={13} strokeWidth={1.75} />{/if}
              </button>
            {:else}<span class="tw"></span>{/if}
            <span class="label">{node.label}</span>
            {#if node.detail}<span class="detail mono">{node.detail}</span>{/if}
          </div>
          <div class="meta num">
            {#if node.rows != null}<span>{Number(node.rows).toLocaleString()} rows</span>{/if}
            {#if node.loops && node.loops > 1}<span>×{node.loops}</span>{/if}
          </div>
          <div class="bar" title="{fmt(node.self)} {unit} in this step · {(share(node) * 100).toFixed(0)}% of total">
            <span class="fill" style:width="{Math.max((node.self / maxSelf) * 100, node.self > 0 ? 3 : 0)}%"></span>
            <span class="val num">{fmt(node.self)}{plan.basis === 'time' ? ' ms' : ''}</span>
          </div>
        </div>
      {/each}
    </div>
  {:else}
    <pre class="raw mono selectable">{raw}</pre>
  {/if}
</div>

<style>
  .plan { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface-2); }
  .head { display: flex; align-items: center; gap: 8px; padding: 6px 12px; border-bottom: 1px solid var(--line); font-size: var(--fs-sm); }
  .spacer { flex: 1; }
  .tree { overflow: auto; padding: 4px 0; flex: 1; }
  .node { display: grid; grid-template-columns: minmax(0, 1fr) auto 150px; align-items: center; gap: 12px; padding: 3px 12px; min-height: 28px; }
  .node:hover { background: var(--hover); }
  .main { display: flex; align-items: baseline; gap: 6px; min-width: 0; padding-left: calc(var(--d) * 18px); }
  .tw { width: 16px; flex: none; border: 0; background: none; color: var(--muted); padding: 0; display: inline-flex; align-self: center; cursor: pointer; }
  .label { font-weight: 500; white-space: nowrap; }
  .detail { color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-sm); }
  .meta { display: flex; gap: 8px; color: var(--muted); font-size: var(--fs-sm); white-space: nowrap; }
  .bar { position: relative; height: 16px; background: var(--hover); border-radius: var(--r-sm); overflow: hidden; }
  .fill { position: absolute; inset: 0 auto 0 0; background: var(--accent); opacity: 0.45; border-radius: var(--r-sm); }
  .warm .fill { background: var(--warning); opacity: 0.6; }
  .hot .fill { background: var(--danger); opacity: 0.7; }
  .val { position: absolute; right: 6px; top: 0; line-height: 16px; font-size: var(--fs-micro); color: var(--text); }
  .raw { margin: 0; padding: 12px 16px; overflow: auto; flex: 1; white-space: pre; color: var(--text-2); }
</style>

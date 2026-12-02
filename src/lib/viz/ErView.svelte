<script module lang="ts">
  import { registerVizCommands } from './commands';
  registerVizCommands();
</script>

<script lang="ts">
  import { api, type TableInfo } from '../api';
  import { ws, type Tab } from '../state/workspace.svelte';
  import { toast } from '../state/commands.svelte';
  import KeyRound from 'lucide-svelte/icons/key-round';
  import Link2 from 'lucide-svelte/icons/link-2';
  import Search from 'lucide-svelte/icons/search';
  import ZoomIn from 'lucide-svelte/icons/zoom-in';
  import ZoomOut from 'lucide-svelte/icons/zoom-out';
  import Scan from 'lucide-svelte/icons/scan';
  import LayoutGrid from 'lucide-svelte/icons/layout-grid';
  import Download from 'lucide-svelte/icons/download';
  import ImageIcon from 'lucide-svelte/icons/image';
  import Copy from 'lucide-svelte/icons/copy';
  import {
    autoLayout, buildModel, edgeGeom, edgeLabel, HEAD, ROW, shortType, tableHeight, toMermaid, toSvg, visibleCols,
    type ColMode, type EdgeGeom, type Pos,
  } from './erLayout';
  import { fmtCompact } from './chartUtil';

  let { tab }: { tab: Tab } = $props();

  let status = $state<'loading' | 'ready' | 'error'>('loading');
  let errMsg = $state('');
  let infos = $state.raw<TableInfo[]>([]);
  const model = $derived(buildModel(infos));
  let pos = $state<Record<string, Pos>>({});
  let mode = $state<ColMode>('all');
  let manual = false;
  let view = $state({ x: 40, y: 40, k: 1 });
  let size = $state({ w: 800, h: 600 });
  let vp: HTMLDivElement | undefined = $state();
  let selected = $state<string | null>(null);
  let hoverEdge = $state<{ text: string; x: number; y: number; id: string } | null>(null);
  let smooth = $state(false);
  let spaceDown = $state(false);
  let query = $state('');
  let searchOpen = $state(false);
  let needFit = false;

  const storeKey = $derived(`kaleidb.er.${tab.connectionId}.${(tab.path ?? []).join('/')}`);

  // ---------- load ----------
  async function load() {
    status = 'loading';
    try {
      const cid = tab.connectionId!;
      await ws.connect(cid);
      const list = await api.describeSchema({ connectionId: cid, path: tab.path ?? [] });
      infos = list;
      const m = buildModel(list);
      let saved: { pos?: Record<string, Pos>; mode?: ColMode; manual?: boolean } = {};
      try { saved = JSON.parse(localStorage.getItem(storeKey) ?? '{}'); } catch {}
      mode = saved.mode ?? (m.tables.length > 40 ? 'keys' : 'all');
      manual = !!saved.manual;
      const auto = autoLayout(m, mode);
      const keep: Record<string, Pos> = {};
      for (const t of m.tables) keep[t.id] = saved.pos?.[t.id] ?? auto[t.id];
      pos = keep;
      selected = null;
      status = 'ready';
      needFit = true;
      queueFit();
    } catch (e: any) {
      errMsg = e?.message ?? String(e);
      status = 'error';
    }
  }
  $effect(() => { tab.connectionId; tab.path; void load(); });

  let saveT: ReturnType<typeof setTimeout> | undefined;
  function persist() {
    clearTimeout(saveT);
    saveT = setTimeout(() => {
      try { localStorage.setItem(storeKey, JSON.stringify({ pos: $state.snapshot(pos), mode, manual })); } catch {}
    }, 250);
  }

  function relayout() {
    manual = false;
    pos = autoLayout(model, mode);
    persist();
    fit();
  }
  function setMode(m: ColMode) {
    mode = m;
    if (!manual) pos = autoLayout(model, mode);
    persist();
  }

  // ---------- view ----------
  $effect(() => {
    if (!vp) return;
    const ro = new ResizeObserver(([e]) => { size = { w: e.contentRect.width, h: e.contentRect.height }; if (needFit) queueFit(); });
    ro.observe(vp);
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      needFit = false;
      const r = vp!.getBoundingClientRect();
      if (e.ctrlKey || e.metaKey) zoomAt(e.clientX - r.left, e.clientY - r.top, Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.01)));
      else { view.x -= e.deltaX; view.y -= e.deltaY; }
    };
    vp.addEventListener('wheel', wheel, { passive: false });
    return () => { ro.disconnect(); vp!.removeEventListener('wheel', wheel); };
  });

  // Fit once the viewport is really measured; keep refitting on resize until the user pans/zooms/drags.
  function queueFit() { requestAnimationFrame(() => requestAnimationFrame(() => { if (vp && vp.clientWidth > 50 && status === 'ready') { fit(false); } })); }
  function anim() { smooth = true; setTimeout(() => (smooth = false), 260); }
  function zoomAt(cx: number, cy: number, f: number) {
    const k = Math.min(3, Math.max(0.04, view.k * f));
    const r = k / view.k;
    view.x = cx - (cx - view.x) * r; view.y = cy - (cy - view.y) * r; view.k = k;
  }
  function bounds() {
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (const t of model.tables) {
      const p = pos[t.id]; if (!p) continue;
      x0 = Math.min(x0, p.x); y0 = Math.min(y0, p.y); x1 = Math.max(x1, p.x + t.w); y1 = Math.max(y1, p.y + tableHeight(t, mode));
    }
    return Number.isFinite(x0) ? { x0, y0, x1, y1 } : { x0: 0, y0: 0, x1: 100, y1: 100 };
  }
  function fit(animate = true) {
    const b = bounds();
    // measure the canvas itself (not the stale ResizeObserver state, not the toolbar above it)
    const w = vp?.clientWidth || size.w, h = vp?.clientHeight || size.h;
    const pad = 48;
    const bw = Math.max(1, b.x1 - b.x0), bh = Math.max(1, b.y1 - b.y0);
    const k = Math.min(1.1, Math.max(0.04, Math.min((w - pad * 2) / bw, (h - pad * 2) / bh)));
    if (animate) anim();
    view.k = k;
    view.x = (w - bw * k) / 2 - b.x0 * k;
    view.y = (h - bh * k) / 2 - b.y0 * k;
  }
  function zoomBtn(f: number) {
    needFit = false;
    anim();
    zoomAt(size.w / 2, size.h / 2, f);
  }
  function focusTable(id: string) {
    const t = model.byId.get(id), p = pos[id];
    if (!t || !p) return;
    selected = id;
    anim();
    const k = Math.max(view.k, 0.8);
    view.k = k;
    view.x = size.w / 2 - (p.x + t.w / 2) * k;
    view.y = size.h / 2 - (p.y + tableHeight(t, mode) / 2) * k;
  }

  // ---------- pointer ----------
  type Drag =
    | { type: 'pan'; sx: number; sy: number; vx: number; vy: number; moved: boolean }
    | { type: 'card'; id: string; sx: number; sy: number; px: number; py: number; moved: boolean };
  let drag: Drag | null = null;
  let lastClick = { id: '', t: 0 };

  function down(e: PointerEvent) {
    needFit = false;
    if (e.button !== 0 && e.button !== 1) return;
    const el = (e.target as Element).closest('[data-tid]') as HTMLElement | null;
    if (el && !spaceDown && e.button === 0) {
      const id = el.dataset.tid!;
      drag = { type: 'card', id, sx: e.clientX, sy: e.clientY, px: pos[id].x, py: pos[id].y, moved: false };
    } else drag = { type: 'pan', sx: e.clientX, sy: e.clientY, vx: view.x, vy: view.y, moved: false };
    vp!.setPointerCapture(e.pointerId);
    hoverEdge = null;
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const dx = e.clientX - drag.sx, dy = e.clientY - drag.sy;
    if (!drag.moved && Math.hypot(dx, dy) < 3) return;
    drag.moved = true;
    if (drag.type === 'pan') { view.x = drag.vx + dx; view.y = drag.vy + dy; }
    else { pos[drag.id] = { x: drag.px + dx / view.k, y: drag.py + dy / view.k }; manual = true; }
  }
  function up(e: PointerEvent) {
    const d = drag; drag = null;
    if (!d) return;
    if (d.type === 'card') {
      if (d.moved) persist();
      else {
        selected = d.id;
        const now = performance.now();
        if (lastClick.id === d.id && now - lastClick.t < 380) { openTable(d.id); lastClick = { id: '', t: 0 }; }
        else lastClick = { id: d.id, t: now };
      }
    } else if (!d.moved) selected = null;
  }
  function openTable(id: string) {
    const t = model.byId.get(id);
    if (!t) return;
    ws.openTab({ kind: 'table', title: t.name, connectionId: tab.connectionId, path: t.info.path, preview: false });
  }

  function key(e: KeyboardEvent) {
    const typing = (e.target as Element)?.closest?.('input,textarea,select');
    if (ws.activeTabId !== tab.id) return;
    if (e.code === 'Space' && !typing) { spaceDown = e.type === 'keydown'; if (spaceDown) e.preventDefault(); return; }
    if (e.type !== 'keydown' || typing || e.metaKey || e.ctrlKey) return;
    if (e.key === '+' || e.key === '=') zoomBtn(1.25);
    else if (e.key === '-') zoomBtn(0.8);
    else if (e.key === '0') fit();
    else if (e.key === 'Escape') selected = null;
  }
  $effect(() => {
    const f = () => { if (ws.activeTabId === tab.id) fit(); };
    window.addEventListener('kaleidb:er-fit', f);
    return () => window.removeEventListener('kaleidb:er-fit', f);
  });

  // ---------- derived render sets ----------
  const geoms = $derived.by(() => {
    const out: { id: string; from: string; to: string; g: EdgeGeom; label: string }[] = [];
    for (const e of model.edges) {
      const g = edgeGeom(e, model, pos, mode);
      if (g) out.push({ id: e.id, from: e.from, to: e.to, g, label: edgeLabel(e, model) });
    }
    return out;
  });
  const world = $derived({ x0: -view.x / view.k - 80, y0: -view.y / view.k - 80, x1: (size.w - view.x) / view.k + 80, y1: (size.h - view.y) / view.k + 80 });
  const shown = $derived(model.tables.filter((t) => {
    const p = pos[t.id];
    return p && (t.id === selected || (p.x < world.x1 && p.x + t.w > world.x0 && p.y < world.y1 && p.y + tableHeight(t, mode) > world.y0));
  }));
  const shownEdges = $derived(geoms.filter(({ g }) =>
    Math.max(g.x1, g.x2) + 60 > world.x0 && Math.min(g.x1, g.x2) - 60 < world.x1 && Math.max(g.y1, g.y2) > world.y0 && Math.min(g.y1, g.y2) < world.y1));
  const related = $derived.by(() => {
    if (!selected) return null;
    const s = new Set([selected]);
    for (const e of model.edges) { if (e.from === selected) s.add(e.to); if (e.to === selected) s.add(e.from); }
    return s;
  });
  const lod = $derived(view.k < 0.42);
  const matches = $derived(query.trim() ? model.tables.filter((t) => t.name.toLowerCase().includes(query.trim().toLowerCase())).slice(0, 8) : []);

  // ---------- minimap ----------
  const MM = { w: 176, h: 112 };
  const mm = $derived.by(() => {
    const b = bounds();
    const pad = 60;
    const bx0 = Math.min(b.x0, world.x0 + 80) - pad, by0 = Math.min(b.y0, world.y0 + 80) - pad;
    const bx1 = Math.max(b.x1, world.x1 - 80) + pad, by1 = Math.max(b.y1, world.y1 - 80) + pad;
    const s = Math.min(MM.w / (bx1 - bx0), MM.h / (by1 - by0));
    return { s, ox: (MM.w - (bx1 - bx0) * s) / 2 - bx0 * s, oy: (MM.h - (by1 - by0) * s) / 2 - by0 * s };
  });
  let mmDrag = false;
  function mmMove(e: PointerEvent) {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    const wx = (e.clientX - r.left - mm.ox) / mm.s, wy = (e.clientY - r.top - mm.oy) / mm.s;
    view.x = size.w / 2 - wx * view.k; view.y = size.h / 2 - wy * view.k;
  }

  // ---------- export ----------
  function theme() {
    const cs = getComputedStyle(vp!);
    const v = (n: string) => cs.getPropertyValue(n).trim();
    return { bg: v('--bg'), card: v('--surface-2'), head: v('--surface-1'), line: v('--line'), lineStrong: v('--line-strong'), text: v('--text'), muted: v('--muted'), faint: v('--faint'), accent: v('--accent'), mono: 'JetBrains Mono, ui-monospace, Menlo, monospace', ui: 'Inter, system-ui, sans-serif' };
  }
  const baseName = $derived(`${ws.connection(tab.connectionId)?.name ?? 'schema'}${tab.path?.length ? '-' + tab.path.join('.') : ''}-er`);
  async function exportSvg() {
    const { svg } = toSvg(model, pos, mode, theme());
    const where = await api.saveFile({ suggestedName: `${baseName}.svg`, contents: svg });
    if (where) toast('success', `Saved ${where}`);
  }
  async function exportPng() {
    const { svg, width, height } = toSvg(model, pos, mode, theme());
    const sc = Math.min(2, 8000 / Math.max(width, height));
    const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    try {
      const img = new Image();
      img.src = url;
      await img.decode();
      const c = document.createElement('canvas');
      c.width = Math.round(width * sc); c.height = Math.round(height * sc);
      const ctx = c.getContext('2d')!;
      ctx.scale(sc, sc);
      ctx.drawImage(img, 0, 0, width, height);
      const blob: Blob | null = await new Promise((r) => c.toBlob(r, 'image/png'));
      if (!blob) throw new Error('canvas export failed');
      const a = document.createElement('a');
      a.href = URL.createObjectURL(blob); a.download = `${baseName}.png`; a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 4000);
      toast('success', 'PNG downloaded');
    } catch (e: any) {
      toast('error', `Could not export PNG: ${e?.message ?? e}. Try exporting SVG instead.`);
    } finally { URL.revokeObjectURL(url); }
  }
  async function copyMermaid() {
    try { await navigator.clipboard.writeText(toMermaid(model)); toast('success', 'Copied Mermaid erDiagram'); }
    catch { toast('error', 'Could not copy to the clipboard'); }
  }

  const fmtEst = (n: number | null | undefined) => (n == null ? '' : '~' + fmtCompact(n));
</script>

<svelte:window onkeydown={key} onkeyup={key} />

<div class="er">
  <div class="tb">
    <div class="search">
      <Search size={14} />
      <input class="input" placeholder="Find a table" aria-label="Find a table" bind:value={query}
        onfocus={() => (searchOpen = true)} onblur={() => setTimeout(() => (searchOpen = false), 120)}
        onkeydown={(e) => { if (e.key === 'Enter' && matches[0]) { focusTable(matches[0].id); query = ''; } else if (e.key === 'Escape') { query = ''; (e.currentTarget as HTMLElement).blur(); } }} />
      {#if searchOpen && matches.length}
        <div class="popover results" role="listbox">
          {#each matches as m (m.id)}
            <button class="res" role="option" aria-selected="false" onclick={() => { focusTable(m.id); query = ''; }}>{m.name}<span class="faint mono">{m.info.columns.length} cols</span></button>
          {/each}
        </div>
      {/if}
    </div>
    <div class="seg" role="group" aria-label="Show columns">
      {#each [['all', 'All'], ['keys', 'Keys'], ['none', 'None']] as [id, label]}
        <button class="seg-b" class:on={mode === id} aria-pressed={mode === id} onclick={() => setMode(id as ColMode)}>{label}</button>
      {/each}
    </div>
    <button class="btn btn-ghost" onclick={() => fit()}><Scan size={14} />Fit</button>
    <button class="btn btn-ghost" onclick={relayout}><LayoutGrid size={14} />Relayout</button>
    <span class="sp"></span>
    <span class="muted stat num">{model.tables.length} tables · {model.edges.length} relations</span>
    <button class="btn btn-ghost" onclick={exportSvg}><Download size={14} />SVG</button>
    <button class="btn btn-ghost" onclick={exportPng}><ImageIcon size={14} />PNG</button>
    <button class="btn btn-ghost" onclick={copyMermaid}><Copy size={14} />Mermaid</button>
  </div>

  {#if status === 'loading'}
    <div class="msg muted">Reading schema…</div>
  {:else if status === 'error'}
    <div class="msg"><div>Could not read the schema.</div><div class="muted selectable">{errMsg}</div><button class="btn" onclick={load}>Retry</button></div>
  {:else if !model.tables.length}
    <div class="msg"><div class="hero">No tables in this schema</div><div class="muted">Create a table, or pick another schema, to see its relationships.</div></div>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_static_element_interactions -->
    <div class="vp" class:pan={spaceDown} tabindex="0" role="application" aria-label="ER diagram. Drag to pan, Ctrl or Cmd plus scroll to zoom."
      bind:this={vp} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}
      style:background-size="{24 * view.k}px {24 * view.k}px" style:background-position="{view.x}px {view.y}px"
      style:--dots={view.k > 0.45 ? 'var(--line)' : 'transparent'}>
      <div class="world" class:smooth style:transform="translate({view.x}px, {view.y}px) scale({view.k})">
        <svg class="edges" width="1" height="1" aria-hidden="true">
          {#each shownEdges as { id, from, to, g, label } (id)}
            {@const hot = selected !== null && (from === selected || to === selected)}
            {@const hov = hoverEdge?.id === id}
            <g class="edge" class:dim={selected !== null && !hot} class:hot={hot || hov}>
              <path d={g.d} class="ln" />
              <path d={g.many + g.one} class="mk" />
              <path d={g.d} class="hit" role="presentation"
                onpointerenter={(e) => { const r = vp!.getBoundingClientRect(); hoverEdge = { id, text: label, x: e.clientX - r.left, y: e.clientY - r.top }; }}
                onpointermove={(e) => { const r = vp!.getBoundingClientRect(); if (hoverEdge) hoverEdge = { id, text: label, x: e.clientX - r.left, y: e.clientY - r.top }; }}
                onpointerleave={() => (hoverEdge = null)} />
            </g>
          {/each}
        </svg>
        {#each shown as t (t.id)}
          {@const p = pos[t.id]}
          {@const cols = lod ? [] : visibleCols(t, mode)}
          <div class="card" class:sel={selected === t.id} class:dim={related && !related.has(t.id)} class:lod class:view={t.isView}
            data-tid={t.id} style:transform="translate({p.x}px, {p.y}px)" style:width="{t.w}px" style:height="{lod ? HEAD : tableHeight(t, mode)}px">
            <div class="head" style:height="{HEAD}px">
              <span class="nm" class:big={lod}>{t.name}</span>
              {#if !lod}<span class="est mono">{t.isView ? 'view' : fmtEst(t.info.rowEstimate)}</span>{/if}
            </div>
            {#each cols as c (c.name)}
              <div class="row" style:height="{ROW}px">
                <span class="ic">
                  {#if c.isPrimaryKey}<KeyRound size={12} strokeWidth={1.75} class="pk" />{:else if t.fkCols.has(c.name)}<Link2 size={12} strokeWidth={1.75} class="fk" />{/if}
                </span>
                <span class="cn" class:key={c.isPrimaryKey}>{c.name}</span>
                <span class="ty mono">{shortType(c.dataType)}</span>
              </div>
            {/each}
          </div>
        {/each}
      </div>

      {#if hoverEdge}
        <div class="popover etip mono" style:left="{hoverEdge.x + 12}px" style:top="{hoverEdge.y + 12}px">{hoverEdge.text}</div>
      {/if}

      <div class="zoom">
        <button class="btn btn-icon" aria-label="Zoom out" title="Zoom out (-)" onclick={() => zoomBtn(0.8)}><ZoomOut size={16} /></button>
        <span class="num pct">{Math.round(view.k * 100)}%</span>
        <button class="btn btn-icon" aria-label="Zoom in" title="Zoom in (+)" onclick={() => zoomBtn(1.25)}><ZoomIn size={16} /></button>
      </div>

      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="mm" onpointerdown={(e) => { e.stopPropagation(); mmDrag = true; (e.currentTarget as Element).setPointerCapture(e.pointerId); mmMove(e); }}
        onpointermove={(e) => mmDrag && mmMove(e)} onpointerup={() => (mmDrag = false)} onpointercancel={() => (mmDrag = false)}>
        <svg width={MM.w} height={MM.h} aria-label="Minimap" role="img">
          {#each model.tables as t (t.id)}
            {@const p = pos[t.id]}
            {#if p}<rect x={mm.ox + p.x * mm.s} y={mm.oy + p.y * mm.s} width={Math.max(2, t.w * mm.s)} height={Math.max(2, tableHeight(t, mode) * mm.s)}
              rx="1" class="mmr" class:on={selected === t.id} />{/if}
          {/each}
          <rect x={mm.ox + (-view.x / view.k) * mm.s} y={mm.oy + (-view.y / view.k) * mm.s} width={(size.w / view.k) * mm.s} height={(size.h / view.k) * mm.s} class="mmv" />
        </svg>
      </div>
    </div>
  {/if}
</div>

<style>
  .er { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--bg); }
  .tb { display: flex; align-items: center; gap: 8px; padding: 6px 12px; border-bottom: 1px solid var(--line); background: var(--surface-2); flex: none; flex-wrap: wrap; }
  .sp { flex: 1; }
  .stat { font-size: var(--fs-sm); margin-right: 4px; }
  .search { position: relative; display: flex; align-items: center; color: var(--muted); }
  .search :global(svg) { position: absolute; left: 9px; pointer-events: none; }
  .search .input { padding-left: 28px; width: 190px; }
  .results { position: absolute; top: calc(100% + 4px); left: 0; width: 260px; z-index: 30; padding: 4px; }
  .res { display: flex; justify-content: space-between; width: 100%; height: 26px; align-items: center; padding: 0 8px; border: 0; background: transparent; border-radius: var(--r-sm); cursor: pointer; text-align: left; }
  .res:hover { background: var(--hover); }
  .faint { color: var(--faint); font-size: var(--fs-micro); }
  .seg { display: inline-flex; border: 1px solid var(--line-strong); border-radius: var(--r); padding: 2px; gap: 2px; }
  .seg-b { height: 22px; padding: 0 9px; border: 0; background: transparent; color: var(--muted); border-radius: var(--r-sm); cursor: pointer; font-size: var(--fs-sm); }
  .seg-b:hover { color: var(--text); background: var(--hover); }
  .seg-b.on { background: var(--accent-soft); color: var(--accent); }
  .msg { flex: 1; display: grid; place-content: center; gap: 8px; text-align: center; justify-items: center; }
  .hero { font-size: var(--fs-hero); color: var(--text); }
  .vp { position: relative; flex: 1; min-height: 0; overflow: hidden; cursor: default; outline: none; touch-action: none;
    background-image: radial-gradient(circle, var(--dots) 1px, transparent 1.2px); }
  .vp.pan { cursor: grab; }
  .vp.pan * { cursor: grab !important; }
  .world { position: absolute; left: 0; top: 0; transform-origin: 0 0; }
  .world.smooth { transition: transform 240ms var(--ease); }
  .edges { position: absolute; left: 0; top: 0; overflow: visible; pointer-events: none; }
  .edge .ln { fill: none; stroke: var(--line-strong); stroke-width: 1.5; transition: stroke var(--dur-fast) var(--ease), opacity var(--dur-fast) var(--ease); }
  .edge .mk { fill: none; stroke: var(--muted); stroke-width: 1.5; stroke-linecap: round; }
  .edge .hit { fill: none; stroke: transparent; stroke-width: 12; pointer-events: stroke; cursor: pointer; }
  .edge.hot .ln { stroke: var(--accent); stroke-width: 2; }
  .edge.hot .mk { stroke: var(--accent); }
  .edge.dim { opacity: 0.12; }
  .card { position: absolute; left: 0; top: 0; background: var(--surface-2); border: 1px solid var(--line-strong); border-radius: var(--r-lg); overflow: hidden; cursor: default;
    transition: opacity var(--dur) var(--ease), border-color var(--dur-fast) var(--ease); }
  .card:hover { border-color: var(--muted); }
  .card.sel { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .card.dim { opacity: 0.28; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 0 12px; background: var(--surface-1); border-bottom: 1px solid var(--line); }
  .card.lod .head { border-bottom: 0; background: var(--surface-1); }
  .nm { font-weight: 500; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card.view .nm { font-style: italic; }
  .nm.big { font-size: 20px; }
  .est { color: var(--faint); font-size: var(--fs-micro); flex: none; }
  .row { display: flex; align-items: center; gap: 6px; padding: 0 12px 0 10px; font-size: var(--fs-sm); }
  .ic { width: 14px; display: grid; place-items: center; flex: none; }
  .ic :global(.pk) { color: var(--accent); }
  .ic :global(.fk) { color: var(--info); }
  .cn { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-2); }
  .cn.key { color: var(--text); }
  .ty { color: var(--faint); font-size: var(--fs-micro); flex: none; }
  .etip { position: absolute; padding: 4px 8px; pointer-events: none; z-index: 10; white-space: nowrap; font-size: var(--fs-sm); }
  .zoom { position: absolute; left: 12px; bottom: 12px; display: flex; align-items: center; background: var(--surface-3); border: 1px solid var(--line-strong); border-radius: var(--r-lg); padding: 2px; }
  .pct { min-width: 40px; text-align: center; color: var(--text-2); font-size: var(--fs-sm); }
  .mm { position: absolute; right: 12px; bottom: 12px; background: var(--surface-3); border: 1px solid var(--line-strong); border-radius: var(--r-lg); overflow: hidden; cursor: pointer; }
  .mm svg { display: block; }
  .mmr { fill: var(--line-strong); }
  .mmr.on { fill: var(--accent); }
  .mmv { fill: var(--accent-soft); stroke: var(--accent); stroke-width: 1; }
</style>

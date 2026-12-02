<script lang="ts" module>
  export interface MapPoint { id: string; x: number; y: number; cat: number; dim: boolean }
</script>

<script lang="ts">
  import { Maximize2, ZoomIn, ZoomOut } from 'lucide-svelte';

  let {
    points, selectedId = null, queryId = null, hits = [], onselect, onhover, onclear,
  }: {
    points: MapPoint[];
    selectedId?: string | null;
    queryId?: string | null;
    hits?: string[];
    onselect: (id: string) => void;
    onhover: (id: string | null, x: number, y: number) => void;
    onclear: () => void;
  } = $props();

  let W = $state(600), H = $state(400);
  let k = $state(1), tx = $state(0), ty = $state(0);
  let box: HTMLDivElement | undefined = $state();

  const PAD = 28;
  const fit = $derived.by(() => {
    if (!points.length) return { px: (_: number) => 0, py: (_: number) => 0 };
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
    for (const p of points) { x0 = Math.min(x0, p.x); x1 = Math.max(x1, p.x); y0 = Math.min(y0, p.y); y1 = Math.max(y1, p.y); }
    const sx = (W - PAD * 2) / Math.max(1e-9, x1 - x0), sy = (H - PAD * 2) / Math.max(1e-9, y1 - y0);
    const s = Math.min(sx, sy);
    const ox = (W - (x1 - x0) * s) / 2, oy = (H - (y1 - y0) * s) / 2;
    return { px: (x: number) => ox + (x - x0) * s, py: (y: number) => oy + (y1 - y) * s };
  });
  const screen = $derived(new Map(points.map((p) => [p.id, [fit.px(p.x), fit.py(p.y)] as const])));
  const hitSet = $derived(new Set(hits));
  const q = $derived(queryId ? screen.get(queryId) : undefined);

  function reset() { k = 1; tx = 0; ty = 0; }
  function zoomAt(f: number, mx = W / 2, my = H / 2) {
    const nk = Math.min(40, Math.max(0.5, k * f));
    tx = mx - (mx - tx) * (nk / k); ty = my - (my - ty) * (nk / k); k = nk;
  }
  function onwheel(e: WheelEvent) {
    e.preventDefault();
    const r = box!.getBoundingClientRect();
    zoomAt(Math.exp(-e.deltaY * 0.0015), e.clientX - r.left, e.clientY - r.top);
  }
  let pan: { x: number; y: number; moved: boolean } | null = null;
  function down(e: PointerEvent) {
    if ((e.target as Element).closest('.pt')) return;
    pan = { x: e.clientX, y: e.clientY, moved: false };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!pan) return;
    const dx = e.clientX - pan.x, dy = e.clientY - pan.y;
    if (Math.abs(dx) + Math.abs(dy) > 3) pan.moved = true;
    tx += dx; ty += dy; pan.x = e.clientX; pan.y = e.clientY;
  }
  function up() { if (pan && !pan.moved) onclear(); pan = null; }
  function tip(e: PointerEvent, id: string) {
    const r = box!.getBoundingClientRect();
    onhover(id, e.clientX - r.left, e.clientY - r.top);
  }
  $effect(() => { if (!box) return; const ro = new ResizeObserver(() => { W = box!.clientWidth; H = box!.clientHeight; }); ro.observe(box); box.addEventListener('wheel', onwheel, { passive: false }); return () => { ro.disconnect(); box?.removeEventListener('wheel', onwheel); }; });
</script>

<div class="vm" bind:this={box}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <svg width={W} height={H} onpointerdown={down} onpointermove={move} onpointerup={up} role="img" aria-label="2D projection of sampled vectors. Use the Table view for an accessible list.">
    <g transform="translate({tx} {ty}) scale({k})">
      {#if q}
        {#each hits as h}
          {@const s = screen.get(h)}
          {#if s}<line x1={q[0]} y1={q[1]} x2={s[0]} y2={s[1]} class="ln" vector-effect="non-scaling-stroke" />{/if}
        {/each}
      {/if}
      {#each points as p (p.id)}
        {@const s = screen.get(p.id)!}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <circle
          class="pt" class:dim={p.dim || (hits.length > 0 && !hitSet.has(p.id) && p.id !== queryId && p.id !== selectedId)}
          cx={s[0]} cy={s[1]} r={(hitSet.has(p.id) || p.id === selectedId || p.id === queryId ? 6 : 4) / k}
          style:fill={p.cat < 0 ? 'var(--muted)' : `oklch(var(--pl) 0.14 ${[155, 255, 25, 320, 85, 205, 350, 285][p.cat % 8]})`}
          stroke={p.id === selectedId || p.id === queryId ? 'var(--text)' : hitSet.has(p.id) ? 'var(--accent)' : 'none'} stroke-width={1.5 / k}
          onpointerenter={(e) => tip(e, p.id)} onpointermove={(e) => tip(e, p.id)} onpointerleave={() => onhover(null, 0, 0)}
          onclick={(e) => { e.stopPropagation(); onselect(p.id); }}
        />
      {/each}
    </g>
  </svg>
  <div class="zc">
    <button class="btn btn-icon" aria-label="Zoom in" onclick={() => zoomAt(1.5)}><ZoomIn size={14} /></button>
    <button class="btn btn-icon" aria-label="Zoom out" onclick={() => zoomAt(1 / 1.5)}><ZoomOut size={14} /></button>
    <button class="btn btn-icon" aria-label="Reset view" onclick={reset}><Maximize2 size={14} /></button>
  </div>
</div>

<style>
  .vm { --pl: 0.74; position: relative; width: 100%; height: 100%; overflow: hidden; background: var(--surface-1); touch-action: none; }
  :global([data-theme='light']) .vm { --pl: 0.56; }
  svg { display: block; cursor: grab; }
  svg:active { cursor: grabbing; }
  .pt { cursor: pointer; opacity: 0.9; transition: opacity var(--dur-fast) var(--ease); }
  .pt:hover { opacity: 1; stroke: var(--text); stroke-width: 1.5px; }
  .pt.dim { opacity: 0.16; }
  .ln { stroke: var(--accent); stroke-width: 1; opacity: 0.55; }
  .zc { position: absolute; right: 10px; top: 10px; display: flex; flex-direction: column; gap: 4px; }
  .zc .btn { background: var(--surface-3); width: 28px; }
</style>

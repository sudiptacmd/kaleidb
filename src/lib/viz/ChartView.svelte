<script lang="ts">
  import type { QueryResult } from '../api';
  import ChartBar from 'lucide-svelte/icons/chart-bar';
  import ChartLine from 'lucide-svelte/icons/chart-line';
  import ChartArea from 'lucide-svelte/icons/chart-area';
  import ChartPie from 'lucide-svelte/icons/chart-pie';
  import ChartScatter from 'lucide-svelte/icons/chart-scatter';
  import Hash from 'lucide-svelte/icons/hash';
  import ChevronDown from 'lucide-svelte/icons/chevron-down';
  import Check from 'lucide-svelte/icons/check';
  import ArrowUp from 'lucide-svelte/icons/arrow-up';
  import ArrowDown from 'lucide-svelte/icons/arrow-down';
  import {
    detectTypes, fmtCompact, fmtDate, fmtFull, lttb, niceScale, seriesColor, timeTicks, toNumber, toTime,
  } from './chartUtil';

  type Kind = 'bar' | 'line' | 'area' | 'pie' | 'scatter' | 'metric';
  let { result, x = $bindable(), y = $bindable(), kind = $bindable(), controls = true }: {
    result: QueryResult; x?: string; y?: string[]; kind?: Kind;
    /** Show the toolbar (kind, axes, sort...). Dashboard cards hide it and pass the mapping in. */
    controls?: boolean;
  } = $props();

  const KINDS: { id: Kind; label: string; icon: any }[] = [
    { id: 'bar', label: 'Bar', icon: ChartBar }, { id: 'line', label: 'Line', icon: ChartLine },
    { id: 'area', label: 'Area', icon: ChartArea }, { id: 'pie', label: 'Donut', icon: ChartPie },
    { id: 'scatter', label: 'Scatter', icon: ChartScatter }, { id: 'metric', label: 'Metric', icon: Hash },
  ];
  const MAX_SERIES = 6;

  // ---------- column analysis ----------
  const names = $derived(result.columns.map((c) => c.name));
  const types = $derived(detectTypes(result));
  const numericCols = $derived(names.filter((_, i) => types[i] === 'number'));

  const auto = $derived.by(() => {
    const isId = (n: string) => /(^|_)id$/i.test(n) || n.toLowerCase() === 'id';
    const ix = types.findIndex((t) => t === 'date');
    const tx = ix >= 0 ? ix : types.findIndex((t) => t === 'text');
    let nums = numericCols.filter((n) => !isId(n) || numericCols.length === 1);
    if (!nums.length) nums = numericCols;
    let ax: string | undefined = tx >= 0 ? names[tx] : undefined;
    let k: Kind;
    const rows = result.rows.length;
    if (!numericCols.length) k = 'bar';
    else if (rows === 1) k = 'metric';
    else if (ix >= 0) k = 'line';
    else if (tx < 0 && nums.length >= 2) { ax = nums[0]; nums = nums.slice(1); k = 'scatter'; }
    else if (tx < 0) k = 'line';
    else k = 'bar';
    nums = nums.filter((n) => n !== ax).slice(0, k === 'metric' ? 4 : 3);
    return { x: ax, y: nums, kind: k };
  });

  const ak = $derived<Kind>(kind ?? auto.kind);
  const ax = $derived(x && names.includes(x) ? x : auto.x);
  const ays = $derived.by(() => {
    const picked = (y ?? []).filter((n) => names.includes(n));
    return (picked.length ? picked : auto.y).slice(0, MAX_SERIES);
  });

  let sort = $state<'auto' | 'x' | 'ydesc' | 'yasc'>('auto');
  let stacked = $state(false);
  let topN = $state(0);
  let hidden = $state<string[]>([]);
  let ydrop = $state(false);

  // ---------- prepared data ----------
  type Pt = { label: string; x: number; v: number[] };
  type Mode = 'time' | 'linear' | 'cat';
  const series = $derived(ays.map((name, k) => ({ name, k, ci: names.indexOf(name), color: seriesColor(k) })));
  const vis = $derived(series.filter((s) => !hidden.includes(s.name)));

  const prep = $derived.by((): { mode: Mode; pts: Pt[]; other: boolean } => {
    const xi = ax ? names.indexOf(ax) : -1;
    const xt = xi >= 0 ? types[xi] : 'text';
    const cat = ak === 'bar' || ak === 'pie';
    let mode: Mode = cat ? 'cat' : ak === 'scatter' ? 'linear' : xt === 'date' ? 'time' : xt === 'number' ? 'linear' : 'cat';
    let pts: Pt[] = [];
    const rows = result.rows;
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i];
      const v = series.map((s) => toNumber(r[s.ci]) ?? NaN);
      const cell = xi >= 0 ? r[xi] : null;
      if (mode === 'time') {
        const t = toTime(cell);
        if (t === null) continue;
        pts.push({ label: fmtDate(t), x: t, v });
      } else if (mode === 'linear') {
        const n = xi >= 0 ? toNumber(cell) : null;
        if (n === null && ak === 'scatter' && xi >= 0) continue;
        pts.push({ label: n === null ? `#${i + 1}` : fmtFull(n), x: n ?? i, v });
      } else {
        let label = xi < 0 ? `#${i + 1}` : cell === null ? '(null)' : xt === 'date' && toTime(cell) !== null ? fmtDate(toTime(cell)!) : String(cell);
        pts.push({ label, x: i, v });
      }
    }
    if (mode === 'cat' && xi >= 0) {
      const m = new Map<string, Pt>();
      for (const p of pts) {
        const e = m.get(p.label);
        if (!e) m.set(p.label, { ...p, v: [...p.v] });
        else e.v = e.v.map((a, k) => (Number.isNaN(a) ? p.v[k] : Number.isNaN(p.v[k]) ? a : a + p.v[k]));
      }
      pts = [...m.values()];
    }
    const first = Math.max(0, series.findIndex((s) => !hidden.includes(s.name)));
    const key = (p: Pt) => (Number.isNaN(p.v[first]) ? -Infinity : p.v[first]);
    if (mode !== 'cat') pts.sort((a, b) => a.x - b.x);
    else if (sort === 'x') pts.sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true }));
    else if (sort === 'ydesc') pts.sort((a, b) => key(b) - key(a));
    else if (sort === 'yasc') pts.sort((a, b) => key(a) - key(b));
    let other = false;
    const n = ak === 'pie' ? topN || 5 : topN;
    if (mode === 'cat' && n > 0 && pts.length > n + 1) {
      const rank = (p: Pt) => vis.reduce((s, v) => s + Math.abs(Number.isNaN(p.v[v.k]) ? 0 : p.v[v.k]), 0);
      const ranked = [...pts].sort((a, b) => rank(b) - rank(a));
      const keep = new Set(ranked.slice(0, n));
      const rest = ranked.slice(n);
      const kept = sort === 'auto' ? ranked.slice(0, n) : pts.filter((p) => keep.has(p));
      const ov = series.map((_, k) => rest.reduce((s, p) => s + (Number.isNaN(p.v[k]) ? 0 : p.v[k]), 0));
      pts = [...kept, { label: `Other (${rest.length})`, x: 0, v: ov }];
      other = true;
    }
    if (mode === 'cat') pts.forEach((p, i) => (p.x = i));
    return { mode, pts, other };
  });

  // ---------- size ----------
  let box: HTMLDivElement | undefined = $state();
  let W = $state(480);
  let H = $state(260);
  $effect(() => {
    if (!box) return;
    const ro = new ResizeObserver(([e]) => {
      W = Math.max(120, Math.floor(e.contentRect.width));
      H = Math.max(100, Math.floor(e.contentRect.height));
    });
    ro.observe(box);
    return () => ro.disconnect();
  });

  // ---------- geometry (bar / line / area / scatter) ----------
  function barPath(x0: number, w: number, base: number, end: number, r: number, round: boolean): string {
    const h = Math.abs(end - base);
    if (h < 0.4) return '';
    const rr = round ? Math.min(r, w / 2, h) : 0;
    const x1 = x0 + w;
    return end <= base
      ? `M${x0} ${base}V${end + rr}Q${x0} ${end} ${x0 + rr} ${end}H${x1 - rr}Q${x1} ${end} ${x1} ${end + rr}V${base}Z`
      : `M${x0} ${base}V${end - rr}Q${x0} ${end} ${x0 + rr} ${end}H${x1 - rr}Q${x1} ${end} ${x1} ${end - rr}V${base}Z`;
  }

  const geo = $derived.by(() => {
    if (ak === 'pie' || ak === 'metric' || !vis.length) return null;
    const { mode, pts } = prep;
    const n = pts.length;
    if (!n) return null;
    const top = 10, bottom = 26, right = 14;
    const plotH = Math.max(40, H - top - bottom);
    const isScatter = ak === 'scatter';
    const stk = stacked && (ak === 'bar' || ak === 'area') && vis.length > 1;

    // y domain
    let lo = Infinity, hi = -Infinity;
    const posBase: number[][] = []; // per series, per point: [low, high] for stacking
    if (stk) {
      for (const p of pts) {
        let pos = 0, neg = 0;
        for (const s of vis) {
          const v = Number.isNaN(p.v[s.k]) ? 0 : p.v[s.k];
          if (v >= 0) pos += v; else neg += v;
        }
        hi = Math.max(hi, pos); lo = Math.min(lo, neg);
      }
    } else {
      for (const p of pts) for (const s of vis) {
        const v = p.v[s.k];
        if (Number.isNaN(v)) continue;
        if (v < lo) lo = v;
        if (v > hi) hi = v;
      }
    }
    if (!Number.isFinite(lo)) { lo = 0; hi = 1; }
    if (ak === 'bar' || ak === 'area' || (ak === 'line' && lo >= 0 && lo < hi * 0.35)) { lo = Math.min(lo, 0); hi = Math.max(hi, 0); }
    const ys = niceScale(lo, hi, Math.max(3, Math.round(plotH / 44)));
    const labW = Math.max(...ys.ticks.map((t) => fmtCompact(t).length)) * 6.4 + 12;
    const left = Math.max(34, labW);
    const plotW = Math.max(40, W - left - right);
    const py = (v: number) => top + plotH - ((v - ys.min) / (ys.max - ys.min)) * plotH;
    const baseY = py(Math.max(ys.min, Math.min(0, ys.max)));

    // x scale
    let x0 = 0, x1 = 1;
    let xs: Float64Array = new Float64Array(n);
    let xTicks: { x: number; label: string }[] = [];
    const step = plotW / n;
    if (mode === 'cat' && !isScatter) {
      for (let i = 0; i < n; i++) xs[i] = left + step * (i + 0.5);
      const per = Math.max(1, Math.ceil(n / Math.max(1, Math.floor(plotW / 72))));
      for (let i = 0; i < n; i += per) xTicks.push({ x: xs[i], label: pts[i].label.length > 14 ? pts[i].label.slice(0, 13) + '…' : pts[i].label });
    } else {
      x0 = pts[0].x; x1 = pts[n - 1].x;
      for (const p of pts) { if (p.x < x0) x0 = p.x; if (p.x > x1) x1 = p.x; }
      if (x0 === x1) { x0 -= 1; x1 += 1; }
      let sx = (v: number) => left + ((v - x0) / (x1 - x0)) * plotW;
      if (isScatter) { const ns = niceScale(x0, x1, Math.max(3, Math.round(plotW / 80))); x0 = ns.min; x1 = ns.max; xTicks = ns.ticks.map((t) => ({ x: sx(t), label: fmtCompact(t) })); sx = (v) => left + ((v - x0) / (x1 - x0)) * plotW; xTicks = ns.ticks.map((t) => ({ x: sx(t), label: fmtCompact(t) })); }
      else if (mode === 'time') xTicks = timeTicks(x0, x1, plotW / 90).map((t) => ({ x: sx(t.t), label: t.label }));
      else { const ns = niceScale(x0, x1, Math.max(3, Math.round(plotW / 80))); xTicks = ns.ticks.filter((t) => t >= x0 && t <= x1).map((t) => ({ x: sx(t), label: fmtCompact(t) })); }
      for (let i = 0; i < n; i++) xs[i] = sx(pts[i].x);
    }

    // marks
    const lines: { d: string; color: string; name: string }[] = [];
    const areas: { d: string; color: string }[] = [];
    const bars: { d: string; color: string }[] = [];
    const dots: { d: string; color: string }[] = [];
    const yPx: Float64Array[] = vis.map(() => new Float64Array(n));
    const maxPts = Math.max(60, Math.floor(plotW * 1.2));

    if (ak === 'bar') {
      const ns = vis.length;
      const groupW = stk ? Math.min(step * 0.62, 44) : Math.min(step * 0.74, ns * 30);
      const bw = stk ? groupW : Math.max(2, groupW / ns - (ns > 1 ? 2 : 0));
      const perBar: string[][] = vis.map(() => []);
      for (let i = 0; i < n; i++) {
        let pos = 0, neg = 0;
        vis.forEach((s, j) => {
          const v = pts[i].v[s.k];
          if (Number.isNaN(v)) { yPx[j][i] = baseY; return; }
          if (stk) {
            const a = v >= 0 ? pos : neg;
            const b = a + v;
            if (v >= 0) pos = b; else neg = b;
            const last = vis.slice(j + 1).every((t) => !(pts[i].v[t.k] >= 0 === v >= 0) || Number.isNaN(pts[i].v[t.k]) || pts[i].v[t.k] === 0);
            perBar[j].push(barPath(xs[i] - bw / 2, bw, py(a), py(b), 4, last));
            yPx[j][i] = py(b);
          } else {
            const bx = xs[i] - groupW / 2 + j * (groupW / ns) + (ns > 1 ? 1 : 0);
            perBar[j].push(barPath(bx, bw, baseY, py(v), 4, true));
            yPx[j][i] = py(v);
          }
        });
      }
      vis.forEach((s, j) => bars.push({ d: perBar[j].join(''), color: s.color }));
    } else if (ak === 'line' || ak === 'area') {
      const idxFor = (j: number): number[] => {
        if (n <= maxPts) return Array.from({ length: n }, (_, i) => i);
        if (stk) { const st = Math.ceil(n / maxPts); const a: number[] = []; for (let i = 0; i < n; i += st) a.push(i); if (a[a.length - 1] !== n - 1) a.push(n - 1); return a; }
        const vals = new Float64Array(n);
        for (let i = 0; i < n; i++) { const v = pts[i].v[vis[j].k]; vals[i] = Number.isNaN(v) ? 0 : v; }
        return lttb(xs, vals, maxPts);
      };
      const cum = new Float64Array(n);
      vis.forEach((s, j) => {
        const idx = idxFor(j);
        let d = '';
        let run: number[] = [];
        const runs: number[][] = [];
        const lowV = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          const v = pts[i].v[s.k];
          const vv = Number.isNaN(v) ? 0 : v;
          lowV[i] = cum[i];
          const top2 = stk ? cum[i] + vv : v;
          yPx[j][i] = Number.isNaN(top2) ? NaN : py(top2);
        }
        for (const i of idx) {
          if (Number.isNaN(yPx[j][i])) { if (run.length) runs.push(run); run = []; } else run.push(i);
        }
        if (run.length) runs.push(run);
        for (const r of runs) {
          d += r.map((i, q) => `${q ? 'L' : 'M'}${xs[i].toFixed(1)} ${yPx[j][i].toFixed(1)}`).join('');
          if (r.length === 1) dots.push({ d: `M${xs[r[0]].toFixed(1)} ${yPx[j][r[0]].toFixed(1)}h0`, color: s.color });
          if (ak === 'area') {
            const fwd = r.map((i, q) => `${q ? 'L' : 'M'}${xs[i].toFixed(1)} ${yPx[j][i].toFixed(1)}`).join('');
            const back = [...r].reverse().map((i) => `L${xs[i].toFixed(1)} ${(stk ? py(lowV[i]) : baseY).toFixed(1)}`).join('');
            areas.push({ d: fwd + back + 'Z', color: s.color });
          }
        }
        lines.push({ d, color: s.color, name: s.name });
        if (stk) for (let i = 0; i < n; i++) { const v = pts[i].v[s.k]; cum[i] += Number.isNaN(v) ? 0 : v; }
      });
    } else if (isScatter) {
      const sx = (v: number) => left + ((v - x0) / (x1 - x0)) * plotW;
      vis.forEach((s, j) => {
        let d = '';
        for (let i = 0; i < n; i++) {
          const v = pts[i].v[s.k];
          if (Number.isNaN(v)) { yPx[j][i] = NaN; continue; }
          yPx[j][i] = py(v);
          d += `M${sx(pts[i].x).toFixed(1)} ${yPx[j][i].toFixed(1)}h0`;
        }
        dots.push({ d, color: s.color });
      });
    }
    return {
      left, top, right, plotW, plotH, bottom, xs, yPx, ys, py, baseY, step, xTicks, lines, areas, bars, dots, n, stk,
      yTicks: ys.ticks.map((t) => ({ v: t, y: py(t), label: fmtCompact(t) })),
    };
  });

  // ---------- pie ----------
  const pie = $derived.by(() => {
    if (ak !== 'pie' || !series.length) return null;
    const s = vis[0] ?? series[0];
    const items = prep.pts
      .map((p, i) => ({ label: p.label, v: Math.max(0, Number.isNaN(p.v[s.k]) ? 0 : p.v[s.k]), i }))
      .filter((d) => d.v > 0);
    const total = items.reduce((a, d) => a + d.v, 0);
    if (!total) return null;
    const R = Math.max(30, Math.min(W - 160, H - 50) / 2);
    const r0 = R * 0.62;
    const cx = W / 2, cy = H / 2;
    let a = -Math.PI / 2;
    const slices = items.map((d, q) => {
      const f = d.v / total;
      const a0 = a, a1 = a + f * Math.PI * 2;
      a = a1;
      const isOther = prep.other && d.i === prep.pts.length - 1;
      const color = isOther ? 'var(--s-other)' : seriesColor(q);
      const pt = (rr: number, ang: number) => `${(cx + Math.cos(ang) * rr).toFixed(2)} ${(cy + Math.sin(ang) * rr).toFixed(2)}`;
      let path: string;
      if (f > 0.9999) path = `M${pt(R, a0)}A${R} ${R} 0 1 1 ${pt(R, a0 + Math.PI)}A${R} ${R} 0 1 1 ${pt(R, a0)}ZM${pt(r0, a0)}A${r0} ${r0} 0 1 0 ${pt(r0, a0 + Math.PI)}A${r0} ${r0} 0 1 0 ${pt(r0, a0)}Z`;
      else path = `M${pt(R, a0)}A${R} ${R} 0 ${f > 0.5 ? 1 : 0} 1 ${pt(R, a1)}L${pt(r0, a1)}A${r0} ${r0} 0 ${f > 0.5 ? 1 : 0} 0 ${pt(r0, a0)}Z`;
      const mid = (a0 + a1) / 2;
      const lx = cx + Math.cos(mid) * (R + 12), ly = cy + Math.sin(mid) * (R + 12);
      return { ...d, f, path, color, a0, a1, lx, ly, right: Math.cos(mid) >= 0 };
    });
    return { slices, total, cx, cy, R, r0, name: s.name };
  });

  // ---------- metric ----------
  const metrics = $derived.by(() => {
    if (ak !== 'metric') return [];
    const rows = result.rows;
    if (!rows.length) return [];
    const xi = ax ? names.indexOf(ax) : -1;
    let order = rows.map((_, i) => i);
    if (xi >= 0 && types[xi] === 'date') order.sort((a, b) => (toTime(rows[b][xi]) ?? 0) - (toTime(rows[a][xi]) ?? 0));
    return series.map((s) => {
      const cur = toNumber(rows[order[0]][s.ci]);
      const prev = rows.length > 1 ? toNumber(rows[order[1]][s.ci]) : null;
      const delta = cur !== null && prev !== null ? cur - prev : null;
      const pct = delta !== null && prev ? (delta / Math.abs(prev)) * 100 : null;
      return { name: s.name, cur, delta, pct };
    });
  });

  // ---------- state messages ----------
  const emptyMsg = $derived.by(() => {
    if (!result.columns.length) return 'No columns to chart';
    if (!result.rows.length) return 'No rows to chart';
    if (!numericCols.length) return 'Add a numeric column to chart it';
    if (!ays.length) return 'Pick a numeric column for the y axis';
    return null;
  });

  // ---------- hover ----------
  type Tip = { px: number; py: number; title: string; rows: { name: string; color: string; value: string }[] };
  let tip = $state<Tip | null>(null);
  let hoverI = $state(-1);
  let hoverSlice = $state(-1);
  let hoverPt = $state<{ x: number; y: number; color: string } | null>(null);
  let svgEl: SVGSVGElement | undefined = $state();

  function nearest(xs: Float64Array, mx: number): number {
    let lo = 0, hi = xs.length - 1;
    while (hi - lo > 1) { const m = (lo + hi) >> 1; if (xs[m] < mx) lo = m; else hi = m; }
    return Math.abs(xs[lo] - mx) <= Math.abs(xs[hi] - mx) ? lo : hi;
  }

  function onMove(e: PointerEvent) {
    if (!svgEl) return;
    const r = svgEl.getBoundingClientRect();
    const mx = e.clientX - r.left, my = e.clientY - r.top;
    if (pie) {
      const dx = mx - pie.cx, dy = my - pie.cy, d = Math.hypot(dx, dy);
      if (d < pie.r0 * 0.9 || d > pie.R * 1.08) { hoverSlice = -1; tip = null; return; }
      let ang = Math.atan2(dy, dx);
      if (ang < -Math.PI / 2) ang += Math.PI * 2;
      const q = pie.slices.findIndex((s) => ang >= s.a0 && ang < s.a1);
      hoverSlice = q;
      if (q < 0) { tip = null; return; }
      const s = pie.slices[q];
      tip = { px: mx, py: my, title: s.label, rows: [{ name: pie.name, color: s.color, value: `${fmtFull(s.v)} · ${(s.f * 100).toFixed(1)}%` }] };
      return;
    }
    if (!geo) return;
    if (mx < geo.left - 4 || mx > geo.left + geo.plotW + 4 || my < geo.top - 4 || my > geo.top + geo.plotH + 4) { tip = null; hoverI = -1; hoverPt = null; return; }
    if (ak === 'scatter') {
      let best = 14 * 14, bi = -1, bj = -1;
      for (let j = 0; j < vis.length; j++) for (let i = 0; i < geo.n; i++) {
        const yy = geo.yPx[j][i];
        if (Number.isNaN(yy)) continue;
        const dx = geo.xs[i] - mx, dy = yy - my, dd = dx * dx + dy * dy;
        if (dd < best) { best = dd; bi = i; bj = j; }
      }
      if (bi < 0) { tip = null; hoverPt = null; return; }
      hoverPt = { x: geo.xs[bi], y: geo.yPx[bj][bi], color: vis[bj].color };
      const p = prep.pts[bi];
      tip = { px: geo.xs[bi], py: geo.yPx[bj][bi], title: `${ax ?? 'x'}: ${p.label}`, rows: [{ name: vis[bj].name, color: vis[bj].color, value: fmtFull(p.v[vis[bj].k]) }] };
      return;
    }
    const i = ak === 'bar' ? Math.max(0, Math.min(geo.n - 1, Math.floor((mx - geo.left) / geo.step))) : nearest(geo.xs, mx);
    hoverI = i;
    const p = prep.pts[i];
    const ys = vis.map((_, j) => geo.yPx[j][i]).filter((v) => !Number.isNaN(v));
    tip = {
      px: geo.xs[i], py: ys.length ? Math.min(...ys) : my, title: p.label,
      rows: vis.map((s) => ({ name: s.name, color: s.color, value: Number.isNaN(p.v[s.k]) ? '–' : fmtFull(p.v[s.k]) })),
    };
  }
  function onLeave() { tip = null; hoverI = -1; hoverSlice = -1; hoverPt = null; }

  const tipStyle = $derived.by(() => {
    if (!tip) return '';
    const flip = tip.px > W * 0.6;
    const left = flip ? tip.px - 14 : tip.px + 14;
    return `left:${left}px;top:${Math.max(4, Math.min(H - 60, tip.py - 12))}px;transform:translateX(${flip ? '-100%' : '0'})`;
  });

  function toggleSeries(name: string) {
    hidden = hidden.includes(name) ? hidden.filter((n) => n !== name) : series.length - hidden.length > 1 ? [...hidden, name] : hidden;
  }
  function toggleY(name: string) {
    const cur = ays;
    const next = cur.includes(name) ? cur.filter((n) => n !== name) : [...cur, name].slice(0, MAX_SERIES);
    if (next.length) y = next;
  }
  const showSort = $derived((ak === 'bar' || ak === 'pie') || (prep.mode === 'cat' && (ak === 'line' || ak === 'area')));
  const showLegend = $derived(series.length >= 2 && ak !== 'metric' && ak !== 'pie');
  const gridId = $props.id();
</script>

<svelte:window onpointerdown={(e) => { if (ydrop && !(e.target as Element).closest?.('.ydrop')) ydrop = false; }} />

<div class="chart">
  {#if controls}
    <div class="bar">
      <div class="seg" role="group" aria-label="Chart type">
        {#each KINDS as k (k.id)}
          {@const I = k.icon}
          <button class="seg-b" class:on={ak === k.id} aria-pressed={ak === k.id} aria-label={k.label} title={k.label}
            onclick={() => (kind = k.id)}><I size={14} strokeWidth={1.75} /></button>
        {/each}
      </div>
      {#if ak !== 'metric'}
        <label class="fld"><span class="label">{ak === 'scatter' ? 'X' : ak === 'pie' ? 'Label' : 'X'}</span>
          <select class="input sel" value={ax ?? ''} onchange={(e) => (x = e.currentTarget.value)}>
            {#if !ax}<option value="">Row number</option>{/if}
            {#each names as n}<option value={n}>{n}</option>{/each}
          </select>
        </label>
      {/if}
      <div class="ydrop">
        <button class="input sel ybtn" aria-haspopup="listbox" aria-expanded={ydrop} onclick={() => (ydrop = !ydrop)}>
          <span class="label">{ak === 'pie' ? 'Value' : 'Y'}</span>
          <span class="ytxt">{ays.length === 1 ? ays[0] : `${ays.length} columns`}</span>
          <ChevronDown size={12} />
        </button>
        {#if ydrop}
          <div class="popover ypop" role="listbox" aria-multiselectable="true">
            {#each names as n, i}
              {#if types[i] === 'number'}
                <button class="yopt" role="option" aria-selected={ays.includes(n)} onclick={() => toggleY(n)}>
                  <span class="chk" class:on={ays.includes(n)}>{#if ays.includes(n)}<Check size={11} strokeWidth={2.5} />{/if}</span>{n}
                </button>
              {/if}
            {:else}<div class="muted yopt">No numeric columns</div>{/each}
          </div>
        {/if}
      </div>
      {#if showSort}
        <label class="fld"><span class="label">Sort</span>
          <select class="input sel" bind:value={sort}>
            <option value="auto">Result order</option><option value="x">By label</option>
            <option value="ydesc">Value, high to low</option><option value="yasc">Value, low to high</option>
          </select>
        </label>
      {/if}
      {#if ak === 'bar' || ak === 'pie'}
        <label class="fld"><span class="label">Show</span>
          <select class="input sel" value={String(topN)} onchange={(e) => (topN = +e.currentTarget.value)}>
            <option value="0">{ak === 'pie' ? 'Top 5 + other' : 'All'}</option>
            {#each [5, 10, 20] as n}{#if !(ak === 'pie' && n === 5)}<option value={n}>Top {n} + other</option>{/if}{/each}
          </select>
        </label>
      {/if}
      {#if (ak === 'bar' || ak === 'area') && series.length > 1}
        <button class="btn btn-ghost tgl" class:on={stacked} aria-pressed={stacked} onclick={() => (stacked = !stacked)}>Stacked</button>
      {/if}
    </div>
  {/if}

  {#if showLegend}
    <div class="legend">
      {#each series as s (s.name)}
        <button class="lg" class:off={hidden.includes(s.name)} aria-pressed={!hidden.includes(s.name)} onclick={() => toggleSeries(s.name)}>
          <span class="sw" style:background={s.color}></span>{s.name}
        </button>
      {/each}
    </div>
  {/if}

  <div class="plot" bind:this={box}>
    {#if emptyMsg}
      <div class="empty">{emptyMsg}</div>
    {:else if ak === 'metric'}
      <div class="metrics">
        {#each metrics as m, i}
          <div class="metric">
            <div class="mname">{m.name}</div>
            <div class="mval num" style:font-size={metrics.length > 2 ? '36px' : '52px'}>{m.cur === null ? '–' : fmtCompact(m.cur)}</div>
            {#if m.cur !== null && Math.abs(m.cur) >= 1000}<div class="mfull num muted">{fmtFull(m.cur)}</div>{/if}
            {#if m.delta !== null}
              <div class="mdelta num" title="Compared with the previous row">
                {#if m.delta > 0}<ArrowUp size={13} />{:else if m.delta < 0}<ArrowDown size={13} />{/if}
                {m.delta > 0 ? '+' : ''}{fmtCompact(m.delta)}{#if m.pct !== null} ({m.pct > 0 ? '+' : ''}{m.pct.toFixed(1)}%){/if}
                <span class="muted">vs previous</span>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {:else if pie}
      <svg bind:this={svgEl} width={W} height={H} role="img" aria-label="Donut chart of {pie.name} by {ax ?? 'row'}" onpointermove={onMove} onpointerleave={onLeave}>
        {#each pie.slices as s, q (q)}
          <path d={s.path} fill-rule="evenodd" style:fill={s.color} stroke="var(--surface-2)" stroke-width="2"
            opacity={hoverSlice >= 0 && hoverSlice !== q ? 0.45 : 1} />
        {/each}
        {#each pie.slices as s, q (q)}
          {#if s.f >= 0.04}
            <text x={s.lx + (s.right ? 2 : -2)} y={s.ly} text-anchor={s.right ? 'start' : 'end'} dominant-baseline="middle" class="lbl">
              {s.label.length > 16 ? s.label.slice(0, 15) + '…' : s.label} <tspan class="pct">{(s.f * 100).toFixed(s.f < 0.1 ? 1 : 0)}%</tspan>
            </text>
          {/if}
        {/each}
        <text x={pie.cx} y={pie.cy - 2} text-anchor="middle" class="ctr num">{fmtCompact(pie.total)}</text>
        <text x={pie.cx} y={pie.cy + 16} text-anchor="middle" class="lbl">{pie.name}</text>
      </svg>
    {:else if geo}
      <svg bind:this={svgEl} width={W} height={H} role="img" aria-label="{ak} chart of {vis.map((s) => s.name).join(', ')}"
        onpointermove={onMove} onpointerleave={onLeave}>
        <defs><clipPath id="clip-{gridId}"><rect x={geo.left} y={geo.top - 4} width={geo.plotW} height={geo.plotH + 8} /></clipPath></defs>
        {#each geo.yTicks as t (t.v)}
          <line x1={geo.left} x2={geo.left + geo.plotW} y1={t.y} y2={t.y} class="grid" class:zero={t.v === 0} />
          <text x={geo.left - 8} y={t.y} text-anchor="end" dominant-baseline="middle" class="tick num">{t.label}</text>
        {/each}
        {#each geo.xTicks as t, i (i)}
          <text x={t.x} y={geo.top + geo.plotH + 17} text-anchor="middle" class="tick">{t.label}</text>
        {/each}
        {#if hoverI >= 0 && ak === 'bar'}
          <rect x={geo.left + hoverI * geo.step} y={geo.top} width={geo.step} height={geo.plotH} fill="var(--hover)" opacity="0.6" />
        {/if}
        <g clip-path="url(#clip-{gridId})">
          {#each geo.areas as a}<path d={a.d} style:fill={a.color} opacity={geo.stk ? 0.78 : 0.16} stroke={geo.stk ? 'var(--surface-2)' : 'none'} stroke-width="1" />{/each}
          {#each geo.bars as b}<path d={b.d} style:fill={b.color} stroke="var(--surface-2)" stroke-width={geo.stk ? 1.5 : 0} />{/each}
          {#each geo.lines as l}<path d={l.d} fill="none" style:stroke={l.color} stroke-width="2" stroke-linejoin="round" stroke-linecap="round" />{/each}
          {#each geo.dots as d}<path d={d.d} fill="none" style:stroke={d.color} stroke-width={ak === 'scatter' ? 7 : 6} stroke-linecap="round" opacity={ak === 'scatter' ? 0.62 : 1} />{/each}
        </g>
        {#if hoverI >= 0 && ak !== 'bar' && ak !== 'scatter'}
          <line x1={geo.xs[hoverI]} x2={geo.xs[hoverI]} y1={geo.top} y2={geo.top + geo.plotH} class="cross" />
          {#each vis as s, j (s.name)}
            {#if !Number.isNaN(geo.yPx[j][hoverI])}
              <circle cx={geo.xs[hoverI]} cy={geo.yPx[j][hoverI]} r="4" style:fill={s.color} stroke="var(--surface-2)" stroke-width="2" />
            {/if}
          {/each}
        {/if}
        {#if hoverPt}<circle cx={hoverPt.x} cy={hoverPt.y} r="5" style:fill={hoverPt.color} stroke="var(--surface-2)" stroke-width="2" />{/if}
      </svg>
    {/if}

    {#if tip}
      <div class="tip popover" style={tipStyle}>
        <div class="tt">{tip.title}</div>
        {#each tip.rows as r}
          <div class="tr"><span class="sw" style:background={r.color}></span><span class="tn">{r.name}</span><span class="tv num">{r.value}</span></div>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .chart {
    --s1: var(--accent); --s2: #3987e5; --s3: #d95926; --s4: #d55181; --s5: #c98500; --s6: #9085e9; --s-other: var(--faint);
    display: flex; flex-direction: column; width: 100%; height: 100%; min-height: 0; min-width: 0;
    background: var(--surface-2); user-select: none;
  }
  :global([data-theme='light']) .chart { --s2: #eb6834; --s3: #1baf7a; --s4: #eda100; --s5: #e87ba4; --s6: #2a78d6; }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--line); flex: none; }
  .seg { display: inline-flex; border: 1px solid var(--line-strong); border-radius: var(--r); padding: 2px; gap: 2px; }
  .seg-b { width: 26px; height: 22px; display: grid; place-items: center; border: 0; background: transparent; color: var(--muted); border-radius: var(--r-sm); cursor: pointer; transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease); }
  .seg-b:hover { color: var(--text); background: var(--hover); }
  .seg-b.on { background: var(--accent-soft); color: var(--accent); }
  .fld { display: inline-flex; align-items: center; gap: 6px; }
  .sel { padding-right: 4px; max-width: 170px; }
  .ydrop { position: relative; }
  .ybtn { display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .ytxt { max-width: 120px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ypop { position: absolute; top: calc(100% + 4px); left: 0; z-index: 20; min-width: 180px; max-height: 260px; overflow: auto; padding: 4px; }
  .yopt { display: flex; align-items: center; gap: 8px; width: 100%; height: 26px; padding: 0 8px; border: 0; background: transparent; border-radius: var(--r-sm); cursor: pointer; text-align: left; }
  .yopt:hover { background: var(--hover); }
  .chk { width: 14px; height: 14px; border: 1px solid var(--line-strong); border-radius: 3px; display: grid; place-items: center; }
  .chk.on { background: var(--accent); border-color: var(--accent); color: var(--on-accent); }
  .tgl.on { background: var(--accent-soft); color: var(--accent); }
  .legend { display: flex; flex-wrap: wrap; gap: 4px 12px; padding: 8px 14px 0; flex: none; }
  .lg { display: inline-flex; align-items: center; gap: 6px; border: 0; background: transparent; padding: 2px 0; color: var(--text-2); font-size: var(--fs-sm); cursor: pointer; }
  .lg:hover { color: var(--text); }
  .lg.off { color: var(--faint); text-decoration: line-through; }
  .lg.off .sw { opacity: 0.3; }
  .sw { width: 10px; height: 10px; border-radius: 2px; flex: none; }
  .plot { position: relative; flex: 1; min-height: 0; overflow: hidden; }
  svg { display: block; }
  .grid { stroke: var(--line); stroke-width: 1; }
  .grid.zero { stroke: var(--line-strong); }
  .tick { fill: var(--muted); font-size: 11px; font-family: var(--font-ui); }
  .lbl { fill: var(--text-2); font-size: 11.5px; font-family: var(--font-ui); }
  .pct { fill: var(--muted); font-variant-numeric: tabular-nums; }
  .ctr { fill: var(--text); font-size: 22px; font-weight: 500; font-family: var(--font-ui); }
  .cross { stroke: var(--line-strong); stroke-width: 1; stroke-dasharray: 3 3; }
  .empty { height: 100%; display: grid; place-items: center; color: var(--muted); padding: 24px; text-align: center; }
  .tip { position: absolute; pointer-events: none; padding: 8px 10px; min-width: 120px; max-width: 280px; font-size: var(--fs-sm); z-index: 5; }
  .tt { color: var(--text-2); margin-bottom: 4px; }
  .tr { display: flex; align-items: center; gap: 6px; line-height: 1.6; }
  .tn { color: var(--text-2); flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tv { color: var(--text); font-weight: 500; margin-left: 12px; }
  .metrics { height: 100%; display: flex; flex-wrap: wrap; align-content: center; justify-content: center; gap: 12px 40px; padding: 16px; }
  .metric { display: flex; flex-direction: column; align-items: center; min-width: 0; }
  .mname { color: var(--muted); font-size: var(--fs); margin-bottom: 4px; }
  .mval { font-weight: 500; letter-spacing: -0.02em; line-height: 1.1; color: var(--text); }
  .mfull { font-size: var(--fs-sm); margin-top: 2px; }
  .mdelta { display: inline-flex; align-items: center; gap: 4px; margin-top: 8px; color: var(--text-2); font-size: var(--fs); }
</style>

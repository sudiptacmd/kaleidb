import { sleep0 } from './util';

/**
 * Top-2 principal components by power iteration with deflation. The covariance matrix is never
 * built: C·v is computed as Xᵀ(X·v)/n, so cost per step is O(n·d) (500×1536 is ~1.5M multiply-adds).
 * Yields to the event loop between batches of iterations so the UI stays responsive.
 */
export async function pca2(vectors: number[][], opts: { iterations?: number; signal?: { cancelled: boolean } } = {}): Promise<[number, number][]> {
  const n = vectors.length;
  if (n === 0) return [];
  const d = vectors[0].length;
  const X = new Float64Array(n * d);
  const mean = new Float64Array(d);
  for (let i = 0; i < n; i++) for (let j = 0; j < d; j++) mean[j] += vectors[i][j] / n;
  for (let i = 0; i < n; i++) for (let j = 0; j < d; j++) X[i * d + j] = vectors[i][j] - mean[j];

  const iters = opts.iterations ?? 60;
  const comps: Float64Array[] = [];
  let seed = 1234567;
  const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 4294967296) - 0.5;
  const w = new Float64Array(n);

  for (let c = 0; c < Math.min(2, d); c++) {
    let v = new Float64Array(d);
    for (let j = 0; j < d; j++) v[j] = rnd();
    normalize(v);
    for (let it = 0; it < iters; it++) {
      for (let i = 0; i < n; i++) { let s = 0; const o = i * d; for (let j = 0; j < d; j++) s += X[o + j] * v[j]; w[i] = s; }
      const u = new Float64Array(d);
      for (let i = 0; i < n; i++) { const o = i * d, wi = w[i]; for (let j = 0; j < d; j++) u[j] += X[o + j] * wi; }
      for (const p of comps) { let dot = 0; for (let j = 0; j < d; j++) dot += u[j] * p[j]; for (let j = 0; j < d; j++) u[j] -= dot * p[j]; }
      if (normalize(u) === 0) break;
      let diff = 0; for (let j = 0; j < d; j++) diff += Math.abs(u[j] - v[j]);
      v = u;
      if (diff < 1e-7) break;
      if (it % 8 === 7) { await sleep0(); if (opts.signal?.cancelled) return []; }
    }
    comps.push(v);
  }
  const out: [number, number][] = [];
  for (let i = 0; i < n; i++) {
    const o = i * d;
    const p: number[] = [0, 0];
    comps.forEach((v, k) => { let s = 0; for (let j = 0; j < d; j++) s += X[o + j] * v[j]; p[k] = s; });
    out.push([p[0], p[1]]);
  }
  return out;
}

function normalize(v: Float64Array): number {
  let s = 0;
  for (let j = 0; j < v.length; j++) s += v[j] * v[j];
  s = Math.sqrt(s);
  if (s > 0) for (let j = 0; j < v.length; j++) v[j] /= s;
  return s;
}

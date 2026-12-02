import type { ResultColumn, Value } from '../api';

/** Page cache for one table tab. Plain class so it is not proxied by tab.state. */
export class PageCache {
  key = '';
  limit = 500;
  pages = new Map<number, Value[][]>();
  inflight = new Set<number>();
  total: number | null = null;
  columns: ResultColumn[] = [];
  durationMs = 0;
  /** Bumped on reset so late responses from an old query are ignored. */
  gen = 0;

  reset(key: string, limit: number) {
    this.key = key;
    this.limit = limit;
    this.pages.clear();
    this.inflight.clear();
    this.total = null;
    this.gen++;
  }
  /** Rows currently addressable: the known total, or loaded rows plus one sentinel if more may exist. */
  rowCount(): number {
    if (this.total !== null) return this.total;
    let maxP = -1;
    for (const p of this.pages.keys()) if (p > maxP) maxP = p;
    if (maxP < 0) return 0;
    const last = this.pages.get(maxP)!;
    return maxP * this.limit + last.length + (last.length >= this.limit ? 1 : 0);
  }
  row(j: number): Value[] | undefined {
    return this.pages.get(Math.floor(j / this.limit))?.[j % this.limit];
  }
  loadedRows(max = Infinity): Value[][] {
    const out: Value[][] = [];
    const keys = [...this.pages.keys()].sort((a, b) => a - b);
    for (const k of keys) {
      if (k * this.limit !== out.length) break;
      for (const r of this.pages.get(k)!) { out.push(r); if (out.length >= max) return out; }
    }
    return out;
  }
}

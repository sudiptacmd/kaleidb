export interface FuzzyHit { score: number; indices: number[] }

/** Subsequence match with bonuses for word starts and consecutive runs. Returns null when q is not a subsequence of text. */
export function fuzzy(q: string, text: string): FuzzyHit | null {
  if (!q) return { score: 0, indices: [] };
  const t = text.toLowerCase();
  const query = q.toLowerCase().replace(/\s+/g, '');
  // Exact substring beats scattered matches.
  const sub = t.indexOf(query);
  if (sub >= 0) {
    const idx = Array.from({ length: query.length }, (_, i) => sub + i);
    return { score: 100 + (sub === 0 ? 40 : /[\s._\-:/]/.test(t[sub - 1] ?? ' ') ? 20 : 0) - sub * 0.5 - (t.length - query.length) * 0.1, indices: idx };
  }
  const indices: number[] = [];
  let ti = 0, score = 0, run = 0;
  for (const ch of query) {
    const found = t.indexOf(ch, ti);
    if (found < 0) return null;
    const boundary = found === 0 || /[\s._\-:/]/.test(t[found - 1]);
    run = found === ti && indices.length ? run + 1 : 0;
    score += 1 + run * 2 + (boundary ? 4 : 0) - (found - ti) * 0.2;
    indices.push(found);
    ti = found + 1;
  }
  return { score: score - t.length * 0.05, indices };
}

/** Splits text into [text, matched] segments for highlighting. */
export function segments(text: string, indices: number[]): [string, boolean][] {
  if (!indices.length) return [[text, false]];
  const set = new Set(indices);
  const out: [string, boolean][] = [];
  let cur = '', on = false;
  for (let i = 0; i < text.length; i++) {
    const m = set.has(i);
    if (i && m !== on) { out.push([cur, on]); cur = ''; }
    on = m;
    cur += text[i];
  }
  if (cur) out.push([cur, on]);
  return out;
}

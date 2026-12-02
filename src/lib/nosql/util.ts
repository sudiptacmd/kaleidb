import { BackendError } from '../api';
import { toast } from '../state/commands.svelte';

export async function copyText(text: string, what = 'Copied') {
  try {
    await navigator.clipboard.writeText(text);
    toast('success', what);
  } catch {
    toast('error', 'Could not copy. Clipboard access was denied.');
  }
}

/** Turns a backend error into a sentence a person can act on. */
export function humanError(e: unknown): string {
  if (e instanceof BackendError) {
    const m = e.message || 'Something went wrong';
    switch (e.code) {
      case 'connection': return `Lost the connection. ${m}. Check that the server is running, then retry.`;
      case 'read_only': return `This connection is read-only. ${m}`;
      case 'unsupported': return `${m} is not supported by this database yet.`;
      case 'not_found': return `${m}. It may have been deleted or renamed.`;
      case 'cancelled': return 'The operation was cancelled.';
      default: return m;
    }
  }
  const m = (e as any)?.message ?? String(e);
  return m;
}

export function fmtNum(n: number | null | undefined): string {
  return n == null ? '' : n.toLocaleString();
}

export function fmtDuration(totalSec: number): string {
  const s = Math.max(0, Math.floor(totalSec));
  const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60), x = s % 60;
  if (d) return `${d}d ${h}h ${String(m).padStart(2, '0')}m`;
  if (h) return `${h}h ${String(m).padStart(2, '0')}m ${String(x).padStart(2, '0')}s`;
  if (m) return `${m}m ${String(x).padStart(2, '0')}s`;
  return `${x}s`;
}

/** Parses "90", "90s", "5m", "2h", "1d" into seconds. */
export function parseDuration(text: string): number | null {
  const m = /^\s*(\d+(?:\.\d+)?)\s*([smhd]?)\s*$/i.exec(text);
  if (!m) return null;
  const mult = { '': 1, s: 1, m: 60, h: 3600, d: 86400 }[m[2].toLowerCase() as '' | 's' | 'm' | 'h' | 'd'];
  return Math.round(Number(m[1]) * mult);
}

export function sleep0(): Promise<void> {
  return new Promise((r) => setTimeout(r, 0));
}

/** Glob match for Redis style patterns (* ? [abc]). */
export function globToRegExp(glob: string): RegExp {
  let re = '';
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === '*') re += '.*';
    else if (c === '?') re += '.';
    else if (c === '[') {
      const j = glob.indexOf(']', i);
      if (j < 0) re += '\\[';
      else { re += glob.slice(i, j + 1); i = j; }
    } else if (c === '\\') { re += '\\' + (glob[++i] ?? ''); }
    else re += c.replace(/[.+^${}()|]/g, '\\$&');
  }
  return new RegExp('^' + re + '$');
}

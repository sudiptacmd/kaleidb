import type { Backend } from './backend';

export * from './types';
export type { Backend } from './backend';

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

let impl: Backend | null = null;

/** Lazily loads the Tauri or mock backend. Await once at startup via initBackend(). */
export async function initBackend(): Promise<Backend> {
  if (impl) return impl;
  impl = isTauri ? (await import('./tauri')).tauriBackend : (await import('./mock')).mockBackend;
  return impl;
}

/** Synchronous access after initBackend() resolved (App.svelte awaits it before rendering). */
export const api: Backend = new Proxy({} as Backend, {
  get(_t, prop: string) {
    if (!impl) throw new Error(`Backend not initialised (called api.${prop} before initBackend)`);
    return (impl as any)[prop].bind(impl);
  },
});

export function uid(prefix = ''): string {
  return prefix + Math.random().toString(36).slice(2, 10) + Date.now().toString(36).slice(-4);
}

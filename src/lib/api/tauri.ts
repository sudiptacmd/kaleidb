// STUB — replaced by the platform agent.
import type { Backend } from './backend';
export const tauriBackend = new Proxy({} as Backend, { get: (_t, p) => async () => { throw new Error(`tauri ${String(p)} not implemented`); } });

// STUB — replaced by the mock backend agent.
import type { Backend } from '../backend';
export const mockBackend = new Proxy({} as Backend, { get: (_t, p) => async () => { throw new Error(`mock ${String(p)} not implemented`); } });

import { invoke } from '@tauri-apps/api/core';
import type { Backend } from './backend';
import { BackendError } from './types';

const CODES = ['read_only', 'needs_confirmation', 'cancelled', 'connection', 'query', 'unsupported', 'not_found', 'internal'];

/** Rust errors arrive as `{ code, message }`; anything else is wrapped as an internal error. */
function toBackendError(e: unknown): BackendError {
  if (e instanceof BackendError) return e;
  if (e && typeof e === 'object' && 'code' in e && CODES.includes((e as any).code)) {
    return new BackendError((e as any).code, String((e as any).message ?? ''));
  }
  return new BackendError('internal', typeof e === 'string' ? e : e instanceof Error ? e.message : JSON.stringify(e));
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toBackendError(e);
  }
}

export const tauriBackend: Backend = {
  listConnections: () => call('list_connections'),
  saveConnection: (a) => call('save_connection', a),
  deleteConnection: (a) => call('delete_connection', a),
  testConnection: (a) => call('test_connection', a),
  connect: (a) => call('connect', a),
  disconnect: (a) => call('disconnect', a),

  listChildren: (a) => call('list_children', a),
  describe: (a) => call('describe', a),
  describeSchema: (a) => call('describe_schema', a),

  fetchRows: (a) => call('fetch_rows', a),
  applyChanges: (a) => call('apply_changes', a),
  analyzeQuery: (a) => call('analyze_query', a),
  execute: (a) => call('execute', a),
  cancel: (a) => call('cancel', a),

  inspectKey: (a) => call('inspect_key', a),
  scanKeys: (a) => call('scan_keys', a),
  setKey: (a) => call('set_key', a),
  deleteKey: (a) => call('delete_key', a),

  vectorInfo: (a) => call('vector_info', a),
  vectorSample: (a) => call('vector_sample', a),
  vectorSearch: (a) => call('vector_search', a),

  listHistory: (a) => call('list_history', a),
  clearHistory: (a) => call('clear_history', a),
  listSaved: () => call('list_saved'),
  saveQuery: (a) => call('save_query', a),
  deleteSaved: (a) => call('delete_saved', a),

  listWorkbooks: () => call('list_workbooks'),
  saveWorkbook: (a) => call('save_workbook', a),
  deleteWorkbook: (a) => call('delete_workbook', a),

  mcpStatus: () => call('mcp_status'),
  listApprovals: () => call('list_approvals'),
  resolveApproval: (a) => call('resolve_approval', a),

  saveFile: (a) => call('save_file', a),
  openFile: (a) => call('open_file', a),
};

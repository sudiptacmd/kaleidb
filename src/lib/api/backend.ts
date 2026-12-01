import type {
  ApplyResult, BrowseRequest, BrowseResult, ConnectionConfig, ExecOptions, HistoryEntry, KeyInspect,
  McpStatus, ObjectPath, PendingApproval, QueryResult, RowChange, SafetyReport, SavedQuery, SchemaNode,
  TableInfo, TestResult, VectorCollectionInfo, VectorPoint, VectorSearchRequest, Workbook,
} from './types';

/**
 * Everything the UI can ask of the backend. Two implementations:
 *  - tauri.ts: invoke() into the Rust core. Command name = method name in snake_case,
 *    arguments passed as one object with the same camelCase keys as below.
 *  - mock/: in-memory demo data so the UI runs in a plain browser (pnpm dev).
 * Errors are thrown as BackendError.
 */
export interface Backend {
  // Connections
  listConnections(): Promise<ConnectionConfig[]>;
  saveConnection(args: { config: ConnectionConfig; password?: string | null }): Promise<ConnectionConfig>;
  deleteConnection(args: { id: string }): Promise<void>;
  testConnection(args: { config: ConnectionConfig; password?: string | null }): Promise<TestResult>;
  connect(args: { id: string }): Promise<TestResult>;
  disconnect(args: { id: string }): Promise<void>;

  // Schema
  listChildren(args: { connectionId: string; path: ObjectPath }): Promise<SchemaNode[]>;
  describe(args: { connectionId: string; path: ObjectPath }): Promise<TableInfo>;
  /** All tables in a schema/database, with columns and foreign keys, for ER diagrams and autocomplete. */
  describeSchema(args: { connectionId: string; path: ObjectPath }): Promise<TableInfo[]>;

  // Data
  fetchRows(args: { connectionId: string; path: ObjectPath; request: BrowseRequest }): Promise<BrowseResult>;
  applyChanges(args: { connectionId: string; path: ObjectPath; changes: RowChange[]; dryRun: boolean }): Promise<ApplyResult>;
  analyzeQuery(args: { connectionId: string; query: string }): Promise<SafetyReport>;
  execute(args: { connectionId: string; query: string; options: ExecOptions }): Promise<QueryResult[]>;
  cancel(args: { queryId: string }): Promise<void>;

  // Key-value (Redis)
  inspectKey(args: { connectionId: string; path: ObjectPath }): Promise<KeyInspect>;
  scanKeys(args: { connectionId: string; db: string; pattern: string; cursor: string; count: number }): Promise<{ keys: SchemaNode[]; cursor: string }>;
  setKey(args: { connectionId: string; path: ObjectPath; value: KeyInspect }): Promise<void>;
  deleteKey(args: { connectionId: string; path: ObjectPath }): Promise<void>;

  // Vector
  vectorInfo(args: { connectionId: string; path: ObjectPath }): Promise<VectorCollectionInfo>;
  vectorSample(args: { connectionId: string; path: ObjectPath; limit: number; withVectors: boolean }): Promise<VectorPoint[]>;
  vectorSearch(args: { connectionId: string; path: ObjectPath; request: VectorSearchRequest }): Promise<VectorPoint[]>;

  // History and saved queries
  listHistory(args: { connectionId?: string | null; search?: string; limit: number }): Promise<HistoryEntry[]>;
  clearHistory(args: { connectionId?: string | null }): Promise<void>;
  listSaved(): Promise<SavedQuery[]>;
  saveQuery(args: { query: SavedQuery }): Promise<SavedQuery>;
  deleteSaved(args: { id: string }): Promise<void>;

  // Workbooks (dashboards)
  listWorkbooks(): Promise<Workbook[]>;
  saveWorkbook(args: { workbook: Workbook }): Promise<Workbook>;
  deleteWorkbook(args: { id: string }): Promise<void>;

  // MCP
  mcpStatus(): Promise<McpStatus>;
  listApprovals(): Promise<PendingApproval[]>;
  resolveApproval(args: { id: string; approve: boolean }): Promise<void>;

  // Files (import/export). In the browser these fall back to download/upload.
  saveFile(args: { suggestedName: string; contents: string }): Promise<string | null>;
  openFile(args: { extensions: string[] }): Promise<{ name: string; contents: string } | null>;
}

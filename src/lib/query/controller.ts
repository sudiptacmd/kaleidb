import type { QueryResult } from '../api';
import { ws } from '../state/workspace.svelte';

/** What the command palette can ask of the query view in the active tab. */
export interface QueryController {
  run(): void;
  runAll(): void;
  format(): void;
  explain(): void;
  save(): void;
  toggleBuilder(): void;
  toggleAI(): void;
  toggleHistory(): void;
  focus(): void;
}

export const controllers = new Map<string, QueryController>();
export const activeController = () => (ws.activeTabId ? controllers.get(ws.activeTabId) : undefined);

/** Results survive tab switches (the view remounts), but not app restarts. */
export interface ResultMemo {
  results: QueryResult[];
  plan: QueryResult | null;
  planAnalyze: boolean;
  active: number;
  error: { message: string; range: { from: number; to: number } | null; sql: string } | null;
}
export const resultMemo = new Map<string, ResultMemo>();

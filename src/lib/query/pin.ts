import { api, uid, type QueryResult, type Workbook, type WorkbookCard } from '../api';
import { shared, ws } from '../state/workspace.svelte';
import { toast } from '../state/commands.svelte';

function titleFor(query: string, fallback: string): string {
  const one = query.replace(/--[^\n]*/g, '').replace(/\s+/g, ' ').trim();
  return one ? (one.length > 48 ? one.slice(0, 47) + '…' : one) : fallback;
}

/** Adds the query behind a result to the first workbook (creating "My workbook" if there is none). */
export async function pinToWorkbook(result: QueryResult | null, connectionId: string | undefined, query: string, fallbackTitle = 'Query') {
  if (!connectionId) { toast('error', 'Pick a connection before pinning.'); return; }
  const text = (result?.statement ?? query).trim();
  if (!text) { toast('error', 'Nothing to pin yet. Run a query first.'); return; }
  try {
    shared.lastResult = result;
    const books = await api.listWorkbooks();
    const card: WorkbookCard = { id: uid('c'), title: titleFor(text, fallbackTitle), connectionId, query: text, view: 'table', w: 2, h: 1 };
    const book: Workbook = books[0]
      ? { ...books[0], cards: [...books[0].cards, card] }
      : { id: uid('w'), name: 'My workbook', cards: [card], updatedAt: new Date().toISOString() };
    const saved = await api.saveWorkbook({ workbook: book });
    toast('success', `Pinned to ${saved.name}`, {
      label: 'Open',
      run: () => ws.openTab({ kind: 'workbook', title: saved.name, state: { workbookId: saved.id } }),
    });
  } catch (e: any) {
    toast('error', `Could not pin: ${e?.message ?? e}`);
  }
}

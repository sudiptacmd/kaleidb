import { registerCommand } from '../state/commands.svelte';
import { ws } from '../state/workspace.svelte';

/** Commands are registered once; views listen for them while their tab is active. */
export type NosqlCmd = 'redis.console' | 'redis.refresh' | 'vector.similar' | 'vector.refresh' | 'mongo.insert' | 'mongo.refresh';

export function emit(cmd: NosqlCmd) {
  window.dispatchEvent(new CustomEvent('kaleidb:nosql', { detail: cmd }));
}

/** Subscribe while mounted. Handler fires only when `tabId` is the active tab. */
export function listen(tabId: () => string, handler: (cmd: NosqlCmd) => void): () => void {
  const fn = (e: Event) => {
    if (ws.activeTabId === tabId()) handler((e as CustomEvent).detail);
  };
  window.addEventListener('kaleidb:nosql', fn);
  return () => window.removeEventListener('kaleidb:nosql', fn);
}

let done = false;
export function registerNosqlCommands() {
  if (done) return;
  done = true;
  const is = (kind: string) => () => ws.activeTab?.kind === kind;
  registerCommand({ id: 'redis.console', title: 'Redis: Open console', group: 'Data', when: is('key'), run: () => emit('redis.console'), keywords: ['command', 'cli', 'terminal'] });
  registerCommand({ id: 'redis.refresh', title: 'Redis: Refresh key', group: 'Data', when: is('key'), run: () => emit('redis.refresh'), keywords: ['reload'] });
  registerCommand({ id: 'vector.similar', title: 'Vector: Find similar to selected point', group: 'Data', when: is('vector'), run: () => emit('vector.similar'), keywords: ['search', 'nearest'] });
  registerCommand({ id: 'vector.refresh', title: 'Vector: Resample collection', group: 'Data', when: is('vector'), run: () => emit('vector.refresh') });
  registerCommand({ id: 'mongo.insert', title: 'MongoDB: Insert document', group: 'Data', when: is('collection'), run: () => emit('mongo.insert'), keywords: ['add', 'new'] });
  registerCommand({ id: 'mongo.refresh', title: 'MongoDB: Refresh documents', group: 'Data', when: is('collection'), run: () => emit('mongo.refresh'), keywords: ['reload'] });
}

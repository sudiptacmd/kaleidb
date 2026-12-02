import { registerCommand } from '../state/commands.svelte';
import { ws } from '../state/workspace.svelte';
import { activeController } from './controller';

const inQuery = () => ws.activeTab?.kind === 'query' && !!activeController();

/** Registered once, when the query view module first loads. */
registerCommand({ id: 'query.run', title: 'Run statement', group: 'Query', shortcut: 'Mod+Enter', when: inQuery, keywords: ['execute', 'sql'], run: () => activeController()?.run() });
registerCommand({ id: 'query.runAll', title: 'Run all statements', group: 'Query', shortcut: 'Mod+Shift+Enter', when: inQuery, keywords: ['execute', 'script'], run: () => activeController()?.runAll() });
// Format lives on Mod+Shift+F inside the editor; the shell owns that chord elsewhere.
registerCommand({ id: 'query.format', title: 'Format SQL', group: 'Query', when: inQuery, keywords: ['pretty', 'beautify', 'indent'], run: () => activeController()?.format() });
registerCommand({ id: 'query.explain', title: 'Explain query plan', group: 'Query', shortcut: 'Mod+Shift+E', when: inQuery, keywords: ['plan', 'analyze', 'performance'], run: () => activeController()?.explain() });
registerCommand({ id: 'query.save', title: 'Save to SQL book', group: 'Query', shortcut: 'Mod+S', when: inQuery, keywords: ['saved', 'snippet'], run: () => activeController()?.save() });
registerCommand({ id: 'query.builder', title: 'Toggle visual query builder', group: 'Query', shortcut: 'Mod+Shift+B', when: inQuery, keywords: ['build', 'click', 'no code'], run: () => activeController()?.toggleBuilder() });
registerCommand({ id: 'query.ai', title: 'Ask AI to write or fix a query', group: 'AI', shortcut: 'Mod+J', when: inQuery, keywords: ['assistant', 'natural language', 'claude'], run: () => activeController()?.toggleAI() });
registerCommand({ id: 'query.history', title: 'Toggle history and SQL book panel', group: 'Query', shortcut: 'Mod+Shift+H', when: inQuery, keywords: ['recent', 'saved'], run: () => activeController()?.toggleHistory() });
registerCommand({
  id: 'query.newPick', title: 'New query tab (choose connection)', group: 'Query', keywords: ['sql', 'editor'],
  run: () => {
    if (!ws.connections.length) { ws.connectionDialog = { open: true }; return; }
    const n = ws.tabs.filter((t) => t.kind === 'query').length + 1;
    ws.openTab({ kind: 'query', title: `Query ${n}`, state: { text: '' } });
  },
});

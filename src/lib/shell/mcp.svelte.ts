import { api, type PendingApproval } from '../api';
import { toast } from '../state/commands.svelte';
import { ws } from '../state/workspace.svelte';

/** Single poller for MCP approvals, shared by the sidebar chip and the MCP view. */
export const mcp = $state({ approvals: [] as PendingApproval[], polling: false });

let timer: ReturnType<typeof setInterval> | undefined;
const seen = new Set<string>();
let first = true;

async function tick() {
  try {
    const list = await api.listApprovals();
    for (const a of list) {
      if (!seen.has(a.id) && !first) {
        const name = ws.connection(a.connectionId)?.name ?? 'a connection';
        toast('warning', `An AI agent wants to run a write on ${name}.`, {
          label: 'Review',
          run: () => ws.openTab({ kind: 'mcp', title: 'MCP' }),
        }, 9000);
      }
      seen.add(a.id);
    }
    first = false;
    mcp.approvals = list;
  } catch {}
}

export function startMcpPolling() {
  if (timer) return;
  mcp.polling = true;
  tick();
  timer = setInterval(tick, 2000);
}

export async function pollNow() {
  await tick();
}

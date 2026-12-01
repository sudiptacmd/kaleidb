/**
 * Promise-based confirm dialog. The shell renders it (src/lib/shell/ConfirmDialog.svelte).
 * Use for anything destructive: deletes, writes on prod, DELETE/UPDATE without WHERE.
 *
 *   if (!(await confirmAction({ title: 'Apply 3 changes to prod?', code: sql, danger: true, confirmLabel: 'Apply changes' }))) return;
 */
export interface ConfirmRequest {
  title: string;
  body?: string;
  /** SQL or commands shown in a mono block so the user sees exactly what will run. */
  code?: string;
  danger?: boolean;
  confirmLabel?: string;
  /** When set, the user must type this text (e.g. the table name) to enable the confirm button. */
  typeToConfirm?: string;
}

export const confirmState = $state<{ req: ConfirmRequest | null; resolve: ((ok: boolean) => void) | null }>({
  req: null,
  resolve: null,
});

export function confirmAction(req: ConfirmRequest): Promise<boolean> {
  return new Promise((resolve) => {
    confirmState.resolve?.(false);
    confirmState.req = req;
    confirmState.resolve = resolve;
  });
}

export function settleConfirm(ok: boolean) {
  const r = confirmState.resolve;
  confirmState.req = null;
  confirmState.resolve = null;
  r?.(ok);
}

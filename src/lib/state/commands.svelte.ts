/**
 * Global command registry. Every user-facing action should be registered here so it shows up
 * in the command palette (Ctrl/Cmd+K) with its shortcut. Modules register on import.
 *
 * Shortcut syntax: 'Mod+Enter', 'Mod+Shift+P', 'Alt+ArrowUp'. Mod = Cmd on macOS, Ctrl elsewhere.
 */
export interface Command {
  id: string;
  title: string;
  group: 'Connection' | 'Navigate' | 'Query' | 'Data' | 'View' | 'AI' | 'Help';
  shortcut?: string;
  /** Hidden from the palette when false. */
  when?: () => boolean;
  run: () => void | Promise<void>;
  keywords?: string[];
}

export const commands = $state<Command[]>([]);

export function registerCommand(cmd: Command) {
  const i = commands.findIndex((c) => c.id === cmd.id);
  if (i >= 0) commands[i] = cmd;
  else commands.push(cmd);
  return () => {
    const j = commands.findIndex((c) => c.id === cmd.id);
    if (j >= 0) commands.splice(j, 1);
  };
}

export const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

export function formatShortcut(s: string): string[] {
  return s.split('+').map((k) =>
    k === 'Mod' ? (isMac ? '⌘' : 'Ctrl') : k === 'Shift' ? (isMac ? '⇧' : 'Shift') : k === 'Alt' ? (isMac ? '⌥' : 'Alt')
      : k === 'Enter' ? '↵' : k === 'ArrowUp' ? '↑' : k === 'ArrowDown' ? '↓' : k,
  );
}

export function matchShortcut(e: KeyboardEvent, s: string): boolean {
  const parts = s.split('+');
  const key = parts.pop()!;
  const mod = parts.includes('Mod');
  if (mod !== (isMac ? e.metaKey : e.ctrlKey)) return false;
  if (parts.includes('Shift') !== e.shiftKey) return false;
  if (parts.includes('Alt') !== e.altKey) return false;
  return e.key.toLowerCase() === key.toLowerCase() || e.code === key;
}

/** Called once by the shell on window keydown. */
export function dispatchShortcut(e: KeyboardEvent): boolean {
  for (const c of commands) {
    if (c.shortcut && matchShortcut(e, c.shortcut) && (!c.when || c.when())) {
      e.preventDefault();
      c.run();
      return true;
    }
  }
  return false;
}

/** Toasts, owned by the shell UI but callable from anywhere. */
export interface Toast { id: number; kind: 'info' | 'success' | 'error' | 'warning'; text: string; action?: { label: string; run: () => void } }
export const toasts = $state<Toast[]>([]);
let toastSeq = 0;
export function toast(kind: Toast['kind'], text: string, action?: Toast['action'], ms = 4000) {
  const id = ++toastSeq;
  toasts.push({ id, kind, text, action });
  setTimeout(() => {
    const i = toasts.findIndex((t) => t.id === id);
    if (i >= 0) toasts.splice(i, 1);
  }, ms);
}

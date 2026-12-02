import { confirmAction } from './dialogs.svelte';
import { api, uid, type ConnectionConfig, type ObjectPath, type QueryResult, type TestResult } from '../api';

export type TabKind =
  | 'welcome' | 'table' | 'query' | 'er' | 'key' | 'collection' | 'vector' | 'workbook' | 'settings' | 'mcp' | 'structure';

export interface Tab {
  id: string;
  kind: TabKind;
  title: string;
  connectionId?: string;
  path?: ObjectPath;
  /** Per-kind state a view wants to keep across tab switches (editor text, scroll, filters...). */
  state: Record<string, any>;
  /** Preview tabs (single click in the sidebar) get replaced by the next preview, like VS Code. */
  preview?: boolean;
  dirty?: boolean;
}

export type ConnStatus = 'idle' | 'connecting' | 'connected' | 'error';

export type Theme = 'dark' | 'light' | 'system';
export type Density = 'compact' | 'default' | 'comfortable';

export interface AiSettings {
  provider: 'anthropic' | 'openai' | 'gemini' | 'ollama' | 'none';
  model: string;
  apiKey?: string;
  baseUrl?: string;
}

export interface Settings {
  theme: Theme;
  density: Density;
  rowLimit: number;
  confirmWritesOnProd: boolean;
  ai: AiSettings;
}

const SETTINGS_KEY = 'kaleidb.settings';
const defaultSettings: Settings = {
  theme: 'dark',
  density: 'default',
  rowLimit: 500,
  confirmWritesOnProd: true,
  ai: { provider: 'none', model: '' },
};

function loadSettings(): Settings {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    if (raw) return { ...defaultSettings, ...JSON.parse(raw), ai: { ...defaultSettings.ai, ...JSON.parse(raw).ai } };
  } catch {}
  return structuredClone(defaultSettings);
}

class Workspace {
  connections = $state<ConnectionConfig[]>([]);
  status = $state<Record<string, ConnStatus>>({});
  statusInfo = $state<Record<string, TestResult>>({});
  tabs = $state<Tab[]>([]);
  activeTabId = $state<string | null>(null);
  /** Connection the user is "in": drives the sidebar highlight, new query tabs and the prod banner. */
  activeConnectionId = $state<string | null>(null);
  settings = $state<Settings>(loadSettings());
  sidebarWidth = $state(248);
  sidebarCollapsed = $state(false);
  /** Status bar slot that the active view can write to: e.g. "1,240 rows · 38 ms". */
  get statusText(): string {
    return this.statusByTab[this.activeTabId ?? ''] ?? '';
  }
  set statusText(v: string) {
    this.statusByTab[this.activeTabId ?? ''] = v;
  }
  private statusByTab = $state<Record<string, string>>({});
  /** Name of the currently running operation shown with a spinner and a cancel button; null when idle. */
  busy = $state<{ label: string; startedAt: number; cancel?: () => void } | null>(null);
  /** Dialog state owned by the shell. */
  connectionDialog = $state<{ open: boolean; editing?: ConnectionConfig | null }>({ open: false });
  paletteOpen = $state(false);

  get activeTab(): Tab | undefined {
    return this.tabs.find((t) => t.id === this.activeTabId);
  }
  get activeConnection(): ConnectionConfig | undefined {
    return this.connections.find((c) => c.id === this.activeConnectionId);
  }
  connection(id: string | undefined): ConnectionConfig | undefined {
    return id ? this.connections.find((c) => c.id === id) : undefined;
  }

  async loadConnections() {
    this.connections = await api.listConnections();
  }

  async connect(id: string): Promise<boolean> {
    if (this.status[id] === 'connected') return true;
    this.status[id] = 'connecting';
    try {
      const res = await api.connect({ id });
      this.statusInfo[id] = res;
      this.status[id] = res.ok ? 'connected' : 'error';
      return res.ok;
    } catch (e: any) {
      this.statusInfo[id] = { ok: false, error: e?.message ?? String(e) };
      this.status[id] = 'error';
      return false;
    }
  }

  async disconnect(id: string) {
    await api.disconnect({ id });
    this.status[id] = 'idle';
    this.tabs = this.tabs.filter((t) => t.connectionId !== id || t.kind === 'welcome');
    if (!this.tabs.find((t) => t.id === this.activeTabId)) this.activeTabId = this.tabs.at(-1)?.id ?? null;
  }

  /**
   * Opens a tab, or focuses an existing one with the same kind + connection + path.
   * preview = true replaces the current preview tab instead of adding one.
   */
  openTab(init: Omit<Tab, 'id' | 'state'> & { state?: Record<string, any> }): Tab {
    const same = this.tabs.find(
      (t) => t.kind === init.kind && t.connectionId === init.connectionId &&
        JSON.stringify(t.path ?? null) === JSON.stringify(init.path ?? null) && init.kind !== 'query',
    );
    if (same) {
      if (!init.preview) same.preview = false;
      this.activeTabId = same.id;
      if (same.connectionId) this.activeConnectionId = same.connectionId;
      return same;
    }
    const tab: Tab = { ...init, id: uid('t'), state: init.state ?? {} };
    const previewIdx = init.preview ? this.tabs.findIndex((t) => t.preview) : -1;
    if (previewIdx >= 0) this.tabs[previewIdx] = tab;
    else {
      const activeIdx = this.tabs.findIndex((t) => t.id === this.activeTabId);
      this.tabs.splice(activeIdx >= 0 ? activeIdx + 1 : this.tabs.length, 0, tab);
    }
    this.activeTabId = tab.id;
    if (tab.connectionId) this.activeConnectionId = tab.connectionId;
    return this.tabs.find((t) => t.id === tab.id)!;
  }

  /** Asks before closing a tab with unsaved edits unless force is set. Resolves true when the tab closed. */
  async closeTab(id: string, force = false): Promise<boolean> {
    const tab = this.tabs.find((t) => t.id === id);
    if (!tab) return false;
    if (tab.dirty && !force) {
      const ok = await confirmAction({
        title: `Close "${tab.title}"?`,
        body: 'This tab has changes that aren\'t applied or saved. Closing it discards them.',
        danger: true,
        confirmLabel: 'Discard and close',
      });
      if (!ok) return false;
    }
    const i = this.tabs.findIndex((t) => t.id === id);
    if (i < 0) return false;
    this.tabs.splice(i, 1);
    if (this.activeTabId === id) this.activeTabId = (this.tabs[i] ?? this.tabs[i - 1])?.id ?? null;
    return true;
  }

  newQueryTab(connectionId = this.activeConnectionId ?? undefined, query = '') {
    const n = this.tabs.filter((t) => t.kind === 'query').length + 1;
    return this.openTab({ kind: 'query', title: `Query ${n}`, connectionId, state: { text: query } });
  }

  saveSettings() {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify($state.snapshot(this.settings)));
  }
}

export const ws = new Workspace();

/** A result handed between views, e.g. "open this result as a chart" or "pin to workbook". */
export const shared = $state<{ lastResult: QueryResult | null }>({ lastResult: null });

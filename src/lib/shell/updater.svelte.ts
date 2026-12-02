// In-app updates (tauri-plugin-updater). Everything here is a no-op outside the Tauri shell, so the
// browser build (website demo, mock backend) never loads the plugins.
import { isTauri } from '../api';
import { toast } from '../state/commands.svelte';

const AUTO_KEY = 'kaleidb.autoUpdate';

function loadAuto(): boolean {
  try { return localStorage.getItem(AUTO_KEY) !== 'off'; } catch { return true; }
}

export interface AvailableUpdate { version: string; notes: string; date?: string }

export const updater = $state({
  /** False in the browser build; the UI hides update controls then. */
  supported: isTauri,
  currentVersion: '',
  auto: loadAuto(),
  checking: false,
  available: null as AvailableUpdate | null,
  dialogOpen: false,
  installing: false,
  /** 0..1 while downloading, or -1 when the size is unknown. */
  progress: 0,
  error: '',
});

export function setAutoUpdate(on: boolean) {
  updater.auto = on;
  try { localStorage.setItem(AUTO_KEY, on ? 'on' : 'off'); } catch {}
}

type PendingUpdate = import('@tauri-apps/plugin-updater').Update;
let pending: PendingUpdate | null = null;

/** Reads the app version and, if the user hasn't opted out, checks for an update shortly after startup. */
export async function initUpdater() {
  if (!isTauri) return;
  try {
    updater.currentVersion = await (await import('@tauri-apps/api/app')).getVersion();
  } catch {}
  if (updater.auto) setTimeout(() => void checkForUpdates(false), 4000);
}

/** `manual` checks report "up to date" and errors; silent startup checks stay quiet. */
export async function checkForUpdates(manual: boolean) {
  if (!isTauri || updater.checking || updater.installing) return;
  updater.checking = true;
  updater.error = '';
  try {
    const { check } = await import('@tauri-apps/plugin-updater');
    const update = await check();
    if (update) {
      pending = update;
      updater.available = { version: update.version, notes: update.body ?? '', date: update.date };
      if (manual) updater.dialogOpen = true;
      else toast('info', `Kaleidb ${update.version} is available`, { label: 'View', run: () => (updater.dialogOpen = true) }, 10000);
    } else {
      pending = null;
      updater.available = null;
      if (manual) toast('success', 'Kaleidb is up to date');
    }
  } catch (e) {
    updater.error = String(e);
    if (manual) toast('error', `Couldn't check for updates: ${e}`);
  } finally {
    updater.checking = false;
  }
}

export async function installUpdate() {
  if (!pending || updater.installing) return;
  updater.installing = true;
  updater.progress = 0;
  updater.error = '';
  try {
    let total = 0;
    let done = 0;
    await pending.downloadAndInstall((ev) => {
      if (ev.event === 'Started') total = ev.data.contentLength ?? 0;
      else if (ev.event === 'Progress') {
        done += ev.data.chunkLength;
        updater.progress = total ? Math.min(1, done / total) : -1;
      }
    });
    const { relaunch } = await import('@tauri-apps/plugin-process');
    await relaunch();
  } catch (e) {
    updater.error = String(e);
    updater.installing = false;
  }
}

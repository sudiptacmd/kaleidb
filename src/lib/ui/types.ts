import type { Database } from 'lucide-svelte';

/** Any lucide-svelte icon component (they share one constructor type). */
export type IconComponent = typeof Database;

export interface MenuItem {
  label?: string;
  icon?: IconComponent;
  /** Shortcut syntax from the command registry, e.g. 'Mod+Shift+P'. */
  shortcut?: string;
  danger?: boolean;
  disabled?: boolean;
  separator?: boolean;
  /** Renders a check mark (for single-choice menus). */
  checked?: boolean;
  run?: () => void | Promise<void>;
}

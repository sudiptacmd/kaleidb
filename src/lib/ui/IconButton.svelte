<script lang="ts">
  import { tooltip } from './tooltip';
  import type { IconComponent } from './types';

  let {
    icon: Icon, label, shortcut, onclick, size = 14, active = false, disabled = false, class: cls = '',
  }: {
    icon: IconComponent; label: string; shortcut?: string; onclick?: (e: MouseEvent) => void;
    size?: number; active?: boolean; disabled?: boolean; class?: string;
  } = $props();
</script>

<button
  type="button" class="ib {cls}" class:active {disabled} aria-label={label} aria-pressed={active || undefined}
  use:tooltip={{ text: label, shortcut }} {onclick}
>
  <Icon {size} strokeWidth={1.75} />
</button>

<style>
  .ib {
    display: inline-flex; align-items: center; justify-content: center; flex: none;
    width: 26px; height: 26px; border-radius: var(--r); border: 0; background: transparent;
    color: var(--muted); cursor: pointer; padding: 0;
    transition: background var(--dur-fast) var(--ease), color var(--dur-fast) var(--ease), transform var(--dur-fast) var(--ease);
  }
  .ib:hover { background: var(--hover); color: var(--text); }
  .ib:active { transform: scale(0.94); }
  .ib.active { color: var(--accent); background: var(--accent-soft); }
  .ib:disabled { opacity: 0.4; cursor: default; pointer-events: none; }
</style>

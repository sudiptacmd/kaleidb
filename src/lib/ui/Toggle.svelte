<script lang="ts">
  let {
    checked = $bindable(false), label, disabled = false, onchange,
  }: { checked?: boolean; label: string; disabled?: boolean; onchange?: (v: boolean) => void } = $props();
</script>

<button
  type="button" role="switch" aria-checked={checked} aria-label={label} {disabled} class:on={checked}
  onclick={() => { checked = !checked; onchange?.(checked); }}
>
  <span class="knob"></span>
</button>

<style>
  button {
    position: relative; width: 28px; height: 16px; flex: none; padding: 0; border-radius: 10px; cursor: pointer;
    border: 1px solid var(--line-strong); background: var(--surface-1);
    transition: background var(--dur-fast) var(--ease), border-color var(--dur-fast) var(--ease);
  }
  button.on { background: var(--accent); border-color: var(--accent); }
  button:disabled { opacity: 0.5; cursor: default; }
  .knob {
    position: absolute; top: 2px; left: 2px; width: 10px; height: 10px; border-radius: 50%; background: var(--muted);
    transition: transform var(--dur) var(--ease), background var(--dur-fast) var(--ease);
  }
  .on .knob { transform: translateX(12px); background: var(--on-accent); }
</style>

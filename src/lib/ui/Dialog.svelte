<script lang="ts">
  import type { Snippet } from 'svelte';
  import { X } from 'lucide-svelte';
  import IconButton from './IconButton.svelte';
  import { tick } from 'svelte';

  let {
    open = $bindable(false), title, titleSnippet, footer, children, width = 520, onclose, dismissable = true, initialFocus,
  }: {
    open?: boolean; title?: string; titleSnippet?: Snippet; footer?: Snippet; children: Snippet;
    width?: number; onclose?: () => void; dismissable?: boolean;
    /** CSS selector of the element to focus on open; defaults to the first field. */
    initialFocus?: string;
  } = $props();

  let panel = $state<HTMLDivElement>();
  let returnTo: HTMLElement | null = null;
  const titleId = `dlg-${Math.random().toString(36).slice(2, 8)}`;

  const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

  function close() {
    if (!dismissable) return;
    open = false;
    onclose?.();
  }

  $effect(() => {
    if (!open) return;
    returnTo = document.activeElement as HTMLElement | null;
    tick().then(() => {
      const target = (initialFocus && panel?.querySelector<HTMLElement>(initialFocus))
        || panel?.querySelector<HTMLElement>('[data-autofocus], input:not([type=hidden]), textarea, select')
        || panel?.querySelector<HTMLElement>(FOCUSABLE);
      target?.focus();
    });
    return () => {
      if (returnTo?.isConnected) returnTo.focus();
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      e.preventDefault();
      close();
      return;
    }
    if (e.key !== 'Tab' || !panel) return;
    const items = [...panel.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.offsetParent !== null);
    if (!items.length) return;
    const first = items[0], last = items[items.length - 1];
    const active = document.activeElement;
    if (e.shiftKey && (active === first || !panel.contains(active))) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && (active === last || !panel.contains(active))) { e.preventDefault(); first.focus(); }
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" onkeydown={onkeydown} onpointerdown={(e) => { if (e.target === e.currentTarget) close(); }}>
    <div bind:this={panel} class="dlg popover" role="dialog" aria-modal="true" aria-labelledby={titleId} style:width="min({width}px, calc(100vw - 32px))">
      <header>
        <h2 id={titleId}>{#if titleSnippet}{@render titleSnippet()}{:else}{title}{/if}</h2>
        {#if dismissable}<IconButton icon={X} label="Close" shortcut="Esc" onclick={close} />{/if}
      </header>
      <div class="body">{@render children()}</div>
      {#if footer}<footer>{@render footer()}</footer>{/if}
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed; inset: 0; z-index: 500; background: var(--scrim); display: flex; align-items: flex-start; justify-content: center;
    padding: min(12vh, 96px) 16px 16px; animation: fade var(--dur) var(--ease);
  }
  .dlg {
    display: flex; flex-direction: column; max-height: 100%; min-height: 0; user-select: text;
    animation: rise var(--dur) var(--ease);
  }
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 12px 12px 8px 16px; }
  h2 { margin: 0; font-size: var(--fs-title); font-weight: 500; color: var(--text); display: flex; align-items: center; gap: 8px; min-width: 0; }
  .body { padding: 4px 16px 16px; overflow: auto; min-height: 0; }
  footer { display: flex; align-items: center; justify-content: flex-end; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--line); }
  @keyframes fade { from { opacity: 0; } }
  @keyframes rise { from { opacity: 0; transform: translateY(6px) scale(0.99); } }
</style>

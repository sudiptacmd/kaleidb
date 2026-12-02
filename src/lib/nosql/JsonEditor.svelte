<script lang="ts">
  import { parseJsonText } from './jsonutil';

  let {
    text = $bindable(''),
    rows = 12,
    placeholder = '{\n  "name": "…"\n}',
    kind = 'object',
    label = 'JSON',
    onvalid,
  }: {
    text: string;
    rows?: number;
    placeholder?: string;
    /** Required top-level shape. */
    kind?: 'object' | 'any' | 'array';
    label?: string;
    onvalid?: (ok: boolean) => void;
  } = $props();

  const res = $derived.by(() => {
    const r = parseJsonText(text);
    if (!r.ok) return r;
    if (kind === 'object' && (r.value === null || typeof r.value !== 'object' || Array.isArray(r.value))) return { ok: false as const, error: 'Top level must be an object' };
    if (kind === 'array' && !Array.isArray(r.value)) return { ok: false as const, error: 'Top level must be an array' };
    return r;
  });
  $effect(() => { onvalid?.(res.ok); });

  function format() {
    if (res.ok) text = JSON.stringify(res.value, null, 2);
  }
  function onkey(e: KeyboardEvent) {
    if (e.key === 'Tab' && !e.shiftKey) {
      e.preventDefault();
      const el = e.target as HTMLTextAreaElement;
      const s = el.selectionStart;
      text = text.slice(0, s) + '  ' + text.slice(el.selectionEnd);
      queueMicrotask(() => el.setSelectionRange(s + 2, s + 2));
    }
  }
</script>

<div class="je">
  <div class="top">
    <span class="label">{label}</span>
    <span class="status" class:ok={res.ok && text.trim() !== ''} class:bad={!res.ok && text.trim() !== ''} role="status">
      {#if text.trim() === ''}Empty{:else if res.ok}Valid JSON{:else}{res.error}{/if}
    </span>
    <button class="btn btn-ghost fmt" disabled={!res.ok} onclick={format}>Format</button>
  </div>
  <textarea class="ta mono selectable" {rows} {placeholder} spellcheck="false" bind:value={text} onkeydown={onkey} class:invalid={!res.ok && text.trim() !== ''} aria-label={label}></textarea>
</div>

<style>
  .je { display: flex; flex-direction: column; gap: 4px; }
  .top { display: flex; align-items: center; gap: 8px; }
  .status { flex: 1; font-size: var(--fs-sm); color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .status.ok { color: var(--accent); }
  .status.bad { color: var(--danger); }
  .fmt { height: 22px; font-size: var(--fs-sm); }
  .ta { width: 100%; resize: vertical; background: var(--surface-1); border: 1px solid var(--line-strong); border-radius: var(--r); padding: 8px 10px; color: var(--text); outline: none; line-height: 1.5; tab-size: 2; white-space: pre; overflow: auto; }
  .ta:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .ta.invalid { border-color: var(--danger); }
</style>

<script lang="ts">
  import { Database, FileJson2, Zap, Waypoints, HardDrive } from 'lucide-svelte';
  import { PARADIGM, type DbKind } from '../api';

  /**
   * Identity marker for a database kind: a glyph in the kind color (never a fill behind text).
   * `tile` adds a quiet bordered square, used on engine cards.
   */
  let { kind, size = 14, tile = false, color }: { kind: DbKind; size?: number; tile?: boolean; color?: string } = $props();

  const Glyph = $derived(
    kind === 'sqlite' || kind === 'duckdb' ? HardDrive
    : PARADIGM[kind] === 'document' ? FileJson2
    : PARADIGM[kind] === 'keyvalue' ? Zap
    : PARADIGM[kind] === 'vector' ? Waypoints
    : Database,
  );
  const c = $derived(color ?? `var(--db-${kind})`);
</script>

{#if tile}
  <span class="tile" style:--c={c} style:width="{size + 18}px" style:height="{size + 18}px" aria-hidden="true">
    <Glyph {size} strokeWidth={1.75} />
  </span>
{:else}
  <span class="glyph" style:--c={c} aria-hidden="true"><Glyph {size} strokeWidth={1.75} /></span>
{/if}

<style>
  .glyph { display: inline-flex; color: var(--c); flex: none; }
  .tile {
    display: inline-flex; align-items: center; justify-content: center; flex: none;
    color: var(--c); border: 1px solid var(--line-strong); border-radius: var(--r); background: var(--surface-1);
  }
</style>

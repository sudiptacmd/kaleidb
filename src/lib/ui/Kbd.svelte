<script lang="ts">
  import { formatShortcut } from '../state/commands.svelte';
  let { keys }: { keys: string } = $props();
</script>

<span class="keys">{#each formatShortcut(keys) as k}<kbd>{k}</kbd>{/each}</span>

<style>
  .keys { display: inline-flex; gap: 2px; }
</style>

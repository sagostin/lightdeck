<script lang="ts">
  // Flashes each time a route acts; a steady ring while it runs, hollow when it doesn't.
  import { untrack } from "svelte";
  let { fires, running }: { fires: number; running: boolean } = $props();
  const first = untrack(() => fires); // (don't flash just because the row appeared)
</script>

{#key fires}<span class="lamp" class:running class:hit={fires !== first} title={running ? "Running: flashes each time it acts" : "Not running"}></span>{/key}

<style>
  .lamp { width: 10px; height: 10px; border-radius: 50%; border: 1px solid var(--line-2); flex-shrink: 0; }
  .running { border-color: var(--accent); }
  .hit { animation: hit 0.35s ease-out; }
  @keyframes hit { from { background: var(--accent-2); box-shadow: 0 0 8px var(--accent-2); } to { background: transparent; box-shadow: none; } }
</style>

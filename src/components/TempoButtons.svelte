<script lang="ts">
  import { app } from "../lib/store.svelte";
  import { tempo } from "../lib/tempo";

  /** `full` adds half, double and auto. */
  let { full = false }: { full?: boolean } = $props();
  const on = $derived(!!app.frame?.features.running);
</script>

<!-- pointerdown, not click: timing counts, and a click only lands on release -->
<button disabled={!on} onpointerdown={() => tempo("tap")} onkeydown={(e) => { if (!e.repeat && (e.key === "Enter" || e.key === " ")) tempo("tap"); }}
  title="Tap on the beat, four times or more, to set the tempo">Tap</button>
<button disabled={!on} onpointerdown={() => tempo("downbeat")} onkeydown={(e) => { if (!e.repeat && (e.key === "Enter" || e.key === " ")) tempo("downbeat"); }}
  title="Press on the first beat of a bar to line bars up with the music">Set the 1</button>
{#if full}
  <button disabled={!on} onclick={() => tempo("half")} title="Halve the tempo">½×</button>
  <button disabled={!on} onclick={() => tempo("double")} title="Double the tempo">2×</button>
  <button disabled={!on} onclick={() => tempo("auto")} title="Forget the tapped, halved or doubled tempo and follow the music">Auto</button>
{/if}

<style>
  button { white-space: nowrap; touch-action: manipulation; }
</style>

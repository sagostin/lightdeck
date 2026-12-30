<script lang="ts">
  // A ready-made request to paste into a connected AI client.
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { app, toast } from "../lib/store.svelte";

  let { title, prompt, note = "" }: { title: string; prompt: string; note?: string } = $props();
  let on = $state(true);
  onMount(async () => { on = (await invoke<{ running: boolean } | null>("mcp_status"))?.running ?? false; });
  async function copy() {
    await navigator.clipboard.writeText(prompt);
    toast("Copied. Paste it into your AI client and fill in the [brackets]");
  }
</script>

<div class="ask col">
  <div class="row">
    <h3 class="grow">{title}</h3>
    {#if !on && app.view !== "ai"}<button onclick={() => (app.view = "ai")}>Connect a client first</button>{/if}
    <button class:primary={on} onclick={copy}>Copy prompt</button>
  </div>
  {#if note}<span class="muted small">{note}</span>{/if}
  <pre class="small">{prompt}</pre>
</div>

<style>
  .ask { gap: 6px; }
  h3 { margin: 0; }
  pre { margin: 0; padding: 8px 10px; border: 1px solid var(--line); border-radius: 6px; white-space: pre-wrap; font: inherit; font-size: 12px; color: var(--muted); user-select: text; }
</style>

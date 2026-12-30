<script lang="ts">
  // Letting an AI client (Claude Code, opencode…) set up the show: switch, connection details,
  // undo, and requests to start from.
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { toast } from "../lib/store.svelte";
  import AskClient from "../components/AskClient.svelte";
  import { PROMPTS } from "../lib/mcp/prompts";
  import { canUndo, mcp, undoLast } from "../lib/mcp/host.svelte";

  interface Status { enabled: boolean; running: boolean; port: number; token: string; url: string; error: string | null }
  let st = $state<Status | null>(null);
  let port = $state(47810);
  let error = $state("");
  let busy = $state(false);
  let client = $state<"claude" | "opencode">("claude");
  let show = $state(false);
  let sure = $state(false);

  onMount(async () => { st = await invoke<Status>("mcp_status"); port = st.port; });

  async function set(enabled: boolean, newToken = false) {
    busy = true; error = "";
    try { st = await invoke<Status>("mcp_set", { enabled, port, newToken }); port = st.port; }
    catch (e) { error = String(e); }
    busy = false;
  }
  const setup = (token: string) => client === "claude"
    ? `claude mcp add --transport http --scope user lightdeck ${st!.url} --header "Authorization: Bearer ${token}"`
    : `opencode mcp add lightdeck --url ${st!.url} --header "Authorization=Bearer ${token}"`;
  async function copy() {
    await navigator.clipboard.writeText(setup(st!.token));
    toast("Copied. Run it in a terminal, then start a new session");
  }
  function undo() {
    if (!undoLast(sure)) { sure = true; return; }
    sure = false;
  }
  const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
</script>

{#if st}
  <div class="panel col form">
    <div class="row">
      <h2 class="grow">Set up your show with AI</h2>
      {#if st.running}<span class="tag accent">On</span>{/if}
    </div>
    <p class="muted small">
      LightDeck works with the AI client you already use. Connect Claude Code, opencode or another MCP client on this computer. Describe your space and lights, or give it a rough sketch,
      and it can draw the rooms, add fixtures and their types, and make groups, routes, scenes and controls in the open project.
      It can't play scenes, switch outputs on or loosen safety limits.
    </p>
    <label class="row check"><input type="checkbox" checked={st.enabled} disabled={busy} onchange={(e) => set(e.currentTarget.checked)} /> Allow AI clients on this computer</label>
    {#if st.error || error}<span class="err small">{error || st.error}</span>{/if}

    {#if st.enabled}
      <div class="row">
        <label for="mcp-port">Port</label>
        <input id="mcp-port" type="number" min="1024" max="65535" bind:value={port} />
        {#if port !== st.port || st.error}<button onclick={() => set(true)} disabled={busy}>Use this port</button>{/if}
      </div>
      <div class="row">
        <button class:on={client === "claude"} onclick={() => (client = "claude")}>Claude Code</button>
        <button class:on={client === "opencode"} onclick={() => (client = "opencode")}>opencode</button>
        <span class="grow"></span>
        <button class="ghost" onclick={() => (show = !show)}>{show ? "Hide key" : "Show key"}</button>
        <button class="primary" onclick={copy}>Copy command</button>
      </div>
      <code class="mono small">{setup(show ? st.token : "••••••••")}</code>
      <p class="faint small">
        Run it once in a terminal. The command holds a key that lets programs on this computer edit your show, so don't share it.
        <button class="ghost" onclick={() => set(true, true)} disabled={busy}>Make a new key</button> (clients then need the new command)
      </p>
    {/if}

    {#if mcp.log.length}
      <div class="row">
        <h3 class="grow">Changes made in this project</h3>
        {#if canUndo()}
          <button class:warn={sure} onclick={undo} title={`Undo: ${mcp.last}`}>{sure ? "Undo, and lose your later changes there?" : "Undo last"}</button>
        {/if}
      </div>
      <div class="log small">
        {#each mcp.log as l}<div><span class="faint mono">{time(l.at)}</span> {l.text}</div>{/each}
      </div>
    {/if}
  </div>

  <div class="panel col form">
    <h2>Things to ask</h2>
    <p class="muted small">Copy one, paste it into your AI client and fill in the [brackets].</p>
    <AskClient title="A whole show from a sketch" prompt={PROMPTS.show} />
    <AskClient title="A fixture type from its manual" prompt={PROMPTS.chart} />
    <AskClient title="New scenes" prompt={PROMPTS.scenes} />
    <AskClient title="Autopilot set-up" prompt={PROMPTS.autopilot} />
  </div>
{/if}

<style>
  .form { max-width: 640px; margin-bottom: 12px; }
  .check { gap: 8px; }
  input[type="number"] { width: 110px; }
  code { display: block; padding: 8px 10px; border: 1px solid var(--line); border-radius: 6px; overflow-wrap: anywhere; user-select: text; }
  .log { max-height: 180px; overflow: auto; display: flex; flex-direction: column; gap: 3px; }
  .warn { background: var(--danger); color: #fff; }
</style>

<script lang="ts">
  import RoomCanvas from "../components/RoomCanvas.svelte";
  import Meters from "../components/Meters.svelte";
  import Knobs from "../components/Knobs.svelte";
  import Autopilot from "../components/Autopilot.svelte";
  import { isScene } from "../lib/scenes";
  import { app, modeChannels, capabilityAt, profileOf, recallPreset, releasePreset } from "../lib/store.svelte";

  const show = app.show!;
  let selected = $state<string | null>(null);
  const room = $derived(show.rooms.find((r) => r.id === show.active_room) ?? show.rooms[0]);
  const scenes = $derived(show.presets.filter(isScene));
  const presets = $derived(show.presets.filter((p) => !isScene(p)));
  const playing = $derived(scenes.find((p) => p.id === app.scene));
  const sel = $derived(show.fixtures.find((f) => f.id === selected));
</script>

<div class="live">
  <div class="col grow">
    <div class="row">
      {#each show.rooms as r}
        <button class:on={room?.id === r.id} onclick={() => (show.active_room = r.id)}>{r.name}</button>
      {/each}
      <span class="grow"></span>
      <span class="muted small">Click a fixture to inspect it</span>
    </div>
    {#if room}
      <RoomCanvas {room} {selected} onselect={(id) => (selected = id)} height={520} />
    {:else}
      <div class="empty panel">No rooms yet. Add one in Rooms.</div>
    {/if}

    <Knobs />

    {#if show.presets.length}
      <div class="panel">
        {#if scenes.length}
          <div class="row" style="margin-bottom:8px">
            <h2>Scenes</h2><span class="muted small grow">one plays at a time</span>
            <button class="small" disabled={!playing} onclick={() => playing && releasePreset(playing.id)} title="Stop the playing scene and the routes it turned on">Stop scene</button>
          </div>
          <div class="pilot"><Autopilot mode="compact" /></div>
          <div class="routes">
            {#each scenes as p (p.id)}
              <button class="preset" class:on={app.scene === p.id} aria-pressed={app.scene === p.id} style="--c:{p.color}"
                onclick={() => recallPreset(p.id)}>{p.name}</button>
            {/each}
          </div>
        {/if}
        {#if presets.length}
          <div class="row" class:gap={scenes.length} style="margin-bottom:8px"><h2>Presets</h2><span class="muted small">channels set by hand, on top of the scene; click again to take one off</span></div>
          <div class="routes">
            {#each presets as p (p.id)}
              {@const on = app.activePresets.includes(p.id)}
              <button class="preset" class:on aria-pressed={on} style="--c:{p.color}"
                onclick={() => (on ? releasePreset : recallPreset)(p.id)}>{p.name}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    <div class="panel">
      <div class="row" style="margin-bottom:8px"><h2>Routes</h2><span class="muted small">toggle to enable or disable live</span></div>
      <div class="routes">
        {#each show.routes as r}
          <button class="route" class:on={r.enabled} onclick={() => (r.enabled = !r.enabled)}>
            <span class="src">{r.source}</span> → {r.name || r.channel}
            <span class="faint small">{r.action.type.replace("_", " ")}</span>
          </button>
        {/each}
      </div>
    </div>
  </div>

  <div class="col side">
    <div class="panel"><Meters /></div>
    {#if sel}
      {@const values = app.frame?.fixtures[sel.id] ?? []}
      <div class="panel col">
        <div class="row"><h2 class="grow">{sel.name}</h2><span class="tag">{profileOf(sel)?.model}</span></div>
        <div class="scroll chans">
          {#each modeChannels(sel) as ch, i}
            {@const v = values[i] ?? 0}
            {@const cap = capabilityAt(ch, v)}
            <div class="chan">
              <span class="mono faint">{sel.address + i}</span>
              <span class="grow name" title={ch.name}>{ch.name}</span>
              <span class="mono">{v}</span>
            </div>
            <div class="capl small faint" title={cap?.label}>{cap?.label ?? ""}</div>
          {/each}
        </div>
        <button onclick={() => (app.view = "patch")}>Open in Patch</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .live { display: flex; gap: 16px; align-items: flex-start; }
  .side { width: 320px; flex-shrink: 0; }
  .routes { display: flex; flex-wrap: wrap; gap: 6px; }
  .pilot { margin-bottom: 12px; }
  .gap { margin-top: 14px; }
  .route { color: var(--muted); }
  .preset { border-left: 4px solid var(--c); min-width: 110px; padding: 8px 12px; }
  .preset.on { background: color-mix(in srgb, var(--c) 22%, transparent); border-color: var(--c); color: var(--text); }
  .src { color: var(--accent-2); }
  .chans { max-height: 420px; }
  .chan { display: flex; gap: 8px; padding-top: 4px; }
  .name { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .capl { padding-left: 30px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-bottom: 1px solid #ffffff08; padding-bottom: 3px; }
</style>

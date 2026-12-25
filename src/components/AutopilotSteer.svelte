<script lang="ts">
  // Steering the autopilot while it plays: next scene, stay, "that's wrong", what's coming up,
  // and the energy. On the Live and Scenes screens; pads and keys do the same (autopilot_do).
  import { invoke } from "@tauri-apps/api/core";
  import { app } from "../lib/store.svelte";
  import { ENERGY, autopilotSettings, comingUp, energyOf, sectionInfo } from "../lib/autopilot";

  const show = app.show!;
  const st = $derived(app.autopilot);
  const energy = $derived(energyOf(show));
  const nextName = $derived(show.presets.find((p) => p.id === st?.next?.scene)?.name);
  const coming = $derived(comingUp(show, st));
  const wrong = $derived(st && st.section !== "groove" && !st.forced ? sectionInfo(st.section)?.name.toLowerCase() : "");
  const steer = (op: "next" | "stay" | "wrong") => invoke("autopilot_do", { op });

  async function setEnergy(level: number) {
    autopilotSettings(show).energy = level;
    await invoke("autopilot_energy", { level });
  }
</script>

<div class="steer row">
  {#if st?.running}
    <button onclick={() => steer("next")} disabled={!nextName} title={nextName ? `Go to ${nextName} now` : "There's no other scene to go to"}>Next</button>
    <button class:on={st.stay} aria-pressed={!!st.stay} onclick={() => steer("stay")}
      title="Keep this scene, and any you pick, until you press it again">{st.stay ? "Staying" : "Stay"}</button>
  {/if}
  <!-- (always there, so the others don't move under your finger) -->
  <button class="wrong" disabled={!wrong} onclick={() => steer("wrong")}
    title={wrong ? "It heard this part wrong: go back, and don't hear it again for 8 bars" : "For when it hears a breakdown, build or drop that isn't one"}>{wrong ? `Not a ${wrong}` : "Heard wrong"}</button>
  {#if coming}<span class="small muted coming">{coming}</span>{/if}
  <span class="grow"></span>
  <div class="energy" role="group" aria-label="Energy">
    <span class="small faint">Energy</span>
    {#each ENERGY as e, i}
      <button class="small" class:on={energy === i} aria-pressed={energy === i} title={e.hint} onclick={() => setEnergy(i)}>{e.name}</button>
    {/each}
  </div>
</div>

<style>
  .steer { flex-wrap: wrap; gap: 6px 8px; }
  .wrong { min-width: 124px; }
  .energy { display: flex; align-items: center; gap: 4px; }
  .energy button { padding: 4px 8px; }
</style>

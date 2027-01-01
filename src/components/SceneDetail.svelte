<script module lang="ts">
  // Kept across scenes and view switches.
  const ui = $state({ all: false });
</script>

<script lang="ts">
  // One scene: its pads and autopilot tags, the blocks it's built from, then the rig. For each
  // fixture group (or fixture outside groups) the scene uses: the look it sits in, the routes
  // the scene switches on or off for it, and values captured from the rig.
  import { onDestroy, untrack } from "svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import SceneBlocks from "./SceneBlocks.svelte";
  import { SECTIONS, fadeTimes, toggleSection } from "../lib/autopilot";
  import { currentGenre } from "../lib/genres";
  import { blocksKey, captureScene, carriedOver, deleteScene, duplicateScene, ownedRoutes, rebuildScene, renameScene, rigRows, sceneRoute, rowLook, rowUsed, setRoutes, setRowLook, turnedOff, type RigRow, type RouteState } from "../lib/scenes";
  import { describeTrigger } from "../lib/design";
  import { app, clearManual, recallPreset, releasePreset, startLearn, toast, uid } from "../lib/store.svelte";
  import type { ControlMapping, Preset, Route } from "../lib/types";

  let { preset: p, onopen }: { preset: Preset; onopen: (id: string) => void } = $props();
  const show = app.show!;
  let skipped = $state<string[]>([]);
  let name = $state(untrack(() => p.name));

  // Rebuild the scene's routes a moment after its blocks change.
  // (Blocks that have no routes at all haven't been built yet.)
  let built = untrack(() => (p.blocks?.length && !ownedRoutes(show, p.id).length ? "" : blocksKey(p.blocks)));
  function build() {
    clearTimeout(timer);
    timer = undefined;
    built = blocksKey(p.blocks);
    skipped = rebuildScene(show, p.id, currentGenre(show), playing);
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const key = blocksKey(p.blocks);
    if (key === built || !p.blocks) return;
    clearTimeout(timer);
    timer = setTimeout(build, 350);
  });
  onDestroy(() => { if (timer) build(); }); // don't lose an edit made just before leaving

  const playing = $derived(app.scene === p.id);
  const rows = $derived(rigRows(show).filter((r) => r.fixtures.length && (r.id !== "all" || r.routes.length)));
  const valuesOn = (row: RigRow) => (p.base ?? []).filter((v) => row.id !== "all" && row.fixtures.some((f) => f.id === v.fixture));
  const own = (r: Route) => r.scene === p.id;
  // Parts of the rig the scene uses. One you've just emptied stays until you leave the page.
  let touched = $state<Record<string, boolean>>({});
  const shown = $derived(rows.filter((r) => ui.all || touched[r.id] || rowUsed(p, r)));
  // Routes built for other scenes go off by themselves, so they're only listed when that's not so.
  const listed = (row: RigRow) => row.routes.filter((r) => !own(r) && (!r.scene || ui.all || sceneRoute(p, r) === "on"));
  const carried = $derived(carriedOver(show, p));
  const off = $derived(turnedOff(show, p));
  const names = (rs: Route[]) => rs.slice(0, 4).map((r) => r.name || r.action.type).join(", ") + (rs.length > 4 ? ` and ${rs.length - 4} more` : "");

  const STATES: { id: RouteState; label: string; title: string }[] = [
    { id: "on", label: "On", title: "This scene turns the route on" },
    { id: "off", label: "Off", title: "This scene turns the route off" },
    { id: "leave", label: "Leave", title: "Stays as it was when the scene starts" },
  ];
  function choose(routes: Route[], state: RouteState) {
    setRoutes(p, routes.map((r) => r.id), state);
    if (playing && state !== "leave") for (const r of routes) r.enabled = state === "on"; // show it straight away
  }
  async function remove() {
    if (playing) await releasePreset(p.id); // while the engine still has it
    deleteScene(show, p.id);
    onopen("");
  }
  function duplicate() {
    const copy = duplicateScene(show, p.id, uid("scene"), currentGenre(show));
    if (!copy) return;
    onopen(copy.id);
    toast(`Made "${copy.name}". Tag it for the autopilot when it's ready.`);
  }
  function setLook(row: RigRow, look: string) {
    touched[row.id] = true;
    setRowLook(p, row, look); // a playing scene picks it up straight away
  }
  function clearValues(row: RigRow) {
    touched[row.id] = true;
    const ids = new Set(row.fixtures.map((f) => f.id));
    p.base = (p.base ?? []).filter((v) => !ids.has(v.fixture));
  }

  async function capture() {
    const manualCount = Object.values(app.manual).reduce((n, c) => n + Object.keys(c).length, 0);
    const r = captureScene(show, p, $state.snapshot(app.manual), $state.snapshot(show.presets.find((x) => x.id === app.scene) ?? null) as Preset | null);
    // The scene now holds those values itself: give the channels back and play the scene.
    if (manualCount) await clearManual();
    await recallPreset(p.id);
    toast(`Captured ${r.routes} routes on${r.looks ? `, ${r.looks} look${r.looks === 1 ? "" : "s"}` : ""}${r.values ? ` and ${r.values} set values` : ""} into "${p.name}"`);
  }

  const triggers = $derived(show.controls.filter((c) => c.action.type === "preset" && c.action.preset === p.id));
  function assign(source: "midi" | "key") {
    const m: ControlMapping = {
      id: uid("ctl"), name: p.name, enabled: true,
      trigger: { source, kind: "note", channel: 0, number: 36, key: "", mode: "on" },
      action: { type: "preset", preset: p.id },
    };
    show.controls.push(m);
    const midiWas = show.midi.enabled;
    startLearn(m.id);
    toast(source === "key" ? "Press the key for this scene… (Esc cancels)" : `${midiWas ? "" : "Switched MIDI on. "}Press the pad for this scene…`);
  }
  $effect(() => {
    // A cancelled key Learn leaves an empty control behind: remove it.
    if (app.learning) return;
    const empty = untrack(() => show.controls.filter((c) => c.action.type === "preset" && c.action.preset === p.id && c.trigger.source === "key" && !c.trigger.key));
    if (empty.length) untrack(() => (show.controls = show.controls.filter((c) => !empty.includes(c))));
  });
</script>

<div class="detail col">
  <div class="row head">
    <input type="color" bind:value={p.color} title="Scene colour (also its pad colour)" />
    <input class="name grow" bind:value={name} onchange={() => renameScene(show, p.id, name)} />
    {#if playing}<span class="tag accent">playing</span>{/if}
    <button class="primary" onclick={() => recallPreset(p.id)}>Recall</button>
    {#if playing}<button onclick={() => releasePreset(p.id)} title="Stop this scene and the routes it turned on">Stop</button>{/if}
    <button class="ghost" onclick={duplicate} title="Copy this scene, to try a variation">Duplicate</button>
    <ConfirmButton onconfirm={remove}>Delete scene</ConfirmButton>
  </div>

  <div class="row flow">
    <span class="lbl">Recalled by</span>
    {#each triggers as c (c.id)}<span class="tag">{app.learning === c.id ? "Learning…" : describeTrigger(c)}</span>{/each}
    {#if !triggers.length}<span class="small faint">nothing yet</span>{/if}
    <button class="ghost small" onclick={() => assign("midi")}>+ MIDI pad</button>
    <button class="ghost small" onclick={() => assign("key")}>+ Key</button>
    <label class="lbl fade" title="How long this scene takes to come in. Pads you hold always cut.">Fades in
      <select value={p.fade_ms ?? "usual"} onchange={(e) => { if (e.currentTarget.value === "usual") delete p.fade_ms; else p.fade_ms = +e.currentTarget.value; }}>
        <option value="usual">As usual</option>
        {#each fadeTimes(p.fade_ms) as f}<option value={f.ms}>{f.name}</option>{/each}
      </select>
    </label>
    <span class="grow"></span>
    <span class="lbl">Autopilot plays it in</span>
    {#each SECTIONS as s}
      <button class="chip" class:on={p.sections?.includes(s.id)} style="--c:{s.color}" title={s.hint} onclick={() => toggleSection(p, s.id)}>{s.name}</button>
    {/each}
  </div>

  <h3>Blocks</h3>
  {#if p.blocks}
    <span class="small faint">What the lights do to the music. Open a block's <b>Sections…</b> to play it only in some parts of a track, or differently in the drop.</span>
    <SceneBlocks bind:blocks={p.blocks} />
    {#each skipped as s}<span class="small warn">Skipped {s}</span>{/each}
  {:else}
    <div class="row flow"><span class="small faint">This scene switches routes and looks, below. Blocks build more for it without going to the Routes screen.</span>
      <button onclick={() => (p.blocks = [])}>Add blocks</button></div>
  {/if}

  <div class="row">
    <h3 class="grow">The rig in this scene</h3>
    <button onclick={capture} title="Save which routes are on and the channels you've set by hand into this scene, then play it">Capture the rig as it is now</button>
  </div>
  <span class="small faint">
    Fixtures sit in their <b>look</b>, and routes play on top. To set this up live, switch routes and set channels by hand, then <b>Capture</b>.
  </span>
  {#if carried.length}
    <div class="row flow note small">
      <span class="grow">{carried.length === 1 ? "1 route carries" : `${carried.length} routes carry`} over from whatever played before: {names(carried)}.</span>
      <button class="small" onclick={() => choose(carried, "off")} title="Turn {carried.length === 1 ? "it" : "them"} off whenever this scene starts">Turn off in this scene</button>
    </div>
  {/if}
  {#if off.length}<span class="small faint">Turns off {off.length === 1 ? "1 route" : `${off.length} routes`}: {names(off)}.</span>{/if}

  <div class="rig col">
    {#each shown as row (row.id)}
      {@const mine = row.routes.filter(own)}
      {@const others = listed(row)}
      {@const stored = rowLook(p, row)}
      {@const look = row.looks.find((l) => l.value === stored)?.value ?? row.looks.find((l) => l.name === stored)?.value ?? stored}
      {@const vals = valuesOn(row)}
      <div class="rrow">
        <div class="who">
          <b>{row.label}</b>
          <span class="small faint">{row.id === "all" ? "routes aimed at everything" : `${row.fixtures.length} fixture${row.fixtures.length === 1 ? "" : "s"}`}</span>
        </div>
        <div class="what col">
          {#if row.looks.length}
            <div class="row flow">
              <span class="lbl">Look</span>
              <select value={look} onchange={(e) => setLook(row, e.currentTarget.value)}>
                <option value="">— none —</option>
                {#each [...new Set(row.looks.map((l) => l.group))] as g}
                  <optgroup label={g}>
                    {#each row.looks.filter((l) => l.group === g) as l}<option value={l.value}>{l.name}{l.tags.length ? ` (${l.tags.join(", ")})` : ""}{l.count < row.fixtures.length ? ` · ${l.count} of ${row.fixtures.length}` : ""}</option>{/each}
                  </optgroup>
                {/each}
                {#if look && !row.looks.some((l) => l.value === look)}<option value={look}>{look} (missing)</option>{/if}
              </select>
            </div>
          {/if}
          {#if mine.length}
            <div class="row flow">
              <span class="lbl">Blocks</span>
              {#each mine as r (r.id)}<span class="tag" title="Built from this scene's blocks, above">{r.name || r.action.type}</span>{/each}
            </div>
          {/if}
          {#each others as r, i (r.id)}
            {@const st = sceneRoute(p, r)}
            <div class="row">
              <span class="lbl">{i ? "" : "Routes"}</span>
              <span class="grow rn s-{st}">{r.name || r.action.type} <span class="small faint">{r.source} → {r.action.type.replace("_", " ")}{r.scene ? ` · from ${show.presets.find((x) => x.id === r.scene)?.name ?? "another scene"}` : ""}</span></span>
              <div class="seg" role="group" aria-label={r.name || r.action.type}>
                {#each STATES as x}
                  {#if x.id !== "leave" || !r.scene}<button class="s-{x.id}" class:sel={st === x.id} aria-pressed={st === x.id} title={x.title} onclick={() => { touched[row.id] = true; choose([r], x.id); }}>{x.label}</button>{/if}
                {/each}
              </div>
            </div>
          {/each}
          {#if vals.length}
            <div class="row flow small">
              <span class="lbl">Set values</span>
              <span class="faint">{vals.length} channel{vals.length === 1 ? "" : "s"} ({[...new Set(vals.map((v) => v.channel))].slice(0, 4).join(", ")}{new Set(vals.map((v) => v.channel)).size > 4 ? "…" : ""})</span>
              <button class="ghost small" onclick={() => clearValues(row)}>clear</button>
            </div>
          {/if}
          {#if !row.looks.length && !mine.length && !others.length && !vals.length}<span class="small faint">No looks or routes for these fixtures yet.</span>{/if}
        </div>
      </div>
    {:else}
      <div class="rrow small faint">This scene doesn't set anything on the rig yet. Add a block, or show the whole rig.</div>
    {/each}
  </div>
  {#if ui.all || shown.length < rows.length}
    <button class="ghost more" onclick={() => (ui.all = !ui.all)}>{ui.all ? "Show only what this scene uses" : `Show the whole rig (${rows.length - shown.length} more)`}</button>
  {/if}
</div>

<style>
  .fade { display: flex; align-items: center; gap: 6px; margin: 0; }
  .detail { gap: 10px; }
  .head input[type="color"] { width: 34px; padding: 2px; }
  .name { font-size: 16px; font-weight: 600; }
  .flow { flex-wrap: wrap; gap: 6px; }
  .lbl { color: var(--faint); font-size: 12px; min-width: 38px; }
  .chip { font-size: 11px; padding: 2px 8px; color: var(--muted); }
  .chip.on { background: color-mix(in srgb, var(--c) 30%, transparent); border-color: var(--c); color: var(--text); }
  .rig { gap: 0; border: 1px solid var(--line); border-radius: 8px; }
  .rrow { display: flex; gap: 12px; padding: 8px 10px; border-top: 1px solid var(--line); }
  .rrow:first-child { border-top: 0; }
  .who { width: 150px; flex-shrink: 0; display: flex; flex-direction: column; }
  .what { flex: 1; min-width: 0; gap: 6px; }
  .what select { max-width: 100%; }
  .rn { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rn.s-leave { color: var(--muted); }
  .seg { display: inline-flex; flex-shrink: 0; border: 1px solid var(--line-2); border-radius: 6px; overflow: hidden; }
  .seg button { border: 0; border-radius: 0; padding: 1px 8px; font-size: 12px; background: transparent; color: var(--muted); }
  .seg button.sel { color: var(--text); background: #ffffff1c; }
  .seg button.s-on.sel { background: color-mix(in srgb, var(--accent) 45%, transparent); }
  .seg button.s-off.sel { background: #ff5c6c55; }
  .note { padding: 6px 10px; border: 1px solid var(--line-2); border-radius: 8px; }
  .warn { color: var(--warn); }
  .more { align-self: flex-start; }
  h3 { margin: 6px 0 0; }
  @media (max-width: 1100px) { .rrow { flex-direction: column; gap: 4px; } .who { width: auto; flex-direction: row; gap: 8px; align-items: baseline; } }
</style>

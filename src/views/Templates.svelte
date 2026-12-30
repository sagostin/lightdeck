<script module lang="ts">
  import type { DesignResult } from "../lib/design";
  // Kept across view switches so a result isn't lost when you look at Routes.
  const saved = $state({
    template: "club",
    genre: "",
    /** Show "map your controller next" after scenes were added. */
    mapNext: false,
    /** Off to start with: it also removes what an AI client added. */
    replace: false,
    result: null as DesignResult | null,
    keep: [] as string[],
    undo: "",
  });
</script>

<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { app, toast } from "../lib/store.svelte";
  import { GENRES, applyGenre, currentGenre } from "../lib/genres";
  import { aiCounts, applyPlan, describeRoute, type Plan } from "../lib/design";
  import { TEMPLATES, buildTemplate } from "../lib/templates";
  import type { Show } from "../lib/types";

  let { embedded = false, onadded }: { embedded?: boolean; onadded?: (firstScene: string) => void } = $props();
  const show = app.show!;
  const s = saved;
  // Templates style scenes for the genre you've tuned detection for on Audio.
  if (!s.genre) s.genre = currentGenre(show)?.id ?? "";
  let error = $state("");

  onMount(() => {
    // Dev only: ?build builds the template so screenshots can show a result.
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("build") && !s.result) {
      s.genre = "techno";
      buildFromTemplate();
    }
  });

  const genre = $derived(GENRES.find((g) => g.id === s.genre) ?? null);
  const plan = $derived(s.result?.plan ?? null);
  const keep = $derived(new Set(s.keep));
  const prior = $derived(aiCounts(show));
  const priorTotal = $derived(prior.routes + prior.presets + prior.controls);

  /** Genre tuning is part of the plan too. */
  function addGenreBands(plan: Plan, base: Show) {
    if (!genre) return;
    for (const b of base.audio.bands) {
      const before = show.audio.bands.find((x) => x.id === b.id);
      const changed = !before || JSON.stringify(before) !== JSON.stringify(b);
      if (changed && !plan.bands.some((x) => x.id === b.id)) plan.bands.push(b);
    }
    plan.sensitivity ??= base.audio.sensitivity;
  }

  function show_result(r: DesignResult) {
    s.result = r;
    s.keep = [
      ...r.plan.routes.map((x) => x.id), ...r.plan.presets.map((x) => x.id), ...r.plan.controls.map((x) => x.id),
      ...r.plan.palettes.map((x) => x.id), ...r.plan.bands.map((b) => `band:${b.id}`), "sensitivity",
    ];
  }

  async function buildFromTemplate() {
    error = "";
    const base: Show = $state.snapshot(show) as Show;
    if (genre) applyGenre(base, genre);
    const plan = buildTemplate(base, s.template, genre);
    if (!plan.routes.length) { error = "Nothing to build: add fixtures with brightness/colour channels, or lasers with saved looks, first."; return; }
    addGenreBands(plan, base);
    try {
      const r = await invoke<DesignResult>("design_check", { show: base, plan });
      show_result(r);
    } catch (e) {
      error = String(e);
    }
  }


  function toggle(id: string) {
    s.keep = keep.has(id) ? s.keep.filter((k) => k !== id) : [...s.keep, id];
  }
  function toggleAll(ids: string[]) {
    const all = ids.every((i) => keep.has(i));
    s.keep = all ? s.keep.filter((k) => !ids.includes(k)) : [...new Set([...s.keep, ...ids])];
  }

  function apply() {
    if (!plan) return;
    s.undo = JSON.stringify($state.snapshot(show));
    const msg = applyPlan(show, $state.snapshot(plan) as typeof plan, keep, s.replace);
    s.mapNext = plan.presets.some((p) => keep.has(p.id));
    toast(`${msg}.`);
    onadded?.(plan.presets.find((p) => keep.has(p.id) && show.presets.some((x) => x.id === p.id))?.id ?? "");
  }
  function undo() {
    if (!s.undo || !app.show) return;
    app.show = JSON.parse(s.undo);
    s.undo = "";
    s.mapNext = false;
    app.epoch++;
    toast("Took the scenes out again");
  }


  // Routes by scene (route group) for the preview.
  const scenes = $derived.by(() => {
    const m = new Map<string, NonNullable<typeof plan>["routes"]>();
    for (const r of plan?.routes ?? []) m.set(r.group, [...(m.get(r.group) ?? []), r]);
    return [...m.entries()];
  });
  const bandName = (id: string) => show.audio.bands.find((b) => b.id === id)?.name;
</script>

<div class="templates-view" class:embedded>
  <div class="col form" class:panel={!embedded}>
    <h2>Add scenes from a template</h2>
      <p class="muted small">
        Ready-made scene layouts built from your rig: your fixture groups, focus points and laser looks. Works offline.
        You review everything before it's added, and it's all editable afterwards.
      </p>
      <div class="templates">
        {#each TEMPLATES as t}
          <label class="tpl" class:on={s.template === t.id}>
            <input type="radio" name="tpl" value={t.id} bind:group={s.template} />
            <span class="col"><b>{t.name}</b><span class="small muted">{t.description}</span></span>
          </label>
        {/each}
      </div>
    <label for="d-genre">Genre</label>
    <div class="row">
      <select id="d-genre" class="grow" bind:value={s.genre}>
        <option value="">Any / mixed</option>
        {#each GENRES as g}<option value={g.id}>{g.name} ({g.bpm[0]}–{g.bpm[1]} BPM)</option>{/each}
      </select>
    </div>
    {#if genre}<p class="faint small">{genre.style}</p>{/if}
    <p class="faint small">Tuning detection for a genre is on the <button class="link" onclick={() => (app.view = "audio")}>Audio</button> screen.</p>

    <div class="row go">
      <button class="primary" onclick={buildFromTemplate}>Build scenes</button>
    </div>
    <p class="faint small">Template scenes are made of blocks, so you can change them on the scene afterwards.</p>
    {#if error}<p class="err small">{error}</p>{/if}
  </div>

  <div class="col result" class:panel={!embedded}>
    {#if !plan}
      <div class="empty col">
        <span class="big">✧</span>
        <span>The scenes will appear here to review.</span>
        <span class="faint small">Tip: name your fixture groups, add focus points, and tag your laser looks (chill, peak…) first. Templates use them.</span>
      </div>
    {:else}
      <div class="row">
        <h2 class="grow">{plan.title}</h2>
        {#if s.undo}<button onclick={undo}>Undo apply</button>{/if}
      </div>
      {#if s.mapNext && s.undo}
        <div class="next row">
          <span class="grow small"><b>Next: map your controller.</b> Controller setup assigns these scenes to your pads and keys, plus strobe, fog, master and group faders for whatever your rig has.</span>
          <button class="primary" onclick={() => { s.mapNext = false; app.view = "control"; }}>Open Controller setup</button>
        </div>
      {/if}
      {#if plan.summary}<p class="summary">{plan.summary}</p>{/if}
      {#if s.result?.warnings.length}
        <details class="warnings">
          <summary class="small">{s.result.warnings.length === 1 ? "1 thing was" : `${s.result.warnings.length} things were`} fixed or skipped to fit your rig</summary>
          <ul class="small muted">{#each s.result.warnings as w}<li>{w}</li>{/each}</ul>
        </details>
      {/if}

      <div class="scroll sections">
        {#if plan.bands.length || plan.sensitivity !== null}
          <section>
            <h3><button class="ghost all" onclick={() => toggleAll([...plan.bands.map((b) => `band:${b.id}`), "sensitivity"])}>Audio detection</button></h3>
            {#if plan.sensitivity !== null}
              <label class="item"><input type="checkbox" checked={keep.has("sensitivity")} onchange={() => toggle("sensitivity")} />
                <span class="grow">Global sensitivity</span><span class="mono small">{Math.round(show.audio.sensitivity * 100)}% → {Math.round(plan.sensitivity * 100)}%</span></label>
            {/if}
            {#each plan.bands as b}
              <label class="item"><input type="checkbox" checked={keep.has(`band:${b.id}`)} onchange={() => toggle(`band:${b.id}`)} />
                <span class="swatch" style="background:{b.color}"></span>
                <span class="grow">{b.name} <span class="faint small">{bandName(b.id) ? "retuned" : "new band"}</span></span>
                <span class="mono small faint">{b.ranges.map((r) => `${Math.round(r.lo_hz)}–${Math.round(r.hi_hz)}`).join(" + ")} Hz · {b.detect} · {Math.round(b.sensitivity * 100)}%</span></label>
            {/each}
          </section>
        {/if}

        {#if plan.palettes.length}
          <section>
            <h3><button class="ghost all" onclick={() => toggleAll(plan.palettes.map((p) => p.id))}>Palettes</button></h3>
            {#each plan.palettes as p}
              <label class="item"><input type="checkbox" checked={keep.has(p.id)} onchange={() => toggle(p.id)} />
                <span class="grow">{p.name}</span>
                <span class="pal">{#each p.colors as c}<i style="background:{c}"></i>{/each}</span></label>
            {/each}
          </section>
        {/if}

        {#each scenes as [scene, routes]}
          <section>
            <h3><button class="ghost all" onclick={() => toggleAll(routes.map((r) => r.id))}>Scene: {scene}</button>
              <span class="faint small">{routes.length} routes{routes.some((r) => r.enabled) ? " · starts on" : ""}</span></h3>
            {#each routes as r}
              <label class="item"><input type="checkbox" checked={keep.has(r.id)} onchange={() => toggle(r.id)} />
                <span class="name">{r.name}</span>
                <span class="grow small muted">{describeRoute(r, show, plan)}</span></label>
            {/each}
          </section>
        {/each}

        {#if plan.presets.length}
          <section>
            <h3><button class="ghost all" onclick={() => toggleAll(plan.presets.map((p) => p.id))}>Scene presets</button></h3>
            {#each plan.presets as p}
              {@const on = Object.entries(p.routes).filter(([, v]) => v).length}
              <label class="item"><input type="checkbox" checked={keep.has(p.id)} onchange={() => toggle(p.id)} />
                <span class="swatch" style="background:{p.color}"></span><span class="name">{p.name}</span>
                <span class="grow small muted">turns on {on} route{on === 1 ? "" : "s"}{p.values.length ? `, sets ${p.values.length} channels` : ""}</span></label>
            {/each}
          </section>
        {/if}

      </div>

      <div class="row foot">
        <label class="inline small" title="Remove routes, scenes and controls from earlier templates and AI clients before adding these">
          <input type="checkbox" checked={s.replace && priorTotal > 0} onchange={(e) => (s.replace = e.currentTarget.checked)} disabled={!priorTotal} />
          Replace scenes from earlier templates and AI clients{priorTotal ? ` (${prior.routes} routes, ${prior.presets} scenes, ${prior.controls} controls)` : ""}
        </label>
        <div class="grow"></div>
        <button class="primary" onclick={apply} disabled={!s.keep.length}>Add to show</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .templates-view { display: grid; grid-template-columns: minmax(320px, 420px) 1fr; gap: 12px; align-items: start; height: 100%; }
  .form label { margin-top: 6px; }
  .templates { display: flex; flex-direction: column; gap: 6px; }
  .tpl { display: flex; gap: 8px; align-items: flex-start; padding: 8px; border: 1px solid var(--line-2); border-radius: 8px; margin: 0; cursor: pointer; }
  .tpl.on { border-color: var(--accent); background: var(--accent-bg); }
  .tpl input { margin-top: 3px; }
  .inline { display: flex; gap: 6px; align-items: center; margin: 0; font-size: 13px; }
  .go { margin-top: 10px; }
  .result { min-height: 420px; max-height: calc(100vh - 120px); }
  .empty { align-items: center; justify-content: center; gap: 8px; text-align: center; flex: 1; padding: 60px 20px; }
  .big { font-size: 34px; opacity: 0.5; }
  .summary { margin: 0; line-height: 1.5; white-space: pre-wrap; }
  .warnings summary { cursor: pointer; color: var(--warn, #f2b54a); }
  .warnings ul { margin: 6px 0; padding-left: 18px; }
  .sections { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 10px; }
  section h3 { margin: 4px 0; display: flex; align-items: baseline; gap: 8px; }
  .all { padding: 0; font: inherit; font-weight: 600; }
  .item { display: flex; align-items: center; gap: 8px; padding: 4px 6px; border-radius: 6px; margin: 0; cursor: pointer; }
  .item:hover { background: #ffffff08; }
  .item .name { min-width: 140px; }
  .swatch { width: 12px; height: 12px; border-radius: 3px; flex: none; }
  .pal { display: flex; gap: 2px; }
  .pal i { width: 16px; height: 12px; border-radius: 2px; }
  .next { padding: 8px 10px; border: 1px solid var(--accent); border-radius: 8px; background: var(--accent-bg); }
  .foot { border-top: 1px solid var(--line-2); padding-top: 8px; }
  @media (max-width: 980px) { .templates-view { grid-template-columns: 1fr; } }
  .templates-view.embedded { grid-template-columns: 1fr; height: auto; }
  .templates-view.embedded .result { max-height: none; min-height: 0; border-top: 1px solid var(--line); padding-top: 12px; }
  .link { padding: 0; border: 0; background: none; color: var(--accent); text-decoration: underline; font: inherit; }
</style>

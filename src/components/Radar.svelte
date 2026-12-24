<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "../lib/store.svelte";
  import { TEMPO_STATES } from "../lib/tempo";
  import { fmtHz, type BandDef, type BandRange } from "../lib/types";
  import { angleOf, arc, dragRange, LOOKAHEAD, point, polar, R_AHEAD, R_IN, R_OUT, reach, ringRadius, setRing, SIZE, spokes, upcoming, wedge } from "../lib/radar";

  let { selected = $bindable<string | null>(null) }: { selected?: string | null } = $props();

  const C = SIZE / 2;
  const ticks = [50, 100, 200, 500, 1000, 2000, 5000, 10000];
  const bands = $derived(app.show!.audio.bands);
  const f = $derived(app.frame?.features);
  const outs = $derived(new Map(f?.bands.map((o) => [o.id, o])));
  const sel = $derived(bands.find((b) => b.id === selected));
  // The selected band is drawn last, so it's on top where bands overlap.
  const drawn = $derived([...bands.filter((b) => b.id !== selected), ...(sel ? [sel] : [])]);

  // Frames come 20 times a second; run the beat on between them.
  let now = $state(performance.now());
  let frameAt = 0;
  onMount(() => {
    let id = requestAnimationFrame(function loop(t) { now = t; id = requestAnimationFrame(loop); });
    return () => cancelAnimationFrame(id);
  });
  const hits = new Map<string, number>();
  let flashed = $state<Record<string, number>>({});
  $effect(() => {
    if (!f) return;
    now = frameAt = performance.now(); // (animation frames stop while the window is hidden)
    for (const o of f.bands) {
      if (hits.has(o.id) && o.hits > hits.get(o.id)!) flashed[o.id] = frameAt;
      hits.set(o.id, o.hits);
    }
  });
  const pos = $derived(f ? f.beats + f.beat_phase + (Math.min(200, Math.max(0, now - frameAt)) / 60000) * f.bpm : 0);
  const flash = (id: string) => Math.min(1, Math.max(0, 1 - (now - (flashed[id] ?? -1e9)) / 220));

  // ---------- dragging ----------
  let svg: SVGSVGElement;
  type Mode = "lo" | "hi" | "move" | "ring";
  let drag: { band: BandDef; r?: BandRange; mode: Mode; deg: number; turned: number; from: { lo: number; hi: number } } | null = null;
  function at(e: PointerEvent) {
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(svg.getScreenCTM()!.inverse());
    return polar(p.x, p.y);
  }
  function down(e: PointerEvent, band: BandDef, mode: Mode, r?: BandRange) {
    e.stopPropagation();
    // The first press only picks the band, so overlapping bands don't get moved by accident.
    if (selected !== band.id) { selected = band.id; return; }
    drag = { band, r, mode, deg: at(e).deg, turned: 0, from: { lo: r?.lo_hz ?? 0, hi: r?.hi_hz ?? 0 } };
    svg.setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const p = at(e);
    if (drag.mode === "ring") { setRing(drag.band, p.r); return; }
    // Add up small turns, so passing the bottom of the circle doesn't jump.
    let d = p.deg - drag.deg;
    if (d > 180) d -= 360; else if (d < -180) d += 360;
    drag.deg = p.deg;
    drag.turned += d;
    const to = dragRange(drag.mode, drag.from, drag.turned);
    drag.r!.lo_hz = to.lo; drag.r!.hi_hz = to.hi;
  }
  const up = () => (drag = null);
  function ringKey(e: KeyboardEvent, b: BandDef) {
    const up = ["ArrowUp", "ArrowRight"].includes(e.key) ? 1 : ["ArrowDown", "ArrowLeft"].includes(e.key) ? -1 : 0;
    if (!up) return;
    // More sensitive is further in; a higher level line is further out.
    const out = b.detect === "level" ? up : -up;
    e.preventDefault();
    setRing(b, ringRadius(b) + out * 3);
  }
  const span = (r: BandRange): [number, number] => [angleOf(Math.min(r.lo_hz, r.hi_hz)), angleOf(Math.max(r.lo_hz, r.hi_hz))];
  const ringText = (b: BandDef) => b.detect === "level" ? `level line ${Math.round(b.level_threshold * 100)}%` : `sensitivity ${Math.round(b.sensitivity * 100)}%`;
</script>

<div class="radar">
  <svg bind:this={svg} viewBox="-18 -6 {SIZE + 36} {SIZE - 4}" onpointermove={move} onpointerup={up} onpointercancel={up}
    role="group" aria-label="Radar: frequency runs clockwise, loudness outwards">
    <path d={arc(-160, 160, R_OUT)} class="grid" />
    <path d={arc(-160, 160, R_AHEAD)} class="grid" />
    {#each ticks as t}
      {@const [x0, y0] = point(angleOf(t), R_IN)}
      {@const [x1, y1] = point(angleOf(t), R_AHEAD)}
      {@const [tx, ty] = point(angleOf(t), R_AHEAD + 13)}
      <line x1={x0} y1={y0} x2={x1} y2={y1} class="grid" />
      <text x={tx} y={ty + 4} class="axis">{fmtHz(t)}</text>
    {/each}
    <path d={spokes(f?.spectrum ?? [])} class="spokes" />

    {#each drawn as b (b.id)}
      {@const out = outs.get(b.id)}
      {@const on = b.id === selected}
      {@const ring = ringRadius(b)}
      {@const lit = flash(b.id)}
      <g class:muted={!b.enabled} style="--c:{b.color}">
        {#each b.ranges as r}
          {@const [d0, d1] = span(r)}
          <path d={wedge(d0, d1, R_IN, R_OUT)} fill={b.color} fill-opacity={(on ? 0.14 : 0.06) + lit * 0.4} class="body" class:on
            stroke={b.color} stroke-opacity={on ? 0.8 : 0.3} onpointerdown={(e) => down(e, b, "move", r)} role="button" tabindex="-1" aria-label={b.name}>
            <title>{b.name}: {fmtHz(r.lo_hz)}–{fmtHz(r.hi_hz)} Hz, {ringText(b)}</title>
          </path>
          {#if out && b.enabled}
            <path d={wedge(d0, d1, R_IN, reach(b, out.flux, out.threshold))} fill={b.color} fill-opacity={on ? 0.45 : 0.25} class="through" />
            {#each upcoming(out.pattern, pos) as e (e.slot)}
              <path d={arc(d0, d1, ring + (R_AHEAD - ring) * (e.beats / LOOKAHEAD))} class="ahead" stroke={b.color}
                stroke-opacity={e.chance * (1 - (0.75 * e.beats) / LOOKAHEAD)} />
            {/each}
          {/if}
          <path d={arc(d0, d1, ring)} class="ring" stroke={b.color} stroke-width={on ? 3 : 2} stroke-opacity={on ? 1 : 0.7} />
        {/each}
      </g>
    {/each}

    {#if sel}
      {@const b = sel}
      <!-- Handles last, above every band -->
      {#each b.ranges as r, i}
        {@const [d0, d1] = span(r)}
        {#each [["lo", d0], ["hi", d1]] as const as [mode, d]}
          {@const [x0, y0] = point(d, R_IN)}
          {@const [x1, y1] = point(d, R_OUT)}
          <line x1={x0} y1={y0} x2={x1} y2={y1} class="edge" onpointerdown={(e) => down(e, b, mode, r)} role="button" tabindex="-1" aria-label="{b.name} range edge" />
        {/each}
        <path d={arc(d0, d1, ringRadius(b))} class="grab" onpointerdown={(e) => down(e, b, "ring", r)} onkeydown={(e) => ringKey(e, b)}
          role="slider" tabindex={i ? -1 : 0} aria-label="{b.name} trigger ring"
          aria-valuemin="0" aria-valuemax="100" aria-valuetext={ringText(b)}
          aria-valuenow={Math.round((b.detect === "level" ? b.level_threshold : b.sensitivity) * 100)} />
      {/each}
    {/if}

    <text x={C} y={C - 2} class="bpm">{f?.running ? f.bpm.toFixed(1) : "--"}</text>
    <text x={C} y={C + 14} class="axis">BPM</text>
    {#each [0, 1, 2, 3] as i}
      <circle cx={C - 24 + i * 16} cy={C + 30} r="5" class="beat" class:lit={!!f?.running && f.beats % 4 === i} class:unsure={f?.tempo !== "locked"} />
    {/each}
    <text x={C} y={C - 36} class="axis">{f?.running && TEMPO_STATES[f.tempo] ? TEMPO_STATES[f.tempo].name : ""}</text>
  </svg>

  <div class="legend">
    {#each bands as b (b.id)}
      {@const o = outs.get(b.id)}
      <button class="chip" class:on={b.id === selected} aria-pressed={b.id === selected} onclick={() => (selected = b.id)}
        title={o?.pattern.length ? "How often the expected hits have been right lately" : "Learns the rhythm once there's a beat to follow"}>
        <span class="swatch" style="background:{b.color}"></span>{b.name}
        <span class="faint mono">{!b.enabled ? "muted" : o?.pattern.length && o.accuracy >= 0.05 ? `${Math.round(o.accuracy * 100)}%` : "–"}</span>
      </button>
    {/each}
  </div>
  <p class="small muted">
    {#if sel}<b>{sel.name}</b>: {ringText(sel)}. Drag its ring in to trigger more easily, or out for fewer hits. Drag its range or edges, here or on the spectrum, to change what it listens to.
    {:else}Click a band to adjust it.{/if}
    Arcs closing in are expected hits; the percentage is how often they've been right.
  </p>
</div>

<style>
  .radar { min-width: 0; }
  svg { width: 100%; max-height: 560px; display: block; background: #0a0b10; border-radius: 8px; border: 1px solid var(--line); touch-action: none; user-select: none; }
  .grid { fill: none; stroke: #ffffff12; pointer-events: none; }
  .axis { fill: var(--muted); font-size: 11px; text-anchor: middle; pointer-events: none; }
  .bpm { fill: var(--text); font-size: 26px; font-weight: 600; text-anchor: middle; pointer-events: none; }
  .spokes { stroke: #ffffff3a; stroke-width: 3; pointer-events: none; }
  .body { cursor: pointer; }
  .body.on { cursor: grab; }
  .body:focus, .grab:focus { outline: none; }
  .through, .ring { pointer-events: none; }
  .ring, .ahead { fill: none; }
  .ahead { stroke-width: 4; pointer-events: none; }
  .edge { stroke: transparent; stroke-width: 12; cursor: ew-resize; }
  .edge:hover { stroke: #ffffff2a; }
  .grab { fill: none; stroke: transparent; stroke-width: 18; cursor: move; }
  .grab:hover { stroke: #ffffff1f; }
  .grab:focus-visible { stroke: #ffffff3a; }
  g.muted { opacity: 0.35; }
  .beat { fill: none; stroke: var(--line-2); }
  .beat.lit { fill: var(--accent); stroke: var(--accent); }
  .beat.unsure { opacity: 0.45; }
  .legend { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
  .chip { display: inline-flex; align-items: center; gap: 6px; padding: 3px 8px; font-size: 12px; }
  .chip.on { color: var(--text); }
  .swatch { width: 10px; height: 10px; border-radius: 3px; }
  p { margin: 8px 0 0; line-height: 1.4; }
</style>

<script lang="ts">
  // What each controller knob does and where it is, with the live sound in its frequency range.
  import { app } from "../lib/store.svelte";
  import { bandEase, knobViews } from "../lib/controllers";
  import { bandSpan, type BandDef } from "../lib/types";

  const bands = $derived(app.show?.audio.bands ?? []);
  const knobs = $derived(app.show ? knobViews(app.show, app.master, app.manual) : []);
  const loose = $derived(bands.filter((b) => !knobs.some((k) => k.band === b.id)));
  const bandOf = (id: string | null) => bands.find((b) => b.id === id);
  const pct = (v: number) => `${Math.round(v * 100)}%`;

  // Where the line is drawn: level bands have a real one; for the others the sound is shown
  // relative to what it takes to hit.
  const LINE = 0.7;
  const line = (b: BandDef) => (b.detect === "level" ? b.level_threshold : LINE);
  const sound = (b: BandDef) => {
    const o = app.frame?.features.bands.find((x) => x.id === b.id);
    if (!o || !b.enabled) return 0;
    return b.detect === "level" ? o.level : Math.min(1, (o.flux / Math.max(o.threshold, 1e-6)) * LINE);
  };
</script>

{#snippet hearing(b: BandDef)}
  {@const s = sound(b)}
  <div class="hz mono small">{bandSpan(b)} Hz{b.enabled ? "" : " · muted"}</div>
  <div class="ear" title="Sound in this range now. It hits when the bar passes the line.">
    <i class:hit={s > line(b)} style="transform:scaleX({s})"></i><b style="left:{line(b) * 100}%"></b>
  </div>
{/snippet}

{#if knobs.length || loose.length}
  <div class="panel knobs">
    <div class="row head">
      <h2>Knobs and sound</h2>
      <span class="muted small grow">a band hits when its bar passes the line</span>
      <button class="ghost" onclick={() => (app.view = "audio")}>Tune ranges</button>
    </div>
    <div class="cards">
      {#each knobs as k (k.id)}
        {@const b = bandOf(k.band)}
        <div class="card" style="--c:{b?.color ?? 'var(--accent-2)'}">
          <div class="row"><span class="key">{k.input}</span><span class="mono grow val">{k.value === null ? "Auto" : pct(k.value)}</span></div>
          <div class="name" title={k.name}>{k.name}</div>
          <div class="set"><i style="transform:scaleX({k.value ?? 0})"></i></div>
          {#if b}{@render hearing(b)}{:else}<div class="hz small">{k.value === null ? "the show decides" : ""}</div>{/if}
        </div>
      {/each}
      {#each loose as b (b.id)}
        <div class="card" style="--c:{b.color}">
          <div class="row"><span class="key none">No knob</span><span class="mono grow val">{pct(bandEase(b))}</span></div>
          <div class="name" title={b.name}>{b.name} sensitivity</div>
          <div class="set"><i style="transform:scaleX({bandEase(b)})"></i></div>
          {@render hearing(b)}
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .knobs { container-type: inline-size; }
  .head { margin-bottom: 8px; }
  .cards { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; } /* four across, like the knobs */
  @container (max-width: 560px) { .cards { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  .card { min-width: 0; padding: 8px 10px; background: var(--panel-2); border: 1px solid var(--line); border-radius: 6px; }
  .key { padding: 1px 6px; border-radius: 4px; border: 1px solid var(--line-2); font-size: 12px; white-space: nowrap; }
  .key.none { border-color: transparent; padding-left: 0; color: var(--muted); }
  .val { text-align: right; }
  .name { margin: 5px 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .set, .ear { position: relative; border-radius: 3px; background: var(--bg); overflow: hidden; }
  .set { height: 4px; }
  .ear { height: 10px; }
  .set i, .ear i { position: absolute; inset: 0; transform-origin: left; background: var(--c); }
  .ear i { opacity: 0.45; }
  .ear i.hit { opacity: 1; }
  .ear b { position: absolute; top: 0; bottom: 0; width: 2px; margin-left: -1px; background: var(--text); }
  .hz { margin: 6px 0 4px; color: var(--muted); min-height: 16px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>

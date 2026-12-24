<script lang="ts">
  import { onMount } from "svelte";
  import { app } from "../lib/store.svelte";
  import { addTracks, refreshRehearsal, rehearse } from "../lib/rehearsal";
  import { clock } from "../lib/clock";

  const r = $derived(app.rehearsal);
  const track = $derived(r?.tracks[r.current]);
  const length = $derived(track?.duration ?? 0);
  let list = $state(false);
  /** Where the slider is being dragged to; it seeks on release. */
  let drag = $state<number | null>(null);

  onMount(() => {
    refreshRehearsal();
    const t = setInterval(() => { if (app.rehearsal?.tracks.length) refreshRehearsal(); }, 250);
    return () => clearInterval(t);
  });

  function toggle() {
    if (!r) return;
    if (!r.active) rehearse("play", r.current);
    else rehearse(r.playing ? "pause" : "resume");
  }
  async function seek(to: number) {
    await rehearse("seek", to);
    drag = null;
  }
</script>

{#if r?.tracks.length}
  <div class="bar" role="region" aria-label="Rehearsal player">
    {#if list}
      <ol class="list">
        {#each r.tracks as t, i}
          <li class:current={i === r.current}>
            <button class="ghost name" onclick={() => rehearse("play", i)}>{t.name}</button>
            <span class="mono small faint">{clock(t.duration)}</span>
            <button class="ghost" onclick={() => rehearse("remove", i)} aria-label="Remove {t.name}">×</button>
          </li>
        {/each}
      </ol>
    {/if}
    <div class="row controls">
      <span class="tag accent">Rehearsal</span>
      <button disabled={r.current === 0} onclick={() => rehearse("play", r.current - 1)} aria-label="Previous track">⏮</button>
      <button onclick={toggle} class="play">{r.playing ? "Pause" : "Play"}</button>
      <button disabled={r.current >= r.tracks.length - 1} onclick={() => rehearse("play", r.current + 1)} aria-label="Next track">⏭</button>
      <span class="title" title={track?.name}>{track?.name}</span>
      <span class="mono small">{clock(drag ?? r.position)}</span>
      <input class="seek" type="range" min="0" max={length || 1} step="0.1" disabled={!r.active || !length} aria-label="Position in track"
        value={drag ?? r.position} oninput={(e) => (drag = +e.currentTarget.value)} onchange={(e) => seek(+e.currentTarget.value)} />
      <span class="mono small faint">{clock(track?.duration)}</span>
      <label class="small" title="Speaker volume. Detection hears the file at full level whatever this is.">Volume
        <input class="vol" type="range" min="0" max="1" step="0.01" value={r.volume} oninput={(e) => rehearse("volume", +e.currentTarget.value)} /></label>
      <button class:live={r.lights} aria-pressed={r.lights} onclick={() => rehearse("lights", r.lights ? 0 : 1)}
        title="Off: only the room plan shows the show, and every real light is kept dark. On: real lights run too.">{r.lights ? "Real lights on" : "Real lights off"}</button>
      <button class:on={list} aria-expanded={list} onclick={() => (list = !list)}>Tracks ({r.tracks.length})</button>
      <button onclick={addTracks}>Add…</button>
      <button onclick={() => { list = false; rehearse("close"); }} title="End the rehearsal: clear the playlist and go back to the live input">End</button>
    </div>
  </div>
{/if}

<style>
  .bar { border-top: 1px solid var(--line); background: var(--panel); padding: 8px 16px; }
  .controls { flex-wrap: wrap; gap: 8px; }
  .controls button { white-space: nowrap; }
  .play { min-width: 60px; }
  .title { max-width: 160px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
  .seek { flex: 1; min-width: 120px; }
  .vol { width: 80px; vertical-align: middle; }
  .live { color: var(--warn); border-color: var(--warn); }
  .list { margin: 0 0 8px; padding: 0; list-style: none; max-height: 180px; overflow: auto; }
  .list li { display: flex; align-items: center; gap: 8px; }
  .name { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; }
  .current .name { color: var(--accent-2); font-weight: 600; }
</style>

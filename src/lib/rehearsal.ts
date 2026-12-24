import { invoke } from "@tauri-apps/api/core";
import { app, toast } from "./store.svelte";
import type { RehearsalStatus } from "./types";

type Op = "play" | "pause" | "resume" | "seek" | "remove" | "volume" | "lights" | "close";

let shown: string | null = null;
function show(s: RehearsalStatus | null) {
  app.rehearsal = s;
  const error = s?.error ?? null;
  if (error && error !== shown) toast(error);
  shown = error;
}

export async function refreshRehearsal() {
  show(await invoke<RehearsalStatus | null>("rehearsal_status"));
}

/** Pick files and add them; starts playing if nothing was. */
export async function addTracks() {
  try {
    const before = app.rehearsal?.tracks.length ?? 0;
    const s = await invoke<RehearsalStatus>("rehearsal_add");
    show(s);
    if (!s.active && s.tracks.length > before) await rehearse("play", before);
  } catch (e) { toast(String(e)); }
}

export async function rehearse(op: Op, value = 0) {
  await invoke("rehearsal_command", { op, value });
  await refreshRehearsal();
}

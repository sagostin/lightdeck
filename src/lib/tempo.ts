import { invoke } from "@tauri-apps/api/core";
import type { TempoOp, TempoState } from "./types";

export const tempo = (op: TempoOp) => invoke("tempo", { op });

/** What each button or pad does to the beat clock. */
export const TEMPO_OPS: { id: TempoOp; name: string; hint: string }[] = [
  { id: "tap", name: "Tap tempo", hint: "Tap on the beat, four times or more." },
  { id: "downbeat", name: "Set the 1", hint: "Press on the first beat of a bar." },
  { id: "half", name: "Half time", hint: "Halves the tempo." },
  { id: "double", name: "Double time", hint: "Doubles the tempo." },
  { id: "auto", name: "Follow the music", hint: "Forgets a tapped, halved or doubled tempo." },
];

export const TEMPO_STATES: Record<TempoState, { name: string; hint: string }> = {
  locked: { name: "Locked", hint: "Following the beat" },
  holding: { name: "Holding", hint: "No clear beat: keeping the last tempo" },
  set: { name: "Set by you", hint: "Running at your tempo; no clear beat heard" },
  searching: { name: "Searching", hint: "No beat found yet" },
};

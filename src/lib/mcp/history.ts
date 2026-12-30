// Applying an AI client's edits to the live show, and undoing them. Edits are made on a copy,
// then only the parts that changed are swapped in. Switches that move while a show plays (routes
// and bands turned on and off by pads and the autopilot) never count as changes and are kept.
import type { Show } from "../types";
import { clone } from "../clone";

type Parts = Partial<Show>;
type Key = keyof Show;

export interface Edit { id: number; label: string; before: Parts; after: Parts }

/** A part of the show as text, without what changes by itself while playing. */
function stamp(show: Parts, key: Key): string {
  const v = show[key];
  if (key === "routes") return JSON.stringify((v as Show["routes"] | undefined)?.map((r) => ({ ...r, enabled: null })));
  if (key === "audio" && v) {
    const a = v as Show["audio"];
    return JSON.stringify({ ...a, bands: a.bands.map((b) => ({ ...b, enabled: null, sensitivity: null })) });
  }
  if (key === "autopilot" && v) return JSON.stringify({ ...(v as object), energy: null });
  return JSON.stringify(v) ?? "";
}

/** Keep live switches as they are now where they've moved since `then`. */
function carryLive(into: Parts, now: Show, then: Parts) {
  for (const r of into.routes ?? []) {
    const n = now.routes.find((x) => x.id === r.id), t = then.routes?.find((x) => x.id === r.id);
    if (n && t && n.enabled !== t.enabled) r.enabled = n.enabled;
  }
  for (const b of into.audio?.bands ?? []) {
    const n = now.audio.bands.find((x) => x.id === b.id), t = then.audio?.bands.find((x) => x.id === b.id);
    if (!n || !t) continue;
    if (n.enabled !== t.enabled) b.enabled = n.enabled;
    if (n.sensitivity !== t.sensitivity) b.sensitivity = n.sensitivity;
  }
  if (into.autopilot && then.autopilot && now.autopilot && now.autopilot.energy !== then.autopilot.energy) into.autopilot.energy = now.autopilot.energy;
}

/** Swap parts into the show in place: the screens hold on to the show object. */
function swapIn(show: Show, parts: Parts) {
  for (const [k, v] of Object.entries(parts)) {
    if (v === undefined) delete (show as unknown as Record<string, unknown>)[k];
    else (show as unknown as Record<string, unknown>)[k] = v;
  }
}

export class Conflict extends Error {}

export class History {
  edits: Edit[] = [];
  private next = 1;

  /** Make `after` (an edited copy of `before`) live. Returns null when nothing changed. */
  commit(show: Show, before: Show, after: Show, label: string): Edit | null {
    const keys = [...new Set([...Object.keys(before), ...Object.keys(after)])] as Key[];
    const changed = keys.filter((k) => JSON.stringify(before[k]) !== JSON.stringify(after[k]));
    if (!changed.length) return null;
    if (changed.some((k) => stamp(show, k) !== stamp(before, k))) throw new Conflict("The show was changed in LightDeck at the same moment, so nothing was applied. Read it again and retry.");
    const pick = (s: Show) => Object.fromEntries(changed.map((k) => [k, clone(s[k])])) as Parts;
    const live = pick(after);
    carryLive(live, show, before);
    const edit = { id: this.next++, label, before: pick(show), after: clone(live) };
    swapIn(show, live);
    this.edits = [...this.edits, edit].slice(-30);
    return edit;
  }

  /** Has the show changed by hand since the last edit, in the parts that edit touched? */
  changedSince(show: Show): boolean {
    const e = this.edits.at(-1);
    return !!e && (Object.keys(e.after) as Key[]).some((k) => stamp(show, k) !== stamp(e.after, k));
  }

  /** Undo the last edit. Refuses if that would also undo later changes made by hand, unless forced. */
  undo(show: Show, force = false): Edit | null {
    const e = this.edits.at(-1);
    if (!e) return null;
    if (!force && this.changedSince(show)) throw new Conflict(`Something "${e.label}" touched has been changed in LightDeck since. Undoing it would lose those changes too; the user can still undo it on the AI screen.`);
    const back = clone(e.before);
    // (a part the edit added)
    for (const k of Object.keys(e.after)) if (!(k in back)) (back as Record<string, unknown>)[k] = undefined;
    carryLive(back, show, e.after);
    swapIn(show, back);
    this.edits = this.edits.slice(0, -1);
    return e;
  }

  clear() { this.edits = []; }
}

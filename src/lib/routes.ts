// The Routes screen's logic: run order, and why a route isn't showing.
import type { Fixture, Route, RouteStatus } from "./types";

/** Put a route just before or after another in run order. Returns the new list. */
export function moveRoute(routes: Route[], id: string, target: string, after: boolean): Route[] {
  const r = routes.find((x) => x.id === id);
  if (!r || id === target || !routes.some((x) => x.id === target)) return routes;
  const rest = routes.filter((x) => x.id !== id);
  rest.splice(rest.findIndex((x) => x.id === target) + (after ? 1 : 0), 0, r);
  return rest;
}

/** How the screen looks up fixtures and channels. */
export interface RigLookup {
  fixtures: (r: Route) => Fixture[];
  channels: (f: Fixture) => { key: string; group: string }[];
}

/** The channels a route sets whenever it runs, as "fixture|channel". Null when that depends
 *  on what plays (looks, strobes, random values), so it can't be said to cover or be covered. */
function writes(r: Route, rig: RigLookup): Set<string> | null {
  const a = r.action;
  const out = new Set<string>();
  const add = (pick: (c: { key: string; group: string }) => boolean) => {
    for (const f of rig.fixtures(r)) for (const c of rig.channels(f)) if (pick(c)) out.add(`${f.id}|${c.key}`);
  };
  switch (a.type) {
    case "flash": case "modulate": case "cycle":
      add((c) => (r.channel.startsWith("@") ? c.group === r.channel.slice(1) : c.key === r.channel));
      return out;
    case "palette":
      add((c) => c.group === "color" || (a.brightness > 0 && c.group === "intensity"));
      return out;
    case "twinkle": case "wave":
      add((c) => c.group === "color" || c.group === "intensity");
      return out;
    default:
      return null;
  }
}

/** For each running route that nothing shows of: the later route covering it. A route counts
 *  as covered only when a single later one sets every channel it does. */
export function coveredBy(running: Route[], rig: RigLookup): Record<string, string> {
  const sets = running.map((r) => writes(r, rig));
  const out: Record<string, string> = {};
  running.forEach((r, i) => {
    const mine = sets[i];
    // (one that also moves channels or switches routes still does something)
    if (!mine?.size || Object.keys(r.motions ?? {}).length || r.switches?.length) return;
    for (let j = running.length - 1; j > i; j--) {
      const over = sets[j];
      if (over && [...mine].every((k) => over.has(k))) { out[r.id] = running[j].id; return; }
    }
  });
  return out;
}

export interface NoteContext {
  /** The band the route listens to was deleted, or is switched off. */
  missing: boolean;
  silenced: string;
  /** Names of the sections it plays in, and the one playing. */
  plays: string[];
  section: string;
  /** Fixtures of its own held by hand, out of how many. */
  held: number;
  fixtures: number;
  coveredBy: string;
}

/** Why a route that's on isn't showing, in a few words; "" when it is. `warn` = needs fixing. */
export function routeNote(st: RouteStatus | undefined, c: NoteContext): { text: string; warn: boolean } {
  const note = (text: string, warn = false) => ({ text, warn });
  if (c.missing) return note("needs a sound", true);
  if (st?.why === "off") return note("");
  if (st?.why === "targets") return note("nothing to drive", true);
  if (st?.why === "section") return note(`waits for ${c.plays.join(" or ")}`);
  if (st?.why === "strobe") return note(`no strobe in ${c.section}`);
  if (c.silenced) return note(`${c.silenced} is switched off`, true);
  if (c.held) return note(c.held === c.fixtures ? "held by hand" : `${c.held} of ${c.fixtures} held by hand`);
  if (c.coveredBy) return note(`covered by ${c.coveredBy}`, true);
  if ((st?.wait_ms ?? 0) >= 1000) return note(`cooling down ${Math.ceil(st!.wait_ms / 1000)} s`);
  return note("");
}

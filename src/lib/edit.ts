// Editing the rig: rooms, fixtures, groups and DMX addresses. Plain functions on a show,
// shared by the screens and the MCP tools (mcp/tools.ts), so both follow the same rules.
import type { ChannelDef, Fixture, FocusPoint, Room, Route, Show } from "./types";
import { aimAt } from "./aim";
import { profileFor } from "./rig";

export const uid = (p: string) => `${p}-${Math.random().toString(36).slice(2, 9)}`;
const round1 = (v: number) => Math.round(v * 10) / 10;

export const GROUP_COLORS = ["#7c5cff", "#45d39a", "#f2b54a", "#ff5c6c", "#4fb3ff", "#ff7ad9", "#4fe0d0", "#ff9a4d"];
export const FOCUS_COLORS = ["#ffd27a", "#4fe0d0", "#ff7ad9", "#a594ff"];

// ---------- addresses ----------

/** The channels of the fixture's mode, in DMX order. */
export function channelsOf(show: Show, f: Fixture): ChannelDef[] {
  const p = profileFor(show, f);
  const mode = p?.modes.find((m) => m.name === f.mode) ?? p?.modes[0];
  return (mode?.channels ?? []).map((k) => p!.channels.find((c) => c.key === k)).filter(Boolean) as ChannelDef[];
}

/** Zigbee lights have no DMX address. */
const isDmx = (f: Fixture) => f.zigbee_device === null || f.zigbee_device === undefined;

/** Where `size` channels fit on an output: after the last fixture, else the first gap; null when full. */
export function freeAddress(show: Show, output: string, size: number): number | null {
  const used = show.fixtures.filter((f) => isDmx(f) && f.output_id === output)
    .map((f) => [f.address, f.address + channelsOf(show, f).length] as const).sort((a, b) => a[0] - b[0]);
  const end = Math.max(1, ...used.map((u) => u[1]));
  if (end + size - 1 <= 512) return end;
  let at = 1;
  for (const [from, to] of used) {
    if (from - at >= size) return at;
    at = Math.max(at, to);
  }
  return null;
}

/** What's wrong with a fixture's address or device, in words. */
export function patchConflicts(show: Show, f: Fixture): string[] {
  if (!isDmx(f)) {
    const dup = show.fixtures.find((o) => o.id !== f.id && o.zigbee_device === f.zigbee_device && f.zigbee_device);
    return [...(f.zigbee_device ? [] : ["no Zigbee device chosen"]), ...(dup ? [`same device as ${dup.name}`] : [])];
  }
  const a0 = f.address, a1 = f.address + channelsOf(show, f).length - 1;
  const hits = show.fixtures.filter((o) => o.id !== f.id && isDmx(o) && o.output_id === f.output_id &&
    o.address <= a1 && o.address + channelsOf(show, o).length - 1 >= a0);
  return [...hits.map((h) => `overlaps ${h.name}`), ...(a1 > 512 ? ["runs past 512"] : [])];
}

// ---------- fixtures and groups ----------

/** Drop an id from a route's targets. A route's last target stays, pointing at nothing: with no
 *  targets at all it would drive every fixture. */
function untarget(r: Route, list: "fixtures" | "groups", id: string) {
  if (r.fixtures.length + r.groups.length > 1) r[list] = r[list].filter((x) => x !== id);
}

/** Take a fixture out of the show and out of everything that targets it. */
export function removeFixture(show: Show, id: string) {
  show.fixtures = show.fixtures.filter((f) => f.id !== id);
  for (const r of show.routes) untarget(r, "fixtures", id);
  for (const g of show.groups) g.fixtures = g.fixtures.filter((x) => x !== id);
}

export function removeGroup(show: Show, id: string) {
  show.groups = show.groups.filter((g) => g.id !== id);
  for (const r of show.routes) untarget(r, "groups", id);
}

/**
 * Point a fixture at a focus point. Aimed fixtures get facing and tilt so the beam's centre
 * lands on the floor at the point (or at the point's height, for fixtures on the floor);
 * fixtures that aren't aimed just turn to face it.
 */
export function aimFixture(f: Fixture, fp: { x: number; y: number; z: number }) {
  if (f.tilt === null || f.tilt === undefined) {
    if (Math.hypot(fp.x - f.x, fp.y - f.y) < 0.05) return;
    f.rotation = Math.round(((Math.atan2(fp.y - f.y, fp.x - f.x) * 180) / Math.PI + 360) % 360);
    return;
  }
  const a = aimAt(f, { x: fp.x, y: fp.y, z: f.z > 0.5 ? 0 : fp.z });
  if (a) { f.rotation = a.rotation; f.tilt = a.tilt; }
}

// ---------- rooms ----------

/** The middle of a room's outline. */
export function roomCentre(room: Room): { x: number; y: number } {
  if (!room.walls.length) return { x: 0, y: 0 };
  const xs = room.walls.map((p) => p[0]), ys = room.walls.map((p) => p[1]);
  return { x: round1((Math.min(...xs) + Math.max(...xs)) / 2), y: round1((Math.min(...ys) + Math.max(...ys)) / 2) };
}

export const boxWalls = (w: number, d: number): [number, number][] => [[0, 0], [w, 0], [w, d], [0, d]];

export function newFocus(room: Room, more: Partial<FocusPoint> = {}): FocusPoint {
  const n = room.focus.length;
  return { id: uid("focus"), name: n ? `Focus ${n + 1}` : "Dance floor", ...roomCentre(room), z: 1.2, radius: 2.5, color: FOCUS_COLORS[n % FOCUS_COLORS.length], ...more };
}

export function removeFocus(show: Show, room: Room, id: string) {
  room.focus = room.focus.filter((f) => f.id !== id);
  for (const r of show.routes) if (r.focus === id) { r.focus = ""; r.falloff = false; }
}

/** Delete a room; its fixtures stay in the show, in no room. Routes limited to it reach nothing. */
export function removeRoom(show: Show, id: string) {
  const room = show.rooms.find((r) => r.id === id);
  if (!room) return;
  for (const f of [...room.focus]) removeFocus(show, room, f.id);
  for (const f of show.fixtures) if (f.room_id === id) f.room_id = null;
  show.rooms = show.rooms.filter((r) => r.id !== id);
  if (show.active_room === id) show.active_room = show.rooms[0]?.id ?? null;
}

/**
 * Add an inner wall to an outline. Walls are one closed line, so an inner wall is drawn by
 * going out along it and back. It must start on a wall that's already there; null if it doesn't.
 */
export function withInnerWall(walls: [number, number][], path: [number, number][]): [number, number][] | null {
  const [p] = path;
  let best: { i: number; d: number; at: [number, number] } | null = null;
  for (let i = 0; i < walls.length; i++) {
    const a = walls[i], b = walls[(i + 1) % walls.length];
    const dx = b[0] - a[0], dy = b[1] - a[1], len2 = dx * dx + dy * dy;
    if (!len2) continue;
    const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2));
    const at: [number, number] = [a[0] + t * dx, a[1] + t * dy];
    const d = Math.hypot(p[0] - at[0], p[1] - at[1]);
    if (!best || d < best.d - 1e-9) best = { i, d, at };
  }
  if (!best || best.d > 0.15) return null;
  const rest = path.slice(1);
  const same = (a: [number, number], b: [number, number]) => Math.hypot(a[0] - b[0], a[1] - b[1]) < 1e-6;
  const out: [number, number][] = [...walls.slice(0, best.i + 1), best.at, ...rest, ...rest.slice(0, -1).reverse(), best.at, ...walls.slice(best.i + 1)];
  // (starting at a corner would repeat it)
  return out.filter((q, i) => i === 0 || !same(q, out[i - 1]));
}

/** Is a point inside the outline, or within `slack` metres of a wall? */
export function insideRoom(walls: [number, number][], x: number, y: number, slack = 0.1): boolean {
  let inside = false;
  for (let i = 0, j = walls.length - 1; i < walls.length; j = i++) {
    const [ax, ay] = walls[i], [bx, by] = walls[j];
    const len2 = (bx - ax) ** 2 + (by - ay) ** 2;
    const t = len2 ? Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / len2)) : 0;
    if (Math.hypot(x - ax - t * (bx - ax), y - ay - t * (by - ay)) <= slack) return true;
    if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) inside = !inside;
  }
  return inside;
}

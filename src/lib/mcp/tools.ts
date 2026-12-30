// What an AI client (Claude, opencode…) can do with the show over MCP. Each tool edits a copy
// of the show and either succeeds whole or throws, so a call never half-applies; host.svelte.ts
// makes the result live and undoable. Nothing here plays scenes or touches live controls.
//
// Safety rules, for every tool:
// - limits can be added or tightened, never loosened;
// - a fixture with limits can't be deleted, re-addressed or change mode;
// - outputs are created switched off, and one that is sending can't be changed;
// - passwords, keys and other settings are never in an answer.
import type { ArtNetOutput, ChannelDef, Fixture, Limit, Mode, Preset, Profile, Room, Route, Section, Show } from "../types";
import type { DesignResult } from "../design";
import { applyPlan } from "../design";
import { GROUPS, KINDS } from "../types";
import { lightSpot } from "../aim";
import { autopilotSettings, coverageNote, guessSections, SECTIONS } from "../autopilot";
import { ALL_SECTIONS, analyseRig, BLOCKS, blockDef, buildScenes, defaultTarget, moodsFor, soundOptions, targetOptions, type BlockUse, type Variant } from "../blocks";
import { clone } from "../clone";
import { aimFixture, boxWalls, channelsOf, freeAddress, GROUP_COLORS, insideRoom, newFocus, patchConflicts, removeFixture, removeFocus, removeGroup, removeRoom, uid, withInnerWall } from "../edit";
import { applyGenre, currentGenre, GENRES } from "../genres";
import { addCopy, compare } from "../library";
import { profileFor } from "../rig";
import { addBlockScene, deleteScene, isScene, ownedRoutes, rebuildScene, renameScene, routeState } from "../scenes";
import { TEMPLATES, templateScenes } from "../templates";
import { bool, int, list, num, obj, oneOf, str, type Schema } from "./schema";

/** A mistake the client can fix; its message is the answer. */
export class ToolError extends Error {}
const fail = (m: string): never => { throw new ToolError(m); };

export interface Context {
  project: string;
  /** Id of the scene playing now. */
  playing: string | null;
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  /** What can be undone, newest last. */
  edits: string[];
  undo(): string | null;
  newProject(): Promise<void>;
}
export interface Answer {
  /** What changed, for the user. */
  label?: string;
  data: unknown;
}
export interface Tool {
  name: string; title: string; description: string; input: Schema;
  /** Only looks. */
  reads?: boolean;
  /** Removes or replaces things. */
  destructive?: boolean;
  /** Works on the app itself rather than on a copy of the show. */
  direct?: boolean;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  run(show: Show, args: any, ctx: Context): Answer | Promise<Answer>;
}

// ---------- finding things ----------

type Named = { id: string; name: string };
/** Look something up by id, or by name if only one has it. */
function find<T extends Named>(items: T[], ref: string, what: string): T {
  const exact = items.find((x) => x.id === ref);
  if (exact) return exact;
  const named = items.filter((x) => x.name.trim().toLowerCase() === ref.trim().toLowerCase());
  if (named.length === 1) return named[0];
  if (named.length > 1) fail(`More than one ${what} is called "${ref}"; use an id: ${named.map((x) => x.id).join(", ")}`);
  return fail(`There's no ${what} "${ref}". ${items.length ? `There are: ${items.slice(0, 40).map((x) => `${x.name} (${x.id})`).join(", ")}` : `The show has none yet.`}`);
}
const typeName = (p: Profile) => [p.manufacturer, p.model].filter(Boolean).join(" ");
const types = (show: Show) => show.profiles.map((p) => ({ id: p.id, name: p.model, profile: p }));
const findType = (show: Show, ref: string) => {
  const full = show.profiles.filter((p) => typeName(p).toLowerCase() === ref.trim().toLowerCase());
  return full.length === 1 ? full[0] : find(types(show), ref, "fixture type").profile;
};
function freeName(items: Named[], name: string, what: string, self?: string) {
  const n = name.trim();
  if (!n) fail(`The ${what} needs a name`);
  if (items.some((x) => x.id !== self && x.name.trim().toLowerCase() === n.toLowerCase())) fail(`There's already a ${what} called "${n}". Pass its id to change it, or pick another name.`);
  return n;
}
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const round = (v: number) => Math.round(v * 100) / 100;

// ---------- limits ----------

const limitSet = (l: Limit | undefined) => !!l && (l.lock !== null && l.lock !== undefined || !!l.range || !!l.require_tags?.length || l.min_hold_ms > 0);
export const hasLimits = (f: Fixture) => Object.values(f.limits ?? {}).some(limitSet);
function unprotected(f: Fixture, doing: string) {
  if (hasLimits(f)) fail(`"${f.name}" has safety limits, so ${doing} is only possible in LightDeck. Ask the user to do it on the Patch screen.`);
}

// ---------- describing ----------

const size = (r: Room) => {
  const xs = r.walls.map((p) => p[0]), ys = r.walls.map((p) => p[1]);
  return r.walls.length ? { x: [Math.min(...xs), Math.max(...xs)].map(round), y: [Math.min(...ys), Math.max(...ys)].map(round) } : { x: [0, 0], y: [0, 0] };
};
const focusInfo = (r: Room) => r.focus.map((f) => ({ id: f.id, name: f.name, x: round(f.x), y: round(f.y), height: f.z, radius: f.radius }));
const fixtureInfo = (show: Show, f: Fixture) => ({
  id: f.id, name: f.name, type: f.profile_id, room: f.room_id, x: round(f.x), y: round(f.y), height: round(f.z), facing: f.rotation, tilt: f.tilt ?? null,
  ...(f.zigbee_device !== null && f.zigbee_device !== undefined ? { zigbee: true } : { output: f.output_id, address: f.address, channels: channelsOf(show, f).length }),
  ...(f.enabled === false ? { switched_off: true } : {}), ...(hasLimits(f) ? { has_limits: true } : {}),
});
const sceneInfo = (show: Show, p: Preset) => ({
  id: p.id, name: p.name, sections: p.sections ?? [], made_of: p.blocks ? "blocks" : isScene(p) ? "routes" : "set values",
  routes_on: show.routes.filter((r) => p.routes[r.id]).length,
});
const targetNames = (show: Show, r: Pick<Route, "rooms" | "groups" | "fixtures">) => [
  ...r.rooms.map((x) => show.rooms.find((y) => y.id === x)?.name ?? x), ...r.groups.map((x) => show.groups.find((y) => y.id === x)?.name ?? x),
  ...r.fixtures.map((x) => show.fixtures.find((y) => y.id === x)?.name ?? x),
];

/** A room drawn in text, to check a layout made from a sketch. */
export function plan(show: Show, room: Room): string {
  const s = size(room), w = s.x[1] - s.x[0], d = s.y[1] - s.y[0];
  if (!(w > 0 && d > 0)) return "";
  const cell = Math.max(w / 60, d / 30, 0.1), cols = Math.round(w / cell) + 1, rows = Math.round(d / (cell * 2)) + 1;
  const grid = Array.from({ length: rows }, () => Array<string>(cols).fill(" "));
  const put = (x: number, y: number, ch: string) => {
    const r = Math.round((y - s.y[0]) / (cell * 2)), c = Math.round((x - s.x[0]) / cell);
    if (grid[r]?.[c] !== undefined) grid[r][c] = ch;
  };
  room.walls.forEach((a, i) => {
    const b = room.walls[(i + 1) % room.walls.length], n = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / (cell / 2)));
    for (let k = 0; k <= n; k++) put(a[0] + ((b[0] - a[0]) * k) / n, a[1] + ((b[1] - a[1]) * k) / n, "#");
  });
  const key: string[] = [];
  const marks = "123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ", low = "abcdefghijklmnopqrstuvwxyz";
  room.focus.forEach((f, i) => { put(f.x, f.y, low[i] ?? "?"); key.push(`${low[i] ?? "?"} = ${f.name}`); });
  show.fixtures.filter((f) => f.room_id === room.id).forEach((f, i) => { put(f.x, f.y, marks[i] ?? "*"); key.push(`${marks[i] ?? "*"} = ${f.name}`); });
  return `${grid.map((r) => r.join("").trimEnd()).join("\n")}\n${key.join(", ")}`;
}

/** Everything that looks wrong or unfinished. */
export function check(show: Show): { problems: string[]; notes: string[] } {
  const problems: string[] = [], notes: string[] = [];
  const outputs = new Map(show.outputs.map((o) => [o.id, o]));
  for (const f of show.fixtures) {
    if (!profileFor(show, f)) problems.push(`${f.name}: its fixture type is missing`);
    for (const c of patchConflicts(show, f)) problems.push(`${f.name}: ${c}`);
    if ((f.zigbee_device === null || f.zigbee_device === undefined) && !outputs.has(f.output_id)) problems.push(`${f.name}: it isn't on an output`);
    const room = show.rooms.find((r) => r.id === f.room_id);
    if (!room) notes.push(`${f.name} isn't in a room`);
    else {
      if (room.walls.length > 2 && !insideRoom(room.walls, f.x, f.y)) problems.push(`${f.name}: it's outside the walls of ${room.name}`);
      if (f.z > room.ceiling_m + 0.01) problems.push(`${f.name}: it's above the ceiling of ${room.name} (${room.ceiling_m} m)`);
    }
    if (profileFor(show, f)?.kind === "laser" && !hasLimits(f)) notes.push(`${f.name} is a laser with no limits: lock it to its DMX mode and keep its beam in a safe area (set_limits), and check it by eye before a show`);
  }
  for (const r of show.rooms) for (const p of r.focus) if (r.walls.length > 2 && !insideRoom(r.walls, p.x, p.y)) problems.push(`Focus point ${p.name}: it's outside the walls of ${r.name}`);
  for (const g of show.groups) if (!g.fixtures.some((id) => show.fixtures.some((f) => f.id === id))) notes.push(`Group ${g.name} is empty`);
  const reach = (r: Route) => show.fixtures.filter((f) => ((!r.fixtures.length && !r.groups.length) || r.fixtures.includes(f.id) || show.groups.some((g) => r.groups.includes(g.id) && g.fixtures.includes(f.id)))
    && (!r.rooms.length || r.rooms.includes(f.room_id ?? "")));
  const bands = new Set(show.audio.bands.map((b) => b.id));
  for (const r of show.routes) {
    if (!reach(r).length && !r.switches?.length) problems.push(`Route ${r.name} (${r.group}): it reaches no fixtures`);
    else if (r.channel && !r.switches?.length && !reach(r).some((f) => channelsOf(show, f).some((c) => (r.channel.startsWith("@") ? c.group === r.channel.slice(1) : c.key === r.channel)))) problems.push(`Route ${r.name} (${r.group}): none of its fixtures has the channel ${r.channel}`);
    const src = r.source.replace(/\.level$/, "");
    if (!["beat", "bar", "level", "energy", "phase"].includes(src) && !bands.has(src)) problems.push(`Route ${r.name} (${r.group}): it listens to ${r.source}, which doesn't exist`);
  }
  for (const p of show.presets) {
    if (!isScene(p)) continue;
    if (p.blocks) for (const s of buildScenes(show, [{ name: p.name, blocks: p.blocks }], { genre: null, title: p.name }).skipped) problems.push(s);
    const on = show.routes.filter((r) => routeState(p, r.id) === "on" && reach(r).length);
    if (!on.length && !p.looks?.length && !p.base?.length && !p.values.length) problems.push(`Scene ${p.name} lights nothing`);
    else if (on.length) {
      const lit = new Set(on.flatMap((r) => reach(r).map((f) => f.room_id)));
      const dark = show.rooms.filter((r) => !lit.has(r.id) && show.fixtures.some((f) => f.room_id === r.id && f.enabled !== false));
      if (dark.length) notes.push(`Scene ${p.name} has nothing playing in ${dark.map((r) => r.name).join(", ")}`);
    }
  }
  if (show.presets.some(isScene)) { const c = coverageNote(show); if (c) notes.push(c); }
  for (const o of show.outputs) if (!o.enabled && show.fixtures.some((f) => f.output_id === o.id)) notes.push(`Output ${o.name} isn't sending. The user checks its IP address and switches it on in LightDeck (Art-Net screen) when ready`);
  return { problems, notes };
}
const after = (show: Show) => { const c = check(show); return c.problems.length ? { problems: c.problems } : {}; };

// ---------- shared argument shapes ----------

const HEX = { pattern: "^#[0-9a-fA-F]{6}$" };
const point = (what: string): Schema => list(num("metres", -200, 200), what, { minItems: 2, maxItems: 2 });
const NAME = { maxLength: 80 };
const sectionList = (d: string) => list(oneOf(ALL_SECTIONS, "part of a track"), d);
const FOCUS = obj({
  name: str("e.g. Dance floor, DJ booth, Bar", NAME), x: num("metres", -200, 200), y: num("metres", -200, 200),
  height: num("metres above the floor (default 1.2)", 0, 30), radius: num("how far its area reaches, metres (default 2.5)", 0.1, 100),
}, ["name", "x", "y"]);
const INNER = list(list(point("[x, y]"), "corners of one inner wall, in order", { minItems: 2 }),
  "Walls inside the room, e.g. between a kitchen and a dance floor. Each must start on a wall that already exists; stop it short of the far side to leave a doorway.");

type Pt = [number, number];
function outline(a: { width?: number; depth?: number; walls?: Pt[]; inner_walls?: Pt[][] }, name: string): Pt[] | null {
  let walls: Pt[] | null = null;
  if (a.walls) {
    if (a.width !== undefined || a.depth !== undefined) fail(`${name}: give either walls, or width and depth`);
    walls = a.walls.map(([x, y]) => [x, y]);
    const first = walls[0], last = walls[walls.length - 1];
    if (walls.length > 3 && first[0] === last[0] && first[1] === last[1]) walls.pop();
    const area = walls.reduce((s, p, i) => { const q = walls![(i + 1) % walls!.length]; return s + p[0] * q[1] - q[0] * p[1]; }, 0) / 2;
    if (walls.length < 3 || Math.abs(area) < 0.5) fail(`${name}: the walls don't enclose a room; list the corners in order around the outside`);
  } else if (a.width !== undefined && a.depth !== undefined) walls = boxWalls(a.width, a.depth);
  else if (a.width !== undefined || a.depth !== undefined) fail(`${name}: give both width and depth`);
  return walls;
}
function addInner(walls: Pt[], inner: Pt[][] | undefined, name: string): Pt[] {
  for (const w of inner ?? []) walls = withInnerWall(walls, w) ?? fail(`${name}: the inner wall from [${w[0].join(", ")}] doesn't start on a wall. Start it on the outline or on an inner wall listed before it.`);
  return walls;
}
function addFocus(room: Room, f: { name: string; x: number; y: number; height?: number; radius?: number }) {
  if (!insideRoom(room.walls, f.x, f.y)) fail(`${f.name} at ${f.x}, ${f.y} is outside ${room.name} (x ${size(room).x.join(" to ")}, y ${size(room).y.join(" to ")})`);
  const p = newFocus(room, { name: freeName(room.focus, f.name, "focus point"), x: f.x, y: f.y, ...(f.height === undefined ? {} : { z: f.height }), ...(f.radius === undefined ? {} : { radius: f.radius }) });
  room.focus.push(p);
}

const PLACE = {
  x: num("metres, in the room's coordinates", -200, 200), y: num("metres; larger y is lower on the plan", -200, 200), height: num("metres above the floor", 0, 30),
  facing: num("degrees on the plan: 0 = right (+x), 90 = down the plan (+y), 180 = left, 270 = up", -360, 360),
  tilt: num("degrees from level: -90 = straight down, 0 = level, 90 = straight up. Leave out if unknown", -90, 90),
  aim_at: str("Point it at a focus point in its room (name or id): works out facing and tilt for you"),
  beam: num("beam angle in degrees, if it differs from the fixture type's", 1, 170),
};
interface Place { x?: number; y?: number; height?: number; facing?: number; tilt?: number; aim_at?: string; beam?: number }
function place(show: Show, f: Fixture, a: Place) {
  if (a.x !== undefined) f.x = a.x;
  if (a.y !== undefined) f.y = a.y;
  if (a.height !== undefined) f.z = a.height;
  if (a.facing !== undefined) f.rotation = ((a.facing % 360) + 360) % 360;
  if (a.tilt !== undefined) f.tilt = a.tilt;
  if (a.beam !== undefined) f.beam_deg = a.beam;
  const room = show.rooms.find((r) => r.id === f.room_id);
  if (room && room.walls.length > 2 && !insideRoom(room.walls, f.x, f.y)) fail(`${f.name} at ${f.x}, ${f.y} is outside ${room.name} (x ${size(room).x.join(" to ")}, y ${size(room).y.join(" to ")})`);
  if (room && f.z > room.ceiling_m) fail(`${f.name}: ${f.z} m is above the ceiling of ${room.name} (${room.ceiling_m} m)`);
  if (a.aim_at !== undefined) {
    if (!room) fail(`${f.name} needs a room before it can aim at something`);
    f.tilt ??= 0;
    aimFixture(f, find(room!.focus, a.aim_at, `focus point in ${room!.name}`));
  }
}

// ---------- fixture types ----------

interface RangeArg { from: number; to: number; label: string; color?: string; tags?: string[] }
interface TypeArg {
  manufacturer?: string; model: string; kind: string; beam?: number; notes?: string;
  channels: { name: string; type: string; default?: number; ranges?: RangeArg[] }[];
  modes?: { name: string; channels: string[]; heads?: { name: string; channels: string[] }[] }[];
}
const slug = (s: string) => s.trim().toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "");

export function defineType(a: TypeArg): Profile {
  const keys = new Map<string, string>();
  const channels = a.channels.map((c): ChannelDef => {
    const key = slug(c.name) || fail(`Channel "${c.name}" needs a name with letters or numbers`);
    if ([...keys.values()].includes(key)) fail(`Two channels are called "${c.name}"; give each its own name`);
    keys.set(c.name.trim().toLowerCase(), key);
    const ranges = [...(c.ranges ?? [])].sort((x, y) => x.from - y.from);
    ranges.forEach((r, i) => {
      if (r.to < r.from) fail(`${c.name}: the range ${r.from}-${r.to} is backwards`);
      if (i && r.from <= ranges[i - 1].to) fail(`${c.name}: the ranges ${ranges[i - 1].from}-${ranges[i - 1].to} and ${r.from}-${r.to} overlap`);
    });
    return { key, name: c.name.trim(), group: c.type, default: c.default ?? 0, values: [],
      capabilities: ranges.map((r) => ({ min: r.from, max: r.to, label: r.label, color: r.color ?? null, tags: r.tags ?? [] })) };
  });
  const keyOf = (n: string, where: string) => keys.get(n.trim().toLowerCase()) ?? (channels.some((c) => c.key === n) ? n : fail(`${where}: there's no channel "${n}"`));
  const modes = (a.modes ?? [{ name: `${channels.length} channel`, channels: channels.map((c) => c.key) }]).map((m): Mode => {
    const own = m.channels.map((c) => keyOf(c, `Mode ${m.name}`));
    if (new Set(own).size !== own.length) fail(`Mode ${m.name} lists a channel twice`);
    const heads = (m.heads ?? []).map((h) => ({ name: h.name, channels: h.channels.map((c) => keyOf(c, `Head ${h.name}`)) }));
    for (const h of heads) for (const c of h.channels) if (!own.includes(c)) fail(`Head ${h.name}: channel ${c} isn't in mode ${m.name}`);
    return { name: m.name, channels: own, heads };
  });
  return {
    id: `${slug([a.manufacturer, a.model].filter(Boolean).join(" ")).replaceAll("_", "-")}` || fail("The fixture type needs a model name"),
    manufacturer: a.manufacturer?.trim() ?? "", model: a.model.trim(), kind: a.kind, channels, modes, notes: a.notes ?? "", beam_deg: a.beam ?? 0, looks: [], look_sets: [],
  };
}

// ---------- scenes ----------

const VARIANT = {
  speed: oneOf(["slow", "medium", "fast"], "default medium"),
  sound: str("What it reacts to: an id from list_building_blocks (hit sounds for hit blocks, levels for level blocks)"),
  palette: str("Palette name or id, or \"calm\" / \"hot\" for the genre's usual colours"),
  tag: str("Laser looks: only ones with this tag, or \"calm\" / \"peak\" for the best match"),
};
const BLOCK = obj({
  block: oneOf(BLOCKS.map((b) => b.id), "see list_building_blocks"),
  target: str("A fixture group's name or id, or \"all\", \"a\" / \"b\" (halves of the colour lights), \"lasers\", \"fog\". Default: everything the block can drive"),
  ...VARIANT,
  follow_section: bool("Laser looks: pick looks tagged with the part of the track playing"),
  sections: sectionList("Play this block only in these parts of a track; leave out for always"),
  by_section: { type: "object", description: "Different settings in some parts, e.g. {\"drop\": {\"speed\": \"fast\"}}", additionalProperties: false, properties: Object.fromEntries(ALL_SECTIONS.map((s) => [s, obj(VARIANT)])) },
}, ["block"]);

interface BlockArg extends Variant { block: string; target?: string; follow_section?: boolean; sections?: Section[]; by_section?: Partial<Record<Section, Variant>> }
function toBlock(show: Show, a: BlockArg): BlockUse {
  const d = blockDef(a.block)!, rig = analyseRig(show);
  const options = targetOptions(show, rig, d.needs);
  let target = a.target ?? defaultTarget(d.needs);
  if (!options.some((o) => o.id === target)) {
    const g = show.groups.find((x) => x.id === target) ?? show.groups.find((x) => x.name.toLowerCase() === target.toLowerCase());
    if (!g) fail(`${d.name}: there's no target "${target}". It can use: ${options.map((o) => (o.id.startsWith("g:") ? o.label : `${o.id} (${o.label})`)).join(", ")}`);
    if (!options.some((o) => o.id === `g:${g!.id}`)) fail(`${d.name} can't drive the group ${g!.name}: ${d.needs === "glow" ? "it has no brightness or colour lights" : d.needs === "laser" ? "it has no lasers with saved looks" : "it has no fog machine"}`);
    target = `g:${g!.id}`;
  }
  const settings = (v: Variant): Variant => {
    if (v.sound !== undefined) {
      if (!d.sound) fail(`${d.name} doesn't react to a sound`);
      const ok = soundOptions(show, d.sound!.kind).map((o) => o.id);
      if (!ok.includes(v.sound)) fail(`${d.name} can't use the sound "${v.sound}". It can use: ${ok.join(", ")}`);
    }
    if (v.palette !== undefined && !["calm", "hot"].includes(v.palette)) return { ...v, palette: find(show.palettes, v.palette, "palette").id };
    return { ...v };
  };
  const { block, target: _t, follow_section, sections, by_section, ...rest } = a;
  return {
    block, target, speed: "medium", ...(d.sound ? { sound: d.sound.default } : {}), ...(d.palette ? { palette: d.palette } : {}), ...(d.tag !== undefined ? { tag: d.tag } : {}), ...settings(rest),
    ...(follow_section !== undefined ? { follow: follow_section } : {}), ...(sections?.length ? { sections } : {}),
    ...(by_section ? { variants: Object.fromEntries(Object.entries(by_section).map(([s, v]) => [s, settings(v!)])) } : {}),
  };
}
/** Keep the routes of blocks that stay, so pads pointing at them keep working. */
function keepRoutes(blocks: BlockUse[], old: BlockUse[]) {
  const spare = [...old];
  for (const b of blocks) {
    const i = spare.findIndex((o) => o.block === b.block && o.target === b.target);
    if (i >= 0) { const [o] = spare.splice(i, 1); if (o.routes) b.routes = clone(o.routes); }
  }
}
/** The genre's moods by name, so later rebuilds keep the colours. */
const fixMoods = (blocks: BlockUse[], [calm, hot]: [string, string]) => {
  const fix = (v: Variant) => { if (v.palette === "calm") v.palette = calm; else if (v.palette === "hot") v.palette = hot; };
  for (const b of blocks) { fix(b); for (const v of Object.values(b.variants ?? {})) fix(v!); }
};

/** Check routes, scenes, bands and controls the way template plans are checked. */
const checked = (show: Show, plan: unknown, ctx: Context) => ctx.invoke<DesignResult>("design_check", { show, plan });
const ROUTE_FIELDS = ["name", "source", "rooms", "groups", "fixtures", "channel", "focus", "falloff", "action", "cooldown_ms", "every", "probability", "predict", "lead_ms", "sections", "motions", "switches"];

// ---------- the tools ----------

const KINDS_TO_REMOVE = ["room", "focus_point", "fixture", "fixture_type", "group", "output", "scene", "route", "palette", "control"] as const;

export const TOOLS: Tool[] = [
  {
    name: "get_show", title: "Read the show", reads: true,
    description: "The whole show in brief: rooms, fixture types, fixtures, groups, outputs, scenes, routes, palettes, controls, and anything that looks wrong. Start here, and read it again after the user has been editing.",
    input: obj({}),
    run: (show, _a, ctx) => ({ data: {
      project: ctx.project,
      rooms: show.rooms.map((r) => ({ id: r.id, name: r.name, ...size(r), ceiling: r.ceiling_m, focus_points: focusInfo(r) })),
      fixture_types: show.profiles.map((p) => ({ id: p.id, name: typeName(p), kind: p.kind, modes: p.modes.map((m) => ({ name: m.name, channels: m.channels.length })), looks: p.looks.length })),
      fixtures: show.fixtures.map((f) => fixtureInfo(show, f)),
      groups: show.groups.map((g) => ({ id: g.id, name: g.name, fixtures: g.fixtures })),
      outputs: show.outputs.map((o) => ({ id: o.id, name: o.name, ip: o.ip, net: o.net, subnet: o.subnet, universe: o.universe, sending: o.enabled })),
      scenes: show.presets.map((p) => sceneInfo(show, p)), playing: ctx.playing,
      routes: show.routes.map((r) => ({ id: r.id, name: r.name, group: r.group, source: r.source, action: r.action.type, targets: targetNames(show, r) })),
      palettes: show.palettes.map((p) => ({ id: p.id, name: p.name, colors: p.colors })),
      controls: show.controls.map((c) => ({ id: c.id, name: c.name, trigger: c.trigger.source === "key" ? `key ${c.trigger.key}` : `MIDI ${c.trigger.kind} ${c.trigger.number}`, does: c.action.type })),
      detection_matches_genre: currentGenre(show)?.id ?? null, autopilot: show.autopilot ?? null,
      ...check(show), undoable_edits: ctx.edits,
    } }),
  },
  {
    name: "get_details", title: "Read one thing in full", reads: true,
    description: "Everything about one room (with a text drawing of its layout), fixture, fixture type, scene, route or control.",
    input: obj({ kind: oneOf(["room", "fixture", "fixture_type", "scene", "route", "control"], "what it is"), item: str("its id or name") }, ["kind", "item"]),
    run: (show, a) => {
      if (a.kind === "room") {
        const r = find(show.rooms, a.item, "room");
        return { data: { id: r.id, name: r.name, walls: r.walls, ceiling: r.ceiling_m, focus_points: focusInfo(r), fixtures: show.fixtures.filter((f) => f.room_id === r.id).map((f) => fixtureInfo(show, f)), drawing: plan(show, r) } };
      }
      if (a.kind === "fixture") {
        const f = find(show.fixtures, a.item, "fixture"), room = show.rooms.find((r) => r.id === f.room_id) ?? null, spot = lightSpot(f, room);
        return { data: { ...fixtureInfo(show, f), mode: f.mode, limits: f.limits, beam_lands: spot && { on: spot.on, x: round(spot.x), y: round(spot.y), height: round(spot.z) },
          channel_list: channelsOf(show, f).map((c, i) => ({ address: f.address + i, key: c.key, name: c.name, type: c.group })) } };
      }
      if (a.kind === "fixture_type") {
        const { looks, ...p } = findType(show, a.item);
        return { data: { ...p, looks: looks.slice(0, 100).map((l) => ({ name: l.name, tags: l.tags, head: l.head })), look_count: looks.length } };
      }
      if (a.kind === "scene") {
        const p = find(show.presets, a.item, "scene");
        return { data: { ...p, blocks: p.blocks, routes_on: show.routes.filter((r) => p.routes[r.id]).map((r) => ({ id: r.id, name: r.name, source: r.source, targets: targetNames(show, r), action: r.action })) } };
      }
      return { data: a.kind === "route" ? find(show.routes, a.item, "route") : find(show.controls, a.item, "control") };
    },
  },
  {
    name: "list_building_blocks", title: "List scene blocks", reads: true,
    description: "What scenes can be made of on this rig: blocks with the targets and sounds each can use, palettes, ready-made templates, genres and the parts of a track. Read it before save_scene.",
    input: obj({}),
    run: (show) => {
      const rig = analyseRig(show);
      return { data: {
        blocks: BLOCKS.map((b) => ({ id: b.id, name: b.name, does: b.description, targets: targetOptions(show, rig, b.needs).map((o) => (o.id.startsWith("g:") ? o.label : o.id)), sounds: b.sound ? soundOptions(show, b.sound.kind).map((o) => o.id) : [], uses_palette: !!b.palette,
          ...(b.needs === "glow" ? !rig.glow.length : b.needs === "laser" ? !rig.lasers.length : !rig.fog.length) ? { unavailable: b.needs === "laser" ? "no lasers with saved looks" : "nothing on this rig can play it" } : {} })),
        palettes: show.palettes.map((p) => p.name), laser_look_tags: rig.tags,
        templates: TEMPLATES, sections: SECTIONS.map((s) => ({ id: s.id, what: s.hint })), genres: GENRES.map((g) => ({ id: g.id, name: g.name, style: g.style })),
      } };
    },
  },
  {
    name: "check_show", title: "Check the show", reads: true,
    description: "Looks for problems (overlapping addresses, fixtures outside the walls, routes and scenes that reach nothing) and things left to do. Run it when you think you're finished.",
    input: obj({}), run: (show) => ({ data: check(show) }),
  },
  {
    name: "add_rooms", title: "Add rooms",
    description: "Add rooms from measurements or a sketch. Metres; x grows to the right and y grows down the plan, from the top left corner. For a home or venue whose areas are open to each other, make ONE room with inner_walls and a focus point per area, so effects can travel between them; use separate rooms for spaces that are really apart. From a rough sketch, estimate sizes from what the user told you, say what you assumed, and compare the drawing in the answer with the sketch.",
    input: obj({ rooms: list(obj({
      name: str("e.g. Main room", NAME), width: num("metres, for a rectangular room", 0.5, 200), depth: num("metres, for a rectangular room", 0.5, 200),
      walls: list(point("[x, y]"), "Corners in order around the outside, for any other shape", { minItems: 3, maxItems: 200 }), inner_walls: INNER,
      ceiling: num("ceiling height in metres (default 2.4)", 1, 50), focus_points: list(FOCUS, "Places effects can centre on; add one for each area"),
    }, ["name"]), "rooms to add", { minItems: 1, maxItems: 30 }) }, ["rooms"]),
    run: (show, a) => {
      const made: Room[] = [];
      for (const r of a.rooms) {
        const name = freeName(show.rooms, r.name, "room");
        const walls = addInner(outline(r, name) ?? fail(`${name}: give width and depth, or walls`), r.inner_walls, name);
        const room: Room = { id: uid("room"), name, walls, ceiling_m: r.ceiling ?? 2.4, focus: [] };
        for (const f of r.focus_points ?? []) addFocus(room, f);
        show.rooms.push(room);
        made.push(room);
      }
      show.active_room ??= made[0].id;
      return { label: `Added ${made.length === 1 ? `the room ${made[0].name}` : count(made.length, "room")}`, data: { rooms: made.map((r) => ({ id: r.id, name: r.name, focus_points: focusInfo(r), drawing: plan(show, r) })) } };
    },
  },
  {
    name: "update_room", title: "Change a room",
    description: "Rename or reshape a room, or add focus points and inner walls. New width and depth or walls replace the outline and its inner walls. To move a focus point, give it with the same name.",
    input: obj({ room: str("id or name"), name: str("new name", NAME), width: num("metres", 0.5, 200), depth: num("metres", 0.5, 200), walls: list(point("[x, y]"), "new outline, corners in order", { minItems: 3, maxItems: 200 }), inner_walls: INNER, ceiling: num("metres", 1, 50), focus_points: list(FOCUS, "added, or moved if the name exists") }, ["room"]),
    run: (show, a) => {
      const room = find(show.rooms, a.room, "room");
      if (a.name !== undefined) room.name = freeName(show.rooms, a.name, "room", room.id);
      room.walls = addInner(outline(a, room.name) ?? room.walls, a.inner_walls, room.name);
      if (a.ceiling !== undefined) room.ceiling_m = a.ceiling;
      for (const f of a.focus_points ?? []) {
        const old = room.focus.find((x) => x.name.toLowerCase() === f.name.trim().toLowerCase());
        if (!old) { addFocus(room, f); continue; }
        if (!insideRoom(room.walls, f.x, f.y)) fail(`${f.name} at ${f.x}, ${f.y} is outside ${room.name}`);
        Object.assign(old, { x: f.x, y: f.y, ...(f.height === undefined ? {} : { z: f.height }), ...(f.radius === undefined ? {} : { radius: f.radius }) });
      }
      return { label: `Changed the room ${room.name}`, data: { id: room.id, focus_points: focusInfo(room), drawing: plan(show, room), ...after(show) } };
    },
  },
  {
    name: "add_fixture_type", title: "Add a fixture type",
    description: "Give the project a new kind of fixture, one of four ways: `library` (a type saved in LightDeck's library; call with no arguments to list them), `qxf` (the text of a QLC+ .qxf file), `lightdeck_fixture` (the text of a .lightdeck-fixture file), or `define` (from the DMX chart in the manual). When defining: list channels in DMX order, use the channel types given, and name colour channels exactly Red, Green, Blue and White. Copy value ranges from the chart; tag ranges that run built-in auto, sound or demo programs \"blocked\" (LightDeck then never sends them) and the range that turns the light off \"off\". Never invent a chart: ask for the manual, or say plainly that you've used a common layout the user must check against the fixture.",
    input: obj({
      library: str("id of a type in the library"), qxf: str("contents of a .qxf file"), lightdeck_fixture: str("contents of a .lightdeck-fixture file"),
      define: obj({
        manufacturer: str("", NAME), model: str("", NAME), kind: oneOf(KINDS.filter((k) => k !== "zigbee"), "what it is"), beam: num("beam angle in degrees", 1, 170), notes: str("anything worth knowing, e.g. where the chart came from"),
        channels: list(obj({ name: str("", NAME), type: oneOf(GROUPS, "what the channel does"), default: int("value when nothing drives it (default 0)", 0, 255),
          ranges: list(obj({ from: int("", 0, 255), to: int("", 0, 255), label: str("what it does", NAME), color: str("#rrggbb, for colour macros and wheels", HEX), tags: list(str("e.g. blocked, off, safe, chill, peak, strobe"), "tags") }, ["from", "to", "label"]), "what the values do") }, ["name", "type"]), "every channel", { minItems: 1, maxItems: 512 }),
        modes: list(obj({ name: str("", NAME), channels: list(str("channel name"), "in DMX order", { minItems: 1 }), heads: list(obj({ name: str("e.g. P1"), channels: list(str("channel name"), "") }, ["name", "channels"]), "for fixtures with several projectors") }, ["name", "channels"]), "leave out for one mode with every channel", { minItems: 1 }),
      }, ["model", "kind", "channels"]),
      make_looks: bool("Also make looks from its pattern ranges. Laser scenes need looks"),
    }),
    run: async (show, a, ctx) => {
      const ways = ["library", "qxf", "lightdeck_fixture", "define"].filter((k) => a[k] !== undefined);
      if (ways.length > 1) fail(`Give only one of ${ways.join(", ")}`);
      const library = a.library !== undefined || !ways.length ? await ctx.invoke<Profile[]>("get_fixture_library") : [];
      if (!ways.length) return { data: { library: library.map((p) => ({ id: p.id, name: typeName(p), kind: p.kind, looks: p.looks.length, in_project: show.profiles.some((x) => x.id === p.id) })) } };
      let found: Profile[];
      if (a.library !== undefined) {
        const p = find(library.map((x) => ({ id: x.id, name: x.model, profile: x })), a.library, "library type").profile;
        if (show.profiles.some((x) => x.id === p.id)) fail(`${typeName(p)} is already in the project; use its id, ${p.id}`);
        found = [p];
      } else if (a.define) {
        const p = defineType(a.define);
        if (show.profiles.some((x) => x.id === p.id)) fail(`The project already has ${typeName(p)} (${p.id}). Use it, or give this one a different model name`);
        found = [p];
      } else try {
        found = a.qxf !== undefined ? [await ctx.invoke<Profile>("import_qxf", { xml: a.qxf })] : await ctx.invoke<Profile[]>("parse_fixture_file", { text: a.lightdeck_fixture });
      } catch (e) { return fail(`That file couldn't be read: ${e}`); }
      const twin = found.map((p) => show.profiles.find((x) => x.id === p.id && !compare(x, p).definition)).find(Boolean);
      if (twin) fail(`${typeName(twin)} is already in the project; use its id, ${twin.id}`);
      if (a.make_looks) found = await Promise.all(found.map((profile) => ctx.invoke<Profile>("generate_default_looks", { profile, perRange: 3 })));
      const added = found.map((p) => addCopy(show.profiles, p));
      return { label: `Added the fixture type ${added.map(typeName).join(", ")}`, data: { fixture_types: added.map((p) => ({ id: p.id, name: typeName(p), modes: p.modes.map((m) => ({ name: m.name, channels: m.channels.length })), looks: p.looks.length })) } };
    },
  },
  {
    name: "make_looks", title: "Make looks for a fixture type",
    description: "Make simple looks from a fixture type's pattern ranges, leaving out blocked ones. Laser blocks and look routes need looks, and a new laser type has none. Looks the user saved are kept.",
    input: obj({ fixture_type: str("id or name"), per_range: int("looks per pattern range (default 3)", 1, 20) }, ["fixture_type"]),
    run: async (show, a, ctx) => {
      const p = findType(show, a.fixture_type), made = await ctx.invoke<Profile>("generate_default_looks", { profile: p, perRange: a.per_range ?? 3 });
      const n = made.looks.filter((l) => l.builtin).length;
      if (!n) fail(`${typeName(p)} has no pattern ranges to make looks from`);
      show.profiles = show.profiles.map((x) => (x.id === p.id ? made : x));
      return { label: `Made ${count(n, "look")} for ${typeName(p)}`, data: { id: p.id, looks: made.looks.length, note: "They haven't been seen on the real laser: the user should look through them in the pattern browser, block any that aren't safe, and tag the good ones" } };
    },
  },
  {
    name: "tag_fixture_type", title: "Improve a fixture type",
    description: "Correct a fixture type already in the project: what each channel does, and the labels, colours and tags of its value ranges. Useful tags: blocked (never sent: built-in auto and sound programs, reserved ranges), off, static, dynamic, strobe, chase, rotation, zoom, position, large_projection (throws the image wide or high), and safe, chill, peak for choosing. A range you give that exists is changed (its tags are replaced); a new one is added. Channels, modes and ranges are never removed, and neither are the tags blocked and off.",
    input: obj({ fixture_type: str("id or name"), beam: num("beam angle in degrees", 1, 170), notes: str("replaces the notes"),
      channels: list(obj({ channel: str("key or name"), type: oneOf(GROUPS, "what it does"),
        ranges: list(obj({ from: int("", 0, 255), to: int("", 0, 255), label: str("what it does", NAME), color: str("#rrggbb", HEX), tags: list(str("tag"), "all its tags") }, ["from", "to"]), "ranges to change or add") }, ["channel"]), "channels to change") }, ["fixture_type"]),
    run: (show, a) => {
      const p = findType(show, a.fixture_type), limited = show.fixtures.filter((f) => f.profile_id === p.id && hasLimits(f));
      for (const x of a.channels ?? []) {
        const key = find(p.channels.map((c) => ({ id: c.key, name: c.name })), x.channel, `channel on ${typeName(p)}`).id, ch = p.channels.find((c) => c.key === key)!;
        if (x.type !== undefined && x.type !== ch.group) {
          if (limited.length) fail(`${limited[0].name} is of this type and has safety limits, so only the user can change what ${ch.name} does`);
          ch.group = x.type;
        }
        // Values with the tags a limit asks for are the ones it lets through.
        const asked = new Set(limited.flatMap((f) => f.limits[key]?.require_tags ?? []));
        for (const r of x.ranges ?? []) {
          if (r.to < r.from) fail(`${ch.name}: the range ${r.from}-${r.to} is backwards`);
          let cap = ch.capabilities.find((c) => c.min === r.from && c.max === r.to);
          if (!cap) {
            const clash = ch.capabilities.find((c) => r.from <= c.max && c.min <= r.to);
            if (clash) fail(`${ch.name}: ${r.from}-${r.to} overlaps the range ${clash.min}-${clash.max} (${clash.label}); give a range exactly as it is to change it`);
            cap = { min: r.from, max: r.to, label: r.label ?? "", color: null, tags: [] };
            ch.capabilities.push(cap);
          }
          if (r.label !== undefined) cap.label = r.label;
          if (r.color !== undefined) cap.color = r.color;
          if (r.tags) {
            const had = cap.tags, loosens = r.tags.find((t: string) => asked.has(t) && !had.includes(t));
            if (loosens) fail(`${ch.name}: a safety limit only lets through values tagged "${loosens}", so only the user can add that tag`);
            cap.tags = [...new Set<string>([...r.tags, ...had.filter((t) => t === "blocked" || t === "off")])];
          }
        }
        ch.capabilities.sort((m, n) => m.min - n.min);
      }
      if (a.beam !== undefined) p.beam_deg = a.beam;
      if (a.notes !== undefined) p.notes = a.notes;
      return { label: `Improved the fixture type ${typeName(p)}`, data: { id: p.id, channels: p.channels.map((c) => ({ key: c.key, name: c.name, type: c.group, ranges: c.capabilities })) } };
    },
  },
  {
    name: "save_output", title: "Add or change an Art-Net output",
    description: "One output is one DMX universe on an Art-Net node. New outputs start switched off, and only the user can switch one on. Without `output` it adds one.",
    input: obj({ output: str("id or name of one to change"), name: str("", NAME), ip: str("the node's IPv4 address", { pattern: "^(\\d{1,3}\\.){3}\\d{1,3}$" }), net: int("", 0, 127), subnet: int("", 0, 15), universe: int("", 0, 15) }),
    run: (show, a) => {
      if (a.ip && a.ip.split(".").some((n: string) => +n > 255)) fail(`${a.ip} isn't an IP address`);
      let o: ArtNetOutput;
      if (a.output !== undefined) {
        o = find(show.outputs, a.output, "output");
        if (o.enabled) fail(`${o.name} is sending to real lights, so only the user can change it, on the Art-Net screen`);
      } else {
        o = { id: uid("out"), name: "", ip: "2.0.0.10", net: 0, subnet: 0, universe: show.outputs.length % 16, enabled: false };
        show.outputs.push(o);
      }
      if (a.name !== undefined || !o.name) o.name = freeName(show.outputs, a.name ?? `Node ${show.outputs.length}`, "output", o.id);
      for (const k of ["ip", "net", "subnet", "universe"] as const) if (a[k] !== undefined) (o as unknown as Record<string, unknown>)[k] = a[k];
      return { label: `${a.output === undefined ? "Added" : "Changed"} the output ${o.name}`, data: { ...o, ...(a.output === undefined && a.ip === undefined ? { note: "The IP address is an example: ask the user for the node's" } : {}) } };
    },
  },
  {
    name: "add_fixtures", title: "Add fixtures",
    description: "Place fixtures in a room and give them DMX addresses. Leave out `address` to use the next free ones, and tell the user which address to set on each light. Give a `group` to put them all in it. Positions are in the room's coordinates; pars on the floor pointing up are about 0.1 m high with a tilt around 70.",
    input: obj({
      type: str("fixture type, id or name, for all that don't give their own"), room: str("room, id or name, for all that don't give their own"), output: str("output, id or name (default: the first)"), group: str("group to put them in; made if it doesn't exist", NAME),
      fixtures: list(obj({ name: str("e.g. Par 1 (top left)", NAME), type: str("fixture type"), mode: str("the type's mode (default: its first)"), room: str("room"), address: int("DMX start address", 1, 512), ...PLACE }, ["name", "x", "y"]), "fixtures, in address order", { minItems: 1, maxItems: 200 }),
    }, ["fixtures"]),
    run: (show, a) => {
      const out = a.output !== undefined ? find(show.outputs, a.output, "output") : show.outputs[0];
      if (!out) fail("The show has no output yet; add one with save_output first");
      const made: Fixture[] = [];
      for (const x of a.fixtures) {
        const ref = x.type ?? a.type ?? fail(`${x.name}: give a fixture type`);
        const p = findType(show, ref), roomRef = x.room ?? a.room;
        const mode = x.mode === undefined ? p.modes[0] : p.modes.find((m) => m.name.toLowerCase() === x.mode.toLowerCase()) ?? fail(`${typeName(p)} has no mode "${x.mode}". It has: ${p.modes.map((m) => m.name).join(", ")}`);
        const f: Fixture = {
          id: uid("fx"), name: freeName(show.fixtures, x.name, "fixture"), profile_id: p.id, mode: mode?.name ?? "", output_id: out.id,
          address: x.address ?? freeAddress(show, out.id, mode?.channels.length ?? 0) ?? fail(`${out.name} has no room left for ${x.name}; add another output`),
          room_id: roomRef === undefined ? null : find(show.rooms, roomRef, "room").id, x: 0, y: 0, z: 2, rotation: 90, enabled: true, zigbee_device: null, limits: {},
        };
        place(show, f, x);
        show.fixtures.push(f);
        made.push(f);
      }
      for (const f of made) { const c = patchConflicts(show, f); if (c.length) fail(`${f.name} at address ${f.address} ${c.join(" and ")}. Leave out the address to use a free one`); }
      if (a.group !== undefined) {
        let g = show.groups.find((x) => x.id === a.group || x.name.toLowerCase() === a.group.trim().toLowerCase());
        if (!g) { g = { id: uid("grp"), name: freeName(show.groups, a.group, "group"), color: GROUP_COLORS[show.groups.length % GROUP_COLORS.length], fixtures: [] }; show.groups.push(g); }
        g.fixtures = [...g.fixtures, ...made.map((f) => f.id)];
      }
      const rooms = show.rooms.filter((r) => made.some((f) => f.room_id === r.id));
      return { label: `Added ${made.length === 1 ? made[0].name : count(made.length, "fixture")}`, data: {
        fixtures: made.map((f) => ({ id: f.id, name: f.name, output: out.name, address: f.address, channels: channelsOf(show, f).length, facing: f.rotation, tilt: f.tilt ?? null })), drawings: rooms.map((r) => plan(show, r)),
        ...(out.enabled ? { note: `${out.name} is sending, so real fixtures at these addresses respond now` } : {}) } };
    },
  },
  {
    name: "update_fixtures", title: "Change fixtures",
    description: "Move, aim, rename or re-address fixtures. Only what you give changes.",
    input: obj({ fixtures: list(obj({ fixture: str("id or name"), name: str("new name", NAME), room: str("room to move it to"), mode: str("the type's mode"), output: str("output"), address: int("DMX start address", 1, 512), ...PLACE }, ["fixture"]), "changes", { minItems: 1, maxItems: 200 }) }, ["fixtures"]),
    run: (show, a) => {
      const done: Fixture[] = [], patched: Fixture[] = [];
      for (const x of a.fixtures) {
        const f = find(show.fixtures, x.fixture, "fixture"), p = profileFor(show, f);
        if (x.mode !== undefined || x.output !== undefined || x.address !== undefined) {
          const mode = x.mode === undefined ? f.mode : p?.modes.find((m) => m.name.toLowerCase() === x.mode.toLowerCase())?.name ?? fail(`${f.name} has no mode "${x.mode}". It has: ${p?.modes.map((m) => m.name).join(", ")}`);
          const out = x.output === undefined ? f.output_id : find(show.outputs, x.output, "output").id, address = x.address ?? f.address;
          if (mode !== f.mode || out !== f.output_id || address !== f.address) {
            unprotected(f, "changing its mode or address");
            Object.assign(f, { mode, output_id: out, address });
            patched.push(f);
          }
        }
        if (x.name !== undefined) f.name = freeName(show.fixtures, x.name, "fixture", f.id);
        if (x.room !== undefined) f.room_id = find(show.rooms, x.room, "room").id;
        place(show, f, x);
        done.push(f);
      }
      for (const f of patched) { const c = patchConflicts(show, f); if (c.length) fail(`${f.name} at address ${f.address} ${c.join(" and ")}`); }
      return { label: `Changed ${done.length === 1 ? done[0].name : count(done.length, "fixture")}`, data: { fixtures: done.map((f) => fixtureInfo(show, f)), drawings: show.rooms.filter((r) => done.some((f) => f.room_id === r.id)).map((r) => plan(show, r)) } };
    },
  },
  {
    name: "set_limits", title: "Add safety limits",
    description: "Limit what a fixture's channels may ever do, whatever routes and scenes ask for: lock a channel to one value (e.g. a laser's mode channel in DMX mode), keep it in a range, allow only values with certain tags, or hold each value for a time. Limits can only be added or made tighter here; loosening one is up to the user. Set them after the address and mode are right.",
    input: obj({ fixture: str("id or name"), limits: list(obj({ channel: str("channel key or name"), lock: int("always send this value", 0, 255), min: int("lowest value", 0, 255), max: int("highest value", 0, 255), require_tags: list(str("tag"), "random picks must have all of these"), hold_ms: int("keep each value at least this long", 0, 600000) }, ["channel"]), "", { minItems: 1 }) }, ["fixture", "limits"]),
    run: (show, a) => {
      const f = find(show.fixtures, a.fixture, "fixture"), chans = channelsOf(show, f).map((c) => ({ id: c.key, name: c.name }));
      f.limits ??= {};
      for (const x of a.limits) {
        const ch = find(chans, x.channel, `channel on ${f.name}`), old = f.limits[ch.id];
        const l: Limit = { lock: old?.lock ?? null, range: old?.range ?? null, require_tags: [...(old?.require_tags ?? [])], min_hold_ms: old?.min_hold_ms ?? 0 };
        const looser = (what: string) => fail(`${f.name}, ${ch.name}: ${what}. That would loosen a limit, which only the user can do, on the Patch screen`);
        if (x.min !== undefined || x.max !== undefined) {
          const lo = x.min ?? l.range?.[0] ?? 0, hi = x.max ?? l.range?.[1] ?? 255;
          if (lo > hi) fail(`${ch.name}: min is above max`);
          if (l.range && (lo < l.range[0] || hi > l.range[1])) looser(`it's kept within ${l.range[0]}-${l.range[1]}`);
          if (l.lock !== null && (l.lock < lo || l.lock > hi)) looser(`it's locked to ${l.lock}`);
          l.range = [lo, hi];
        }
        if (x.lock !== undefined) {
          if (l.lock !== null && l.lock !== x.lock) looser(`it's already locked to ${l.lock}`);
          if (l.range && (x.lock < l.range[0] || x.lock > l.range[1])) looser(`it's kept within ${l.range[0]}-${l.range[1]}`);
          l.lock = x.lock;
        }
        if (x.require_tags) l.require_tags = [...new Set([...l.require_tags, ...x.require_tags])];
        if (x.hold_ms !== undefined) { if (x.hold_ms < l.min_hold_ms) looser(`it holds for ${l.min_hold_ms} ms`); l.min_hold_ms = x.hold_ms; }
        f.limits[ch.id] = l;
      }
      return { label: `Added limits to ${f.name}`, data: { fixture: f.id, limits: f.limits } };
    },
  },
  {
    name: "save_group", title: "Add or change a fixture group",
    description: "Groups are what scenes and routes aim at, e.g. \"Dance floor\", \"Pool room\", \"Diagonal A\". Make one per area and for any halves or pairs that should take turns. Without `group` it adds one.",
    input: obj({ group: str("id or name of one to change"), name: str("", NAME), color: str("#rrggbb", HEX), fixtures: list(str("fixture id or name"), "its members, replacing the old ones") }),
    run: (show, a) => {
      let g = a.group === undefined ? null : find(show.groups, a.group, "group");
      if (!g) {
        g = { id: uid("grp"), name: freeName(show.groups, a.name ?? fail("The group needs a name"), "group"), color: GROUP_COLORS[show.groups.length % GROUP_COLORS.length], fixtures: [] };
        show.groups.push(g);
      } else if (a.name !== undefined) g.name = freeName(show.groups, a.name, "group", g.id);
      if (a.color) g.color = a.color;
      if (a.fixtures) g.fixtures = [...new Set<string>(a.fixtures.map((x: string) => find(show.fixtures, x, "fixture").id))];
      return { label: `${a.group === undefined ? "Added" : "Changed"} the group ${g.name}`, data: { ...g, ...after(show) } };
    },
  },
  {
    name: "save_palette", title: "Add or change a palette",
    description: "Colours for effects to step through. Without `palette` it adds one.",
    input: obj({ palette: str("id or name of one to change"), name: str("", NAME), colors: list(str("#rrggbb", HEX), "in order", { minItems: 1, maxItems: 16 }) }),
    run: (show, a) => {
      let p = a.palette === undefined ? null : find(show.palettes, a.palette, "palette");
      if (!p) {
        p = { id: uid("pal"), name: freeName(show.palettes, a.name ?? fail("The palette needs a name"), "palette"), colors: a.colors ?? fail("The palette needs colours") };
        show.palettes.push(p);
      } else {
        if (a.name !== undefined) p.name = freeName(show.palettes, a.name, "palette", p.id);
        if (a.colors) p.colors = a.colors;
      }
      return { label: `${a.palette === undefined ? "Added" : "Changed"} the palette ${p.name}`, data: p };
    },
  },
  {
    name: "tune_detection", title: "Tune sound detection for a genre",
    description: "Set the detection bands (kick, snare, hats, vocals…) up for a style of music. Do this before making scenes: their colours and sounds follow the genre.",
    input: obj({ genre: oneOf(GENRES.map((g) => g.id), "style of music") }, ["genre"]),
    run: (show, a) => {
      const g = GENRES.find((x) => x.id === a.genre)!;
      applyGenre(show, g);
      return { label: `Tuned detection for ${g.name}`, data: { bands: show.audio.bands.map((b) => ({ id: b.id, name: b.name })), typical_lighting: g.style } };
    },
  },
  {
    name: "save_scene", title: "Add or change a scene",
    description: "Make a scene from building blocks (list_building_blocks). Blocks play together, and later ones win where they drive the same thing, so pair one that sets colour with one that sets brightness. With several rooms or areas, use blocks per group so each area has its own character. Without `scene` it adds one. For a scene made of routes you can change its name, colour, sections, fade and which routes it turns on; make those with apply_design. It isn't played: the user does that.",
    input: obj({ scene: str("id or name of one to change"), name: str("", NAME), color: str("#rrggbb", HEX), sections: sectionList("When the autopilot may use it; [] = never. Left out for a new scene: guessed"), fade_ms: int("how long it takes to fade in; 0 = cut", 0, 60000),
      blocks: list(BLOCK, "replaces all of the scene's blocks", { minItems: 1, maxItems: 40 }), routes: { type: "object", description: "Hand-made routes it switches: {\"route id\": true or false}", additionalProperties: bool("on or off") } }),
    run: (show, a, ctx) => {
      let p = a.scene === undefined ? null : find(show.presets, a.scene, "scene");
      if (p && a.blocks && !p.blocks) fail(`${p.name} is made of routes, not blocks. Make a new scene, or change its routes with update_route`);
      const isNew = !p;
      if (!p) p = a.blocks ? addBlockScene(show, uid("scene"), freeName(show.presets, a.name ?? fail("The scene needs a name"), "scene")) : fail("A new scene needs blocks (or make one of routes with apply_design)");
      else if (a.name !== undefined) renameScene(show, p.id, freeName(show.presets, a.name, "scene", p.id));
      p = show.presets.find((x) => x.id === p!.id)!;
      if (a.color) p.color = a.color;
      if (a.fade_ms !== undefined) p.fade_ms = a.fade_ms;
      if (a.sections) p.sections = a.sections;
      let skipped: string[] = [];
      if (a.blocks) {
        const blocks: BlockUse[] = a.blocks.map((b: BlockArg) => toBlock(show, b)), genre = currentGenre(show);
        keepRoutes(blocks, p.blocks ?? []);
        p.blocks = blocks;
        skipped = rebuildScene(show, p.id, genre, ctx.playing === p.id);
        if (!ownedRoutes(show, p.id).length) fail(`${p.name} would do nothing: ${skipped.join("; ")}`);
      }
      for (const [id, on] of Object.entries((a.routes ?? {}) as Record<string, boolean>)) {
        const r = show.routes.find((x) => x.id === id) ?? fail(`There's no route "${id}"`);
        if (r.scene && r.scene !== p.id) fail(`The route ${r.name} belongs to another scene`);
        p.routes[id] = on;
      }
      if (isNew && !a.sections) p.sections = guessSections(show, p).sections;
      return { label: `${isNew ? "Added" : "Changed"} the scene ${p.name}`, data: { ...sceneInfo(show, p), routes: ownedRoutes(show, p.id).map((r) => ({ id: r.id, name: r.name, targets: targetNames(show, r) })), ...(skipped.length ? { skipped } : {}), ...after(show) } };
    },
  },
  {
    name: "apply_template", title: "Add ready-made scenes",
    description: "Add a set of scenes that suits the rig: club, party, chill, or test (flashes every group, for checking patching). A quick start to adjust with save_scene. With several rooms, scenes of your own with blocks per group usually fit better.",
    input: obj({ template: oneOf(TEMPLATES.map((t) => t.id), "which set"), genre: oneOf(GENRES.map((g) => g.id), "picks the colours (default: the genre detection is tuned for)") }, ["template"]),
    run: (show, a) => {
      const genre = a.genre ? GENRES.find((g) => g.id === a.genre)! : currentGenre(show), made: Preset[] = [], skipped: string[] = [];
      for (const s of templateScenes(a.template, show)) {
        const taken = new Set(show.presets.map((p) => p.name.toLowerCase()));
        let name = s.name;
        for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${s.name} ${n}`;
        const p = addBlockScene(show, uid("scene"), name);
        p.blocks = clone(s.blocks).filter((b) => genre?.id !== "ambient" || b.block !== "strobe");
        fixMoods(p.blocks, a.template === "chill" && !genre ? ["Sunset", "Forest"] : moodsFor(genre));
        p.sections = [...(s.sections ?? [])];
        skipped.push(...rebuildScene(show, p.id, genre));
        if (ownedRoutes(show, p.id).length) made.push(p); else deleteScene(show, p.id);
      }
      if (!made.length) fail(`This rig has nothing those scenes can drive: ${skipped.join("; ")}`);
      return { label: `Added ${count(made.length, "scene")} from the ${a.template} template`, data: { scenes: made.map((p) => sceneInfo(show, p)), ...(skipped.length ? { left_out: skipped } : {}) } };
    },
  },
  {
    name: "set_autopilot", title: "Set up the autopilot",
    description: "The autopilot hears which part of a track is playing (breakdown, groove, build, drop) and switches to a scene tagged for it. Tag scenes from what they do: slow fades, waves and sparse twinkles suit breakdowns; steady colour hits suit grooves; energy-following brightness and faster waves suit builds; kick flashes, strobe, peak laser looks and fog suit drops. Then set how often it switches, and what's allowed in each part. Only what you give changes. It doesn't switch the autopilot on: the user does.",
    input: obj({
      scenes: list(obj({ scene: str("id or name"), sections: sectionList("parts it suits; [] = never played") }, ["scene", "sections"]), "scene tags"),
      min_bars: int("stay on a scene at least this many bars; lower for faster music", 1, 64), max_bars: int("move to another scene for the same part after this many bars; 0 = stay. Usually 16 to 64", 0, 256),
      drop_bars: int("a drop may cut in after this many bars, even before min_bars", 1, 64), pause_s: int("wait this long after the user picks a scene themselves", 0, 600),
      phrase_bars: oneOf(["0", "4", "8", "16", "32"], "changes for variety wait for a phrase this long to end; 0 = any bar. Dance music: 8 or 16"),
      before_drop: num("dim to this over the last bar before a likely drop; 1 = don't", 0, 1),
      rules: { type: "object", description: "What's allowed in a part of a track, whatever plays, e.g. {\"breakdown\": {\"brightness\": 0.6, \"strobe\": false}}. Only the parts you give change", additionalProperties: false,
        properties: Object.fromEntries(ALL_SECTIONS.map((s) => [s, obj({ brightness: num("cap, like a master fader", 0.1, 1), strobe: bool("may strobe"), fog: bool("routes may fire fog") })])) },
    }),
    run: (show, a) => {
      for (const x of a.scenes ?? []) find(show.presets, x.scene, "scene").sections = ALL_SECTIONS.filter((s) => x.sections.includes(s));
      const st = autopilotSettings(show);
      for (const k of ["min_bars", "max_bars", "drop_bars", "pause_s", "before_drop"] as const) if (a[k] !== undefined) st[k] = a[k];
      if (a.phrase_bars !== undefined) st.phrase_bars = +a.phrase_bars;
      if (st.drop_bars > st.min_bars) { if (a.drop_bars !== undefined) fail(`drop_bars can't be more than min_bars (${st.min_bars})`); st.drop_bars = st.min_bars; }
      if (st.max_bars && st.max_bars < st.min_bars) { if (a.max_bars !== undefined) fail(`max_bars can't be less than min_bars (${st.min_bars}); use 0 to stay on a scene`); st.max_bars = st.min_bars; }
      for (const [s, r] of Object.entries(a.rules ?? {}) as [Section, object][]) {
        const rule = { brightness: 1, strobe: true, fog: true, ...st.rules?.[s], ...r };
        st.rules = { ...st.rules, [s]: rule };
        if (rule.brightness >= 1 && rule.strobe && rule.fog) delete st.rules[s];
      }
      return { label: "Set up the autopilot", data: { settings: st, scenes: show.presets.filter(isScene).map((p) => ({ id: p.id, name: p.name, sections: p.sections ?? [] })), note: coverageNote(show) || undefined } };
    },
  },
  {
    name: "design_guide", title: "How to write routes", reads: true,
    description: "The full format for apply_design and update_route: every route action, custom detection bands, scenes made of routes, and MIDI and keyboard controls, with design rules and this rig's ids. Read it before the first apply_design.",
    input: obj({}),
    run: async (show, _a, ctx) => {
      const g = await ctx.invoke<{ format: string; rig: unknown }>("design_guide", { show });
      return { data: { how_to_use: "Pass the JSON object described below as `plan` to apply_design. It adds to the show and never replaces anything.", ...g } };
    },
  },
  {
    name: "apply_design", title: "Add routes, scenes and controls",
    description: "Add custom routes, scenes made of routes, palettes, detection bands and MIDI or keyboard controls in one go, for anything blocks can't do: a sound per light, chases, laser motion, line checks, pads and keys. Read design_guide first for the format. Everything is checked against the rig; what couldn't be used comes back in `warnings`, so read them. Routes a scene uses start switched off until the user plays it.",
    input: obj({ plan: { type: "object", description: "{title, summary, sensitivity, bands, palettes, routes, presets, controls} as in design_guide; leave out what you don't need" } }, ["plan"]),
    run: async (show, a, ctx) => {
      const { plan, warnings } = await checked(show, a.plan, ctx);
      const inScene = new Set(plan.presets.flatMap((p) => Object.entries(p.routes).filter(([, on]) => on).map(([id]) => id)));
      for (const r of plan.routes) if (inScene.has(r.id)) r.enabled = false;
      // Routes several scenes share belong to none, so older scenes must switch them off.
      const shared = plan.routes.filter((r) => inScene.has(r.id) && !r.scene), older = show.presets.filter((p) => isScene(p) && Object.keys(p.routes).length);
      const keep = new Set([...plan.routes, ...plan.presets, ...plan.controls, ...plan.palettes].map((x) => x.id));
      for (const b of plan.bands) keep.add(`band:${b.id}`);
      if (plan.sensitivity !== null) keep.add("sensitivity");
      if (!keep.size) fail(`Nothing in the plan could be used. ${warnings.join(". ")}`);
      applyPlan(show, plan, keep, false);
      for (const p of older) for (const r of shared) p.routes[r.id] ??= false;
      const parts = [[plan.routes, "route"], [plan.presets, "scene"], [plan.palettes, "palette"], [plan.bands, "band"], [plan.controls, "control"]] as const;
      return { label: `Added ${parts.filter(([l]) => l.length).map(([l, n]) => count(l.length, n)).join(", ") || "a new sensitivity"}`, data: {
        ...Object.fromEntries(parts.map(([l, n]) => [`${n}s`, l.map((x) => ({ id: x.id, name: x.name }))])), warnings, ...after(show) } };
    },
  },
  {
    name: "update_route", title: "Change a route",
    description: "Change fields of a hand-made route (see design_guide). Only the fields you give change; `action` is replaced whole. Routes built from a scene's blocks are changed with save_scene.",
    input: obj({ route: str("id or name"), changes: { type: "object", description: `any of: ${ROUTE_FIELDS.join(", ")}` } }, ["route", "changes"]),
    run: async (show, a, ctx) => {
      const r = find(show.routes, a.route, "route");
      if (r.scene && show.presets.find((p) => p.id === r.scene)?.blocks) fail(`${r.name} is built from the blocks of a scene; change those with save_scene`);
      const odd = Object.keys(a.changes).filter((k) => !ROUTE_FIELDS.includes(k));
      if (odd.length) fail(`A route has no ${odd.join(", ")} to change here. It has: ${ROUTE_FIELDS.join(", ")}`);
      const { plan, warnings } = await checked(show, { title: "", routes: [{ ...clone(r), ...a.changes }] }, ctx);
      const next = plan.routes[0] ?? fail(`The route wasn't changed. ${warnings.join(". ")}`);
      if (warnings.length) fail(`The route wasn't changed. ${warnings.join(". ")}`);
      Object.assign(r, next, { id: r.id, scene: r.scene, group: r.group, enabled: r.enabled });
      return { label: `Changed the route ${r.name}`, data: { route: r, ...after(show) } };
    },
  },
  {
    name: "remove", title: "Remove things", destructive: true,
    description: "Remove rooms, focus points, fixtures, groups, scenes, routes and so on. It can be undone. Only remove what the user asked you to, or what you added yourself.",
    input: obj({ items: list(obj({ kind: oneOf(KINDS_TO_REMOVE, "what it is"), item: str("id or name") }, ["kind", "item"]), "", { minItems: 1, maxItems: 200 }) }, ["items"]),
    run: (show, a, ctx) => {
      const gone: string[] = [];
      for (const { kind, item } of a.items as { kind: (typeof KINDS_TO_REMOVE)[number]; item: string }[]) {
        switch (kind) {
          case "room": { const r = find(show.rooms, item, "room"); removeRoom(show, r.id); gone.push(r.name); break; }
          case "focus_point": {
            const f = find(show.rooms.flatMap((r) => r.focus), item, "focus point");
            removeFocus(show, show.rooms.find((r) => r.focus.includes(f))!, f.id); gone.push(f.name); break;
          }
          case "fixture": { const f = find(show.fixtures, item, "fixture"); unprotected(f, "deleting it"); removeFixture(show, f.id); gone.push(f.name); break; }
          case "fixture_type": {
            const p = findType(show, item), n = show.fixtures.filter((f) => f.profile_id === p.id).length;
            if (n) fail(`${typeName(p)} is used by ${count(n, "fixture")}; remove those first`);
            show.profiles = show.profiles.filter((x) => x.id !== p.id); gone.push(typeName(p)); break;
          }
          case "group": { const g = find(show.groups, item, "group"); removeGroup(show, g.id); gone.push(g.name); break; }
          case "output": {
            const o = find(show.outputs, item, "output");
            if (o.enabled) fail(`${o.name} is sending to real lights, so only the user can delete it`);
            if (show.fixtures.some((f) => f.output_id === o.id && !f.zigbee_device)) fail(`${o.name} still has fixtures on it`);
            show.outputs = show.outputs.filter((x) => x.id !== o.id); gone.push(o.name); break;
          }
          case "scene": {
            const p = find(show.presets, item, "scene");
            if (ctx.playing === p.id) fail(`${p.name} is playing now; ask the user to switch to another scene first`);
            deleteScene(show, p.id); gone.push(p.name); break;
          }
          case "route": {
            const r = find(show.routes, item, "route");
            if (r.scene && show.presets.find((p) => p.id === r.scene)?.blocks) fail(`${r.name} is built from the blocks of a scene; change those with save_scene`);
            show.routes = show.routes.filter((x) => x.id !== r.id);
            for (const p of show.presets) delete p.routes[r.id];
            for (const x of show.routes) if (x.switches) x.switches = x.switches.filter((s) => s.route !== r.id);
            for (const c of show.controls) if (c.action.type === "routes") c.action.routes = c.action.routes.filter((x) => x !== r.id);
            gone.push(r.name); break;
          }
          case "palette": {
            const p = find(show.palettes, item, "palette");
            const used = show.routes.find((r) => "palette" in r.action && r.action.palette === p.id) ?? show.presets.find((s) => s.blocks?.some((b) => [b, ...Object.values(b.variants ?? {})].some((v) => v?.palette === p.id || v?.palette?.toLowerCase() === p.name.toLowerCase())));
            if (used) fail(`${p.name} is used by ${used.name}`);
            show.palettes = show.palettes.filter((x) => x.id !== p.id); gone.push(p.name); break;
          }
          case "control": { const c = find(show.controls, item, "control"); show.controls = show.controls.filter((x) => x.id !== c.id); gone.push(c.name); break; }
        }
      }
      return { label: `Removed ${gone.length > 3 ? count(gone.length, "thing") : gone.join(", ")}`, data: { removed: gone, ...after(show) } };
    },
  },
  {
    name: "undo", title: "Undo the last edit", direct: true, destructive: true,
    description: "Take back the last edit made through these tools (one call = one edit). Call it again to go further back. Refuses if the user has since changed the same part of the show.",
    input: obj({}),
    run: (_s, _a, ctx) => { const u = ctx.undo(); return u === null ? fail("There's nothing to undo") : { label: `Undid: ${u}`, data: { undone: u, still_undoable: ctx.edits } }; },
  },
  {
    name: "new_project", title: "Start an empty project", direct: true, destructive: true,
    description: "Close the current project and start an empty one: no rooms or fixtures, one output switched off, and the bundled laser and fog fixture types. Only when the user asked for a new show. Refuses if there are unsaved changes; the user saves those with Cmd+S. The user names and saves the new project in LightDeck.",
    input: obj({}),
    run: async (_s, _a, ctx) => { await ctx.newProject(); return { label: "Started an empty project", data: { next: "add_rooms, then add_fixture_type, add_fixtures, save_group, tune_detection and scenes" } }; },
  },
];

export const INSTRUCTIONS = `LightDeck is a lighting controller that plays DMX lights in time with music. These tools set up the show that's open in the app; the user sees each change as you make it and can undo it.

Building a show from a sketch or description:
1. get_show. Ask only for what you can't work out: room sizes if there are none at all, which lights they have (make, model and DMX mode, or the manual's channel chart), where the lights are, the music, and what each area should feel like. For anything minor, choose something sensible and say so.
2. add_rooms: one room with inner walls and a focus point per area if the spaces are open to each other. Compare the drawing you get back with the sketch.
3. add_fixture_type for each kind of light, then add_fixtures (positions, aim, addresses), then save_group for each area and for halves that take turns.
4. For lasers: set_limits, at least a lock on the mode channel, and make_looks if the type has none.
5. tune_detection for the music, save_palette for the user's colours.
6. Scenes: save_scene with blocks for most; design_guide and apply_design for custom routes, line checks, and MIDI or keyboard controls. Cover breakdown, groove, build and drop so the autopilot can run the show, and set_autopilot to suit the music.
7. check_show, fix the problems, then tell the user: the DMX address to set on each light, what you assumed, and what's left for them to do.

Left to the user, in the app: playing scenes, switching outputs on, loosening limits, and saving the project (Cmd+S). Never tell them a laser is safe: they must check it by eye.`;

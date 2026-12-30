// The MCP tools, run the way the app runs them (mcp/run.ts), including building a house from a
// sketch. The backend's plan checker is stood in for by one that passes plans through.
import { test } from "node:test";
import assert from "node:assert/strict";
import { withInnerWall, insideRoom, freeAddress, removeGroup } from "../src/lib/edit.ts";
import { History } from "../src/lib/mcp/history.ts";
import { definitions, runTool } from "../src/lib/mcp/run.ts";
import { problems } from "../src/lib/mcp/schema.ts";
import { check, type Context } from "../src/lib/mcp/tools.ts";
import type { Show } from "../src/lib/types.ts";
import { clubRig, planProblems } from "./rig.ts";

function session(show: Show, more: Partial<Context> = {}) {
  const history = new History();
  const ctx = (): Context => ({
    project: "Test", playing: null, edits: history.edits.map((e) => e.label), undo: () => history.undo(show)?.label ?? null, newProject: async () => {},
    async invoke<T>(cmd: string, a: any) {
      if (cmd === "design_check") return { plan: { title: "", summary: "", sensitivity: null, bands: [], palettes: [], routes: [], presets: [], controls: [], ...a.plan }, warnings: [] } as T;
      if (cmd === "get_fixture_library") return [] as T;
      throw new Error(`unexpected ${cmd}`);
    }, ...more,
  });
  const run = (name: string, args: unknown = {}) => runTool(name, args, () => show, history, ctx());
  return {
    show, history, ctx,
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    async ok(name: string, args: unknown = {}): Promise<any> { const { reply } = await run(name, args); assert.equal(reply.error, false, `${name}: ${reply.text}`); return JSON.parse(reply.text); },
    async no(name: string, args: unknown, why: RegExp) {
      const before = JSON.stringify(show);
      const { reply } = await run(name, args);
      assert.equal(reply.error, true, `${name} should refuse`);
      assert.match(reply.text, why);
      assert.equal(JSON.stringify(show), before, `${name} changed the show though it refused`);
    },
  };
}
const empty = () => { const s = clubRig(); Object.assign(s, { rooms: [], fixtures: [], groups: [], routes: [], presets: [], controls: [], active_room: null, outputs: [{ id: "out", name: "Node", ip: "2.0.0.10", net: 0, subnet: 0, universe: 0, enabled: false }] }); return s; };
const PAR7 = { manufacturer: "Betopper", model: "LPC018", kind: "par", channels: ["Dimmer:intensity", "Red:color", "Green:color", "Blue:color", "Strobe:strobe", "Macro:mode", "Macro speed:speed"].map((c) => ({ name: c.split(":")[0], type: c.split(":")[1] })) };

test("a sketch of a house becomes a whole show", async () => {
  const s = session(empty());
  const rooms = await s.ok("add_rooms", { rooms: [{ name: "House", width: 12.19, depth: 7.62, ceiling: 2.44,
    inner_walls: [[[3.17, 0], [3.17, 3.05]], [[0, 3.05], [2.2, 3.05]], [[6.1, 0], [6.1, 3.69]], [[6.1, 7.62], [6.1, 5.49]]],
    focus_points: [{ name: "Dance floor", x: 3.05, y: 5.33 }, { name: "Pool room", x: 9.14, y: 5.64, radius: 1.6 }] }] });
  assert.match(rooms.rooms[0].drawing, /#.*a = Dance floor/s);
  await s.ok("add_fixture_type", { define: PAR7 });
  const dance = await s.ok("add_fixtures", { type: "Betopper LPC018", room: "House", group: "Dance floor", fixtures: [
    { name: "Par 1", x: 0.6, y: 3.65, height: 0.1, tilt: 70, facing: 225 }, { name: "Par 2", x: 5.9, y: 3.9, height: 0.1, tilt: 70 },
    { name: "Par 3", x: 5.5, y: 7.02, height: 0.1, aim_at: "Dance floor" }, { name: "Par 4", x: 0.6, y: 7.02, height: 0.1 }] });
  assert.deepEqual(dance.fixtures.map((f: any) => f.address), [1, 8, 15, 22]);
  await s.ok("add_fixtures", { type: "LPC018", room: "House", group: "Pool", fixtures: [{ name: "Par 5", x: 11.1, y: 0.5 }, { name: "Par 6", x: 6.7, y: 7 }] });
  await s.ok("tune_detection", { genre: "house" });
  await s.ok("save_palette", { name: "Green and gold", colors: ["#00ff40", "#ffc000"] });
  const names = ["Warm-up", "Build", "Drop", "Breakdown"], parts = ["groove", "build", "drop", "breakdown"];
  for (const [i, name] of names.entries()) await s.ok("save_scene", { name, sections: [parts[i]], blocks: [
    { block: i === 2 ? "colour_hits" : "wave", target: "Dance floor", palette: "Green and gold", speed: i === 2 ? "fast" : "slow" }, { block: "colour_bar", target: "Pool" }, { block: "follow", target: "Pool", sound: "energy" }] });
  assert.deepEqual(check(s.show).problems, []);
  assert.deepEqual(planProblems({ ...s.show, routes: [], presets: [] }, { bands: [], palettes: [], controls: [], routes: s.show.routes, presets: s.show.presets } as any), []);
  assert.equal(s.show.routes.length, 12);
  assert.ok(s.show.routes.every((r) => !r.enabled), "nothing plays by itself");
  assert.equal(s.show.outputs[0].enabled, false);
  while (s.history.edits.length) await s.ok("undo");
  assert.deepEqual(JSON.parse(JSON.stringify(s.show)), JSON.parse(JSON.stringify(empty())), "undoing it all leaves what was there");
});

test("inner walls are drawn out and back, from a wall that exists", () => {
  const box: [number, number][] = [[0, 0], [6, 0], [6, 4], [0, 4]];
  assert.deepEqual(withInnerWall(box, [[3, 0], [3, 2]]), [[0, 0], [3, 0], [3, 2], [3, 0], [6, 0], [6, 4], [0, 4]]);
  assert.deepEqual(withInnerWall(box, [[3, 0.1], [3, 2], [4, 2]]), [[0, 0], [3, 0], [3, 2], [4, 2], [3, 2], [3, 0], [6, 0], [6, 4], [0, 4]], "snaps to the wall, and can turn");
  assert.deepEqual(withInnerWall(box, [[0, 4], [1, 3]]), [[0, 0], [6, 0], [6, 4], [0, 4], [1, 3], [0, 4]], "from a corner");
  assert.equal(withInnerWall(box, [[3, 1], [3, 2]]), null);
  const walls = withInnerWall(box, [[3, 0], [3, 2]])!;
  assert.ok(insideRoom(walls, 1, 1) && insideRoom(walls, 5, 1) && !insideRoom(walls, 7, 1));
});

test("wrong calls say what's wrong and change nothing", async () => {
  const s = session(clubRig());
  await s.no("add_rooms", { rooms: [{ name: "X", width: "6" }] }, /arguments\.rooms\[0\]\.width must be a number, not string/);
  await s.no("add_rooms", { rooms: [{ name: "Y", width: 5, depth: 5 }, { name: "X", width: 6 }] }, /both width and depth/);
  await s.no("add_rooms", { rooms: [{ name: "main", width: 5, depth: 5 }] }, /already a room/);
  await s.no("get_show", { extra: 1 }, /extra isn't known/);
  await s.no("save_scene", { name: "X", blocks: [{ block: "wave", target: "Laser" }] }, /can't drive the group Laser/);
  await s.no("save_scene", { name: "X", blocks: [{ block: "flash", sound: "energy" }] }, /can't use the sound "energy"/);
  await s.no("remove", { items: [{ kind: "group", item: "Front" }, { kind: "group", item: "Nope" }] }, /no group "Nope"/);
  await s.no("nope", {}, /no tool/);
  await s.no("add_fixture_type", { define: { ...PAR7, channels: [{ name: "Mode", type: "mode", ranges: [{ from: 0, to: 100, label: "a" }, { from: 100, to: 255, label: "b" }] }] } }, /overlap/);
});

test("addresses never overlap", async () => {
  const s = session(empty());
  await s.ok("add_rooms", { rooms: [{ name: "R", width: 5, depth: 5 }] });
  await s.ok("add_fixture_type", { define: PAR7 });
  const at = (name: string, address?: number) => ({ type: "LPC018", room: "R", fixtures: [{ name, x: 1, y: 1, ...(address ? { address } : {}) }] });
  await s.ok("add_fixtures", at("A", 10));
  await s.no("add_fixtures", at("B", 16), /overlaps A/);
  await s.no("add_fixtures", at("B", 510), /runs past 512/);
  await s.ok("add_fixtures", at("C", 506));
  assert.equal(freeAddress(s.show, "out", 7), 1, "the end is full, so the first gap");
  assert.equal(freeAddress(s.show, "out", 10), 17);
  await s.no("update_fixtures", { fixtures: [{ fixture: "C", address: 12 }] }, /overlaps A/);
  await s.no("add_fixtures", { type: "LPC018", room: "R", fixtures: [{ name: "Far", x: 9, y: 1 }] }, /outside R/);
});

test("safety limits can only get tighter, and hold a fixture in place", async () => {
  const rig = clubRig();
  rig.outputs = [{ id: "out", name: "Live", ip: "10.0.0.2", net: 0, subnet: 0, universe: 0, enabled: true }];
  const s = session(rig), laser = rig.fixtures.find((f) => f.id === "laser")!;
  const [a, b] = rig.profiles.find((p) => p.id === laser.profile_id)!.modes[0].channels;
  const limit = (l: object) => ({ fixture: "laser", limits: [l] });
  await s.ok("set_limits", limit({ channel: a, min: 10, max: 100 }));
  await s.ok("set_limits", limit({ channel: a, max: 80, hold_ms: 500 }));
  assert.deepEqual(s.show.fixtures.find((f) => f.id === "laser")!.limits[a], { lock: null, range: [10, 80], require_tags: [], min_hold_ms: 500 });
  await s.no("set_limits", limit({ channel: a, max: 90 }), /loosen/);
  await s.no("set_limits", limit({ channel: a, lock: 200 }), /loosen/);
  await s.no("set_limits", limit({ channel: a, hold_ms: 0 }), /loosen/);
  await s.ok("set_limits", limit({ channel: b, lock: 50 }));
  await s.no("set_limits", limit({ channel: b, lock: 51 }), /loosen/);
  await s.no("remove", { items: [{ kind: "fixture", item: "laser" }] }, /only possible in LightDeck/);
  await s.no("update_fixtures", { fixtures: [{ fixture: "laser", address: 300 }] }, /only possible in LightDeck/);
  await s.ok("update_fixtures", { fixtures: [{ fixture: "laser", name: "Big laser" }] });
  await s.no("save_output", { output: "Live", ip: "10.0.0.3" }, /only the user/);
  await s.no("save_output", { name: "New", enabled: true }, /enabled isn't known/);
  assert.equal((await s.ok("save_output", { name: "New" })).enabled, false);
});

test("undo keeps live switches, and won't take the user's own changes with it", async () => {
  const s = session(clubRig());
  await s.ok("save_scene", { name: "One", blocks: [{ block: "wave" }] });
  await s.ok("save_scene", { name: "Two", blocks: [{ block: "sparkle" }] });
  const one = s.show.routes[0];
  one.enabled = true; // the user plays scene One
  await s.ok("undo");
  assert.deepEqual(s.show.presets.map((p) => p.name), ["One"]);
  assert.equal(s.show.routes[0].enabled, true, "still playing");
  s.show.routes[0].name = "Mine now";
  await s.no("undo", {}, /changed in LightDeck since/);
  assert.equal(s.history.undo(s.show, true)?.label, "Added the scene One");
  await s.no("undo", {}, /nothing to undo/);
});

test("a change made in the app during a call wins", async () => {
  const rig = clubRig();
  const s = session(rig, { async invoke<T>(_cmd: string, a: any) {
    rig.routes.push({ id: "by-hand" } as any); // while the plan is being checked
    return { plan: { title: "", summary: "", sensitivity: null, bands: [], palettes: [], presets: [], controls: [], ...a.plan }, warnings: [] } as T;
  } });
  const route = { id: "r", name: "R", group: "G", rooms: [], groups: [], fixtures: [], source: "kick", channel: "@intensity", action: { type: "flash" } };
  const { reply } = await runTool("apply_design", { plan: { routes: [route] } }, () => rig, s.history, s.ctx());
  assert.match(reply.text, /at the same moment/);
  assert.deepEqual(rig.routes.map((r) => r.id), ["by-hand"]);
});

test("editing a scene keeps the routes of blocks that stay; the playing scene can't be removed", async () => {
  const rig = clubRig(), s = session(rig);
  const made = await s.ok("save_scene", { name: "S", blocks: [{ block: "wave", target: "Front" }, { block: "flash", target: "Back" }] });
  const flash = rig.routes.find((r) => r.name.startsWith("Flash"))!.id;
  await s.ok("save_scene", { scene: "S", blocks: [{ block: "flash", target: "Back", speed: "fast" }] });
  assert.deepEqual(rig.routes.map((r) => r.id), [flash]);
  const live = session(rig, { playing: made.id });
  await live.no("remove", { items: [{ kind: "scene", item: "S" }] }, /playing now/);
});

test("effects in another room centre on that room's focus point", async () => {
  const rig = clubRig({ groups: false });
  rig.groups = [{ id: "g1", name: "Here", color: "#fff", fixtures: ["par1", "par2"] }, { id: "g2", name: "There", color: "#fff", fixtures: ["par3", "par4"] }];
  rig.rooms.push({ id: "two", name: "Two", walls: [], ceiling_m: 3, focus: [{ id: "bar", name: "Bar", x: 1, y: 1, z: 1, radius: 2, color: "#fff" }] });
  for (const f of rig.fixtures) if (["par3", "par4"].includes(f.id)) f.room_id = "two";
  const s = session(rig);
  await s.ok("save_scene", { name: "S", blocks: [{ block: "colour_hits", target: "Here" }, { block: "colour_hits", target: "There" }] });
  assert.deepEqual(rig.routes.map((r) => r.focus), ["floor", "bar"]);
});

test("a route that loses its only group doesn't start driving everything", () => {
  const rig = clubRig();
  rig.routes = [{ id: "r", groups: ["g-front"], fixtures: [], rooms: [] }, { id: "q", groups: ["g-front", "g-back"], fixtures: [], rooms: [] }] as any;
  removeGroup(rig, "g-front");
  assert.deepEqual(rig.routes.map((r) => r.groups), [["g-front"], ["g-back"]]);
});

test("nothing secret is in an answer", async () => {
  const rig = clubRig();
  rig.zigbee = { ...rig.zigbee, password: "hunter2", username: "mqtt-user" };
  const s = session(rig);
  for (const t of ["get_show", "list_building_blocks", "check_show"]) assert.doesNotMatch(JSON.stringify(await s.ok(t)), /hunter2|mqtt-user/);
});

test("tools are described the way MCP wants", () => {
  const defs = definitions();
  assert.equal(new Set(defs.map((d) => d.name)).size, defs.length);
  for (const d of defs) {
    assert.match(d.name, /^[a-z_]+$/);
    assert.equal(d.inputSchema.type, "object");
    assert.deepEqual((d.inputSchema.required ?? []).filter((k) => !d.inputSchema.properties?.[k]), []);
  }
  assert.deepEqual(problems({ type: "integer", maximum: 5 }, 1.5), ["arguments must be an integer, not 1.5"]);
});

test("the autopilot is set up from tags, timing and rules", async () => {
  const rig = clubRig(), s = session(rig);
  await s.ok("save_scene", { name: "Peak", blocks: [{ block: "flash" }] });
  rig.autopilot = { min_bars: 8, max_bars: 32, drop_bars: 2, pause_s: 60, phrase_bars: 8, before_drop: 0.4, energy: 3 };
  const r = await s.ok("set_autopilot", { scenes: [{ scene: "Peak", sections: ["drop", "build"] }], min_bars: 4, drop_bars: 1, phrase_bars: "16", rules: { breakdown: { strobe: false, brightness: 0.6 } } });
  assert.deepEqual(rig.presets[0].sections, ["build", "drop"]);
  assert.deepEqual([r.settings.min_bars, r.settings.phrase_bars, r.settings.max_bars, r.settings.energy], [4, 16, 32, 3]);
  assert.deepEqual(rig.autopilot!.rules, { breakdown: { brightness: 0.6, strobe: false, fog: true } });
  await s.ok("set_autopilot", { rules: { breakdown: { strobe: true, brightness: 1 } } });
  assert.deepEqual(rig.autopilot!.rules, {}, "a rule that allows everything is no rule");
  await s.no("set_autopilot", { drop_bars: 9 }, /can't be more than min_bars \(4\)/);
  await s.no("set_autopilot", { max_bars: 2 }, /can't be less/);
  await s.no("set_autopilot", { energy: 4 }, /energy isn't known/);
  await s.no("set_autopilot", { scenes: [{ scene: "Nope", sections: [] }] }, /no scene/);
});

test("retagging a fixture type can't undo its safety", async () => {
  const rig = clubRig(), s = session(rig), laser = rig.fixtures.find((f) => f.id === "laser")!, p = rig.profiles.find((x) => x.id === laser.profile_id)!;
  p.channels = [{ key: "mode", name: "Mode", group: "mode", default: 0, values: [], capabilities: [{ min: 0, max: 9, label: "Off", color: null, tags: ["off"] }, { min: 100, max: 255, label: "Auto", color: null, tags: ["blocked", "x"] }] }];
  const ranges = (...r: object[]) => ({ fixture_type: p.id, channels: [{ channel: "Mode", ranges: r }] });
  await s.ok("tag_fixture_type", ranges({ from: 100, to: 255, label: "Sound", tags: ["dynamic"] }, { from: 10, to: 99, label: "DMX", tags: ["safe"] }));
  const caps = () => rig.profiles.find((x) => x.id === p.id)!.channels[0].capabilities;
  assert.deepEqual(caps().map((c) => [c.min, c.label, c.tags]), [[0, "Off", ["off"]], [10, "DMX", ["safe"]], [100, "Sound", ["dynamic", "blocked"]]]);
  await s.no("tag_fixture_type", ranges({ from: 50, to: 120, tags: [] }), /overlaps the range 10-99/);
  rig.fixtures.find((f) => f.id === "laser")!.limits = { mode: { lock: null, range: null, require_tags: ["safe"], min_hold_ms: 0 } };
  await s.no("tag_fixture_type", ranges({ from: 100, to: 255, tags: ["safe"] }), /only the user can add that tag/);
  await s.no("tag_fixture_type", { fixture_type: p.id, channels: [{ channel: "mode", type: "speed" }] }, /only the user can change what Mode does/);
});

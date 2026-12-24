import assert from "node:assert/strict";
import test from "node:test";
import { coveredBy, moveRoute, routeNote, type NoteContext, type RigLookup } from "../src/lib/routes.ts";
import type { Fixture } from "../src/lib/types.ts";
import { route, show } from "./fixtures.ts";

const ids = (rs: { id: string }[]) => rs.map((r) => r.id).join("");
const abcd = () => ["a", "b", "c", "d"].map((id) => route(id, id, ""));

test("a route lands right beside the one it's dropped on", () => {
  assert.equal(ids(moveRoute(abcd(), "a", "c", true)), "bcad");
  assert.equal(ids(moveRoute(abcd(), "a", "c", false)), "bacd");
  assert.equal(ids(moveRoute(abcd(), "d", "a", false)), "dabc");
  assert.equal(ids(moveRoute(abcd(), "b", "b", true)), "abcd");
  assert.equal(ids(moveRoute(abcd(), "b", "gone", true)), "abcd");
});

const s = show();
const rig: RigLookup = {
  fixtures: (r) => s.fixtures.filter((f: Fixture) => r.groups.some((g) => s.groups.find((x) => x.id === g)!.fixtures.includes(f.id))),
  channels: () => [{ key: "dim", group: "intensity" }, { key: "red", group: "color" }],
};
const palette = (brightness: number) => ({ type: "palette", palette: "", mode: "all", fade_ms: 0, brightness }) as const;

test("a route is covered only when a later one sets all its channels", () => {
  const flash = route("flash", "", "");
  assert.deepEqual(coveredBy([flash, route("wash", "", "", { action: palette(255) })], rig), { flash: "wash" });
  assert.deepEqual(coveredBy([route("wash", "", "", { action: palette(255) }), flash], rig), {}, "colour still shows under a flash");
  assert.deepEqual(coveredBy([flash, route("wash", "", "", { action: palette(0) })], rig), {}, "a palette that leaves brightness alone");
  assert.deepEqual(coveredBy([route("both", "", "", { groups: ["front", "back"] }), flash], rig), {}, "the back still shows");
  const strobe = route("s", "", "", { action: { type: "strobe", rate: "4", hz: 10, duty: 0.3, burst_ms: 100, threshold: 0.5 } });
  assert.deepEqual(coveredBy([flash, strobe], rig), {}, "a strobe only covers it during bursts");
  const switcher = route("sw", "", "", { switches: [{ route: "flash", to: "on", beats: 0 }] });
  assert.deepEqual(coveredBy([switcher, flash], rig), {}, "it still switches routes");
});

test("the note says why a route isn't showing", () => {
  const c: NoteContext = { missing: false, silenced: "", plays: [], section: "Groove", held: 0, fixtures: 2, coveredBy: "" };
  const say = (st: object, more: Partial<NoteContext> = {}) => routeNote({ fires: 0, why: "", wait_ms: 0, ...st }, { ...c, ...more }).text;
  assert.equal(say({}), "");
  assert.equal(say({ why: "off" }, { held: 2 }), "");
  assert.equal(say({ why: "section" }, { plays: ["Build", "Drop"] }), "waits for Build or Drop");
  assert.equal(say({ why: "strobe" }), "no strobe in Groove");
  assert.equal(say({}, { held: 1 }), "1 of 2 held by hand");
  assert.equal(say({ wait_ms: 31_200 }), "cooling down 32 s");
  assert.equal(say({ wait_ms: 300 }), "", "short cooldowns would only flicker");
  assert.equal(routeNote(undefined, c).text, "", "before the engine has reported");
});

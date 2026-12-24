import { test } from "node:test";
import assert from "node:assert/strict";
import { newScene, pruneScene, routeState, sceneSummary, setRoutes } from "../src/lib/scenes.ts";
import { route, show } from "./fixtures.ts";

function rig() {
  const s = show();
  s.routes = [route("a1", "A1", "Drop", { enabled: true }), route("a2", "A2", "Drop"), route("b1", "B1", "Chill"), route("u1", "U1", "  ")];
  return s;
}

test("a scene turns a route on or off, or leaves it alone", () => {
  const s = rig(), p = newScene(s, "p");
  assert.equal(routeState(p, "a1"), "leave");
  setRoutes(p, ["a1", "a2"], "on");
  setRoutes(p, ["a2", "b1"], "off");
  assert.deepEqual(p.routes, { a1: true, a2: false, b1: false });
  assert.deepEqual(sceneSummary(p, s.routes), { on: 1, off: 2 });
  setRoutes(p, ["a1"], "leave");
  assert.equal(routeState(p, "a1"), "leave");
  s.routes = s.routes.filter((r) => r.id !== "a2");
  assert.deepEqual(sceneSummary(p, s.routes), { on: 0, off: 1 }, "summary ignores routes that are gone");
  pruneScene(p, s.routes);
  assert.deepEqual(p.routes, { b1: false });
});

test("new scenes are named and coloured", () => {
  const s = rig();
  assert.equal(newScene(s, "x").name, "Scene 2", "the show already has one preset");
  assert.equal(newScene(s, "x", "  Drop ").name, "Drop");
  assert.match(newScene(s, "x").color, /^#[0-9a-f]{6}$/);
});

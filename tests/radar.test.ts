import { test } from "node:test";
import assert from "node:assert/strict";
import { angleOf, arc, dragRange, hzOf, point, polar, R_IN, R_OUT, reach, ringRadius, setRing, spokes, upcoming } from "../src/lib/radar.ts";
import { BAND_PRESETS, type BandDef } from "../src/lib/types.ts";

const kick = (over: Partial<BandDef> = {}): BandDef => ({ ...structuredClone(BAND_PRESETS.find((b) => b.name === "Kick")!), id: "kick", ...over });

test("frequencies go around and come back", () => {
  for (const hz of [20, 50, 440, 1000, 20000]) assert.ok(Math.abs(hzOf(angleOf(hz)) - hz) < hz * 0.001);
  assert.ok(angleOf(100) < angleOf(1000));
  for (const deg of [-150, -90, 0, 45, 159]) {
    const p = polar(...point(deg, 120));
    assert.ok(Math.abs(p.deg - deg) < 1e-6 && Math.abs(p.r - 120) < 1e-6);
  }
});

test("a band reaches the ring exactly at its threshold", () => {
  for (const b of [kick(), kick({ sensitivity: 0.9 }), kick({ detect: "level", level_threshold: 0.4 })]) {
    assert.ok(Math.abs(reach(b, 0.3, 0.3) - ringRadius(b)) < 1e-9);
    assert.ok(reach(b, 0.1, 0.3) < ringRadius(b));
    assert.equal(reach(b, 99, 0.3), R_OUT);
    assert.equal(reach(b, 0, 0), R_IN);
  }
});

test("dragging the ring sets the sensitivity or the level line", () => {
  for (const b of [kick(), kick({ detect: "level", level_threshold: 0.4 })]) {
    const r = ringRadius(b) - 20;
    setRing(b, r);
    assert.ok(Math.abs(ringRadius(b) - r) < 1);
  }
  const b = kick();
  setRing(b, R_OUT); assert.equal(b.sensitivity, 0);
  setRing(b, 0); assert.equal(b.sensitivity, 1);
});

test("ranges stay in the spectrum and never flip", () => {
  assert.deepEqual(dragRange("move", { lo: 35, hi: 150 }, 0), { lo: 35, hi: 150 });
  assert.equal(dragRange("move", { lo: 35, hi: 150 }, -500).lo, 20);
  assert.equal(dragRange("move", { lo: 6000, hi: 16000 }, 500).hi, 20000);
  const r = dragRange("lo", { lo: 35, hi: 150 }, 500);
  assert.ok(r.lo < r.hi && r.hi === 150);
  assert.ok(dragRange("hi", { lo: 35, hi: 150 }, -500).hi > 35);
});

test("expected hits count down, across the bar line", () => {
  const four = Array.from({ length: 16 }, (_, i) => (i % 4 === 0 ? 0.9 : 0.1));
  assert.deepEqual(upcoming(four, 3.5).map((e) => [e.slot, e.beats]), [[16, 0.5], [20, 1.5]]);
  assert.equal(upcoming(four, 4)[0].beats, 0);
  assert.deepEqual(upcoming([], 1), []);
  assert.deepEqual(upcoming(Array(16).fill(0.3), 1), [], "unlikely hits aren't shown");
});

test("paths are drawn only where there's something to draw", () => {
  assert.equal(spokes([0, 0]), "");
  assert.match(spokes([0, 1]), /^M[\d.]+,[\d.]+L[\d.]+,[\d.]+$/);
  assert.match(arc(-100, 100, 50), / 0 1 1 /, "long way round");
});

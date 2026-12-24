import assert from "node:assert/strict";
import test from "node:test";
import { settle, usable } from "../src/lib/numbers.ts";

const byte = { min: "0", max: "255", step: "" };

test("a half-typed or impossible number isn't used", () => {
  for (const raw of ["", " ", "300", "-5", "1.5", "abc"]) assert.equal(usable(raw, byte), false, raw);
  for (const raw of ["0", "128", "255"]) assert.equal(usable(raw, byte), true, raw);
  assert.equal(usable("4", { min: "20", max: "20000", step: "" }), false); // on the way to 45
});

test("when you're done, the nearest allowed number is kept", () => {
  assert.equal(settle("", "40", byte), "40");
  assert.equal(settle("300", "40", byte), "255");
  assert.equal(settle("-5", "40", byte), "0");
  assert.equal(settle("1.5", "40", byte), "2");
  assert.equal(settle("99999999999", "0", { min: "0", max: "", step: "50" }), "1000000000");
});

test("decimals are kept where the box allows them", () => {
  assert.equal(settle("0.3", "1", { min: "0.05", max: "60", step: "any" }), "0.3");
  assert.equal(settle("-1.25", "0", { min: "", max: "", step: "0.1" }), "-1.25");
});

// Geometry for the radar: frequency runs clockwise around a circle, like a gauge, with a
// gap at the bottom. Loudness runs outwards. Angles are degrees clockwise from the top.
import { SPEC_HI, SPEC_LO, type BandDef } from "./types";

export const SIZE = 560;
const C = SIZE / 2;
/** Inner edge of the plot, and the outermost a band's fill can reach. */
export const R_IN = 78, R_OUT = 218;
/** Expected hits start here and move in to the trigger ring. */
export const R_AHEAD = 264;
const START = -160, SWEEP = 320;
const OCTAVES = Math.log(SPEC_HI / SPEC_LO);
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));

export const angleOf = (hz: number) => START + (SWEEP * Math.log(clamp(hz, SPEC_LO, SPEC_HI) / SPEC_LO)) / OCTAVES;
export const hzOf = (deg: number) => SPEC_LO * Math.exp((clamp(deg - START, 0, SWEEP) / SWEEP) * OCTAVES);

export function point(deg: number, r: number): [number, number] {
  const a = (deg * Math.PI) / 180;
  return [C + r * Math.sin(a), C - r * Math.cos(a)];
}
/** Angle (-180..180 from the top) and distance from the centre of a point. */
export function polar(x: number, y: number): { deg: number; r: number } {
  return { deg: (Math.atan2(x - C, C - y) * 180) / Math.PI, r: Math.hypot(x - C, y - C) };
}
const xy = (deg: number, r: number) => point(deg, r).map((v) => v.toFixed(1)).join(",");

export function arc(d0: number, d1: number, r: number): string {
  return `M${xy(d0, r)}A${r},${r} 0 ${d1 - d0 > 180 ? 1 : 0} 1 ${xy(d1, r)}`;
}
export function wedge(d0: number, d1: number, r0: number, r1: number): string {
  const big = d1 - d0 > 180 ? 1 : 0;
  return `M${xy(d0, r1)}A${r1},${r1} 0 ${big} 1 ${xy(d1, r1)}L${xy(d1, r0)}A${r0},${r0} 0 ${big} 0 ${xy(d0, r0)}Z`;
}
/** The spectrum as spokes, one path. */
export function spokes(bins: number[]): string {
  return bins.map((v, i) => {
    const d = START + (SWEEP * (i + 0.5)) / bins.length;
    return v > 0.01 ? `M${xy(d, R_IN)}L${xy(d, R_IN + clamp(v, 0, 1) * (R_OUT - R_IN))}` : "";
  }).join("");
}

// ---------- the trigger ring ----------
// Further out is harder to reach: a lower sensitivity, or a higher level line.
const RING_LO = 0.3, RING_HI = 0.85;
const span = R_OUT - R_IN;

export function ringRadius(b: BandDef): number {
  const v = b.detect === "level" ? b.level_threshold : RING_LO + (1 - b.sensitivity) * (RING_HI - RING_LO);
  return R_IN + span * clamp(v, 0, 1);
}
/** Put the ring at this radius: sets the band's sensitivity or level line. */
export function setRing(b: BandDef, r: number) {
  const v = (r - R_IN) / span, round = (x: number) => Math.round(x * 100) / 100;
  if (b.detect === "level") b.level_threshold = round(clamp(v, 0.05, 1));
  else b.sensitivity = round(1 - clamp((v - RING_LO) / (RING_HI - RING_LO), 0, 1));
}
/** How far out the detector reaches: on the ring exactly when it's at the trigger threshold. */
export function reach(b: BandDef, value: number, threshold: number): number {
  const ring = ringRadius(b);
  return threshold > 0 ? clamp(R_IN + (ring - R_IN) * (value / threshold), R_IN, R_OUT) : R_IN;
}

// ---------- expected hits ----------
export const LOOKAHEAD = 2;
/** Chance from which a hit is expected (as in rhythm.rs). */
export const EXPECTED = 0.5;
export interface Expected { slot: number; beats: number; chance: number }

/** Hits expected within the next beats, given the position in beats (a bar starts at each multiple of 4). */
export function upcoming(pattern: number[], pos: number, ahead = LOOKAHEAD): Expected[] {
  const out: Expected[] = [];
  if (pattern.length !== 16) return out;
  for (let slot = Math.ceil(pos * 4); slot / 4 <= pos + ahead; slot++) {
    const chance = pattern[slot % 16];
    if (chance >= EXPECTED) out.push({ slot, beats: slot / 4 - pos, chance });
  }
  return out;
}

/** Move a range to these edges, keeping it inside the spectrum and at least a little wide. */
export function dragRange(mode: "lo" | "hi" | "move", from: { lo: number; hi: number }, turned: number): { lo: number; hi: number } {
  let lo = angleOf(from.lo), hi = angleOf(from.hi);
  const end = START + SWEEP, gap = (SWEEP * Math.log(1.05)) / OCTAVES;
  if (mode === "lo") lo = clamp(lo + turned, START, hi - gap);
  else if (mode === "hi") hi = clamp(hi + turned, lo + gap, end);
  else {
    const by = clamp(turned, START - lo, end - hi);
    lo += by; hi += by;
  }
  return { lo: Math.round(hzOf(lo)), hi: Math.round(hzOf(hi)) };
}

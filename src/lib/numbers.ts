// Keeps number boxes usable: a cleared or out-of-range box must never reach the show,
// because the engine refuses a show with a value it can't hold, and nothing would save.

export interface NumberRules { min: string; max: string; step: string }

/** Far more than any box needs, and still fits the engine's whole numbers. */
const BIGGEST = 1_000_000_000;

function limits(r: NumberRules) {
  const min = r.min === "" ? -BIGGEST : +r.min;
  const max = r.max === "" ? BIGGEST : +r.max;
  // No step means whole numbers, as in HTML. "any" allows decimals.
  const whole = r.step !== "any" && Number.isInteger(+(r.step || 1));
  return { min, max, whole };
}

/** Can what's typed so far be used as it is? */
export function usable(raw: string, r: NumberRules): boolean {
  if (raw.trim() === "") return false;
  const { min, max, whole } = limits(r);
  const n = +raw;
  return Number.isFinite(n) && n >= min && n <= max && (!whole || Number.isInteger(n));
}

/** What the box should hold once you're done typing: the nearest allowed value, or what it was if it's empty. */
export function settle(raw: string, last: string, r: NumberRules): string {
  if (usable(raw, r)) return raw;
  const n = raw.trim() === "" ? NaN : +raw;
  if (!Number.isFinite(n)) return last;
  const { min, max, whole } = limits(r);
  return String(Math.max(min, Math.min(max, whole ? Math.round(n) : n)));
}

/** Guard every number box in the app. Runs before the boxes' own handlers. */
export function guardNumberInputs(root: Window): () => void {
  const last = new WeakMap<HTMLInputElement, string>();
  const box = (e: Event) => (e.target instanceof HTMLInputElement && e.target.type === "number" ? e.target : null);
  const onFocus = (e: Event) => { const el = box(e); if (el) last.set(el, el.value); };
  const onInput = (e: Event) => {
    const el = box(e);
    if (!el) return;
    if (usable(el.value, el)) last.set(el, el.value);
    else e.stopImmediatePropagation(); // keep the last good value while you're typing
  };
  const onDone = (e: Event) => {
    const el = box(e);
    if (!el || usable(el.value, el)) return;
    const v = settle(el.value, last.get(el) ?? "", el);
    if (v === "") return; // it was empty to begin with
    el.value = v;
    el.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const all: [string, (e: Event) => void][] = [["focusin", onFocus], ["input", onInput], ["change", onDone], ["focusout", onDone]];
  for (const [t, f] of all) root.addEventListener(t, f, true);
  return () => { for (const [t, f] of all) root.removeEventListener(t, f, true); };
}

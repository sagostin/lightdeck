/** Seconds as m:ss, or h:mm:ss for long mixes. */
export function clock(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs)) return "-:--";
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}

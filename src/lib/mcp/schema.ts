// The small part of JSON Schema the MCP tools use: enough to describe their arguments to an
// AI client, and to turn a wrong argument into a message it can act on.

export interface Schema {
  type?: "object" | "array" | "string" | "number" | "integer" | "boolean";
  description?: string;
  properties?: Record<string, Schema>;
  required?: string[];
  /** false = other keys are a mistake (the default for objects with properties); a schema = any key, each with this value. */
  additionalProperties?: boolean | Schema;
  items?: Schema;
  minItems?: number;
  maxItems?: number;
  enum?: string[];
  minimum?: number;
  maximum?: number;
  maxLength?: number;
  pattern?: string;
}

export const str = (description: string, more: Schema = {}): Schema => ({ type: "string", description, ...more });
export const num = (description: string, minimum?: number, maximum?: number): Schema =>
  ({ type: "number", description, ...(minimum === undefined ? {} : { minimum }), ...(maximum === undefined ? {} : { maximum }) });
export const int = (description: string, minimum?: number, maximum?: number): Schema => ({ ...num(description, minimum, maximum), type: "integer" });
export const bool = (description: string): Schema => ({ type: "boolean", description });
export const oneOf = (values: readonly string[], description: string): Schema => ({ type: "string", enum: [...values], description });
export const list = (items: Schema, description: string, more: Schema = {}): Schema => ({ type: "array", items, description, ...more });
export const obj = (properties: Record<string, Schema>, required: string[] = [], description?: string): Schema =>
  ({ type: "object", properties, required, additionalProperties: false, ...(description ? { description } : {}) });

const kindOf = (v: unknown) => (v === null ? "null" : Array.isArray(v) ? "array" : typeof v);

/** Everything wrong with a value, as readable problems; empty when it fits. */
export function problems(s: Schema, v: unknown, at = "arguments"): string[] {
  const kind = kindOf(v);
  if (s.type) {
    const ok = s.type === "integer" ? Number.isInteger(v) : s.type === "number" ? kind === "number" && Number.isFinite(v) : kind === s.type;
    if (!ok) return [`${at} must be ${/^[aio]/.test(s.type) ? "an" : "a"} ${s.type}, not ${kind === "number" && s.type === "integer" ? v : kind}`];
  }
  const out: string[] = [];
  if (typeof v === "string") {
    if (s.enum && !s.enum.includes(v)) out.push(`${at} must be one of ${s.enum.join(", ")}, not "${v}"`);
    if (s.maxLength !== undefined && v.length > s.maxLength) out.push(`${at} is longer than ${s.maxLength} characters`);
    if (s.pattern && !new RegExp(s.pattern).test(v)) out.push(`${at} doesn't have the right form (${s.description ?? s.pattern})`);
  } else if (typeof v === "number") {
    if (s.minimum !== undefined && v < s.minimum) out.push(`${at} must be at least ${s.minimum}, not ${v}`);
    if (s.maximum !== undefined && v > s.maximum) out.push(`${at} must be at most ${s.maximum}, not ${v}`);
  } else if (Array.isArray(v)) {
    if (s.minItems !== undefined && v.length < s.minItems) out.push(`${at} needs at least ${s.minItems} item${s.minItems === 1 ? "" : "s"}`);
    if (s.maxItems !== undefined && v.length > s.maxItems) out.push(`${at} takes at most ${s.maxItems} items`);
    if (s.items) v.forEach((x, i) => out.push(...problems(s.items!, x, `${at}[${i}]`)));
  } else if (kind === "object") {
    const o = v as Record<string, unknown>;
    for (const k of s.required ?? []) if (!Object.hasOwn(o, k)) out.push(`${at}.${k} is missing`);
    for (const [k, x] of Object.entries(o)) {
      const p = s.properties && Object.hasOwn(s.properties, k) ? s.properties[k] : undefined;
      if (p) out.push(...problems(p, x, `${at}.${k}`));
      else if (s.additionalProperties === false) out.push(`${at}.${k} isn't known (expected ${Object.keys(s.properties ?? {}).join(", ") || "nothing"})`);
      else if (typeof s.additionalProperties === "object") out.push(...problems(s.additionalProperties, x, `${at}.${k}`));
    }
  }
  return out;
}

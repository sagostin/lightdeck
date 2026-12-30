// Runs one tool call: check the arguments, work on a copy, make the result live, answer.
import type { Show } from "../types";
import { clone } from "../clone";
import { Conflict, History } from "./history";
import { problems } from "./schema";
import { TOOLS, ToolError, type Context } from "./tools";

export interface Reply { text: string; error: boolean }
export interface Done { reply: Reply; /** What changed, for the user. */ label: string | null }

/** `current` gives the live show; it's asked again after waiting, as a project can be opened meanwhile. */
export async function runTool(name: string, args: unknown, current: () => Show, history: History, ctx: Context): Promise<Done> {
  const no = (text: string): Done => ({ reply: { text, error: true }, label: null });
  const tool = TOOLS.find((t) => t.name === name);
  if (!tool) return no(`There's no tool "${name}"`);
  const wrong = problems(tool.input, args ?? {});
  if (wrong.length) return no(wrong.slice(0, 12).join("\n"));
  try {
    const live = current(), before = clone(live), draft = clone(before);
    const { label, data } = await tool.run(draft, clone(args ?? {}), ctx);
    if (!tool.reads && !tool.direct) {
      if (current() !== live) throw new Conflict("Another project was opened in LightDeck, so nothing was applied. Read the show again.");
      history.commit(live, before, draft, label ?? tool.title);
    }
    return { reply: { text: JSON.stringify(data), error: false }, label: tool.reads ? null : label ?? null };
  } catch (e) {
    if (e instanceof ToolError || e instanceof Conflict) return no(e.message);
    return no(`Something went wrong and nothing was changed: ${e instanceof Error ? e.message : String(e)}`);
  }
}

/** The tools as MCP describes them. */
export const definitions = () => TOOLS.map((t) => ({
  name: t.name, title: t.title, description: t.description, inputSchema: t.input,
  annotations: { readOnlyHint: !!t.reads, destructiveHint: !!t.destructive, openWorldHint: false },
}));

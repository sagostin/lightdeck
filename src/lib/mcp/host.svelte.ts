// The app's end of the MCP server (src-tauri/src/mcp.rs): takes tool calls, one at a time, and
// keeps what the AI screen shows about them.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { app, isDirty, newProject, toast } from "../store.svelte";
import { History } from "./history";
import { definitions, runTool } from "./run";
import { INSTRUCTIONS, ToolError, type Context } from "./tools";

export const mcp = $state({
  /** Edits made by clients since the project was opened, newest first. */
  log: [] as { text: string; at: number }[],
  /** The edit Undo would take back. */
  last: null as string | null,
});

const history = new History();
let epoch = 0;
function fresh() {
  if (epoch !== app.epoch) { epoch = app.epoch; history.clear(); mcp.log = []; }
}
const refresh = () => (mcp.last = history.edits.at(-1)?.label ?? null);

const context = (): Context => ({
  project: app.project.name,
  playing: app.scene,
  invoke: (cmd, args) => invoke(cmd, args),
  edits: history.edits.map((e) => e.label),
  undo: () => history.undo(app.show!)?.label ?? null,
  async newProject() {
    if (isDirty()) throw new ToolError(`"${app.project.name}" has unsaved changes. Ask the user to save it (Cmd+S) first.`);
    await invoke("project_backup"); // a working copy from before a restart may never have been saved
    await newProject();
    const show = app.show!;
    Object.assign(show, { rooms: [], fixtures: [], routes: [], active_room: null });
    app.savedJson = JSON.stringify(show);
  },
});

let queue: Promise<unknown> = Promise.resolve();

async function handle(id: number, tool: string, args: unknown) {
  fresh();
  const { reply, label } = app.show
    ? await runTool(tool, args, () => app.show!, history, context())
    : { reply: { text: "LightDeck is still starting", error: true }, label: null };
  fresh();
  if (label) {
    mcp.log = [{ text: label, at: Date.now() }, ...mcp.log].slice(0, 50);
    toast(`AI client: ${label}`);
  }
  refresh();
  await invoke("mcp_reply", { id, reply });
}

export async function startMcp() {
  await listen<{ id: number; tool: string; args: unknown }>("mcp_call", (e) => {
    const { id, tool, args } = e.payload;
    queue = queue.then(() => handle(id, tool, args)).catch((err) => console.error("MCP call failed", err));
  });
  await invoke("mcp_ready", { tools: definitions(), instructions: INSTRUCTIONS });
}

/** Undo from the screen. Returns false if later changes by hand would be lost too, unless `force`. */
export function undoLast(force = false): boolean {
  fresh();
  if (!app.show || (!force && history.changedSince(app.show))) return false;
  const e = history.undo(app.show, true);
  if (e) { mcp.log = [{ text: `You undid: ${e.label}`, at: Date.now() }, ...mcp.log]; toast(`Undid: ${e.label}`); }
  refresh();
  return true;
}
/** Is there an edit in the project that's open now? */
export const canUndo = () => mcp.last !== null && epoch === app.epoch;

// Development only: when the UI is opened in a normal browser (not inside Tauri),
// fake the backend so screens can be viewed and checked. Open http://localhost:1420
// while `npm run dev` or `npx tauri dev` is running. Add ?view=<screen> to jump to one,
// and ?demo for the demo show with a fake audio feed (see demo.ts).
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import sample from "./sample-show.json";
import { demoRecall, demoRelease, demoSteer, demoShow } from "./demo";
import { demoDesign } from "./demo-design";
import type { Show } from "../lib/types";

export function installMocks(demo = false) {
  mockWindows("main");
  let show = (demo ? demoShow(structuredClone(sample) as unknown as Show) : structuredClone(sample)) as unknown as Record<string, unknown>;
  const manual: Record<string, Record<string, number>> = {};
  let userControllers: unknown[] = [];
  let library: unknown[] = [];
  let mcp = { enabled: false, running: false, port: 47810, token: "0123456789abcdef", url: "http://127.0.0.1:47810/mcp", error: null };
  const quiet = () => ({ active: false, playing: false, tracks: [] as { name: string; duration: number }[], current: 0, position: 0, volume: 0.8, lights: false, error: null });
  let player = quiet();
  setInterval(() => { if (player.playing) player.position += 0.25; }, 250);
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "get_show": return show;
      case "save_show": show = a.show as Record<string, unknown>; return null;
      case "get_manual": return manual;
      case "set_manual": {
        const f = a.fixture as string, c = a.channel as string;
        if (a.value === null) delete manual[f]?.[c];
        else (manual[f] ??= {})[c] = a.value as number;
        return null;
      }
      case "clear_manual": {
        if (a.fixture) delete manual[a.fixture as string];
        else for (const k of Object.keys(manual)) delete manual[k];
        return null;
      }
      case "project_info": return { path: null, name: demo ? "Club night" : "Browser preview", recent: [] };
      case "control_state": return { routes: {}, bands: {}, blackout: false, master: 1, manual, active_presets: [], fired: null };
      case "list_audio_devices": return ["Mock input"];
      case "get_band_presets": return [];
      case "zigbee_status": return { enabled: false, mode: "usb", connected: false, bridge_online: null, error: null, state: "Off", coordinator: null, permit_join_until: 0, devices: [], sent_per_sec: 0, backlog: 0, last_send_error: null, log: [] };
      case "midi_status": return { enabled: true, available: demo ? ["APC mini mk2 Control"] : [], connected: demo ? ["APC mini mk2 Control"] : [], feedback: demo ? [["APC mini mk2 Control", "apc_mini_mk2"]] : [], error: null };
      case "get_fixture_library": return library;
      case "save_fixture_library": library = a.library as unknown[]; return null;
      case "fixture_export": return null;
      case "parse_fixture_file": {
        const v = JSON.parse(a.text as string);
        return v.format === "lightdeck-fixture" ? [v.profile] : v.format === "lightdeck-fixtures" ? v.profiles : [v];
      }
      case "get_controller_profiles": return userControllers;
      case "save_controller_profiles": userControllers = a.profiles as unknown[]; return null;
      case "mcp_status": return mcp;
      case "mcp_set": mcp = { ...mcp, enabled: a.enabled as boolean, running: a.enabled as boolean, port: a.port as number, url: `http://127.0.0.1:${a.port}/mcp` }; return mcp;
      case "design_check": return { plan: a.plan, warnings: [] };
      case "ai_design":
        return demo ? new Promise((r) => setTimeout(() => r(demoDesign()), 1200)) : Promise.reject("AI isn't available in the browser preview (try ?demo)");
      case "get_ai_settings": return { schema: "anthropic", base_url: "https://api.anthropic.com", api_key: demo ? "demo" : "", model: "claude-opus-5-5", auth: "x-api-key", extra_headers: {}, max_tokens: 16000 };
      case "zigbee_profiles": return [];
      case "rehearsal_status": return structuredClone(player);
      case "rehearsal_add":
        player.tracks.push({ name: "Opening track", duration: 372 }, { name: "A much longer title for the second track (extended mix)", duration: 4105 });
        return structuredClone(player);
      case "rehearsal_command": {
        const v = a.value as number;
        if (a.op === "play") Object.assign(player, { active: true, playing: true, current: v, position: 0 });
        else if (a.op === "pause" || a.op === "resume") player.playing = a.op === "resume";
        else if (a.op === "seek") player.position = v;
        else if (a.op === "volume") player.volume = v;
        else if (a.op === "lights") player.lights = v > 0;
        else if (a.op === "remove") player.tracks.splice(v, 1);
        if (a.op === "close" || !player.tracks.length) player = quiet();
        return null;
      }
      case "autopilot_status": return null; // the demo feed fills it in
      case "autopilot_set": return null;
      case "preset_apply": if (demo) demoRecall(a.preset as string); return null;
      case "preset_release": if (demo) demoRelease(a.preset as string); return null;
      case "autopilot_resume": return null;
      case "autopilot_do": if (demo) demoSteer(a.op as string); return null;
      case "autopilot_energy": return null; // the screen has set it already
      case "autopilot_force": return null; // the demo feed reads app.autopilot.forced
      case "ai_autopilot":
        return demo
          ? new Promise((r) => setTimeout(() => r({
            sections: { "pre-chill": ["breakdown"], "pre-peak": ["build", "drop"] },
            settings: { min_bars: 8, max_bars: 32, drop_bars: 1, pause_s: 45, phrase_bars: 8, before_drop: 0.4 },
            notes: "Chill carries the breakdowns; Peak time takes builds and drops, cutting in on the first bar of a drop.",
            warnings: [],
          }), 900))
          : Promise.reject("AI isn't available in the browser preview (try ?demo)");
      case "plugin:event|listen": return Math.floor(Math.random() * 1e6);
      default: return null;
    }
  });
}

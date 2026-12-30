# Architecture

LightDeck is a [Tauri 2](https://tauri.app) app. A Rust backend does everything timing-critical (audio analysis, the 40 fps engine, Art-Net, Zigbee pacing, MIDI). A Svelte 5 frontend edits the show and displays live state. A small Node.js helper runs the Zigbee coordinator for USB dongles.

```
┌──────────────── Svelte UI (src/) ────────────────┐
│ views/*  components/*  lib/store.svelte.ts        │
└──── invoke(commands) ▲ events: frame, control_state, midi
┌──────────────── Rust (src-tauri/src) ────────────┐
│ audio ──► features ──┐                            │
│ midi ──► control ────┤                            │
│                      ▼                            │
│ engine (40 fps): routes → manual → limits →       │
│   master/blocked/blackout → universes             │
│        │                         │                │
│     artnet (UDP)            zigbee (paced)        │
│                               │   ├─ MQTT         │
│                               │   └─ helper (stdio JSON)
└───────────────────────────────┼───────────────────┘
                     zigbee-helper/index.mjs (Node, zigbee-herdsman) ─► USB dongle
```

## Repository layout

| Path | What |
|---|---|
| `src/App.svelte` | Shell: sidebar, top bar (BPM, master, blackout), keyboard handling, autosave |
| `src/lib/store.svelte.ts` | Global state (`app`), save debouncing, project actions, target helpers, control-state sync |
| `src/lib/types.ts` | TypeScript mirror of the Rust model, plus presets and labels |
| `src/lib/genres.ts` | Genre presets: detection tuning and lighting-style notes |
| `src/lib/design.ts` | Design plan types, applying a plan to the show, preview text |
| `src/lib/scenes.ts` | Scene helpers: route states, and block scenes (rebuild, add, rename, delete) |
| `src/lib/autopilot.ts` | Sections, scene-tag coverage and guessing, applying AI autopilot suggestions |
| `src/lib/blocks.ts` | Scene building blocks: rig analysis, the block catalogue, building scenes of blocks into a plan |
| `src/lib/templates.ts` | Setup templates: fixed scene lists made of blocks |
| `src/lib/edit.ts` | Edits to rooms, patch and groups, shared by the screens and the MCP tools |
| `src/lib/mcp/` | The MCP tools (`tools.ts`), running a call on a copy of the show (`run.ts`), undo (`history.ts`), argument checks (`schema.ts`), and the link to the app (`host.svelte.ts`) |
| `src/lib/controllers.ts` | Built-in controller layouts, auto-mapping, learning profiles |
| `src/lib/library.ts` | Fixture library: comparing and merging fixture types and their looks |
| `src/lib/routes.ts` | Routes screen logic: moving routes in the run order, which routes a later one covers, and the note saying why a route isn't showing |
| `src/lib/numbers.ts` | Keeps empty or out-of-range number boxes from reaching the show |
| `src/lib/looks.ts` | Groups saved looks under the pattern each was made on |
| `src/lib/tempo.ts`, `radar.ts`, `rehearsal.ts` | Tempo commands, the radar's geometry, and the rehearsal player's commands |
| `src/lib/aim.ts` | Fixture aiming: where a beam lands and its footprint (mirrors `light_spot` in model.rs) |
| `src/lib/rig.ts` | Reading fixture capabilities without app state (shared by templates and auto-mapping) |
| `src/views/` | One file per screen: Live, Rooms, Patch, Library (fixture types), Routes, Scenes (with Designer as its add-scenes pane), Control, Audio, Outputs (Art-Net), Zigbee, AiSettings |
| `src/components/` | Shared UI: SceneDetail, SceneBlocks, ControllerSetup, RoomCanvas, SpectrumEditor, PatternBrowser, TargetPicker, ChannelSelect, Palette*, GroupsPanel, FileMenu, ConfirmButton, Tags, Meters |
| `src-tauri/src/model.rs` | The show format (serde), defaults, migrations |
| `src-tauri/src/engine.rs` | The frame loop, routes, effects, limits, target resolution |
| `src-tauri/src/audio.rs` | Input via `cpal`, FFT bands, onset and level detection |
| `src-tauri/src/punch.rs` | Kick detection that ignores bass notes |
| `src-tauri/src/rhythm.rs` | Learns which sixteenths each band hits, to expect the next |
| `src-tauri/src/beat.rs` | Beat clock: tempo and beat position from the onset envelope, tap tempo |
| `src-tauri/src/sections.rs` | Hears which part of a track is playing: breakdown, groove, build or drop |
| `src-tauri/src/fade.rs` | How long a scene takes to fade in, and how each kind of channel blends |
| `src-tauri/src/stage.rs` | What's playing: recalling scenes and presets, and going back when a held or toggled one is released |
| `src-tauri/src/control.rs` | MIDI/key/button → actions, presets, master |
| `src-tauri/src/midi.rs` | MIDI input and feedback output via `midir`, hot-plug, message parsing |
| `src-tauri/src/feedback.rs` | Pad-light styles per controller: palette mapping, message encoding, Launchpad Programmer mode |
| `src-tauri/src/rehearsal.rs`, `deck.rs` | Rehearsal mode: playing audio files in place of the input, and decoding them |
| `src-tauri/src/autopilot.rs` | Which scene plays when: switching, planning ahead, steering and energy |
| `src-tauri/src/zigbee.rs` | USB-helper and MQTT backends, paced sender, value → light-state mapping, built-in Zigbee profiles |
| `src-tauri/src/artnet.rs` | ArtDmx packets |
| `src-tauri/src/qxf.rs` | QLC+ importer |
| `src-tauri/src/ai.rs` | Anthropic / OpenAI-compatible client for fixture interpretation |
| `src-tauri/src/designer.rs` | AI show designer: rig description for the prompt, and checking a returned plan against the show (id renumbering, reference fixing, clamping) |
| `src-tauri/src/mcp.rs` | MCP server: HTTP on 127.0.0.1, the protocol, the key, and passing tool calls to the UI |
| `src-tauri/src/project.rs` | Project and settings files, prefs |
| `src-tauri/src/lib.rs` | App setup, shared state, Tauri commands, the starter show |
| `zigbee-helper/index.mjs` | Zigbee coordinator helper |
| `src-tauri/Info.plist` | Why macOS is asked for the microphone and the local network |
| `fixtures/` | QLC+ files bundled into the starter show, and a LightDeck fixture type for the example shows |
| `shows/` | Example shows for a four-par rig |
| `scripts/` | `prepare-bundle.mjs` (release bundling), `version.mjs` (set the version everywhere), `screenshots.mjs` (README images) |
| `.github/workflows/` | CI (`ci.yml`) and release builds (`release.yml`) |

## Data model

Everything is one `Show` (see `model.rs`), serialised as JSON. Every struct uses `#[serde(default)]`, so older files load and gain new fields. `Show::migrate()` runs on load and on every save from the UI; it's safe to run repeatedly.

Key types:

- `Profile`: channels (`ChannelDef` with `Capability` ranges, tags and catalogued `ValueNote`s), `Mode`s, `Head`s (projectors), `Look`s (several channel values applied together, optional per-channel `Motion`s, `builtin` for generated defaults) and `LookSet`s.
- `Room`: walls, ceiling and `FocusPoint`s (position, height, radius).
- `Fixture`: an instance with profile, mode, output or `zigbee_device`, position (x, y, z, rotation), room and per-channel `Limit`s.
- `Route`: source, `RouteAction`, target (`rooms`, `groups`, `fixtures`), `channel`, and optional `focus` + `falloff`. The channel is a key, `@<group>` (every channel of that type), or unused by effects.
- `BandDef`: detection band with weighted ranges and a detect mode.
- `Preset`, `ControlMapping`, `Palette`, `FixtureGroup`, `ZigbeeSettings`, `MidiSettings`.

**Ownership:** the UI owns editing. It holds `app.show` and sends the whole show to `save_show` (debounced 250 ms), which applies it to the engine and writes the working copy. When the backend changes the show itself (MIDI or keys toggling routes, muting bands), it emits `control_state` and the UI applies those changes to `app.show`, so they're saved too.

## The engine frame

`engine::compute` runs 40 times a second on its own thread:

1. **Defaults**: every patched channel starts at its default value.
2. **Routes**, in order:
   - Detect triggers: a hit counter changing, or a level crossing 0.6. A route with `predict` goes through `fire_ahead`, which fires for sixteenths the band is expected to hit, `lead_ms` early, and drops the real hit when it comes. Then apply every-N, cooldown and chance.
   - Channel actions write `(fixture, channel)` values. The Look action writes every channel of the chosen look, mapped onto other heads by name with `look_values`. Channels with a `Motion` are evaluated by `motion_value` from the beat clock, the seconds since the look started, or the route's hit count. Seeded random uses a splitmix64 hash of (seed, step), so it's repeatable.
   - Looks being previewed from the pattern browser (`preview_look` command, `Engine::preview`) are applied after routes and before manual values. The UI re-sends previews every second; entries not refreshed within `PREVIEW_TTL` (3 s) are dropped, so a reload or crash can't leave a fixture stuck on a preview.
   - Effects resolve fixtures and their `LookChans` (intensity, RGB(+W), colour macros) and write brightness and colour through `set_intensity` / `set_color`.
   - Effects and node hop measure positions from an **origin**: the route's focus point (`Room.focus`, looked up with `Show::focus_point`) or the targets' centroid. "Fade with distance" multiplies brightness by `1 - distance / radius`.
3. **Manual overrides** (sliders, presets, channel controls) replace route values.
4. **Per channel**: limit range → hold time → lock → master (intensity channels, or the colour channels of a light with no dimmer) → blocked values → blackout or disabled (`off` values).
5. Values go into 512-byte universes per Art-Net output, and into desired light states for Zigbee fixtures.

Every second frame is emitted to the UI as `frame` (audio features plus every fixture's values) at 20 Hz.

## Audio analysis

`cpal` delivers samples into a ring buffer. Every 512 samples, a Hann-windowed 2048-point FFT feeds each band. For each weighted range the band computes log-magnitude **level** and positive spectral **flux**.

- **Kick** bands (`punch.rs`) don't use the FFT for hits: its window smears a kick's punch, so bass notes can show more flux than kicks. They filter the samples to the band, take the peak loudness of each hop, and fire when it jumps past a share of the usual kick (the 90th percentile of quarter-second peaks over 10 seconds).
- **Transient** bands fire when flux exceeds mean + k·σ of the last ~50 frames, with k from sensitivity, and the minimum gap has passed.
- **Level** bands fire when the smoothed level crosses a threshold, with hysteresis.

**Rehearsal mode** (`rehearsal.rs`) tells the audio thread to let go of the input (`AudioCmd::Hold`), then runs its own output stream. `deck.rs` decodes files (Symphonia) about 0.3 s ahead into a queue, resampled to the output's rate. The output callback plays from the queue and passes the same frames, before volume, to an `Analyzer` on its own thread. While the shared `dark` flag is set, `show_and_lights` computes the frame twice: the normal one goes to the screen, and one with blackout on goes to Art-Net and Zigbee.

The beat clock (`beat.rs`) gets the first two bands' flux as one onset envelope. Twice a second it takes the last 8 seconds and:

1. autocorrelates it and scores each tempo from 70 to 180 BPM by how well whole beats match, up to 12 beats apart;
2. folds it on that tempo to find where the beats fall, allowing for the FFT window's delay.

Small differences are nudged in. A different tempo or timing must win several estimates in a row, at close to the usual beat strength, so a breakdown's bassline can't take over. The beat count never goes down: *Set the 1* moves it forward to the next multiple of 4, since a bar is `beats / 4` everywhere. The clock and minimum gaps count analysed samples, not wall time, so tests can feed audio as fast as they like.

`rhythm.rs` keeps, per band, the chance of a hit on each sixteenth of the bar, moved 35% towards what happened each time the slot passes. The UI gets it as `pattern`, with `accuracy`, and `Radar.svelte` runs the beat position on between frames to place expected hits. Its geometry is in `src/lib/radar.ts`. `ready` says routes may act on the pattern: the last four expected hits all came, and at least half of all recent ones were right.

The detector runs about 94 times a second and the UI updates 20 times, so each band's `flux` and `threshold` are held at the closest approach of the last 1/20 s.

## Zigbee

`Zigbee` runs a supervisor thread (connect, restart on settings change or helper exit) and a **send loop**. Each tick it sends one update to the light whose desired state differs most from what it last received, weighted by age. Each tick is `1/max_rate` seconds.

**USB mode** spawns `node zigbee-helper/index.mjs` and talks newline-delimited JSON over stdio:

- Requests `{id, cmd, …}` get replies `{id, ok, result | error}`.
- Commands: `ports`, `start {port, adapter, data_dir, network}`, `stop`, `permit_join {seconds}`, `devices`, `set {ieee, on, brightness, rgb, color_temp, transition}`, `identify`, `interview`, `remove {ieee, force}`.
- Events: `hello`, `devices`, `device_joined`, `device_interview`, `device_left`, `permit_join`, `adapter_disconnected`.
- Logs go to stderr; the Zigbee screen shows the last 80 lines.

The network keys are generated once into `zigbee/network.json` in the app data folder. The helper converts RGB to CIE xy for `moveToColor`.

**MQTT mode** publishes `<base>/<friendly_name>/set` and reads `<base>/bridge/devices` and `<base>/bridge/state`.

## MIDI and controls

`midi.rs` polls ports every 1.5 s, connects to wanted inputs and forwards parsed note, CC and program events. `control.rs` receives those, keyboard events (`control_key`) and on-screen tests (`control_fire`) on one channel, matches `ControlMapping`s, applies actions, and emits `control_state` (route and band states, blackout, master, manual values, active presets, autopilot) and `midi` (for the monitor and Learn).

**Feedback.** When `MidiSettings.feedback` is on, `midi.rs` also opens the output port with the same name as each connected input, choosing a style with `feedback::style_for` (from the port name, or `feedback_style`). A `midi-feedback` thread asks `Controls::leds()` ten times a second which MIDI-mapped pads are lit and in what colour, and `Midi::send_leds` sends only what changed per port, switching off pads whose control was removed. `leds()` takes the control locks before the show lock, the same order `apply_preset` uses.

**Scenes.** `Engine.scene` holds the scene playing (set by `Controls::apply_preset` for any preset where `Preset::is_scene`) and when it started. In `compute`, right after channel defaults, its `looks` (each a `Target` plus a look name or id, applied through `look_values` with motions timed from the scene's start) and `base` values are written, so routes then play on top. Presets that only have `values` are still manual overrides. The UI's scene page groups the rig with `scenes.ts`'s `rigRows`, and `captureScene` records routes and manual values into a scene.

**Sections.** `Engine.section` (an `AtomicU8` index into `SECTIONS`) is the section in effect: the section detector writes it as soon as it changes, or a held section (`Autopilot::force`, from `ControlAction::ForceSection` or the `autopilot_force` command) overrides it at once. `compute` skips routes whose `sections` don't include it, skips strobe routes and resets route-driven fog channels to their defaults when the section's `SectionRule` says so, and multiplies the master by its brightness cap. Block scenes keep their `BlockUse` list in `Preset.blocks` (opaque JSON to Rust); `blocks.ts` turns each block into one route per varied section plus one for the rest (`blockParts`), stamping `Route.scene` with the owning scene, and `scenes.ts`'s `rebuildScene` swaps a scene's owned routes in place; each block keeps its routes' ids (`BlockUse.routes`).

**Scene fades.** `Controls::change_scene` notes what played before a change (routes on, manual values, scene) in a `fade::Change`, with the show locked. The engine keeps a copy of the show and its `Runtime` for each scene going out (at most three), computes them next to the current one, and blends the results per channel (`faded`, `fade::blend`).

**Autopilot.** `autopilot.rs` runs its own thread at 50 Hz on the audio `Features`. `sections::Detector` hears `Features` every tick (kick hits from `kick_band`, and the `power`, `low` and `high` powers, which don't depend on the show's bands), sums them up per beat, and compares them with percentiles of the last 256 beats. Kick and bass coming back is judged within the beat, so drops are on time. Its tests play synthesised tracks through the real `Analyzer`; `sections_of_a_file` prints what it hears in a song of yours. `Pilot::choose` runs every bar, and at once on a drop. The detector also notes the beat a phrase clearly began on (`phrase_beat`); bars and phrases are counted from there. `before_drop` gives the dim in the last bar of a build's phrase, which the engine multiplies into the master (`Engine.dim`). The pilot picks among scenes whose `Preset.sections` include the section (with fallbacks), respecting `AutopilotSettings` (min, drop and max bars), and sends `Input::Autopilot` to the controls thread, which applies the preset only while the autopilot is on. A scene recalled by hand calls `Autopilot::manual_scene`, which follows it and pauses for `pause_s`. It plans scenes ahead (`Pilot::plan`, at most one per section, kept until played), so `Status.next` shows what will really play. `Input::AutopilotDo` (from `ControlAction::AutopilotDo` or the `autopilot_do` command) steers it: Next and corrections are noted in `Inner.asked` and done on the next tick, and `Detector::wrong` rules a section out for 32 beats. `AutopilotSettings.energy` works through `paced` (bars between changes), `limits` (brightness and strobe, used by `compute`) and `fitting` (which scenes suit a section); the control state mirrors it to the UI. Status goes to the UI as the `autopilot` event every bar. `designer::suggest_autopilot` asks the AI for sections and settings and `check_autopilot` validates the reply.

**MCP server.** The UI owns the show while it's open, so the tools run there. `mcp.rs` speaks MCP over HTTP to local clients (2026-07-28, and 2025-11-25 and earlier), emits each call as the `mcp_call` event, and waits up to 60 s for `mcp_reply`. `host.svelte.ts` takes calls one at a time. `runTool` checks the arguments, runs the tool on a copy, and `History` then puts only the changed parts into the live show, or refuses if the user changed them meanwhile. A tool that throws changes nothing. Routes and scenes go through `design_check`, the same check the AI designer's plans get. To add a tool, add it to `TOOLS`; keep to the safety rules at the top of that file.

## Commands

The UI calls these through `invoke` (see `generate_handler!` in `lib.rs`):

- **Show:** `get_show`, `save_show`, `import_qxf`
- **Projects and settings:** `project_*`, `settings_*`, `get_band_presets`, `save_band_presets`, `get_controller_profiles`, `save_controller_profiles`, `get_fixture_library`, `save_fixture_library`, `fixture_export`, `parse_fixture_file`
- **Manual and blackout:** `set_manual`, `clear_manual`, `get_manual`, `set_blackout`
- **Audio:** `list_audio_devices`, `restart_audio`
- **AI:** `get_ai_settings`, `save_ai_settings`, `ai_test`, `ai_interpret`, `ai_design` (takes the show and a design request, returns a checked plan and warnings; the UI applies it), `design_check` (checks a template plan the same way, no AI)
- **MCP:** `mcp_status`, `mcp_set`, `mcp_ready` (the UI hands over its tools), `mcp_reply`, `design_guide` (the plan format and the rig, for a client writing its own plan), `project_backup`
- **Zigbee:** `zigbee_status`, `zigbee_ports`, `zigbee_permit_join`, `zigbee_identify`, `zigbee_remove`, `zigbee_reinterview`, `zigbee_reconnect`, `zigbee_profiles`
- **Control:** `midi_status`, `control_key`, `control_fire`, `control_state`, `preset_apply`, `preset_release`, `set_master`, `route_test`

## Previewing the UI in a browser

During development, opening `http://localhost:1420` in a normal browser (while `npx tauri dev` or `npm run dev` runs) uses `src/dev/mock.ts` to fake the backend with `src/dev/sample-show.json`. Add `?view=routes` (or any screen id) to jump to a screen, and `?demo` for the demo show in `src/dev/demo.ts` with a simulated audio feed, plus `&autopilot` to start with the autopilot on (`npm run screenshots` captures it for the README). `?view=scenes&autodesign` runs the designer against a canned plan in `src/dev/demo-design.ts`. Mocks are only loaded in development builds.

## Tests

```bash
npm test                       # both of the below
cd src-tauri && cargo test     # Rust: importer, Art-Net, migrations, targets, effects, Zigbee (incl. the real helper), MIDI, controls, AI designer
npm run test:ui                # UI logic in tests/: genre presets, applying designs, scenes, controller auto-mapping, building blocks, templates, fixture library merging, MCP tools
npm run check                  # UI type-check
```

The UI tests use Node's built-in test runner on the TypeScript sources directly (Node 24+ strips the types; `tests/resolve-ts.mjs` resolves extensionless imports). They aren't type-checked. `tests/rig.ts` builds a club rig from the bundled laser and fog profiles, and `planProblems` checks that a plan only references things that exist; every template is run against several rig variants and genres.

The AI designer tests never call a model. They check that the prompt documents every route and control action and field the data model has, so a new action fails the tests until the prompt describes it. They also check that plans are cleaned up against a rig: unknown ids, unreachable routes, out-of-range numbers, duplicate triggers, scope, and refining.

The Zigbee helper test starts the real Node helper without a dongle, so it needs Node and `zigbee-helper/node_modules`; it's skipped if Node isn't found.

## Packaging notes

`npm run release:build` merges `src-tauri/tauri.bundle.json`, which runs `scripts/prepare-bundle.mjs` to stage the helper in `zigbee-helper/staged/` (only the target's native prebuilds, plus the target's Node.js runtime in `runtime/`) and bundles that folder as `zigbee-helper/`. It also ad-hoc signs the macOS app. `Zigbee::find_node` prefers `LIGHTDECK_NODE`, then `<helper>/runtime/node`, then a system Node. In development (and plain `npx tauri build`) the helper runs from the source folder. CI and releases are in `.github/workflows/`; see [Building and releasing](releasing.md).

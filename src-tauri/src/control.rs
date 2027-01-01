//! Control surface: MIDI notes/CCs, keyboard keys and on-screen buttons mapped to
//! actions (routes, bands, presets, blackout, master, channel faders).
//!
//! Actions change the live show immediately (so the engine reacts at once) and
//! emit a "control_state" event so the UI mirrors the change and saves it.

use crate::fade::{by_autopilot, by_hand, Change};
use crate::stage::{Return, Stage};
use crate::audio::AudioParams;
use crate::autopilot::Autopilot;
use crate::feedback::{parse_hex, Led};
use crate::engine::{channel_keys, resolve_fixtures};
use crate::midi::MidiEvent;
use crate::model::*;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

type Key = (String, String);

pub enum Input {
    Midi(MidiEvent),
    Key { key: String, down: bool },
    /// From an on-screen button: pressed/released, or a fader value 0..1.
    Fire { mapping: String, pressed: bool, value: Option<f32> },
    Preset { preset: String },
    /// Take a scene or preset off, from the screen.
    PresetOff { preset: String },
    Master { value: f32 },
    /// The autopilot picked a scene.
    Autopilot { preset: String, section: String, bpm: f32 },
    /// Switch the autopilot on/off from the screen.
    AutopilotSet { on: bool },
    /// Steer the autopilot from the screen: one of `AUTOPILOT_OPS`.
    AutopilotDo { op: String },
    /// Set the energy from the screen.
    Energy { level: u8 },
}

#[derive(Serialize, Clone, Default)]
pub struct BandState {
    pub enabled: bool,
    pub sensitivity: f32,
    pub level_threshold: f32,
}

#[derive(Serialize, Clone, Default)]
pub struct ControlState {
    pub routes: BTreeMap<String, bool>,
    pub bands: BTreeMap<String, BandState>,
    pub blackout: bool,
    pub master: f32,
    pub manual: HashMap<String, HashMap<String, u8>>,
    pub active_presets: Vec<String>,
    /// The scene playing (its looks are the layer under the routes).
    pub scene: Option<String>,
    pub autopilot: bool,
    pub energy: u8,
    /// The mapping that just fired, for on-screen feedback.
    pub fired: Option<String>,
}

/// A turning knob sends far more steps than the screen can show: it gets this many apart.
const KNOB_UPDATES: Duration = Duration::from_millis(40);

pub struct Controls {
    pub show: Arc<RwLock<Show>>,
    pub manual: Arc<Mutex<HashMap<Key, u8>>>,
    pub blackout: Arc<AtomicBool>,
    pub master: Arc<AtomicU32>,
    pub audio: Arc<AudioParams>,
    pub app: AppHandle,
    pub autopilot: Arc<Autopilot>,
    /// The playing scene, shared with the engine.
    pub scene: Arc<Mutex<Option<(String, std::time::Instant)>>>,
    /// Scene changes for the engine to fade.
    changes: Arc<Mutex<Vec<Change>>>,
    toggles: Mutex<HashSet<String>>,
    active_presets: Mutex<HashSet<String>>,
    /// How to go back from scenes held or toggled on.
    returns: Mutex<Vec<Return>>,
}

impl Controls {
    pub fn start(
        show: Arc<RwLock<Show>>,
        manual: Arc<Mutex<HashMap<Key, u8>>>,
        blackout: Arc<AtomicBool>,
        master: Arc<AtomicU32>,
        audio: Arc<AudioParams>,
        app: AppHandle,
        autopilot: Arc<Autopilot>,
        scene: Arc<Mutex<Option<(String, std::time::Instant)>>>,
        changes: Arc<Mutex<Vec<Change>>>,
    ) -> (Arc<Self>, Sender<Input>) {
        let c = Arc::new(Self {
            show,
            manual,
            blackout,
            master,
            audio,
            app,
            autopilot,
            scene,
            changes,
            toggles: Mutex::new(HashSet::new()),
            active_presets: Mutex::new(HashSet::new()),
            returns: Mutex::new(vec![]),
        });
        let (tx, rx) = channel::<Input>();
        let me = c.clone();
        std::thread::Builder::new()
            .name("controls".into())
            .spawn(move || {
                // When to tell the screen about knob moves, and the control that moved.
                let mut due: Option<(Instant, Option<String>)> = None;
                loop {
                    let input = match &due {
                        None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                        Some((at, _)) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
                    };
                    match input {
                        Ok(input) => {
                            let knob = matches!(&input, Input::Midi(ev) if ev.kind == "cc");
                            let fired = me.handle(input);
                            let at = match &due {
                                _ if !knob => Instant::now(),
                                Some((at, _)) => *at,
                                None => Instant::now() + KNOB_UPDATES,
                            };
                            due = Some((at, fired.or(due.and_then(|d| d.1))));
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if due.as_ref().is_some_and(|(at, _)| *at <= Instant::now()) {
                        me.emit_state(due.take().and_then(|d| d.1));
                    }
                }
            })
            .unwrap();
        (c, tx)
    }

    /// Returns the mapping that fired.
    fn handle(&self, input: Input) -> Option<String> {
        let mappings: Vec<ControlMapping> =
            self.show.read().unwrap().controls.iter().filter(|m| m.enabled).cloned().collect();
        let mut fired = None;
        match input {
            Input::Midi(ev) => {
                let _ = self.app.emit("midi", &ev);
                for m in mappings.iter().filter(|m| midi_matches(&m.trigger, &ev)) {
                    if ev.relative {
                        self.turn(m, ev.turned());
                        fired = Some(m.id.clone());
                        continue;
                    }
                    let (pressed, value) = match ev.kind.as_str() {
                        "cc" => (ev.value >= 64, Some(ev.value as f32 / 127.0)),
                        "program" => (true, None),
                        _ => (ev.value > 0, None),
                    };
                    self.run(m, pressed, value);
                    fired = Some(m.id.clone());
                }
            }
            Input::Key { key, down } => {
                let key = key.to_lowercase();
                for m in mappings.iter().filter(|m| m.trigger.source == "key" && m.trigger.key.to_lowercase() == key) {
                    self.run(m, down, None);
                    fired = Some(m.id.clone());
                }
            }
            Input::Fire { mapping, pressed, value } => {
                // Look up first: an `if let` on the read guard would hold it while run() takes the write lock.
                let found = self.show.read().unwrap().controls.iter().find(|m| m.id == mapping).cloned();
                if let Some(m) = found {
                    self.run(&m, pressed, value);
                    fired = Some(m.id.clone());
                }
            }
            Input::Preset { preset } => {
                self.recall(&preset, false, |show, p| by_hand(p, &show.fades));
                self.picked_scene(&preset);
            }
            Input::PresetOff { preset } => {
                let stops = self.playing().as_deref() == Some(preset.as_str());
                self.release(&preset, false);
                if stops && self.playing().is_none() {
                    // or a running autopilot would start another within a bar
                    let pause = self.show.read().unwrap().autopilot.pause_s;
                    self.autopilot.hold_off("you stopped the scene; paused", pause);
                }
            }
            Input::Master { value } => self.master.store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed),
            Input::Autopilot { preset, section, bpm } => {
                if self.autopilot.running() {
                    self.recall(&preset, false, |show, p| by_autopilot(p, &show.fades, &section, bpm));
                }
            }
            Input::AutopilotSet { on } => self.set_autopilot(on),
            Input::AutopilotDo { op } => self.steer(&op, Some(!self.autopilot.staying())),
            Input::Energy { level } => self.set_energy(|_| level),
        }
        fired
    }

    /// Resolve a button press/release into a new on/off state given the trigger mode.
    fn button(mode: &str, pressed: bool, current: bool) -> Option<bool> {
        match (mode, pressed) {
            ("momentary", p) => Some(p),
            ("on", true) => Some(true),
            ("off", true) => Some(false),
            ("toggle", true) | ("", true) => Some(!current),
            _ => None,
        }
    }

    /// An endless knob turned: move levels from where they are now; on/off actions go on to
    /// the right and off to the left. Anything else wants a press, so a knob does nothing.
    fn turn(&self, m: &ControlMapping, steps: i32) {
        if steps == 0 {
            return;
        }
        match &m.action {
            ControlAction::Master {} => {
                let now = f32::from_bits(self.master.load(Ordering::Relaxed));
                self.run(m, false, Some(nudge(now, steps)));
            }
            ControlAction::BandSensitivity { band } => {
                let now = self.show.read().unwrap().audio.bands.iter().find(|b| &b.id == band).map(|b| b.ease());
                if let Some(now) = now {
                    self.run(m, false, Some(nudge(now, steps)));
                }
            }
            ControlAction::ChannelValue { target, channel, min, max } => {
                let keys = target_keys(&self.show.read().unwrap(), target, channel);
                let mut manual = self.manual.lock().unwrap();
                // Nothing set by hand yet: start from the top.
                let now = keys.iter().find_map(|k| manual.get(k).copied()).unwrap_or(*max);
                let to = nudge_between(now, steps, *min, *max);
                for k in keys {
                    manual.insert(k, to);
                }
            }
            ControlAction::Routes { .. } | ControlAction::RouteGroup { .. } | ControlAction::Bands { .. }
            | ControlAction::Blackout {} | ControlAction::Autopilot {} => {
                let mut m = m.clone();
                m.trigger.mode = "fader".into();
                self.run(&m, steps > 0, Some(if steps > 0 { 1.0 } else { 0.0 }));
            }
            _ => {}
        }
    }

    fn run(&self, m: &ControlMapping, pressed: bool, value: Option<f32>) {
        let mode = m.trigger.mode.as_str();
        // A fader (CC) on an on/off action acts as a button: up half = on.
        match &m.action {
            ControlAction::Routes { routes } => {
                let mut show = self.show.write().unwrap();
                let current = show.routes.iter().find(|r| routes.contains(&r.id)).map(|r| r.enabled).unwrap_or(false);
                if let Some(on) = fader_or_button(mode, pressed, value, current) {
                    show.routes.iter_mut().filter(|r| routes.contains(&r.id)).for_each(|r| r.enabled = on);
                }
            }
            ControlAction::RouteGroup { group } => {
                let mut show = self.show.write().unwrap();
                let current = show.routes.iter().any(|r| &r.group == group && r.enabled);
                if let Some(on) = fader_or_button(mode, pressed, value, current) {
                    show.routes.iter_mut().filter(|r| &r.group == group).for_each(|r| r.enabled = on);
                }
            }
            ControlAction::Bands { bands } => {
                let mut show = self.show.write().unwrap();
                let current = show.audio.bands.iter().find(|b| bands.contains(&b.id)).map(|b| b.enabled).unwrap_or(true);
                if let Some(on) = fader_or_button(mode, pressed, value, current) {
                    show.audio.bands.iter_mut().filter(|b| bands.contains(&b.id)).for_each(|b| b.enabled = on);
                    self.audio.set(show.audio.gain_db, show.audio.sensitivity, &show.audio.bands);
                }
            }
            ControlAction::BandSensitivity { band } => {
                if let Some(v) = value {
                    let mut show = self.show.write().unwrap();
                    if let Some(b) = show.audio.bands.iter_mut().find(|b| &b.id == band) {
                        b.set_ease(v);
                    }
                    self.audio.set(show.audio.gain_db, show.audio.sensitivity, &show.audio.bands);
                }
            }
            ControlAction::Blackout {} => {
                let current = self.blackout.load(Ordering::Relaxed);
                if let Some(on) = fader_or_button(mode, pressed, value, current) {
                    self.blackout.store(on, Ordering::Relaxed);
                }
            }
            ControlAction::Master {} => {
                let current = f32::from_bits(self.master.load(Ordering::Relaxed)) > 0.5;
                let v = match value {
                    Some(v) => Some(v),
                    None => Self::button(mode, pressed, current).map(|on| if on { 1.0 } else { 0.0 }),
                };
                if let Some(v) = v {
                    self.master.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                }
            }
            ControlAction::Preset { preset } => {
                let current = self.playing().as_deref() == Some(preset.as_str()) || self.active_presets.lock().unwrap().contains(preset);
                // Presets: toggle/momentary can take a look off again; "on" always applies.
                let stays = mode == "on" || mode == "";
                let state = if stays { pressed.then_some(true) } else { fader_or_button(mode, pressed, value, current) };
                match state {
                    Some(true) => {
                        // A pad you hold is for hits: it cuts in and out.
                        self.recall(preset, !stays, |show, p| if mode == "momentary" { 0 } else { by_hand(p, &show.fades) });
                        self.picked_scene(preset);
                    }
                    Some(false) => self.release(preset, mode == "momentary"),
                    None => {}
                }
            }
            ControlAction::Autopilot {} => {
                if let Some(on) = fader_or_button(mode, pressed, value, self.autopilot.running()) {
                    self.set_autopilot(on);
                }
            }
            ControlAction::AutopilotDo { op } => {
                if op == "stay" {
                    self.steer(op, fader_or_button(mode, pressed, value, self.autopilot.staying()));
                } else if pressed {
                    self.steer(op, None);
                }
            }
            ControlAction::ForceSection { section } => {
                let current = self.autopilot.forced() == Some(section.as_str());
                match fader_or_button(mode, pressed, value, current) {
                    Some(true) => self.autopilot.force(Some(section)),
                    // Letting go only clears it if this pad set it.
                    Some(false) if current => self.autopilot.force(None),
                    _ => {}
                }
            }
            ControlAction::Tempo { op } => {
                if pressed {
                    self.audio.tempo(op);
                }
            }
            ControlAction::ReleaseManual {} => {
                if pressed {
                    self.manual.lock().unwrap().clear();
                    self.active_presets.lock().unwrap().clear();
                    self.toggles.lock().unwrap().clear();
                }
            }
            ControlAction::ChannelValue { target, channel, min, max } => {
                let keys = target_keys(&self.show.read().unwrap(), target, channel);
                let mut manual = self.manual.lock().unwrap();
                match value {
                    // fader: scale into min..max
                    Some(v) => {
                        let val = (*min as f32 + (*max as f32 - *min as f32) * v.clamp(0.0, 1.0)).round() as u8;
                        for k in keys {
                            manual.insert(k, val);
                        }
                    }
                    _ => {
                        let mut toggles = self.toggles.lock().unwrap();
                        let current = toggles.contains(&m.id) && still_held(&keys, &manual);
                        if let Some(on) = Self::button(mode, pressed, current) {
                            if on {
                                toggles.insert(m.id.clone());
                                for k in keys {
                                    manual.insert(k, *max);
                                }
                            } else {
                                toggles.remove(&m.id);
                                for k in keys {
                                    manual.remove(&k);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// You picked a scene: the autopilot follows it and pauses.
    /// (A preset of hand-set channels isn't a scene: the scene under it plays on.)
    fn picked_scene(&self, id: &str) {
        if self.playing().as_deref() != Some(id) {
            return;
        }
        let pause = self.show.read().unwrap().autopilot.pause_s;
        self.autopilot.manual_scene(id, pause);
    }

    /// Do one of `AUTOPILOT_OPS`; `stay` is what to switch staying to.
    fn steer(&self, op: &str, stay: Option<bool>) {
        match op {
            "next" => self.autopilot.next(),
            "wrong" => self.autopilot.wrong(),
            "stay" => stay.into_iter().for_each(|on| self.autopilot.set_stay(on)),
            "energy_up" => self.set_energy(|e| e.saturating_add(1)),
            "energy_down" => self.set_energy(|e| e.saturating_sub(1)),
            _ => {}
        }
    }

    fn set_energy(&self, to: impl Fn(u8) -> u8) {
        {
            let mut show = self.show.write().unwrap();
            show.autopilot.energy = to(show.autopilot.energy).min(ENERGY_MAX);
        }
        self.autopilot.emit(); // (what's coming up may change with it)
    }

    fn set_autopilot(&self, on: bool) {
        self.autopilot.set_running(on, self.playing());
    }

    /// Is a scene showing? A scene: while it's the one playing. A preset of manual values:
    /// while recalled.
    fn scene_on(p: &Preset, active: &HashSet<String>, playing: Option<&str>) -> bool {
        if p.is_scene() { playing == Some(p.id.as_str()) } else { active.contains(&p.id) }
    }

    /// The pads to light for MIDI feedback, one per MIDI trigger.
    pub fn leds(&self) -> Vec<Led> {
        // Copied one at a time before the show is locked: `on_stage` locks the show first.
        let active = self.active_presets.lock().unwrap().clone();
        let toggles = self.toggles.lock().unwrap().clone();
        let manual = self.manual.lock().unwrap().clone();
        let playing = self.scene.lock().unwrap().as_ref().map(|(id, _)| id.clone());
        let show = self.show.read().unwrap();
        let blackout = self.blackout.load(Ordering::Relaxed);
        let master = f32::from_bits(self.master.load(Ordering::Relaxed));
        let autopilot = self.autopilot.running();
        let forced = self.autopilot.forced();
        let staying = self.autopilot.staying();
        let mut out: Vec<Led> = vec![];
        for m in show.controls.iter().filter(|m| m.enabled && m.trigger.source == "midi" && m.trigger.kind != "program") {
            // Faders have no light, except on/off actions on CC buttons.
            if m.trigger.mode == "fader" && matches!(m.action, ControlAction::Master {} | ControlAction::BandSensitivity { .. } | ControlAction::ChannelValue { .. }) {
                continue;
            }
            let (lit, auto) = match &m.action {
                ControlAction::Preset { preset } => {
                    let p = show.presets.iter().find(|p| &p.id == preset);
                    (p.is_some_and(|p| Self::scene_on(p, &active, playing.as_deref())), p.map(|p| p.color.clone()).unwrap_or_default())
                }
                ControlAction::Routes { routes } => {
                    let rs: Vec<&Route> = show.routes.iter().filter(|r| routes.contains(&r.id)).collect();
                    let strobe = !rs.is_empty() && rs.iter().all(|r| matches!(r.action, RouteAction::Strobe { .. }));
                    (rs.iter().any(|r| r.enabled), if strobe { "#ffffff" } else { "#4fb3ff" }.to_string())
                }
                ControlAction::RouteGroup { group } => (show.routes.iter().any(|r| &r.group == group && r.enabled), "#45d39a".into()),
                ControlAction::Bands { bands } => (
                    show.audio.bands.iter().filter(|b| bands.contains(&b.id)).all(|b| b.enabled),
                    show.audio.bands.iter().find(|b| bands.contains(&b.id)).map(|b| b.color.clone()).unwrap_or_else(|| "#f2b54a".into()),
                ),
                ControlAction::Blackout {} => (blackout, "#ff0000".into()),
                ControlAction::Master {} => (master > 0.5, "#ffffff".into()),
                ControlAction::ReleaseManual {} => (!manual.is_empty(), "#f2b54a".into()),
                ControlAction::ChannelValue { target, channel, .. } => {
                    (toggles.contains(&m.id) && still_held(&target_keys(&show, target, channel), &manual), if channel == "@fog" { "#4fd8ff" } else { "#f2b54a" }.into())
                }
                ControlAction::Tempo { .. } => (false, "#4fb3ff".into()),
                ControlAction::BandSensitivity { .. } => (false, "#f2b54a".into()),
                ControlAction::Autopilot {} => (autopilot, "#7c5cff".into()),
                ControlAction::AutopilotDo { op } => (op == "stay" && staying, "#7c5cff".into()),
                ControlAction::ForceSection { section } => (forced == Some(section.as_str()), section_color(section).into()),
            };
            let color = parse_hex(if m.color.is_empty() { &auto } else { &m.color });
            let led = Led { kind: m.trigger.kind.clone(), channel: m.trigger.channel, number: m.trigger.number, lit, color };
            // Two controls on one pad: lit if either is on.
            match out.iter_mut().find(|l| l.key() == led.key()) {
                Some(l) => {
                    if lit && !l.lit {
                        *l = led;
                    }
                }
                None => out.push(led),
            }
        }
        out
    }

    /// Work on what's playing. The show is locked before the scene, as the engine does.
    fn on_stage<T>(&self, f: impl FnOnce(Stage) -> T) -> T {
        let mut show = self.show.write().unwrap();
        let mut manual = self.manual.lock().unwrap();
        let mut presets = self.active_presets.lock().unwrap();
        let mut scene = self.scene.lock().unwrap();
        let mut returns = self.returns.lock().unwrap();
        f(Stage { show: &mut show, manual: &mut manual, presets: &mut presets, scene: &mut scene, returns: &mut returns })
    }

    /// Change what's playing. When that's another scene, the engine fades to it over `ms`
    /// (given the show and the scene coming in).
    fn change_scene<T>(&self, ms: impl FnOnce(&Show, Option<&Preset>) -> u32, f: impl FnOnce(&mut Stage) -> T) -> T {
        self.on_stage(|mut s| {
            let mut c = Change {
                ms: 0,
                at: std::time::Instant::now(),
                routes: s.show.routes.iter().map(|r| (r.id.clone(), r.enabled)).collect(),
                manual: s.manual.clone(),
                scene: s.scene.clone(),
                manual_after: HashMap::new(),
            };
            let out = f(&mut s);
            let id = |x: &Option<(String, std::time::Instant)>| x.as_ref().map(|(id, _)| id.clone());
            let playing = id(s.scene);
            if playing != id(&c.scene) {
                c.ms = ms(s.show, s.show.presets.iter().find(|p| Some(&p.id) == playing.as_ref()));
                c.manual_after = s.manual.clone();
                self.changes.lock().unwrap().push(c);
            }
            out
        })
    }

    /// Put a scene or preset on; `for_now` = until its pad is released.
    fn recall(&self, id: &str, for_now: bool, ms: impl FnOnce(&Show, Option<&Preset>) -> u32) {
        let clears = self.show.read().unwrap().presets.iter().any(|p| p.id == id && p.exclusive);
        self.change_scene(ms, |s| s.recall(id, for_now));
        if clears {
            self.toggles.lock().unwrap().clear();
        }
    }

    /// Take a scene or preset off. The autopilot follows whatever plays now.
    fn release(&self, id: &str, cut: bool) {
        if self.change_scene(|show, p| if cut { 0 } else { by_hand(p, &show.fades) }, |s| s.release(id)) {
            match self.playing() {
                Some(back) => self.picked_scene(&back),
                None => self.autopilot.no_scene(),
            }
        }
    }

    fn playing(&self) -> Option<String> {
        self.scene.lock().unwrap().as_ref().map(|(id, _)| id.clone())
    }

    /// Another project was opened: nothing from the last one is playing.
    pub fn reset(&self) {
        self.on_stage(|s| {
            s.manual.clear();
            s.presets.clear();
            s.returns.clear();
            *s.scene = None;
            // (a cut: the last project's scenes mustn't fade out over this one)
            self.changes.lock().unwrap().push(Change { ms: 0, at: std::time::Instant::now(), routes: HashMap::new(), manual: HashMap::new(), scene: None, manual_after: HashMap::new() });
        });
        self.toggles.lock().unwrap().clear();
        self.autopilot.no_scene();
    }

    pub fn state(&self, fired: Option<String>) -> ControlState {
        let mut manual: HashMap<String, HashMap<String, u8>> = HashMap::new();
        for ((f, c), v) in self.manual.lock().unwrap().iter() {
            manual.entry(f.clone()).or_default().insert(c.clone(), *v);
        }
        let scene = self.playing();
        // what shows as on: hand-set presets, and the scene playing
        let active_presets = self.active_presets.lock().unwrap().iter().cloned().chain(scene.clone()).collect();
        let show = self.show.read().unwrap();
        ControlState {
            routes: show.routes.iter().map(|r| (r.id.clone(), r.enabled)).collect(),
            bands: show
                .audio
                .bands
                .iter()
                .map(|b| (b.id.clone(), BandState { enabled: b.enabled, sensitivity: b.sensitivity, level_threshold: b.level_threshold }))
                .collect(),
            blackout: self.blackout.load(Ordering::Relaxed),
            master: f32::from_bits(self.master.load(Ordering::Relaxed)),
            manual,
            active_presets,
            scene,
            autopilot: self.autopilot.running(),
            energy: show.autopilot.energy,
            fired,
        }
    }

    fn emit_state(&self, fired: Option<String>) {
        let _ = self.app.emit("control_state", self.state(fired));
    }
}

/// Section colours, as in the UI.
pub fn section_color(s: &str) -> &'static str {
    match s {
        "breakdown" => "#4fb3ff",
        "build" => "#f2b54a",
        "drop" => "#ff5c6c",
        _ => "#45d39a",
    }
}

/// On/off actions: a CC fader acts as a switch (top half = on); buttons use the mode.
fn fader_or_button(mode: &str, pressed: bool, value: Option<f32>, current: bool) -> Option<bool> {
    match value {
        Some(v) if mode.is_empty() || mode == "fader" => Some(v >= 0.5),
        _ => Controls::button(mode, pressed, current),
    }
}

/// The channels a control's target covers.
fn target_keys(show: &Show, target: &Target, channel: &str) -> Vec<Key> {
    let profiles: HashMap<&str, &Profile> = show.profiles.iter().map(|p| (p.id.as_str(), p)).collect();
    resolve_fixtures(show, &target.rooms, &target.groups, &target.fixtures)
        .into_iter()
        .flat_map(|fx| channel_keys(&profiles, fx, channel).into_iter().map(move |k| (fx.id.clone(), k)))
        .collect()
}

/// Is a pad's value still in place? Not once its channels were released some other way
/// (a Release button, a scene capture), so the next press switches it on again.
fn still_held(keys: &[Key], manual: &HashMap<Key, u8>) -> bool {
    keys.iter().any(|k| manual.contains_key(k))
}

/// A 0..1 level after an endless knob turned `steps`, as fine as a MIDI fader.
fn nudge(now: f32, steps: i32) -> f32 {
    (now + steps as f32 / 127.0).clamp(0.0, 1.0)
}

/// The same between `min` and `max` (which may be the wrong way round); always moves.
fn nudge_between(now: u8, steps: i32, min: u8, max: u8) -> u8 {
    let range = max as i32 - min as i32;
    let by = (steps as f32 * range as f32 / 127.0).round() as i32;
    let by = if by == 0 { steps.signum() * range.signum() } else { by };
    (now as i32 + by).clamp(min.min(max) as i32, min.max(max) as i32) as u8
}

fn midi_matches(t: &ControlTrigger, ev: &MidiEvent) -> bool {
    t.source == "midi" && t.kind == ev.kind && t.number == ev.number && (t.channel == 0 || t.channel == ev.channel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_modes() {
        assert_eq!(Controls::button("toggle", true, false), Some(true));
        assert_eq!(Controls::button("toggle", false, true), None);
        assert_eq!(Controls::button("momentary", true, false), Some(true));
        assert_eq!(Controls::button("momentary", false, true), Some(false));
        assert_eq!(Controls::button("off", true, true), Some(false));
        assert_eq!(Controls::button("on", false, false), None);
    }

    #[test]
    fn matching() {
        let t = ControlTrigger { source: "midi".into(), kind: "note".into(), channel: 0, number: 36, ..Default::default() };
        let ev = |ch, n| MidiEvent { port: "x".into(), kind: "note".into(), channel: ch, number: n, value: 100, relative: false };
        assert!(midi_matches(&t, &ev(10, 36)));
        assert!(!midi_matches(&t, &ev(10, 37)));
        let t2 = ControlTrigger { channel: 2, ..t };
        assert!(!midi_matches(&t2, &ev(1, 36)));
    }

    #[test]
    fn sensitivity_knobs_work_on_every_kind_of_band() {
        for detect in ["kick", "transient", "level"] {
            let mut b = crate::model::BandDef { detect: detect.into(), ..Default::default() };
            b.set_ease(0.3);
            assert!((b.ease() - 0.3).abs() < 0.001, "{detect}");
            let (sens, line) = (b.sensitivity, b.level_threshold);
            b.set_ease(nudge(b.ease(), 5));
            if detect == "level" { assert!(b.level_threshold < line) } else { assert!(b.sensitivity > sens) }
            b.set_ease(1.0);
            assert!(b.level_threshold >= 0.049);
        }
    }

    #[test]
    fn endless_knobs_move_from_where_things_are() {
        assert!((nudge(0.5, 1) - 0.5079).abs() < 0.001);
        assert!(nudge(0.5, -1) < 0.5);
        assert_eq!((nudge(1.0, 3), nudge(0.0, -3)), (1.0, 0.0));
        assert_eq!(nudge_between(255, -1, 0, 255), 253);
        assert_eq!(nudge_between(255, 1, 0, 255), 255);
        assert_eq!(nudge_between(10, 1, 0, 20), 11, "small ranges still move");
        assert_eq!(nudge_between(200, 1, 255, 0), 198, "upside down");
        assert_eq!(nudge_between(9, 1, 9, 9), 9);
    }

    #[test]
    fn a_released_pad_is_off() {
        let keys: Vec<Key> = vec![("fog".into(), "output".into())];
        let mut manual: HashMap<Key, u8> = keys.iter().map(|k| (k.clone(), 255)).collect();
        assert!(still_held(&keys, &manual));
        manual.clear();
        assert!(!still_held(&keys, &manual));
    }
}

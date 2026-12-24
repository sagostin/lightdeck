//! Autopilot: works out which part of a track is playing (breakdown, groove, build, drop)
//! once per bar, and switches to a scene tagged for it.
//!
//! The detector compares each bar's loudness with the range heard over the last couple of
//! minutes, watches whether the kick is playing and whether loudness is rising. The pilot
//! keeps a scene for a minimum number of bars, lets a drop cut in sooner, moves to another
//! scene for the same section after a while, and stays out of the way for a time after you
//! pick a scene yourself.

use crate::audio::Features;
use crate::control::Input;
use crate::sections::{Detector, Heard};
use crate::model::{AutopilotSettings, BandDef, Show, SECTIONS};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// The band that hears the kick: a kick detector, one called "kick", or else the first.
fn kick_band(bands: &[BandDef]) -> String {
    let on = || bands.iter().filter(|b| b.enabled);
    on().find(|b| b.detect == "kick").or_else(|| on().find(|b| b.id == "kick")).or(bands.first()).map(|b| b.id.clone()).unwrap_or_default()
}

/// A scene the autopilot may use and the sections it's for.
#[derive(Debug, Clone)]
pub struct Scene {
    pub id: String,
    pub sections: Vec<String>,
}

pub fn scenes(show: &Show) -> Vec<Scene> {
    show.presets
        .iter()
        .filter(|p| !p.sections.is_empty())
        .map(|p| Scene { id: p.id.clone(), sections: p.sections.clone() })
        .collect()
}

/// Sections to fall back on, in order, when no scene is tagged for one.
fn fallbacks(section: &str) -> &'static [&'static str] {
    match section {
        "drop" => &["drop", "build", "groove"],
        "build" => &["build", "groove", "drop"],
        "breakdown" => &["breakdown", "groove"],
        _ => &["groove", "breakdown", "build"],
    }
}

#[derive(Debug, Clone, Default)]
pub struct Pilot {
    pub scene: Option<String>,
    pub bars_in_scene: u32,
    recent: VecDeque<String>,
    seed: u64,
}

impl Pilot {
    pub fn new(seed: u64) -> Self {
        Self { seed, ..Default::default() }
    }

    fn random(&mut self) -> f32 {
        // splitmix64
        self.seed = self.seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A scene was picked (by you or by the pilot).
    pub fn set_scene(&mut self, id: &str) {
        self.scene = Some(id.to_string());
        self.bars_in_scene = 0;
        self.recent.push_back(id.to_string());
        while self.recent.len() > 2 {
            self.recent.pop_front();
        }
    }

    /// A bar went by.
    pub fn bar(&mut self) {
        self.bars_in_scene += 1;
    }

    /// The scene to switch to and why, if it's time: asked every bar, and the moment a drop
    /// lands. `how` the section is known: "detected", or "forced" when it's held on a pad.
    pub fn choose(&mut self, section: &str, how: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<(String, String)> {
        let (wanted, fits): (&str, Vec<&Scene>) = fallbacks(section)
            .iter()
            .map(|sec| (*sec, scenes.iter().filter(|x| x.sections.iter().any(|y| y == sec)).collect::<Vec<_>>()))
            .find(|(_, v)| !v.is_empty())?;
        let current = self.scene.clone();
        let current_fits = current.as_ref().is_some_and(|c| fits.iter().any(|x| &x.id == c));
        let reason = if current.is_none() || !scenes.iter().any(|x| Some(&x.id) == current.as_ref()) {
            format!("starting on {wanted}")
        } else if !current_fits {
            let wait = if section == "drop" { s.drop_bars.min(s.min_bars) } else { s.min_bars };
            if self.bars_in_scene < wait.max(1) {
                return None;
            }
            if section == wanted { format!("{section} {how}") } else { format!("{section} {how}; no {section} scene, using {wanted}") }
        } else if s.max_bars > 0 && self.bars_in_scene >= s.max_bars && fits.len() > 1 {
            format!("{} bars of {wanted}, changing it up", self.bars_in_scene)
        } else {
            return None;
        };
        let others: Vec<&Scene> = fits.iter().copied().filter(|x| Some(&x.id) != current.as_ref()).collect();
        let pool = if others.is_empty() { fits } else { others };
        let fresh: Vec<&Scene> = pool.iter().copied().filter(|x| !self.recent.contains(&x.id)).collect();
        let pool = if fresh.is_empty() { pool } else { fresh };
        let pick = pool[((self.random() * pool.len() as f32) as usize).min(pool.len() - 1)].id.clone();
        if Some(&pick) == current.as_ref() {
            return None;
        }
        self.set_scene(&pick);
        Some((pick, reason))
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Status {
    pub running: bool,
    /// The section heard now.
    pub section: String,
    /// Sections of the last bars, oldest first.
    pub history: Vec<String>,
    pub scene: Option<String>,
    pub bars_in_scene: u32,
    /// Seconds left of the pause after you picked a scene yourself.
    pub paused_s: u32,
    /// Why the last switch happened.
    pub reason: String,
    /// How many scenes are tagged for the autopilot.
    pub scenes: usize,
    /// Where this bar sits between the quiet and loud parts, 0..1.
    pub loudness: f32,
    /// A section held on a pad, if any.
    pub forced: Option<String>,
}

struct Inner {
    detector: Detector,
    pilot: Pilot,
    running: bool,
    paused_until: Option<Instant>,
    history: VecDeque<String>,
    reason: String,
}

pub struct Autopilot {
    inner: Mutex<Inner>,
    app: Mutex<Option<(AppHandle, Arc<RwLock<Show>>)>>,
    /// The section in effect, shared with the engine.
    section: Arc<AtomicU8>,
    forced: Mutex<Option<&'static str>>,
}

impl Autopilot {
    pub fn new(section: Arc<AtomicU8>) -> Arc<Self> {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Arc::new(Self {
            inner: Mutex::new(Inner { detector: Detector::default(), pilot: Pilot::new(seed), running: false, paused_until: None, history: VecDeque::new(), reason: String::new() }),
            app: Mutex::new(None),
            section,
            forced: Mutex::new(None),
        })
    }

    fn publish(&self, heard: &'static str) {
        let s = self.forced().unwrap_or(heard);
        self.section.store(SECTIONS.iter().position(|x| *x == s).unwrap_or(1) as u8, Ordering::Relaxed);
    }

    pub fn forced(&self) -> Option<&'static str> {
        *self.forced.lock().unwrap()
    }

    /// Hold a section (a pad), or let go of it. Routes follow at once; the autopilot
    /// switches scenes for it on the next bar.
    pub fn force(&self, section: Option<&str>) {
        *self.forced.lock().unwrap() = section.and_then(|s| SECTIONS.iter().copied().find(|x| *x == s));
        let heard = self.inner.lock().unwrap().detector.section;
        self.publish(heard);
        self.emit();
    }

    pub fn status(&self, show: &Show) -> Status {
        let i = self.inner.lock().unwrap();
        let paused_s = i.paused_until.map(|t| t.saturating_duration_since(Instant::now()).as_secs() as u32).unwrap_or(0);
        Status {
            running: i.running,
            section: self.forced().unwrap_or(i.detector.section).to_string(),
            history: i.history.iter().cloned().collect(),
            scene: i.pilot.scene.clone(),
            bars_in_scene: i.pilot.bars_in_scene,
            paused_s,
            reason: i.reason.clone(),
            scenes: scenes(show).len(),
            loudness: i.detector.loudness,
            forced: self.forced().map(String::from),
        }
    }

    pub fn running(&self) -> bool {
        self.inner.lock().unwrap().running
    }

    /// Switch on or off. `current` is the scene playing now, so it isn't replaced straight away.
    pub fn set_running(&self, on: bool, current: Option<String>) {
        let mut i = self.inner.lock().unwrap();
        if on && !i.running {
            i.pilot.scene = None;
            if let Some(c) = current {
                i.pilot.set_scene(&c);
            }
            i.reason = "switched on".into();
        }
        i.running = on;
        i.paused_until = None;
    }

    /// You picked a scene: follow it, and hold off switching for the pause time.
    pub fn manual_scene(&self, id: &str, pause_s: u32) {
        self.inner.lock().unwrap().pilot.set_scene(id);
        self.hold_off("you picked a scene; paused", pause_s);
    }

    /// Don't switch scenes for a while.
    pub fn hold_off(&self, why: &str, pause_s: u32) {
        let mut i = self.inner.lock().unwrap();
        if i.running && pause_s > 0 {
            i.paused_until = Some(Instant::now() + Duration::from_secs(pause_s as u64));
            i.reason = why.into();
        }
    }

    /// Nothing is playing any more: pick a scene when it's next time to.
    pub fn no_scene(&self) {
        self.inner.lock().unwrap().pilot.scene = None;
    }

    pub fn resume(&self) {
        self.inner.lock().unwrap().paused_until = None;
    }

    fn emit(&self) {
        let Some((app, show)) = self.app.lock().unwrap().clone() else { return };
        let st = self.status(&show.read().unwrap());
        let _ = app.emit("autopilot", st);
    }

    /// Follow the audio on a thread of its own, sending scene changes to the controls.
    pub fn start(self: &Arc<Self>, app: AppHandle, show: Arc<RwLock<Show>>, features: Arc<Mutex<Features>>, tx: Sender<Input>) {
        *self.app.lock().unwrap() = Some((app, show.clone()));
        let me = self.clone();
        std::thread::Builder::new()
            .name("autopilot".into())
            .spawn(move || {
                let mut last_bar: Option<u64> = None;
                loop {
                    std::thread::sleep(Duration::from_millis(20));
                    let kick = kick_band(&show.read().unwrap().audio.bands);
                    let heard = Heard::new(&features.lock().unwrap(), &kick);
                    let changed = me.inner.lock().unwrap().detector.hear(heard);
                    let bar = heard.beats / 4;
                    let new_bar = last_bar.is_some_and(|b| b != bar);
                    last_bar = Some(bar);
                    if !new_bar && !changed {
                        continue;
                    }
                    let (list, settings) = {
                        let s = show.read().unwrap();
                        (scenes(&s), s.autopilot.clone())
                    };
                    let forced = me.forced();
                    let switch = {
                        let mut i = me.inner.lock().unwrap();
                        let section = i.detector.section;
                        me.publish(section);
                        if i.paused_until.is_some_and(|t| t <= Instant::now()) {
                            i.paused_until = None;
                        }
                        // With silence there's nothing to follow.
                        let quiet = heard.level < 0.02 && forced.is_none();
                        if new_bar && !quiet {
                            i.pilot.bar();
                        }
                        // Scenes change on the bar, except that a drop doesn't wait for one.
                        let time = new_bar || (section == "drop" && forced.is_none());
                        let r = if i.running && i.paused_until.is_none() && time && !quiet {
                            let how = if forced.is_some() { "forced" } else { "detected" };
                            i.pilot.choose(forced.unwrap_or(section), how, &list, &settings)
                        } else {
                            None
                        };
                        if new_bar {
                            i.history.push_back(forced.unwrap_or(section).to_string());
                            while i.history.len() > 32 {
                                i.history.pop_front();
                            }
                        }
                        if let Some((_, why)) = &r {
                            i.reason = why.clone();
                        }
                        r
                    };
                    if let Some((preset, _)) = switch {
                        let _ = tx.send(Input::Autopilot { preset });
                    }
                    me.emit();
                }
            })
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bar of a section, and the scene picked at its end.
    fn bar(p: &mut Pilot, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<(String, String)> {
        p.bar();
        p.choose(section, "detected", scenes, s)
    }

    #[test]
    fn the_kick_is_found_wherever_it_is() {
        let band = |id: &str, detect: &str, enabled| BandDef { id: id.into(), detect: detect.into(), enabled, ..Default::default() };
        assert_eq!(kick_band(&[band("bass", "level", true), band("kick", "transient", true)]), "kick");
        assert_eq!(kick_band(&[band("kick", "transient", true), band("drum", "kick", true)]), "drum");
        assert_eq!(kick_band(&[band("low", "transient", true), band("kick", "kick", false)]), "low");
        assert_eq!(kick_band(&[]), "");
    }

    fn scene(id: &str, sections: &[&str]) -> Scene {
        Scene { id: id.into(), sections: sections.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn switches_scenes_with_the_music() {
        let scenes = [scene("calm", &["breakdown"]), scene("main", &["groove"]), scene("rise", &["build"]), scene("peak", &["drop"])];
        let s = AutopilotSettings { min_bars: 4, max_bars: 0, drop_bars: 1, pause_s: 0, ..Default::default() };
        let mut p = Pilot::new(7);
        let mut log = vec![];
        let track = [("groove", 16), ("breakdown", 8), ("build", 6), ("drop", 16)];
        for (i, sec) in track.iter().flat_map(|(s, n)| std::iter::repeat(*s).take(*n)).enumerate() {
            if let Some((id, why)) = bar(&mut p, sec, &scenes, &s) {
                log.push((i, id, why));
            }
        }
        let got: Vec<(usize, &str)> = log.iter().map(|(i, id, _)| (*i, id.as_str())).collect();
        assert_eq!(got, [(0, "main"), (16, "calm"), (24, "rise"), (30, "peak")], "{log:?}");
        assert_eq!(log[0].2, "starting on groove");
    }

    #[test]
    fn keeps_a_scene_for_the_minimum_bars() {
        let scenes = [scene("a", &["groove"]), scene("b", &["drop"])];
        let s = AutopilotSettings { min_bars: 8, max_bars: 0, drop_bars: 3, pause_s: 0, ..Default::default() };
        let mut p = Pilot::new(1);
        p.set_scene("a");
        assert_eq!(bar(&mut p, "drop", &scenes, &s), None);
        assert_eq!(bar(&mut p, "drop", &scenes, &s), None);
        assert_eq!(bar(&mut p, "drop", &scenes, &s).unwrap().0, "b", "a drop cuts in after drop_bars");
        for _ in 0..7 {
            assert_eq!(bar(&mut p, "groove", &scenes, &s), None);
        }
        assert_eq!(bar(&mut p, "groove", &scenes, &s).unwrap().0, "a");
        // a drop can land partway through a bar
        (0..3).for_each(|_| p.bar());
        assert_eq!(p.choose("drop", "detected", &scenes, &s).unwrap(), ("b".into(), "drop detected".into()));
        assert_eq!(p.choose("drop", "detected", &scenes, &s), None, "once");
    }

    #[test]
    fn falls_back_and_varies() {
        // No drop scene: a drop uses the build scene.
        let scenes = [scene("g1", &["groove"]), scene("g2", &["groove"]), scene("up", &["build"])];
        let s = AutopilotSettings { min_bars: 1, max_bars: 8, drop_bars: 1, pause_s: 0, ..Default::default() };
        let mut p = Pilot::new(3);
        let seen: std::collections::HashSet<String> = (0..40).filter_map(|_| bar(&mut p, "groove", &scenes, &s)).map(|x| x.0).collect();
        assert!(seen.contains("g1") && seen.contains("g2") && !seen.contains("up"), "max_bars rotates groove scenes: {seen:?}");
        let (id, why) = bar(&mut p, "drop", &scenes, &s).unwrap();
        assert_eq!(id, "up");
        assert!(why.contains("no drop scene"), "{why}");
        assert_eq!(bar(&mut p, "groove", &[], &s), None);
    }
}

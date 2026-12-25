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
use crate::model::{AutopilotSettings, BandDef, Show, ENERGY_MAX, SECTIONS};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// The band that hears the kick: a kick detector, one called "kick", or else the first.
fn kick_band(bands: &[BandDef]) -> String {
    let on = || bands.iter().filter(|b| b.enabled);
    on().find(|b| b.detect == "kick").or_else(|| on().find(|b| b.id == "kick")).or(bands.first()).map(|b| b.id.clone()).unwrap_or_default()
}

/// Beats the dim stays after a phrase ends. A kick takes a moment to hear, and without this the
/// old scene would flash at full just before the drop.
const HOLD: f64 = 0.4;

/// Brightness while a drop may be coming: fades over the last bar of a phrase, then back to
/// full when the drop is heard (it's no longer a build), or just after the beat if none is.
pub fn before_drop(section: &str, age: u32, phrase_pos: f64, s: &AutopilotSettings) -> f32 {
    if section != "build" || s.phrase_bars == 0 {
        return 1.0;
    }
    let phrase = s.phrase_bars as f64 * 4.0;
    // Beats into the last bar, running on through the hold.
    let into = (phrase_pos - HOLD).rem_euclid(phrase) + HOLD - (phrase - 4.0);
    // (only when the build was there before that bar, or the lights would jump down)
    if into <= 0.0 || (age as f64) < 4.0 + into.floor() {
        return 1.0;
    }
    1.0 - (into / 4.0).min(1.0) as f32 * (1.0 - s.before_drop.clamp(0.0, 1.0))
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
fn fallbacks(section: &str, energy: u8) -> &'static [&'static str] {
    match section {
        // Chilled: a drop doesn't get its big scene if there's a calmer one.
        "drop" if energy == 0 => &["groove", "build", "drop"],
        "drop" => &["drop", "build", "groove"],
        "build" => &["build", "groove", "drop"],
        "breakdown" => &["breakdown", "groove"],
        _ => &["groove", "breakdown", "build"],
    }
}

/// The scenes for a section, and the section they're tagged for.
fn fitting<'a>(section: &str, energy: u8, scenes: &'a [Scene]) -> Option<(&'static str, Vec<&'a Scene>)> {
    let tagged = |sec: &str, x: &Scene| x.sections.iter().any(|y| y == sec);
    fallbacks(section, energy).iter().find(|sec| scenes.iter().any(|x| tagged(sec, x))).map(|sec| {
        // Full-on: grooves borrow the build scenes too.
        let borrow = energy >= ENERGY_MAX && *sec == "groove" && section == "groove";
        (*sec, scenes.iter().filter(|x| tagged(sec, x) || borrow && tagged("build", x)).collect())
    })
}

/// The section that usually follows.
fn following(section: &str) -> &'static str {
    match section {
        "breakdown" | "build" => "drop",
        "drop" => "groove",
        _ => "breakdown",
    }
}

#[derive(Debug, Clone, Default)]
pub struct Pilot {
    pub scene: Option<String>,
    /// The scene before this one.
    before: Option<String>,
    pub bars_in_scene: u32,
    /// Scenes played, the last one at the end.
    recent: VecDeque<String>,
    /// The scene already picked for when a section is next due one ("any": for `step`).
    planned: HashMap<&'static str, String>,
    /// You stepped to this scene during this section, so it's fine there.
    stepped: Option<String>,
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
        if self.scene.as_deref() != Some(id) {
            self.before = self.scene.replace(id.to_string());
        }
        self.bars_in_scene = 0;
        self.stepped = None;
        self.recent.retain(|x| x != id);
        self.recent.push_back(id.to_string());
        while self.recent.len() > 32 {
            self.recent.pop_front();
        }
        self.planned.retain(|_, x| x != id);
    }

    /// A bar went by.
    pub fn bar(&mut self) {
        self.bars_in_scene += 1;
    }

    /// Pick one of these scenes, other than the one playing, and keep to it until it's played.
    /// Leaves out the half played most recently.
    fn plan(&mut self, key: &'static str, pool: &[&Scene]) -> Option<String> {
        let mut pool: Vec<&str> = pool.iter().map(|x| x.id.as_str()).filter(|x| Some(*x) != self.scene.as_deref()).collect();
        if let Some(p) = self.planned.get(key).filter(|p| pool.contains(&p.as_str())) {
            return Some(p.clone());
        }
        let keep = pool.len().div_ceil(2);
        for old in self.recent.iter().rev() {
            if pool.len() <= keep {
                break;
            }
            pool.retain(|x| x != old);
        }
        let i = (self.random() * pool.len() as f32) as usize;
        let pick = pool.get(i.min(pool.len().checked_sub(1)?))?.to_string();
        self.planned.insert(key, pick.clone());
        Some(pick)
    }

    /// The other scene planned for a section, if there is one.
    fn planned_for(&mut self, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<String> {
        let key = SECTIONS.iter().find(|x| **x == section)?;
        self.plan(key, &fitting(section, s.energy, scenes)?.1)
    }

    /// Does the scene playing suit the section?
    fn fits(&self, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> bool {
        let Some(current) = &self.scene else { return false };
        scenes.iter().any(|x| &x.id == current)
            && (self.stepped.as_deref() == Some(section) || fitting(section, s.energy, scenes).is_some_and(|(_, v)| v.iter().any(|x| &x.id == current)))
    }

    /// Bars to stay on a scene that doesn't suit the section.
    fn wait(section: &str, s: &AutopilotSettings) -> u32 {
        if section == "drop" { s.drop_bars.min(s.min_bars) } else { s.min_bars }.max(1)
    }

    /// The scene to switch to and why, if it's time: asked every bar, and the moment a drop
    /// lands. Changes for variety wait until a `phrase` begins. `how` the section is known: "detected", or "forced" when it's held on a pad.
    pub fn choose(&mut self, section: &str, how: &str, phrase: bool, scenes: &[Scene], s: &AutopilotSettings) -> Option<(String, String)> {
        let s = &s.paced();
        let (wanted, _) = fitting(section, s.energy, scenes)?;
        let reason = if !scenes.iter().any(|x| Some(&x.id) == self.scene.as_ref()) {
            format!("starting on {wanted}")
        } else if !self.fits(section, scenes, s) {
            if self.bars_in_scene < Self::wait(section, s) {
                return None;
            }
            if section == wanted {
                format!("{section} {how}")
            } else if section == "drop" && s.energy == 0 {
                format!("{section} {how}; chilled, so using {wanted}")
            } else {
                format!("{section} {how}; no {section} scene, using {wanted}")
            }
        } else if phrase && s.max_bars > 0 && self.bars_in_scene >= s.max_bars {
            format!("{} bars of {wanted}, changing it up", self.bars_in_scene)
        } else {
            return None;
        };
        let pick = self.planned_for(section, scenes, s)?;
        self.set_scene(&pick);
        Some((pick, reason))
    }

    /// Where Next goes: another scene for this section, or else the nearest that isn't playing.
    fn next(&mut self, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<String> {
        if let Some(p) = self.planned_for(section, scenes, s) {
            return Some(p);
        }
        let others: Vec<&Scene> = scenes.iter().filter(|x| Some(&x.id) != self.scene.as_ref()).collect();
        let near = fallbacks(section, s.energy).iter().map(|sec| others.iter().copied().filter(|x| x.sections.iter().any(|y| y == sec)).collect::<Vec<_>>());
        let pool = near.into_iter().find(|v| !v.is_empty()).unwrap_or(others);
        self.plan("any", &pool)
    }

    /// Go to the next scene now, and count it as right for this section.
    pub fn step(&mut self, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<(String, String)> {
        let pick = self.next(section, scenes, s)?;
        self.set_scene(&pick);
        self.stepped = Some(section.to_string());
        Some((pick, "you asked for the next scene".into()))
    }

    /// You said the last section was wrong: back to the scene before it, if that suits.
    pub fn correct(&mut self, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<(String, String)> {
        if self.fits(section, scenes, s) {
            return None;
        }
        let before = self.before.clone().filter(|b| fitting(section, s.energy, scenes).is_some_and(|(_, v)| v.iter().any(|x| &x.id == b)));
        let pick = before.or_else(|| self.planned_for(section, scenes, s))?;
        self.set_scene(&pick);
        Some((pick, format!("you corrected it: {section}")))
    }

    /// What comes next, if the section goes on: the scene, and in how many bars. No bars when
    /// it only comes if you ask for it. `bar` is counted from a phrase's start.
    pub fn upcoming(&mut self, section: &str, bar: i64, scenes: &[Scene], s: &AutopilotSettings) -> Option<(String, Option<u32>)> {
        let s = &s.paced();
        let Some(planned) = self.planned_for(section, scenes, s) else { return self.next(section, scenes, s).map(|x| (x, None)) };
        let left = |bars: u32| bars.saturating_sub(self.bars_in_scene).max(1);
        let bars = if self.scene.is_none() {
            Some(1)
        } else if !self.fits(section, scenes, s) {
            Some(left(Self::wait(section, s)))
        } else if s.max_bars > 0 {
            let n = left(s.max_bars);
            Some(if s.phrase_bars > 0 { n + (-(bar + n as i64)).rem_euclid(s.phrase_bars as i64) as u32 } else { n })
        } else {
            None
        };
        Some((planned, bars))
    }

    /// The scene that plays when a section begins: maybe the same one.
    pub fn when(&mut self, section: &str, scenes: &[Scene], s: &AutopilotSettings) -> Option<String> {
        if self.fits(section, scenes, s) { self.scene.clone() } else { self.planned_for(section, scenes, s) }
    }
}

/// The scene that follows, for the screen.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Next {
    pub scene: String,
    /// Bars until it plays if the section goes on; missing when it's only for the Next button.
    pub bars: Option<u32>,
    /// The section that usually comes after this one, and its scene.
    pub then: Option<(String, String)>,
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
    /// The bar of the phrase playing, from 1, and how long phrases are (0 = not counted).
    pub phrase_bar: u32,
    pub phrase_bars: u32,
    /// You're keeping this scene until you say otherwise.
    pub stay: bool,
    /// What's coming up.
    pub next: Option<Next>,
}

/// Something you asked for, done on the next tick.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Asked {
    Next,
    Corrected,
}

struct Inner {
    detector: Detector,
    /// Bars since a phrase clearly began.
    bar: i64,
    pilot: Pilot,
    running: bool,
    paused_until: Option<Instant>,
    stay: bool,
    asked: Option<Asked>,
    history: VecDeque<String>,
    reason: String,
}

pub struct Autopilot {
    inner: Mutex<Inner>,
    app: Mutex<Option<(AppHandle, Arc<RwLock<Show>>)>>,
    /// The section in effect, shared with the engine.
    section: Arc<AtomicU8>,
    /// Brightness asked for before a drop, shared with the engine.
    dim: Arc<AtomicU32>,
    forced: Mutex<Option<&'static str>>,
}

impl Autopilot {
    pub fn new(section: Arc<AtomicU8>, dim: Arc<AtomicU32>) -> Arc<Self> {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Arc::new(Self {
            inner: Mutex::new(Inner { detector: Detector::default(), bar: 0, pilot: Pilot::new(seed), running: false, paused_until: None, stay: false, asked: None, history: VecDeque::new(), reason: String::new() }),
            app: Mutex::new(None),
            section,
            dim,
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
        let mut i = self.inner.lock().unwrap();
        let i = &mut *i;
        let phrase_bars = show.autopilot.phrase_bars;
        let list = scenes(show);
        let section = self.forced().unwrap_or(i.detector.section);
        let on_hold = i.stay || i.paused_until.is_some_and(|t| t > Instant::now());
        let next = i.pilot.upcoming(section, i.bar, &list, &show.autopilot).map(|(scene, bars)| {
            let after = following(section);
            let then = i.pilot.when(after, &list, &show.autopilot).map(|x| (after.to_string(), x));
            Next { scene, bars: bars.filter(|_| !on_hold), then: then.filter(|_| !on_hold) }
        });
        let paused_s = i.paused_until.map(|t| t.saturating_duration_since(Instant::now()).as_secs() as u32).unwrap_or(0);
        Status {
            running: i.running,
            section: section.to_string(),
            history: i.history.iter().cloned().collect(),
            scene: i.pilot.scene.clone(),
            bars_in_scene: i.pilot.bars_in_scene,
            paused_s,
            reason: i.reason.clone(),
            scenes: list.len(),
            loudness: i.detector.loudness,
            forced: self.forced().map(String::from),
            phrase_bar: if phrase_bars > 0 { i.bar.rem_euclid(phrase_bars as i64) as u32 + 1 } else { 0 },
            phrase_bars,
            stay: i.stay,
            next,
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
        i.stay = false;
        i.asked = None;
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

    pub fn staying(&self) -> bool {
        self.inner.lock().unwrap().stay
    }

    /// Keep this scene (and any you pick, or step to) until told otherwise.
    pub fn set_stay(&self, on: bool) {
        {
            let mut i = self.inner.lock().unwrap();
            if !i.running || i.stay == on {
                return;
            }
            i.stay = on;
            i.paused_until = None;
            i.reason = if on { "staying, as you asked" } else { "carrying on" }.into();
        }
        self.emit();
    }

    /// Go to the next scene now. Ends a pause, but not a stay.
    pub fn next(&self) {
        let mut i = self.inner.lock().unwrap();
        if i.running {
            i.asked = Some(Asked::Next);
            i.paused_until = None;
        }
    }

    /// The section heard is wrong. (Not while you hold one: it's yours, not heard.)
    pub fn wrong(&self) {
        let mut i = self.inner.lock().unwrap();
        if self.forced().is_none() && i.detector.wrong() {
            i.asked = Some(Asked::Corrected);
        }
    }

    /// Tell the screen how things stand now.
    pub fn emit(&self) {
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
                let mut last_bar: Option<i64> = None;
                let mut last_dim = 1.0f32;
                loop {
                    std::thread::sleep(Duration::from_millis(20));
                    let kick = kick_band(&show.read().unwrap().audio.bands);
                    let heard = Heard::new(&features.lock().unwrap(), &kick);
                    let playing = me.forced().is_none() && heard.level >= 0.02;
                    let (changed, bar, dim, asked) = {
                        let s = show.read().unwrap();
                        let mut i = me.inner.lock().unwrap();
                        let changed = i.detector.hear(heard);
                        let beat = i.detector.phrase_beat(heard.beats);
                        i.bar = beat.div_euclid(4);
                        let on = playing && i.running && !i.stay && i.paused_until.is_none();
                        let dim = if on { before_drop(i.detector.section, i.detector.age(), beat as f64 + heard.phase as f64, &s.autopilot) } else { 1.0 };
                        (changed, i.bar, dim, i.asked.take())
                    };
                    // At a drop, let the scene change go first, or the old scene shows at full for a frame.
                    let landing = changed && dim > last_dim;
                    if !landing {
                        me.dim.store(dim.to_bits(), Ordering::Relaxed);
                        last_dim = dim;
                    }
                    let new_bar = last_bar.is_some_and(|b| b != bar);
                    last_bar = Some(bar);
                    if !new_bar && !changed && asked.is_none() {
                        continue;
                    }
                    let (list, settings) = {
                        let s = show.read().unwrap();
                        (scenes(&s), s.autopilot.clone())
                    };
                    let forced = me.forced();
                    let bpm = features.lock().unwrap().bpm;
                    let (switch, playing_section) = {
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
                        let phrase = settings.phrase_bars == 0 || bar.rem_euclid(settings.phrase_bars as i64) == 0;
                        let now = forced.unwrap_or(section);
                        let follows = i.running && !i.stay && i.paused_until.is_none();
                        let r = match asked {
                            Some(Asked::Next) if i.running => i.pilot.step(now, &list, &settings),
                            Some(Asked::Corrected) if follows => i.pilot.correct(now, &list, &settings),
                            _ if follows && time && !quiet => {
                                let how = if forced.is_some() { "forced" } else { "detected" };
                                i.pilot.choose(now, how, phrase, &list, &settings)
                            }
                            _ => None,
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
                        (r, forced.unwrap_or(section).to_string())
                    };
                    if let Some((preset, _)) = switch {
                        let _ = tx.send(Input::Autopilot { preset, section: playing_section, bpm });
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
        p.choose(section, "detected", true, scenes, s)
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
        assert_eq!(p.choose("drop", "detected", true, &scenes, &s).unwrap(), ("b".into(), "drop detected".into()));
        assert_eq!(p.choose("drop", "detected", true, &scenes, &s), None, "once");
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

    #[test]
    fn variety_waits_for_the_phrase_but_the_music_does_not() {
        let scenes = [scene("g1", &["groove"]), scene("g2", &["groove"]), scene("calm", &["breakdown"])];
        let s = AutopilotSettings { min_bars: 1, max_bars: 5, drop_bars: 1, pause_s: 0, ..Default::default() };
        let mut p = Pilot::new(3);
        p.set_scene("g1");
        let at: Vec<usize> = (1..=24).filter(|bar| { p.bar(); p.choose("groove", "detected", bar % 8 == 0, &scenes, &s).is_some() }).collect();
        assert_eq!(at, [8, 16, 24], "5 bars, then the next phrase");
        p.bar();
        assert_eq!(p.choose("breakdown", "detected", false, &scenes, &s).unwrap().0, "calm", "a new section doesn't wait");
    }

    #[test]
    fn what_is_coming_up_is_what_plays() {
        let scenes = [scene("g1", &["groove"]), scene("g2", &["groove"]), scene("g3", &["groove"]), scene("calm", &["breakdown"]), scene("p1", &["drop"]), scene("p2", &["drop"])];
        for energy in 0..=ENERGY_MAX {
            for phrase_bars in [0, 4, 8] {
                let s = AutopilotSettings { min_bars: 4, max_bars: 10, drop_bars: 2, phrase_bars, energy, ..Default::default() };
                let mut p = Pilot::new(energy as u64);
                let mut expected: Option<(i64, String)> = None;
                let mut then: Option<(&str, String)> = None;
                let mut last = "groove";
                for bar in 0..400i64 {
                    let section = ["groove", "breakdown", "drop"][(bar / 45 % 3) as usize];
                    p.bar();
                    if section != last {
                        // The section that usually follows plays the scene it said it would.
                        if let Some((sec, id)) = then.take().filter(|x| x.0 == section) {
                            assert_eq!(p.when(sec, &scenes, &s), Some(id));
                        }
                        (expected, last) = (None, section);
                    }
                    let phrase = phrase_bars == 0 || bar % phrase_bars as i64 == 0;
                    let got = p.choose(section, "detected", phrase, &scenes, &s).map(|x| x.0);
                    if let Some((at, id)) = &expected {
                        assert_eq!(got.as_ref(), (bar == *at).then_some(id), "bar {bar}, energy {energy}, phrases {phrase_bars}");
                    }
                    expected = p.upcoming(section, bar, &scenes, &s).and_then(|(id, n)| Some((bar + n? as i64, id)));
                    then = p.when(following(section), &scenes, &s).map(|x| (following(section), x));
                }
            }
        }
    }

    #[test]
    fn next_goes_on_at_once_and_stays_put() {
        let s = AutopilotSettings { min_bars: 8, max_bars: 0, drop_bars: 2, pause_s: 0, ..Default::default() };
        // one scene per section: Next still goes somewhere, and isn't taken back in the same section
        let scenes = [scene("calm", &["breakdown"]), scene("main", &["groove"]), scene("rise", &["build"]), scene("peak", &["drop"])];
        let mut p = Pilot::new(2);
        p.set_scene("peak");
        assert_eq!(p.upcoming("drop", 0, &scenes, &s), Some(("rise".into(), None)));
        assert_eq!(p.step("drop", &scenes, &s).unwrap().0, "rise");
        assert!((0..30).all(|_| bar(&mut p, "drop", &scenes, &s).is_none()));
        assert_eq!(bar(&mut p, "groove", &scenes, &s).unwrap().0, "main", "a new section carries on as usual");
        assert_eq!(p.step("groove", &scenes[1..2], &s), None, "nothing else to play");
        // several: each gets its turn
        let many: Vec<Scene> = (0..6).map(|i| scene(&format!("s{i}"), &["groove"])).collect();
        let mut last: Vec<String> = vec![];
        for _ in 0..60 {
            let (id, _) = p.step("groove", &many, &s).unwrap();
            assert!(!last.iter().rev().take(2).any(|x| x == &id), "{id} again after {last:?}");
            last.push(id);
        }
        assert!(many.iter().all(|x| last.contains(&x.id)));
    }

    #[test]
    fn a_wrong_drop_goes_back_to_the_scene_before() {
        let scenes = [scene("g1", &["groove"]), scene("g2", &["groove"]), scene("g3", &["groove"]), scene("peak", &["drop"]), scene("both", &["groove", "drop"])];
        let s = AutopilotSettings { min_bars: 8, ..Default::default() };
        for seed in 0..8 {
            let mut p = Pilot::new(seed);
            p.set_scene("g2");
            p.set_scene("peak");
            assert_eq!(p.correct("groove", &scenes, &s).unwrap().0, "g2");
            p.set_scene("both");
            assert_eq!(p.correct("groove", &scenes, &s), None, "it suits both");
        }
    }

    #[test]
    fn energy_sets_the_pace_and_the_scenes() {
        let scenes = [scene("main", &["groove"]), scene("rise", &["build"]), scene("peak", &["drop"])];
        let with = |energy| AutopilotSettings { min_bars: 4, max_bars: 16, drop_bars: 1, phrase_bars: 0, energy, ..Default::default() };
        let drop = |energy| { let mut p = Pilot::new(1); p.choose("drop", "detected", true, &scenes, &with(energy)).unwrap().0 };
        assert_eq!([0, 1, 2, 4].map(drop), ["main", "peak", "peak", "peak"]);
        let two = [scene("a", &["groove"]), scene("b", &["groove"])];
        let after = |energy| {
            let mut p = Pilot::new(1);
            p.set_scene("a");
            (1..100).find(|_| bar(&mut p, "groove", &two, &with(energy)).is_some()).unwrap()
        };
        assert_eq!([0, 1, 2, 3, 4].map(after), [32, 24, 16, 12, 8]);
        // full-on, a groove may play the build scene
        let mut p = Pilot::new(1);
        p.set_scene("main");
        assert_eq!(p.planned_for("groove", &scenes, &with(2)), None);
        assert_eq!(p.planned_for("groove", &scenes, &with(4)), Some("rise".into()));
    }

    #[test]
    fn dims_over_the_last_bar_before_a_drop() {
        let s = AutopilotSettings { phrase_bars: 8, before_drop: 0.4, ..Default::default() };
        let at = |beat: f64| before_drop("build", 20, beat, &s);
        assert_eq!((at(1.0), at(16.0), at(28.0)), (1.0, 1.0, 1.0));
        assert!((at(30.0) - 0.7).abs() < 0.01);
        assert!(at(31.99) < 0.41);
        assert!(at(32.0) < 0.41 && at(32.3) < 0.41, "held while the drop's kick is heard");
        assert_eq!((at(32.5), at(-31.5)), (1.0, 1.0), "no drop: back just after the beat");
        // a build heard only during the last bar doesn't jump down
        assert_eq!((before_drop("build", 3, 30.0, &s), before_drop("build", 5, 32.1, &s)), (1.0, 1.0));
        assert!((before_drop("groove", 20, 31.0, &s), before_drop("build", 2, 31.0, &s)) == (1.0, 1.0));
        for off in [AutopilotSettings { phrase_bars: 0, ..s.clone() }, AutopilotSettings { before_drop: 1.0, ..s.clone() }] {
            assert_eq!(before_drop("build", 20, 31.0, &off), 1.0);
        }
    }
}

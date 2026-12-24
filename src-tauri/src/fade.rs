//! Fading from one scene to the next.
//!
//! The scene going out keeps running, with its own routes and state, underneath the one coming
//! in, so chases and beats carry on through the fade. A scene picked mid-fade fades in from
//! whatever shows at that moment.

use crate::engine::{is_colour_light, nearest_allowed, off_value, Key};
use crate::model::{ChannelDef, FadeSettings, Fixture, Preset, Show};
use std::collections::HashMap;
use std::time::Instant;

/// A scene change for the engine to fade. It's sent while the show is locked for the change, so
/// the engine never sees one without the other.
#[derive(Debug, Clone)]
pub struct Change {
    /// 0 = cut.
    pub ms: u32,
    pub at: Instant,
    /// What played before: which routes were on, the values set by hand, the scene.
    pub routes: HashMap<String, bool>,
    pub manual: HashMap<Key, u8>,
    pub scene: Option<(String, Instant)>,
    /// The values set by hand just after.
    pub manual_after: HashMap<Key, u8>,
}

/// The longest a scene takes to fade in.
const LONGEST_MS: u32 = 60_000;

/// How long a scene you pick takes to fade in. Drop scenes cut, unless they say otherwise.
pub fn by_hand(p: Option<&Preset>, s: &FadeSettings) -> u32 {
    let drop = p.is_some_and(|p| p.sections.len() == 1 && p.sections[0] == "drop");
    p.and_then(|p| p.fade_ms).unwrap_or(if drop { 0 } else { s.hand_ms }).min(LONGEST_MS)
}

/// How long a scene the autopilot picks takes to fade in: a number of beats, or a cut in a drop.
pub fn by_autopilot(p: Option<&Preset>, s: &FadeSettings, section: &str, bpm: f32) -> u32 {
    let beat = 60_000.0 / if bpm > 0.0 { bpm } else { 120.0 };
    let usual = if section == "drop" { 0 } else { (s.auto_beats as f32 * beat) as u32 };
    p.and_then(|p| p.fade_ms).unwrap_or(usual).min(LONGEST_MS)
}

/// Can a channel pass through the values between these two? Not when they do something else
/// on the way, like the strobe range of a dimmer. (Off, at the bottom, is fine to leave.)
fn smooth(ch: &ChannelDef, from: u8, to: u8) -> bool {
    let (lo, hi) = (from.min(to), from.max(to));
    let dimmer = ch.group == "intensity";
    ch.capabilities.iter().filter(|c| c.min <= hi && c.max >= lo && !(dimmer && c.min == 0 && c.max < 128)).count() <= 1
}

/// A channel `t` (0..1) of the way through a fade.
fn channel(ch: &ChannelDef, held: bool, from: u8, to: u8, t: f32) -> u8 {
    if from == to {
        return to;
    }
    let words = format!("{} {}", ch.key, ch.name).to_lowercase();
    let blends = match ch.group.as_str() {
        "intensity" => true,
        "color" => is_colour_light(ch) || words.contains("temp"),
        // (the fine half of a position can't be blended on its own)
        "pan" | "tilt" if words.contains("fine") => return to,
        "pan" | "tilt" => true,
        "fog" => return to,
        "strobe" if to == off_value(ch) => return to,
        _ => false,
    };
    if blends && !held && smooth(ch, from, to) {
        (from as f32 + (to as f32 - from as f32) * t).round() as u8
    } else if t < 0.5 {
        from
    } else {
        to
    }
}

/// Blend a fixture's values into those coming in.
pub fn blend(show: &Show, fx: &Fixture, from: &[u8], to: &mut [u8], t: f32, yours: &dyn Fn(&str) -> bool) {
    let Some(p) = show.profiles.iter().find(|p| p.id == fx.profile_id) else { return };
    let Some(mode) = p.mode(&fx.mode) else { return };
    // (a fixture turned off or changed during the fade is simply as it is now)
    if !fx.enabled || from.len() != to.len() {
        return;
    }
    for (i, key) in mode.channels.iter().enumerate() {
        let Some(ch) = p.channel(key).filter(|_| !yours(key)) else { continue };
        let limit = fx.limits.get(key);
        let v = channel(ch, limit.is_some_and(|l| l.min_hold_ms > 0), from[i], to[i], t);
        to[i] = if v != to[i] && ch.value_blocked(v) { nearest_allowed(ch, v, limit) } else { v };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Capability;

    fn ch(group: &str, key: &str, ranges: &[(u8, u8)]) -> ChannelDef {
        let capabilities = ranges.iter().map(|(min, max)| Capability { min: *min, max: *max, ..Default::default() }).collect();
        ChannelDef { key: key.into(), group: group.into(), capabilities, ..Default::default() }
    }

    #[test]
    fn channels_blend_only_when_the_values_between_mean_something() {
        let at = |c: &ChannelDef, from, to| [0.25, 0.75].map(|t| channel(c, false, from, to, t));
        assert_eq!(at(&ch("intensity", "dimmer", &[]), 0, 200), [50, 150]);
        assert_eq!(at(&ch("color", "red", &[(0, 255)]), 200, 0), [150, 50]);
        assert_eq!(at(&ch("pan", "pan", &[]), 0, 200), [50, 150]);
        assert_eq!(at(&ch("pan", "pan_fine", &[]), 0, 200), [200, 200]);
        // a wheel or a pattern swaps halfway
        assert_eq!(at(&ch("color", "color_wheel", &[]), 0, 200), [0, 200]);
        assert_eq!(at(&ch("pattern", "gobo", &[]), 0, 200), [0, 200]);
        // a dimmer with a strobe range doesn't pass through it
        let combo = ch("intensity", "dimmer", &[(0, 7), (8, 134), (135, 239), (240, 255)]);
        assert_eq!(at(&combo, 0, 100), [25, 75]);
        assert_eq!(at(&combo, 0, 255), [0, 255]);
        // fog never lingers, and a strobe stops at once but starts halfway
        assert_eq!(at(&ch("fog", "fog", &[]), 200, 0), [0, 0]);
        assert_eq!(at(&ch("strobe", "strobe", &[]), 200, 0), [0, 0]);
        assert_eq!(at(&ch("strobe", "strobe", &[]), 0, 200), [0, 200]);
        // a value that must be held isn't changed every frame
        assert_eq!(channel(&ch("intensity", "dimmer", &[]), true, 0, 200, 0.25), 0);
    }

    #[test]
    fn drops_cut_and_a_scene_can_say_otherwise() {
        let s = FadeSettings { hand_ms: 1000, auto_beats: 4 };
        let scene = |sections: &[&str], fade_ms| Preset { sections: sections.iter().map(|x| x.to_string()).collect(), fade_ms, ..Default::default() };
        let (calm, drop, slow) = (scene(&["breakdown"], None), scene(&["drop"], None), scene(&["drop"], Some(3000)));
        assert_eq!([&calm, &drop, &slow].map(|p| by_hand(Some(p), &s)), [1000, 0, 3000]);
        assert_eq!(by_hand(Some(&scene(&["build", "drop"], None)), &s), 1000);
        assert_eq!(by_hand(None, &s), 1000);
        assert_eq!(by_autopilot(Some(&calm), &s, "breakdown", 120.0), 2000);
        assert_eq!(by_autopilot(Some(&calm), &s, "breakdown", 0.0), 2000);
        assert_eq!(by_autopilot(Some(&calm), &s, "drop", 120.0), 0);
        assert_eq!(by_autopilot(Some(&slow), &s, "drop", 120.0), 3000);
    }
}

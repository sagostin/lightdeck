//! Which part of a track is playing: breakdown, groove, build or drop.
//!
//! Listens to four things: the kick, the power of the lows (kick and bass), of the highs, and
//! the overall loudness. All are judged against this music's own usual levels and kick pattern,
//! so quiet rooms, compressed masters and half-time beats work alike.
//!
//! - **Breakdown**: the kick or the bass has gone.
//! - **Build**: the highs or the loudness climb bar after bar.
//! - **Drop**: kick and bass come back after a break, or everything jumps in loudness. It's an
//!   event: a steady loud groove is still a groove, and a drop settles into one.

use crate::audio::Features;
use std::collections::VecDeque;

/// Beats remembered (64 bars), so a long breakdown doesn't become the usual.
const HISTORY: usize = 256;
/// A break shorter than this is a fill: the section before it carries on.
const BREAK: u32 = 8;
/// How long a drop lasts: one no louder than the music before the break, and one that is.
const DROP: (u32, u32) = (64, 128);
/// Beats a section isn't heard again after you said it was wrong.
const RULED_OUT: u32 = 32;

/// What's heard at one moment.
#[derive(Debug, Clone, Copy, Default)]
pub struct Heard {
    pub beats: u64,
    /// 0..1 within the beat.
    pub phase: f32,
    /// 0..1 overall level, for telling silence.
    pub level: f32,
    pub power: f32,
    pub low: f32,
    pub high: f32,
    /// The kick band's hit counter.
    pub kicks: u64,
}

impl Heard {
    pub fn new(f: &Features, kick_band: &str) -> Self {
        let kicks = f.band(kick_band).map_or(0, |b| b.hits);
        Self { beats: f.beats, phase: f.beat_phase, level: f.level, power: f.power, low: f.low, high: f.high, kicks }
    }
}

/// Overall, low and high power.
type Powers = [f32; 3];
const LOUD: usize = 0;
const LOW: usize = 1;
const HIGH: usize = 2;

fn db(p: f32) -> f32 {
    10.0 * p.max(1e-9).log10()
}

fn percentile(mut v: Vec<f32>, p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * p).round() as usize]
}

/// Mean power over some readings.
#[derive(Debug, Clone, Copy, Default)]
struct Mean {
    sum: Powers,
    n: u32,
}

impl Mean {
    fn add(&mut self, p: Powers) {
        (0..3).for_each(|i| self.sum[i] += p[i]);
        self.n += 1;
    }
    fn get(&self) -> Powers {
        self.sum.map(|s| s / self.n.max(1) as f32)
    }
}

#[derive(Debug, Clone, Copy)]
struct Beat {
    power: Powers,
    /// The last four beats together, in dB.
    bar: Powers,
    /// Strongest lows within the beat, in dB.
    peak: f32,
    /// Kicks heard, and hits of the kick band whether or not they were like the kick.
    kicks: u32,
    hits: u32,
    /// The beat its first hit landed nearest.
    hit_at: u64,
}

#[derive(Debug, Clone)]
pub struct Detector {
    pub section: &'static str,
    /// Where the music sits between its quiet and loud parts, 0..1.
    pub loudness: f32,
    beats: VecDeque<Beat>,
    beat: Option<u64>,
    now: Mean,
    peak_now: f32,
    kicks_now: u32,
    /// The beats the first hit in this beat, and the last hit of all, landed nearest.
    hit_at: u64,
    last_hit_at: u64,
    hits: Option<u64>,
    /// The last few readings, for reacting within a beat.
    recent: VecDeque<Powers>,
    /// Readings since the last kick.
    after_kick: u32,
    /// Beats since the last kick, and the gaps between kicks lately.
    since_kick: u32,
    gaps: VecDeque<u32>,
    /// How strong the lows of the last kicks were, in dB.
    kick_peaks: VecDeque<f32>,
    /// Beats in this section.
    age: u32,
    /// Beats since the kick or the bass went, and the section and loudness before that.
    broke: u32,
    before: (&'static str, f32),
    before_bar: Powers,
    /// Loudest bar of the drop, or highest highs of the build, and beats since it last rose.
    top: f32,
    flat: u32,
    /// Beats in a row with the kick band hitting as often as the kick does.
    beating: u32,
    /// Readings of silence in a row.
    silent: u32,
    /// The beat a phrase last clearly began on, and the one before that.
    phrase: Option<u64>,
    phrase_before: Option<u64>,
    /// The section you said was wrong, and for how many more beats.
    ruled_out: (&'static str, u32),
}

impl Default for Detector {
    fn default() -> Self {
        Self {
            section: "groove",
            loudness: 0.5,
            beats: VecDeque::new(),
            beat: None,
            now: Mean::default(),
            peak_now: 0.0,
            kicks_now: 0,
            hit_at: 0,
            last_hit_at: 0,
            hits: None,
            recent: VecDeque::new(),
            after_kick: u32::MAX,
            since_kick: 0,
            gaps: VecDeque::new(),
            kick_peaks: VecDeque::new(),
            age: 0,
            broke: 0,
            before: ("groove", f32::MAX),
            before_bar: [f32::MAX; 3],
            top: f32::MIN,
            flat: 0,
            beating: 0,
            silent: 0,
            phrase: None,
            phrase_before: None,
            ruled_out: ("", 0),
        }
    }
}

impl Detector {
    /// Feed what's heard now (about every 20 ms). Returns whether the section changed.
    pub fn hear(&mut self, h: Heard) -> bool {
        let was = self.section;
        let kicks = self.hits.map_or(0, |x| h.kicks.saturating_sub(x)) as u32;
        self.hits = Some(h.kicks);
        if h.level < 0.02 || h.power < 1e-8 {
            self.silent += 1;
            if self.silent == 400 {
                // 8 s of nothing: whatever comes next is new music.
                *self = Self { hits: self.hits, silent: self.silent, ..Self::default() };
            }
            return self.section != was;
        }
        self.silent = 0;
        let p = [h.power, h.low, h.high];
        self.recent.push_back(p);
        if self.recent.len() > 8 {
            self.recent.pop_front();
        }
        self.after_kick = if kicks > 0 { 0 } else { self.after_kick.saturating_add(1) };
        if self.beat.is_some_and(|b| h.beats > b + 1) {
            self.phrase = Some(h.beats); // you set the 1
        }
        // The beat that just ended doesn't include this reading.
        if self.beat != Some(h.beats) {
            if self.beat.is_some() && self.now.n > 0 {
                self.beat_done();
            }
            self.beat = Some(h.beats);
            self.now = Mean::default();
            (self.peak_now, self.kicks_now) = (0.0, 0);
        }
        self.now.add(p);
        self.peak_now = self.peak_now.max(h.low);
        if kicks > 0 {
            self.last_hit_at = h.beats + (h.phase > 0.5) as u64;
            if self.kicks_now == 0 {
                self.hit_at = self.last_hit_at;
            }
        }
        self.kicks_now += kicks;
        if matches!(self.section, "breakdown" | "build") && self.is_back() {
            self.come_back(self.back_at());
        }
        self.section != was
    }

    /// Beats since a phrase began. Phrases are counted from what gives them away: a drop, or
    /// the kick stopping or starting; before that, from the clock's bars.
    pub fn phrase_beat(&self, beats: u64) -> i64 {
        beats as i64 - self.phrase.unwrap_or(0) as i64
    }

    /// Beats in this section.
    pub fn age(&self) -> u32 {
        self.age
    }

    fn may_be(&self, section: &str) -> bool {
        self.ruled_out.1 == 0 || self.ruled_out.0 != section
    }

    /// You say this isn't the section playing: go back to what it must be then, and don't
    /// hear the same thing again for a while. A drop after a break still counts. Returns
    /// whether the section changed (a groove is what's left when nothing else is).
    pub fn wrong(&mut self) -> bool {
        let was = self.section;
        let now = match was {
            "groove" => return false,
            "build" if self.broke >= BREAK => "breakdown",
            _ => "groove",
        };
        if was == "breakdown" {
            // The music is simply like this now: forget what it was like before.
            let keep = (self.broke as usize).clamp(4, 32).min(self.beats.len());
            self.beats.drain(..self.beats.len() - keep);
            self.kick_peaks.clear();
        }
        if now == "groove" {
            self.since_kick = 0;
        }
        self.ruled_out = (was, RULED_OUT);
        self.enter(now);
        true
    }

    fn phrase_began(&mut self, beat: u64) {
        self.phrase_before = self.phrase;
        self.phrase = Some(beat);
    }

    /// The bar line nearest a beat, in the bars counted so far.
    fn bar_line(&self, beat: u64) -> u64 {
        let from = self.phrase.unwrap_or(0) as i64;
        (from + (beat as i64 - from + 2).div_euclid(4) * 4).max(0) as u64
    }

    fn enter(&mut self, section: &'static str) {
        if self.section != section {
            self.section = section;
            self.age = 0;
            self.flat = 0;
            self.top = f32::MIN;
        }
    }

    /// The bar that ended `ago` beats back.
    fn bar(&self, ago: usize, what: usize) -> Option<f32> {
        self.beats.len().checked_sub(1 + ago).map(|i| self.beats[i].bar[what])
    }

    /// The usual low end of a full bar, in dB.
    fn usual_low(&self) -> f32 {
        percentile(self.beats.iter().map(|b| b.bar[LOW]).collect(), 0.8)
    }

    /// Beats between kicks in this music: 1 for four on the floor, 4 for one a bar.
    fn kick_gap(&self) -> u32 {
        percentile(self.gaps.iter().map(|g| *g as f32).collect(), 0.75).clamp(1.0, 8.0) as u32
    }

    fn knows_the_kick(&self) -> bool {
        self.gaps.len() >= 6
    }

    /// The highs or the loudness climbed in each of the last three bars, by `step` dB or more
    /// each and `total` in all. (Something new coming in is one step up, not a climb.)
    fn climbs(&self, step: f32, total: f32) -> bool {
        [HIGH, LOUD].iter().any(|w| {
            let v: Vec<f32> = [12, 8, 4, 0].iter().filter_map(|a| self.bar(*a, *w)).collect();
            v.len() == 4 && v.windows(2).all(|x| x[1] - x[0] >= step) && v[3] - v[0] >= total
        })
    }

    /// Are lows this strong a real kick? Bass notes and hats set the kick band off too, but
    /// weaker than the kick does, or with hardly any low end.
    fn like_a_kick(&self, peak: f32, loud: f32) -> bool {
        // During a break, remember the kick from before it: anything there now is weaker.
        // (Not for ever: the next track may just be quieter.)
        let on_break = matches!(self.section, "breakdown" | "build") && self.broke < 160;
        let usual = if on_break && self.kick_peaks.len() >= 8 {
            percentile(self.kick_peaks.iter().copied().collect(), 0.5)
        } else {
            let lately: Vec<f32> = self.beats.iter().rev().take(64).map(|b| b.peak).collect();
            if lately.len() < 16 { f32::MIN } else { percentile(lately, 0.75) }
        };
        // With the beat going, allow for a quieter part.
        peak > loud - 12.0 && peak > usual - if on_break { 3.0 } else { 4.5 }
    }

    /// The kick band hits as often as this music's kick, over the last bar.
    fn hits_like_the_kick(&self) -> bool {
        self.beats.len() >= 4 && self.beats.iter().rev().take(4).filter(|b| b.hits > 0).count() as u32 >= (4 / self.kick_gap()).max(1)
    }

    /// Everything went down together with the beat still going: the volume changed, not the
    /// music. Remembered levels follow it.
    fn turned_down(&mut self) -> bool {
        let now = self.beats.back().unwrap().bar;
        let by: Vec<f32> = (0..3).map(|i| now[i] - self.before_bar[i]).collect();
        let (least, most) = (by.iter().copied().fold(f32::MAX, f32::min), by.iter().copied().fold(f32::MIN, f32::max));
        if most > -2.0 || most - least > 2.0 {
            return false;
        }
        let shift = by[LOUD];
        for b in self.beats.iter_mut().rev().skip(self.broke as usize) {
            b.bar.iter_mut().for_each(|x| *x += shift);
            b.peak += shift;
        }
        self.kick_peaks.iter_mut().for_each(|x| *x += shift);
        self.since_kick = 0;
        true
    }

    fn beat_done(&mut self) {
        let power = self.now.get();
        let peak = db(self.peak_now);
        let hits = self.kicks_now;
        if !self.like_a_kick(peak, db(power[LOUD])) {
            self.kicks_now = 0;
        } else if self.kicks_now > 0 {
            self.kick_peaks.push_back(peak);
            if self.kick_peaks.len() > 64 {
                self.kick_peaks.pop_front();
            }
        }
        let mut bar = Mean::default();
        bar.add(power);
        self.beats.iter().rev().take(3).for_each(|b| bar.add(b.power));
        self.beats.push_back(Beat { power, bar: bar.get().map(db), peak, kicks: self.kicks_now, hits, hit_at: self.hit_at });
        if self.beats.len() > HISTORY {
            self.beats.pop_front();
        }
        self.since_kick += 1;
        if self.kicks_now > 0 {
            if self.since_kick <= 8 {
                self.gaps.push_back(self.since_kick);
                if self.gaps.len() > 32 {
                    self.gaps.pop_front();
                }
            }
            self.since_kick = 0;
        }
        self.age += 1;
        self.ruled_out.1 = self.ruled_out.1.saturating_sub(1);

        let loud = self.bar(0, LOUD).unwrap();
        let all: Vec<f32> = self.beats.iter().map(|b| b.bar[LOUD]).collect();
        let (lo, mid, hi) = (percentile(all.clone(), 0.1), percentile(all.clone(), 0.5), percentile(all, 0.9));
        self.loudness = (1.0 - (hi - loud) / (hi - lo).max(10.0)).clamp(0.0, 1.0);

        let no_kick = self.since_kick >= (2 * self.kick_gap()).max(4) + 1;
        // (two bars overlapping: one bar without them is a fill)
        let thin = |ago| self.bar(ago, LOW).is_some_and(|l| l < self.usual_low() - 8.0);
        // (just after a drop, the last bars are still the break's)
        let landing = self.section == "drop" && self.age <= 6;
        let no_low = self.beats.len() >= 16 && !landing && thin(0) && thin(1);
        let broken = no_kick || no_low;
        self.beating = if self.hits_like_the_kick() { self.beating + 1 } else { 0 };

        match self.section {
            "groove" | "drop" => {
                if broken && self.section == "drop" && self.age <= 8 && self.broke >= BREAK {
                    self.broke += self.age; // it wasn't the drop after all
                    self.phrase = self.phrase_before;
                    self.enter("build");
                } else if broken && self.may_be("breakdown") {
                    let i = self.beats.len().saturating_sub(10);
                    self.before_bar = self.beats[i].bar;
                    self.before = (self.section, self.before_bar[LOUD]);
                    self.broke = self.since_kick.max(4);
                    // It began when the next kick was due. An even kick tells which beat that
                    // was; otherwise it's the nearest bar line.
                    let starting = self.beat.unwrap_or(0) + 1;
                    let gap = self.kick_gap();
                    let even = self.gaps.len() >= 6 && self.gaps.iter().rev().take(6).all(|g| *g == gap);
                    self.phrase_began(if even && self.since_kick >= gap {
                        (starting + gap as u64).saturating_sub(1 + self.since_kick as u64)
                    } else {
                        self.bar_line(starting.saturating_sub(self.broke as u64))
                    });
                    self.enter("breakdown");
                } else if self.section == "drop" {
                    self.top = self.top.max(loud);
                    self.flat = if loud < self.top - 3.0 { self.flat + 1 } else { 0 };
                    let louder = self.top > self.before.1 + 1.5;
                    if self.flat >= 4 || self.age >= if louder { DROP.1 } else { DROP.0 } {
                        self.enter("groove");
                    }
                } else if self.age >= 16 && self.jumped(loud, mid) && self.may_be("drop") {
                    self.before = ("groove", mid);
                    self.broke = 0;
                    let began = self.beat.unwrap_or(0).saturating_sub(1);
                    self.phrase_began(self.bar_line(began));
                    self.enter("drop");
                } else if self.age >= 16 && self.climbs(0.8, 4.0) && self.may_be("build") {
                    self.before = ("groove", mid);
                    self.broke = 0;
                    self.enter("build");
                }
            }
            _ => {
                self.broke += 1;
                if self.broke < 48 && self.beating >= 4 && self.turned_down() {
                    self.phrase = self.phrase_before;
                    self.enter(self.before.0);
                    return;
                }
                if self.broke >= 48 && self.beating >= 48 && !self.climbs(0.4, 2.0) {
                    // A beat has gone on for 12 bars: this is how the music is now.
                    self.beats.drain(..self.beats.len() - 32);
                    self.kick_peaks.clear();
                    self.since_kick = 0;
                    self.enter("groove");
                    return;
                }
                if self.section == "breakdown" {
                    if self.broke >= 16 && self.climbs(0.4, 2.0) && self.may_be("build") {
                        self.enter("build");
                    }
                    return;
                }
                let high = self.bar(0, HIGH).unwrap().max(loud);
                self.flat = if high > self.top + 0.2 || self.climbs(0.4, 2.0) { 0 } else { self.flat + 1 };
                self.top = self.top.max(high);
                if !broken && self.broke < BREAK {
                    // Climbing over a kick that never stopped.
                    self.broke = 0;
                    if self.jumped(loud, mid) {
                        self.enter("drop");
                    } else if self.flat >= 8 {
                        self.enter("groove");
                    }
                } else if self.flat >= 8 && high < self.top - 3.0 || self.flat >= 32 {
                    self.enter("breakdown");
                }
            }
        }
    }

    /// Clearly louder than any of the last four bars, and than this music usually is.
    fn jumped(&self, loud: f32, usual: f32) -> bool {
        let before: Vec<f32> = [4, 8, 12, 16].iter().filter_map(|a| self.bar(*a, LOUD)).collect();
        before.len() == 4 && before.iter().all(|b| loud > b + 2.0) && loud > usual + 1.5
    }

    /// Kick and bass are there again, judged within the beat so a drop is on time.
    fn is_back(&self) -> bool {
        // (~100 ms after a kick, when its low end has built up)
        if self.section == "build" && self.broke < BREAK || !(3..8).contains(&self.after_kick) {
            return false;
        }
        let of = |what: usize| db(self.recent.iter().map(|p| p[what]).fold(0.0, f32::max));
        let (peak, loud) = (of(LOW), of(LOUD));
        // The lows must also step up from what the break had.
        let during = self.beats.iter().rev().skip(2).take(6).map(|b| b.peak).fold(f32::MIN, f32::max);
        if !self.like_a_kick(peak, loud) || (self.broke >= BREAK && peak < during + 1.5) {
            return false;
        }
        // After a build, the first kick is the drop. Otherwise it takes the pattern coming back.
        let lately = self.kicks_now + self.beats.iter().rev().take(4).map(|b| b.kicks).sum::<u32>();
        lately >= if self.one_is_enough() { 1 } else { 2 }
    }

    fn one_is_enough(&self) -> bool {
        self.section == "build" || self.kick_gap() >= 4
    }

    /// The beat the kick came back on: the first of those that `is_back` counted.
    fn back_at(&self) -> u64 {
        if self.one_is_enough() {
            return self.last_hit_at;
        }
        let lately = self.beats.iter().rev().take(4).filter(|b| b.kicks > 0).map(|b| b.hit_at);
        lately.chain((self.kicks_now > 0).then_some(self.hit_at)).min().unwrap_or(self.last_hit_at)
    }

    fn come_back(&mut self, beat: u64) {
        let next = if self.section == "build" || (self.broke >= BREAK && self.knows_the_kick()) {
            "drop"
        } else if self.broke < BREAK {
            self.before.0
        } else {
            "groove" // an intro ends: nothing has dropped yet
        };
        self.since_kick = 0;
        if self.broke >= BREAK {
            self.phrase_began(beat);
        } else if self.section == "breakdown" {
            self.phrase = self.phrase_before; // only a fill
        }
        self.enter(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Analyzer, AudioParams};
    use crate::model::default_bands;
    use std::f64::consts::TAU;
    use std::sync::{Arc, Mutex};

    const SR: u32 = 48000;

    /// How a part of a test track sounds.
    #[derive(Clone, Copy, Default)]
    struct Mix {
        kick: f64,
        bass: f64,
        hat: f64,
        snare: f64,
        pad: f64,
        /// Noise sweep and snare roll that grow through the part.
        riser: f64,
        /// The pad fades out through the part (so a riser adds no loudness).
        fade: bool,
        volume: f64,
    }

    /// (what it is, bars, how it sounds)
    type Part = (&'static str, usize, Mix);

    struct Track {
        name: &'static str,
        bpm: f64,
        /// Kicks and snares, in beats from the start of the bar.
        kicks: &'static [f64],
        snares: &'static [f64],
        parts: Vec<Part>,
    }

    fn noise(x: &mut u32) -> f64 {
        *x ^= *x << 13;
        *x ^= *x >> 17;
        *x ^= *x << 5;
        *x as f64 / 2147483648.0 - 1.0
    }

    impl Track {
        fn bars(&self) -> Vec<&'static str> {
            self.parts.iter().flat_map(|p| std::iter::repeat(p.0).take(p.1)).collect()
        }

        fn sample(&self, s: f64, rng: &mut u32) -> f32 {
            let beat = s * self.bpm / 60.0;
            let (bar, in_bar) = ((beat / 4.0) as usize, beat % 4.0);
            let secs = |b: f64| b * 60.0 / self.bpm;
            let mut start = 0;
            let Some((_, len, m)) = self.parts.iter().find(|p| { start += p.1; bar < start }).copied() else { return 0.0 };
            let through = (beat / 4.0 - (start - len) as f64) / len as f64;
            // seconds since the last of these, wrapping round the bar
            let since = |at: &[f64]| at.iter().map(|a| secs((in_bar - a).rem_euclid(4.0))).fold(9.0, f64::min);
            // every bar is played a little differently
            let human = 1.0 + 0.06 * ((bar * 7919 % 13) as f64 / 6.0 - 1.0);
            let p = since(self.kicks);
            let mut out = 0.002 * noise(rng);
            out += m.kick * human * 0.6 * (-p * 18.0).exp() * (TAU * (50.0 * p + 3.0 * (1.0 - (-30.0 * p).exp()))).sin();
            out += m.snare * 0.3 * (-since(self.snares) * 25.0).exp() * noise(rng);
            out += m.hat * 0.2 * (-secs((beat + 0.5) % 1.0) * 80.0).exp() * noise(rng);
            if (beat * 2.0) % 1.0 < 0.8 {
                out += m.bass * human * 0.25 * (TAU * [55.0, 65.4, 49.0, 73.4][(beat * 2.0) as usize % 4] * s).sin();
            }
            let chord = [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7]][bar / 2 % 2];
            let swell = if m.fade { 1.0 - 0.7 * through } else { 1.0 };
            out += m.pad * swell * 0.06 * chord.iter().map(|f| (TAU * f * s).sin() + 0.4 * (TAU * 3.0 * f * s).sin()).sum::<f64>();
            let roll = if through < 0.5 { 1.0 } else if through < 0.75 { 0.5 } else { 0.25 };
            out += m.riser * through * (0.1 + 0.3 * (-secs(beat % roll) * 25.0).exp()) * noise(rng);
            ((out * 0.6).tanh() * m.volume) as f32
        }
    }

    const FULL: Mix = Mix { kick: 1.0, bass: 1.0, hat: 1.0, snare: 1.0, pad: 0.6, riser: 0.0, fade: false, volume: 1.0 };
    const LOUDER: Mix = Mix { kick: 1.2, bass: 1.6, hat: 1.6, snare: 1.4, pad: 1.8, riser: 0.0, fade: false, volume: 1.0 };
    const PAD: Mix = Mix { kick: 0.0, bass: 0.0, hat: 0.0, snare: 0.0, pad: 1.4, riser: 0.0, fade: false, volume: 1.0 };
    const RISE: Mix = Mix { riser: 1.0, ..PAD };
    const FOUR: &[f64] = &[0.0, 1.0, 2.0, 3.0];
    const BACK: &[f64] = &[1.0, 3.0];

    fn tracks() -> Vec<Track> {
        vec![
            Track { name: "house", bpm: 124.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 24, FULL), ("breakdown", 12, PAD), ("build", 8, RISE), ("drop", 16, LOUDER), ("groove", 12, FULL),
            ] },
            // the drop is no louder than the groove, and the build no louder than the breakdown
            Track { name: "compressed", bpm: 128.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 24, FULL), ("breakdown", 12, PAD), ("build", 8, Mix { fade: true, ..RISE }), ("drop", 16, FULL),
            ] },
            // parts come and go but nothing drops
            Track { name: "steady", bpm: 126.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 16, Mix { hat: 0.0, snare: 0.0, ..FULL }), ("groove", 16, Mix { snare: 0.0, ..FULL }), ("groove", 16, FULL),
                ("groove", 8, Mix { pad: 1.3, ..FULL }), ("groove", 1, Mix { kick: 0.0, ..FULL }), ("groove", 15, FULL),
            ] },
            Track { name: "half-time", bpm: 140.0, kicks: &[0.0], snares: &[2.0], parts: vec![
                ("groove", 24, FULL), ("breakdown", 12, PAD), ("build", 8, RISE), ("drop", 16, LOUDER),
            ] },
            Track { name: "drum & bass", bpm: 174.0, kicks: &[0.0, 2.5], snares: BACK, parts: vec![
                ("groove", 24, FULL), ("breakdown", 12, PAD), ("build", 8, RISE), ("drop", 16, LOUDER),
            ] },
            // a chorus that's simply louder, with no break before it
            Track { name: "pop", bpm: 100.0, kicks: &[0.0, 2.0], snares: BACK, parts: vec![
                ("groove", 16, FULL), ("drop", 12, LOUDER), ("groove", 12, FULL), ("drop", 12, LOUDER),
            ] },
            // an intro without a kick isn't a drop when the beat starts; the ending is a breakdown
            Track { name: "intro and outro", bpm: 122.0, kicks: FOUR, snares: BACK, parts: vec![
                ("breakdown", 12, Mix { hat: 0.6, ..PAD }), ("groove", 24, FULL), ("breakdown", 12, PAD),
            ] },
            // the bass plays on when the kick goes; the build keeps a thin, filtered kick
            Track { name: "bass stays", bpm: 126.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 24, FULL), ("breakdown", 12, Mix { kick: 0.0, snare: 0.0, ..FULL }),
                ("build", 8, Mix { kick: 0.12, ..RISE }), ("drop", 16, LOUDER),
            ] },
            // the next track is simply quieter
            Track { name: "quieter", bpm: 125.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 24, FULL), ("groove", 40, Mix { volume: 0.5, ..FULL }), ("groove", 40, Mix { volume: 0.35, ..FULL }),
            ] },
            Track { name: "quieter, other mix", bpm: 125.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 24, FULL), ("groove", 40, Mix { volume: 0.45, bass: 0.5, hat: 1.8, pad: 0.2, ..FULL }),
            ] },
            // short breaks between grooves
            Track { name: "fills", bpm: 125.0, kicks: FOUR, snares: BACK, parts: vec![
                ("groove", 23, FULL), ("groove", 1, PAD), ("groove", 15, FULL), ("groove", 1, Mix { hat: 1.0, ..PAD }), ("groove", 16, FULL),
            ] },
        ]
    }

    /// Play a track through the real analysis; calls `hear` every 20 ms with the time in bars.
    fn listen(t: &Track, gain_db: f32, mut hear: impl FnMut(f64, &Features)) {
        let p = Arc::new(AudioParams::new());
        p.set(gain_db, 0.5, &default_bands());
        let f = Arc::new(Mutex::new(Features::default()));
        let mut a = Analyzer::new(SR, f.clone(), p);
        let secs = t.bars().len() as f64 * 240.0 / t.bpm;
        let mut rng = 12345;
        for i in 0..(secs * SR as f64) as usize {
            let s = i as f64 / SR as f64;
            a.push(t.sample(s, &mut rng));
            if i % (SR as usize / 50) == 0 {
                hear(s * t.bpm / 240.0, &f.lock().unwrap());
            }
        }
    }

    /// The sections heard, with when each began (in bars), and the share of the time they were right.
    fn hear(t: &Track, gain_db: f32) -> (Vec<(f64, &'static str)>, f64) {
        let (mut d, truth) = (Detector::default(), t.bars());
        let mut log = vec![(0.0, d.section)];
        let (mut right, mut all) = (0, 0);
        listen(t, gain_db, |at, f| {
            if d.hear(Heard::new(f, "kick")) {
                log.push(((at * 100.0).round() / 100.0, d.section));
            }
            all += 1;
            right += (d.section == truth[(at as usize).min(truth.len() - 1)]) as u32;
        });
        (log, right as f64 / all as f64)
    }

    /// Hear each track on a few threads, and check it.
    fn each(tracks: Vec<Track>, check: impl Fn(&Track, Vec<(f64, &'static str)>, f64) + Sync) {
        let queue = Mutex::new(tracks);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| loop {
                    let Some(t) = queue.lock().unwrap().pop() else { break };
                    let (log, right) = hear(&t, 0.0);
                    check(&t, log, right);
                });
            }
        });
    }

    /// When the drop after a build should land, in bars.
    fn drop_at(t: &Track) -> Option<f64> {
        let i = t.parts.windows(2).position(|w| w[0].0 == "build" && w[1].0 == "drop")?;
        Some(t.parts[..=i].iter().map(|p| p.1).sum::<usize>() as f64)
    }

    #[test]
    fn hears_the_parts_of_a_track() {
        each(tracks(), |t, log, right| {
            let least = if t.name == "quieter, other mix" { 0.75 } else { 0.9 };
            assert!(right >= least, "{}: right {right:.2} of the time: {log:?}", t.name);
            let truth = t.bars();
            if !truth.contains(&"drop") {
                assert!(log.iter().all(|x| x.1 != "drop"), "{}: nothing drops: {log:?}", t.name);
            }
            if let Some(at) = drop_at(t) {
                let drops: Vec<f64> = log.iter().filter(|x| x.1 == "drop").map(|x| x.0).collect();
                assert!(drops.len() == 1 && (drops[0] - at).abs() < 0.2, "{}: one drop, within a beat of bar {at}: {log:?}", t.name);
            }
            if matches!(t.name, "steady" | "fills") {
                assert_eq!(log.len(), 1, "{}: one long groove: {log:?}", t.name);
            }
        });
    }

    /// After a break or a drop, eight-bar phrases are counted from where the music changed.
    #[test]
    fn phrases_are_counted_from_the_music() {
        let phrased = [(8, 8), (16, 16), (16, 8)].map(|(quiet, rise)| Track { name: "phrased", bpm: 128.0, kicks: FOUR, snares: BACK, parts: vec![
            ("groove", 16, FULL), ("breakdown", quiet, PAD), ("build", rise, RISE), ("drop", 16, LOUDER), ("groove", 8, FULL),
        ] });
        let known = |t: &Track| matches!(t.name, "house" | "compressed" | "half-time" | "intro and outro" | "bass stays");
        let all: Vec<Track> = tracks().into_iter().filter(known).chain(phrased).collect();
        assert_eq!(all.len(), 8);
        std::thread::scope(|s| {
            for t in &all {
                s.spawn(move || {
                    // where a break, drop or first beat begins, in bars
                    let mut at = 0;
                    let starts: Vec<(usize, &str)> = t.parts.iter().map(|p| { let r = (at, p.0); at += p.1; r }).collect();
                    let from: Vec<usize> = starts.iter().enumerate().skip(1)
                        .filter(|(i, x)| matches!(x.1, "breakdown" | "drop") || starts[i - 1].1 == "breakdown" && x.1 == "groove")
                        .map(|(_, x)| x.0).collect();
                    let mut d = Detector::default();
                    listen(t, 0.0, |at, f| {
                        d.hear(Heard::new(f, "kick"));
                        // Judged from two bars after each start (a break takes over a bar to notice).
                        let Some(start) = from.iter().rev().find(|x| at >= **x as f64) else { return };
                        if at < *start as f64 + 2.0 { return }
                        let heard = (d.phrase_beat(f.beats) as f64 + f.beat_phase as f64) / 4.0;
                        let off = (heard - (at - *start as f64) + 4.0).rem_euclid(8.0) - 4.0;
                        assert!(off.abs() < 0.1, "{} at bar {at:.2}: {off:.2} bars off", t.name);
                    });
                });
            }
        });
    }

    /// The lights stay down until the drop: the old scene never comes back up in between.
    #[test]
    fn the_dim_before_a_drop_lasts_until_it_lands() {
        let s = crate::model::AutopilotSettings::default();
        std::thread::scope(|scope| {
            for bpm in [95.0, 128.0, 174.0] {
                let s = &s;
                scope.spawn(move || {
                    let t = Track { name: "dim", bpm, kicks: FOUR, snares: BACK, parts: vec![("groove", 16, FULL), ("breakdown", 8, PAD), ("build", 16, RISE), ("drop", 8, LOUDER)] };
                    let (mut d, mut dim, mut landed) = (Detector::default(), 1.0, None);
                    listen(&t, 0.0, |at, f| {
                        let before = dim;
                        if d.hear(Heard::new(f, "kick")) && d.section == "drop" && landed.is_none() {
                            landed = Some((at, before));
                        }
                        dim = crate::autopilot::before_drop(d.section, d.age(), d.phrase_beat(f.beats) as f64 + f.beat_phase as f64, s);
                    });
                    let (at, before) = landed.expect("a drop");
                    assert!(before < 0.5, "{bpm} BPM: at {before:.2} just before the drop, bar {at:.2}");
                });
            }
        });
    }

    #[test]
    fn drops_land_on_time_whatever_the_mix() {
        let mut all = vec![];
        for (bpm, kick) in [(95.0, 1.0), (124.0, 0.6), (132.0, 1.3), (140.0, 1.0)] {
            for (pad, riser, quiet, rise) in [(0.7, 0.5, 16, 16), (2.2, 0.6, 28, 8), (1.2, 1.4, 8, 4)] {
                let kicks: &[f64] = if bpm < 100.0 { &[0.0, 1.5, 2.0] } else { FOUR };
                all.push(Track { name: "mix", bpm, kicks, snares: BACK, parts: vec![
                    ("groove", 20, Mix { kick, ..FULL }), ("breakdown", quiet, Mix { pad, ..PAD }),
                    ("build", rise, Mix { pad, riser, ..PAD }), ("drop", 8, Mix { kick: kick * 1.1, bass: 1.3, ..FULL }),
                ] });
            }
        }
        each(all, |t, log, _| {
            let at = drop_at(t).unwrap();
            let got: Vec<&str> = log.iter().map(|x| x.1).collect();
            assert_eq!(got, ["groove", "breakdown", "build", "drop"], "{} BPM: {log:?}", t.bpm);
            assert!((log[3].0 - at).abs() < 0.5, "{} BPM, bar {at}: {log:?}", t.bpm);
        });
    }

    /// Play a track and say "wrong" a bar after this section is first heard.
    fn corrected(t: &Track, section: &str) -> Vec<(f64, &'static str)> {
        let mut d = Detector::default();
        let (mut log, mut say_at) = (vec![], None);
        listen(t, 0.0, |at, f| {
            let mut changed = d.hear(Heard::new(f, "kick"));
            if changed && d.section == section && say_at.is_none() {
                say_at = Some(at + 1.0);
            }
            if say_at.is_some_and(|x| at >= x) {
                say_at = Some(f64::MAX);
                changed |= d.wrong();
            }
            if changed {
                log.push(((at * 100.0).round() / 100.0, d.section));
            }
        });
        log
    }

    #[test]
    fn takes_your_word_when_it_is_wrong() {
        let all = tracks();
        let find = |name: &str| all.iter().find(|t| t.name == name).unwrap();
        std::thread::scope(|s| {
            // A track that's mixed differently isn't a breakdown: told so once, it stays a groove.
            s.spawn(|| {
                let log = corrected(find("quieter, other mix"), "breakdown");
                assert_eq!(log.iter().map(|x| x.1).collect::<Vec<_>>(), ["breakdown", "groove"], "{log:?}");
            });
            // Not a build: a breakdown again, and the drop still lands.
            s.spawn(|| {
                let log = corrected(find("house"), "build");
                let at: Vec<&str> = log.iter().map(|x| x.1).collect();
                assert_eq!(at[..4], ["breakdown", "build", "breakdown", "drop"], "{log:?}");
                assert!((log[3].0 - 44.0).abs() < 0.2, "{log:?}");
            });
            // Not a drop: a groove, for as long as the beat goes on.
            s.spawn(|| {
                let log = corrected(find("house"), "drop");
                assert_eq!(log.iter().map(|x| x.1).collect::<Vec<_>>(), ["breakdown", "build", "drop", "groove"], "{log:?}");
            });
        });
        assert!(!Detector::default().wrong(), "a groove is what's left");
    }

    #[test]
    fn input_gain_makes_no_difference() {
        for gain in [-18.0, 12.0] {
            let (log, right) = hear(&tracks()[0], gain);
            assert!(right > 0.9, "{gain} dB: {log:?}");
        }
    }

    #[test]
    fn silence_changes_nothing_then_starts_afresh() {
        let mut d = Detector::default();
        let mut h = Heard { level: 0.5, power: 0.01, low: 0.005, high: 0.001, ..Default::default() };
        for i in 0..3000u64 {
            h.beats = i / 25;
            d.hear(h);
        }
        assert_eq!(d.section, "breakdown", "sound, but no kick");
        let quiet = Heard { level: 0.0, power: 0.0, ..h };
        assert!((0..399).all(|_| !d.hear(quiet)));
        assert!(d.hear(quiet));
        assert_eq!((d.section, d.beats.len()), ("groove", 0));
    }

    /// Print the sections heard in your own music:
    /// LIGHTDECK_TRACK=/path/to/song.mp3 cargo test --release sections_of_a_file -- --ignored --nocapture
    #[test]
    #[ignore = "needs a song"]
    fn sections_of_a_file() {
        let path = std::env::var("LIGHTDECK_TRACK").expect("set LIGHTDECK_TRACK to a song");
        let p = Arc::new(AudioParams::new());
        p.set(0.0, 0.5, &default_bands());
        let f = Arc::new(Mutex::new(Features::default()));
        let (mut a, mut d, mut n) = (None, Detector::default(), 0u64);
        println!(" 0:00.0  {}", d.section);
        crate::deck::each_frame(std::path::Path::new(&path), |rate, [l, r]| {
            a.get_or_insert_with(|| Analyzer::new(rate, f.clone(), p.clone())).push((l + r) / 2.0);
            n += 1;
            if n % (rate as u64 / 50) == 0 {
                let f = f.lock().unwrap();
                if d.hear(Heard::new(&f, "kick")) {
                    let s = n as f64 / rate as f64;
                    println!("{:2}:{:04.1}  {:<10} {:.0} BPM", s as u64 / 60, s % 60.0, d.section, f.bpm);
                }
            }
        })
        .unwrap();
    }
}

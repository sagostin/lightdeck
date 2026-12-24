//! Beat clock: tempo and beat position from the onset envelope, plus tap tempo.
//!
//! Twice a second the last few seconds of onsets are compared with themselves at every
//! tempo in range (tempo), then folded on that tempo to find where the beats fall (phase).
//! Between estimates, and through breakdowns, the clock runs on by itself. It counts
//! analysis frames, not wall time, so it doesn't depend on when audio buffers arrive.

use std::collections::VecDeque;

/// Tempos the detector looks for. Taps and half/double may go outside.
const MIN_BPM: f32 = 70.0;
const MAX_BPM: f32 = 180.0;
const WINDOW_S: f32 = 8.0;
const MIN_WINDOW_S: f32 = 4.0;
/// How well the onsets must repeat at the tempo to count as a beat, 0..1.
const MIN_CONFIDENCE: f32 = 0.35;
/// Estimates in a row (two a second) that must disagree before the clock jumps.
const JUMP_AFTER: u32 = 4;
/// The same when you set the tempo yourself.
const JUMP_AFTER_SET: u32 = 16;
/// Estimates that must agree before following a beat for the first time.
const AGREE_FIRST: u32 = 3;
/// Share of the usual beat strength needed to keep following, and to jump to a new tempo or
/// timing. A breakdown's bassline repeats too, but mustn't take over the clock.
const FOLLOW_STRENGTH: f32 = 0.5;
const JUMP_STRENGTH: f32 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TempoCmd {
    /// A tap on the beat, with the tempo once there are enough taps.
    Tap(f32),
    /// The beat nearest to now is the first of the bar.
    Downbeat,
    Scale(f32),
    /// Forget the tapped or scaled tempo and follow the music.
    Auto,
}

/// Works out a tempo from taps, given in seconds.
#[derive(Debug, Default)]
pub struct Taps(Vec<f64>);

impl Taps {
    pub const NEEDED: usize = 4;

    /// Returns the tempo from the fourth tap on. A pause of two seconds starts again.
    pub fn tap(&mut self, t: f64) -> Option<f32> {
        if self.0.last().is_some_and(|l| t - l > 2.0) {
            self.0.clear();
        }
        self.0.push(t);
        if self.0.len() > 8 {
            self.0.remove(0);
        }
        let span = t - self.0[0];
        (self.0.len() >= Self::NEEDED && span > 0.0)
            .then(|| (60.0 * (self.0.len() - 1) as f64 / span) as f32)
            .filter(|b| (40.0..=240.0).contains(b))
    }
}

pub struct BeatClock {
    /// Analysis frames per second.
    fr: f32,
    /// Frames between a sound and its peak in the envelope.
    delay: f32,
    env: VecDeque<f32>,
    since_estimate: usize,
    bpm: f32,
    /// Position in beats. May be pulled back a little; `beats` never is.
    pos: f64,
    beats: u64,
    /// The last estimate was good enough to follow.
    trusted: bool,
    /// The clock has followed a beat at some point.
    found: bool,
    /// You tapped or scaled the tempo.
    user_set: bool,
    /// Strength of the beat when it's playing, to tell a breakdown from the groove.
    reference: f32,
    tempo_off: (f32, u32),
    phase_off: u32,
}

impl BeatClock {
    pub fn new(frame_rate: f32, delay: f32) -> Self {
        Self {
            fr: frame_rate,
            delay,
            env: VecDeque::new(),
            since_estimate: 0,
            bpm: 120.0,
            pos: 0.0,
            beats: 0,
            trusted: false,
            found: false,
            user_set: false,
            reference: 0.0,
            tempo_off: (0.0, 0),
            phase_off: 0,
        }
    }

    pub fn bpm(&self) -> f32 {
        self.bpm
    }

    /// Beats so far; never goes down. A bar starts at each multiple of four.
    pub fn beats(&self) -> u64 {
        self.beats
    }

    /// 0..1 within the beat (held at 0 while the clock waits after being pulled back).
    pub fn phase(&self) -> f32 {
        ((self.pos - self.beats as f64) as f32).clamp(0.0, 0.9999)
    }

    /// "locked" (following the music), "set" (your tempo, no clear beat heard),
    /// "holding" (running on after losing the beat) or "searching".
    pub fn state(&self) -> &'static str {
        match (self.trusted, self.user_set, self.found) {
            (true, ..) => "locked",
            (_, true, _) => "set",
            (_, _, true) => "holding",
            _ => "searching",
        }
    }

    pub fn command(&mut self, c: TempoCmd) {
        match c {
            TempoCmd::Tap(bpm) => {
                self.bpm = bpm;
                self.move_to(self.pos.round());
                self.set_by_user();
            }
            TempoCmd::Downbeat => {
                let target = self.beats + (self.phase() > 0.5) as u64;
                let shift = (4 - target % 4) % 4;
                self.beats += shift;
                // With a beat to follow, its timing is better than your finger's.
                let pos = if self.trusted { self.pos } else { target as f64 };
                self.move_to(pos + shift as f64);
            }
            TempoCmd::Scale(k) => {
                let bpm = self.bpm * k;
                if !(40.0..=240.0).contains(&bpm) {
                    return;
                }
                let p = self.phase() as f64;
                // At half time, keep the beat that starts the bar.
                let p = if k >= 1.0 { (p * k as f64).fract() } else { (p + (self.beats % 2) as f64) * 0.5 };
                self.bpm = bpm;
                self.pos = self.beats as f64 + p;
                self.set_by_user();
            }
            TempoCmd::Auto => {
                self.user_set = false;
                self.tempo_off = (0.0, 0);
            }
        }
    }

    fn set_by_user(&mut self) {
        self.user_set = true;
        self.tempo_off = (0.0, 0);
        self.phase_off = 0;
    }

    fn move_to(&mut self, pos: f64) {
        self.pos = pos;
        self.beats = self.beats.max(pos.max(0.0) as u64);
    }

    /// Feed one analysis frame's onset strength.
    pub fn frame(&mut self, onset: f32) {
        self.env.push_back(onset);
        if self.env.len() > (self.fr * WINDOW_S) as usize {
            self.env.pop_front();
        }
        self.move_to(self.pos + (self.bpm / 60.0 / self.fr) as f64);
        self.since_estimate += 1;
        if self.since_estimate as f32 >= self.fr * 0.5 && self.env.len() as f32 >= self.fr * MIN_WINDOW_S {
            self.since_estimate = 0;
            self.estimate();
        }
    }

    fn estimate(&mut self) {
        let raw: Vec<f32> = self.env.iter().copied().collect();
        let n = raw.len();
        // Onsets last a frame or two: soften them so tempos between whole frames still line up.
        let env: Vec<f32> = (0..n).map(|i| 0.25 * raw[i.saturating_sub(1)] + 0.5 * raw[i] + 0.25 * raw[(i + 1).min(n - 1)]).collect();
        self.trusted = false;
        let Some((mut est, confidence)) = tempo(&env, self.fr) else { return };
        if self.user_set {
            // Your half or double time stands.
            let off = |b: f32| (b / self.bpm).ln().abs();
            est = [est * 0.5, est, est * 2.0].into_iter().min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap();
        }
        let strength = fold(&env, self.fr * 60.0 / est, 0.0, 1.0).1;
        self.reference = (self.reference * 0.993).max(strength);
        if confidence < MIN_CONFIDENCE || strength < FOLLOW_STRENGTH * self.reference {
            return;
        }
        let can_jump = strength >= JUMP_STRENGTH * self.reference;
        let following = self.found || self.user_set;
        if following && (est / self.bpm - 1.0).abs() < 0.04 {
            self.bpm += 0.3 * (est - self.bpm);
            self.tempo_off.1 = 0;
        } else {
            // A different tempo: a new track, or a passing fill?
            if !can_jump {
                self.tempo_off.1 = 0;
                return;
            }
            let same = (est / self.tempo_off.0.max(1.0) - 1.0).abs() < 0.04;
            self.tempo_off = (est, if same { self.tempo_off.1 + 1 } else { 1 });
            let patience = if self.user_set { JUMP_AFTER_SET } else if following { JUMP_AFTER } else { AGREE_FIRST };
            if self.tempo_off.1 < patience {
                return;
            }
            self.bpm = est;
            self.tempo_off.1 = 0;
            self.user_set = false;
            self.phase_off = JUMP_AFTER; // take the new beat's timing at once
        }
        self.trusted = true;
        self.found = true;

        let period = self.fr * 60.0 / self.bpm;
        // Where the envelope should be now: it runs a little behind the music.
        let here = (self.pos.rem_euclid(1.0) as f32 - self.delay / period).rem_euclid(1.0);
        // After taps, only look near where you put the beat.
        let (from, to) = if self.user_set { (here - 0.25, here + 0.25) } else { (0.0, 1.0) };
        let heard = fold(&env, period, from, to).0;
        let mut d = (heard - here).rem_euclid(1.0);
        if d > 0.5 {
            d -= 1.0;
        }
        if d.abs() < 0.15 || self.user_set {
            self.phase_off = 0;
            self.move_to(self.pos + 0.5 * d as f64);
        } else if can_jump {
            self.phase_off += 1;
            if self.phase_off >= JUMP_AFTER {
                self.phase_off = 0;
                self.move_to(self.pos + d as f64);
            }
        }
    }
}

fn at(v: &[f32], i: f32) -> f32 {
    let k = i.floor();
    if k < 0.0 || k as usize + 1 >= v.len() {
        return 0.0;
    }
    let (k, f) = (k as usize, i - k);
    v[k] * (1.0 - f) + v[k + 1] * f
}

/// The tempo the envelope repeats at, and how clearly (0..1).
fn tempo(env: &[f32], fr: f32) -> Option<(f32, f32)> {
    let n = env.len();
    let mean = env.iter().sum::<f32>() / n as f32;
    let v: Vec<f32> = env.iter().map(|x| x - mean).collect();
    let power = v.iter().map(|x| x * x).sum::<f32>() / n as f32;
    if power < 1e-8 {
        return None;
    }
    // Similarity with itself, shifted by each lag.
    let ac: Vec<f32> = (0..=n * 3 / 4)
        .map(|lag| v[lag..].iter().zip(&v).map(|(a, b)| a * b).sum::<f32>() / (n - lag) as f32 / power)
        .collect();
    // One, two, three… beats apart should all match; more beats pin the tempo down further.
    let score = |bpm: f32, beats: usize| {
        let lag = fr * 60.0 / bpm;
        let k = (((ac.len() - 2) as f32 / lag) as usize).clamp(1, beats);
        (1..=k).map(|j| at(&ac, lag * j as f32)).sum::<f32>() / k as f32
    };
    let search = |lo: f32, hi: f32, step: f32, beats: usize| {
        let mut best = (lo, f32::MIN);
        for i in 0..=((hi - lo) / step).round() as usize {
            let b = lo + i as f32 * step;
            let s = score(b, beats);
            if s > best.1 {
                best = (b, s);
            }
        }
        best
    };
    let (mut bpm, best) = search(MIN_BPM, MAX_BPM, 0.25, 4);
    // Every second beat matches just as well as every beat: take the faster, unless
    // nothing much happens in between.
    if bpm * 2.0 <= MAX_BPM + 1.0 {
        let (b, s) = search(bpm * 2.0 - 1.0, bpm * 2.0 + 1.0, 0.25, 4);
        if s >= 0.8 * best {
            bpm = b;
        }
    }
    let (bpm, _) = search(bpm - 0.75, bpm + 0.75, 0.02, 12);
    // Sound that has only just started is alike at every lag, so what counts is how much better
    // whole beats match than points a quarter of the way between them.
    let lag = fr * 60.0 / bpm;
    let between = (1..=4).map(|j| at(&ac, lag * (j as f32 - 0.25))).sum::<f32>() / 4.0;
    Some((bpm, score(bpm, 4) - between.max(0.0)))
}

/// Fold the envelope on the beat: the phase (now, in beats, between `from` and `to`) that puts
/// beats on the strongest onsets, and how strong those are. Recent beats count for more.
fn fold(env: &[f32], period: f32, from: f32, to: f32) -> (f32, f32) {
    let last = (env.len() - 1) as f32;
    let steps = ((to - from) * period * 4.0).ceil().max(1.0) as usize;
    let mut best = (from, f32::MIN);
    for i in 0..steps {
        let phase = from + (to - from) * i as f32 / steps as f32;
        let (mut sum, mut weights, mut w) = (0.0, 0.0, 1.0);
        let mut x = last - phase.rem_euclid(1.0) * period;
        while x >= 0.0 {
            sum += w * at(env, x);
            weights += w;
            w *= 0.93;
            x -= period;
        }
        let s = sum / f32::max(weights, 1e-6);
        if s > best.1 {
            best = (phase, s);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const FR: f32 = 48000.0 / 512.0;

    /// `secs` of onsets: strength of each beat and of the half beat between.
    fn play(c: &mut BeatClock, t0: f32, secs: f32, bpm: f32, on: f32, off: f32) {
        let half = 30.0 / bpm;
        let start = (t0 * FR) as usize;
        for i in start..start + (secs * FR) as usize {
            let (a, b) = (i as f32 / FR, (i + 1) as f32 / FR);
            let k = (a / half).ceil();
            let hit = if k * half < b { if k as i64 % 2 == 0 { on } else { off } } else { 0.0 };
            c.frame(hit);
        }
    }

    fn phase_error(c: &BeatClock, t: f32, bpm: f32) -> f32 {
        let d = (c.phase() - (t * bpm / 60.0).fract()).rem_euclid(1.0);
        d.min(1.0 - d)
    }

    #[test]
    fn taps_give_a_tempo() {
        let mut t = Taps::default();
        assert_eq!((t.tap(0.0), t.tap(0.5), t.tap(1.0)), (None, None, None));
        assert!((t.tap(1.5).unwrap() - 120.0).abs() < 0.01);
        assert_eq!(t.tap(9.0), None, "a pause starts again");
    }

    #[test]
    fn finds_tempo_and_phase() {
        for bpm in [72.0, 85.0, 99.5, 124.0, 126.0, 128.0, 150.0, 174.0] {
            let mut c = BeatClock::new(FR, 0.0);
            assert_eq!(c.state(), "searching");
            play(&mut c, 0.0, 15.0, bpm, 1.0, 0.0);
            assert_eq!(c.state(), "locked");
            assert!((c.bpm() - bpm).abs() < 0.3, "{bpm}: got {}", c.bpm());
            assert!(phase_error(&c, 15.0, bpm) < 0.06, "{bpm}: phase off by {}", phase_error(&c, 15.0, bpm));
        }
    }

    #[test]
    fn holds_through_a_breakdown_with_an_offbeat_bass() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 20.0, 126.0, 1.0, 0.3);
        play(&mut c, 20.0, 16.0, 126.0, 0.0, 0.3);
        assert_eq!(c.state(), "holding");
        assert!((c.bpm() - 126.0).abs() < 0.3);
        assert!(phase_error(&c, 36.0, 126.0) < 0.1, "off by {}", phase_error(&c, 36.0, 126.0));
    }

    #[test]
    fn follows_a_new_track() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 15.0, 124.0, 1.0, 0.0);
        play(&mut c, 15.0, 15.0, 140.0, 1.0, 0.0);
        assert!((c.bpm() - 140.0).abs() < 0.4, "got {}", c.bpm());
        assert!(phase_error(&c, 30.0, 140.0) < 0.08);
    }

    #[test]
    fn silence_and_noise_are_not_a_beat() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 12.0, 120.0, 0.0, 0.0);
        assert_eq!(c.state(), "searching");
        let mut x = 12345u32;
        for _ in 0..2000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            c.frame(x as f32 / u32::MAX as f32);
        }
        assert_eq!(c.state(), "searching");
    }

    #[test]
    fn half_time_sticks_until_the_music_changes() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 12.0, 160.0, 1.0, 0.0);
        c.command(TempoCmd::Scale(0.5));
        play(&mut c, 12.0, 20.0, 160.0, 1.0, 0.0);
        assert!((c.bpm() - 80.0).abs() < 0.3, "got {}", c.bpm());
        play(&mut c, 32.0, 25.0, 124.0, 1.0, 0.0);
        assert!((c.bpm() - 124.0).abs() < 0.4, "got {}", c.bpm());
    }

    #[test]
    fn auto_forgets_your_tempo() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 12.0, 160.0, 1.0, 0.0);
        c.command(TempoCmd::Scale(0.5));
        c.command(TempoCmd::Auto);
        play(&mut c, 12.0, 6.0, 160.0, 1.0, 0.0);
        assert!((c.bpm() - 160.0).abs() < 0.4, "got {}", c.bpm());
    }

    #[test]
    fn tapping_works_without_music() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 1.3, 120.0, 0.0, 0.0);
        c.command(TempoCmd::Tap(100.0));
        assert_eq!((c.state(), c.phase()), ("set", 0.0));
        let b = c.beats();
        play(&mut c, 1.3, 6.1, 120.0, 0.0, 0.0);
        assert_eq!((c.beats() - b, c.bpm()), (10, 100.0));
    }

    #[test]
    fn set_the_one_moves_the_bar_forward_only() {
        for extra in 0..16 {
            let mut c = BeatClock::new(FR, 0.0);
            // 120 BPM, stopping at different points in the bar
            for _ in 0..200 + extra * 12 {
                c.frame(0.0);
            }
            let (before, late) = (c.beats(), c.phase() > 0.5);
            c.command(TempoCmd::Downbeat);
            assert!(c.beats() >= before);
            assert!(c.beats() - before < 5);
            assert_eq!(c.beats() % 4, 0, "late press: {late}");
            assert_eq!(c.phase(), 0.0);
        }
    }

    #[test]
    fn set_the_one_keeps_the_timing_it_hears() {
        let mut c = BeatClock::new(FR, 0.0);
        play(&mut c, 0.0, 15.2, 124.0, 1.0, 0.0);
        let (phase, beats) = (c.phase(), c.beats());
        c.command(TempoCmd::Downbeat);
        assert!((c.phase() - phase).abs() < 0.001);
        assert_eq!((c.beats() + (phase > 0.5) as u64) % 4, 0);
        assert!(c.beats() >= beats);
    }
}

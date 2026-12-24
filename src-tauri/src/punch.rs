//! Kick detection that ignores bass notes.
//!
//! A bass note can look like a bigger change in the spectrum than the kick does, because the
//! FFT window smears a kick's short punch. So this follows the loudness of the band itself,
//! filtered in the time domain, learns how high the kick peaks, and hits when the loudness
//! jumps to near that. Bass notes stay below the line.

use std::collections::VecDeque;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

/// The kick's level is learned from the loudest moment of each of the last 40 quarter seconds.
const BLOCK_S: f32 = 0.25;
const BLOCKS: usize = 40;
/// The learned level is the one this share of blocks stay under: kicks fill more than a tenth
/// of them, and a single boom doesn't raise it.
const PERCENTILE: f32 = 0.9;
/// A hit is this much louder than the quietest of the last few hops.
const RISE: f32 = 1.25;
const RISE_HOPS: usize = 6;
/// Quieter than this is never a kick.
const FLOOR: f32 = 0.01;

struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(sr: f32, hz: f32, high_pass: bool) -> Self {
        let w = TAU * hz.clamp(10.0, sr * 0.45) / sr;
        let (cos, alpha) = (w.cos(), w.sin() * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let (edge, mid) = if high_pass { ((1.0 + cos) / 2.0, -(1.0 + cos)) } else { ((1.0 - cos) / 2.0, 1.0 - cos) };
        Self { b: [edge / a0, mid / a0, edge / a0], a: [-2.0 * cos / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

pub struct Punch {
    /// Per range: weight, high-pass and two low-passes.
    filters: Vec<(f32, [Biquad; 3])>,
    /// Loudest filtered sample of the hop so far, and of the hop before.
    peak: f32,
    prev_peak: f32,
    recent: VecDeque<f32>,
    blocks: VecDeque<f32>,
    hops_in_block: f32,
    hops_per_block: f32,
}

impl Punch {
    /// `ranges`: low Hz, high Hz and weight. `hop` samples between calls to `hop`.
    pub fn new(sr: f32, hop: usize, ranges: &[(f32, f32, f32)]) -> Self {
        let filters = ranges
            .iter()
            .map(|&(lo, hi, w)| (w, [Biquad::new(sr, lo, true), Biquad::new(sr, hi, false), Biquad::new(sr, hi, false)]))
            .collect();
        Self {
            filters,
            peak: 0.0,
            prev_peak: 0.0,
            recent: VecDeque::new(),
            blocks: VecDeque::new(),
            hops_in_block: 0.0,
            hops_per_block: BLOCK_S * sr / hop as f32,
        }
    }

    pub fn sample(&mut self, x: f32) {
        let mut y = 0.0;
        for (w, f) in &mut self.filters {
            y += *w * f.iter_mut().fold(x, |v, b| b.run(v));
        }
        self.peak = self.peak.max(y.abs());
    }

    /// End of a hop: (is it a kick, loudness, the line it has to pass).
    pub fn hop(&mut self, sensitivity: f32) -> (bool, f32, f32) {
        // Two hops cover half a cycle of the lowest notes, so the loudness doesn't ripple.
        let loud = self.peak.max(self.prev_peak);
        self.prev_peak = std::mem::take(&mut self.peak);

        if self.blocks.is_empty() || self.hops_in_block >= self.hops_per_block {
            self.hops_in_block = 0.0;
            self.blocks.push_back(0.0);
            if self.blocks.len() > BLOCKS {
                self.blocks.pop_front();
            }
        }
        self.hops_in_block += 1.0;
        let b = self.blocks.back_mut().unwrap();
        *b = b.max(loud);
        let mut sorted: Vec<f32> = self.blocks.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let usual = sorted[((sorted.len() - 1) as f32 * PERCENTILE).round() as usize];

        let line = (usual * (0.87 - 0.4 * sensitivity.clamp(0.0, 1.0))).max(FLOOR);
        let quietest = self.recent.iter().copied().fold(f32::MAX, f32::min);
        let hit = loud > line && !self.recent.is_empty() && loud > quietest * RISE;
        self.recent.push_back(loud);
        if self.recent.len() > RISE_HOPS {
            self.recent.pop_front();
        }
        (hit, loud, line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: usize = 48000;
    const HOP: usize = 512;

    fn kick(p: f32, amp: f32) -> f32 {
        amp * (-p * 18.0).exp() * (TAU * (50.0 * p + 3.0 * (1.0 - (-30.0 * p).exp()))).sin()
    }

    /// Times of the hits in `secs` of `sound(t)`, with a 140 ms minimum gap as in the app.
    fn hits(p: &mut Punch, secs: f32, sound: impl Fn(f32) -> f32) -> Vec<f32> {
        let mut out: Vec<f32> = vec![];
        for i in 0..(secs * SR as f32) as usize {
            let t = i as f32 / SR as f32;
            p.sample(sound(t));
            if i % HOP == HOP - 1 && p.hop(0.5).0 && out.last().map_or(true, |l| t - l > 0.14) {
                out.push(t);
            }
        }
        out
    }

    fn detector() -> Punch {
        Punch::new(SR as f32, HOP, &[(35.0, 150.0, 1.0)])
    }

    /// A bass note on every eighth at 120 BPM.
    fn bass(t: f32, amp: f32) -> f32 {
        let n = (t / 0.25) as usize;
        let p = t % 0.25;
        if p < 0.2 { amp * (p / 0.005).min(1.0) * (TAU * [55.0, 65.4, 49.0, 73.4][n % 4] * t).sin() } else { 0.0 }
    }

    #[test]
    fn hits_kicks_not_bass_notes() {
        let h = hits(&mut detector(), 10.0, |t| kick(t % 0.5, 0.6) + bass(t, 0.3));
        let late: Vec<f32> = h.into_iter().filter(|t| *t > 2.0).collect();
        assert_eq!(late.len(), 16, "{late:?}");
        assert!(late.iter().all(|t| t % 0.5 < 0.04), "{late:?}");
    }

    #[test]
    fn stays_quiet_in_a_short_breakdown() {
        let h = hits(&mut detector(), 16.0, |t| if t < 10.0 { kick(t % 0.5, 0.6) } else { 0.0 } + bass(t, 0.3));
        assert_eq!(h.iter().filter(|t| **t > 10.1).count(), 0, "{h:?}");
    }

    #[test]
    fn learns_a_quieter_track() {
        let h = hits(&mut detector(), 24.0, |t| kick(t % 0.5, if t < 10.0 { 0.6 } else { 0.2 }));
        assert_eq!(h.iter().filter(|t| **t > 20.4).count(), 7, "{h:?}");
    }

    #[test]
    fn sparse_kicks_still_set_the_level() {
        // half time: a kick every two seconds
        let h = hits(&mut detector(), 20.0, |t| kick(t % 2.0, 0.6) + bass(t, 0.25));
        let late: Vec<f32> = h.into_iter().filter(|t| *t > 4.5).collect();
        assert!(late.len() == 7 && late.iter().all(|t| t % 2.0 < 0.04), "{late:?}");
    }

    #[test]
    fn silence_and_hum_are_not_kicks() {
        assert!(hits(&mut detector(), 5.0, |_| 0.0).is_empty());
        assert!(hits(&mut detector(), 5.0, |t| 0.2 * (TAU * 50.0 * t).sin()).len() <= 1, "only the start of the hum");
    }
}

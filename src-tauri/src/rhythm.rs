//! Learns which sixteenths of the bar a band usually hits, to expect its next hits.

/// Sixteenths in a bar.
pub const SLOTS: usize = 16;
/// How far a slot moves towards what just happened, each bar.
const LEARN: f32 = 0.35;
/// A slot is expected to hit from this chance up.
pub const EXPECTED: f32 = 0.5;
/// Routes may act on expected hits from this accuracy up, after this many in a row came.
const RELIABLE: f32 = 0.5;
const IN_A_ROW: u32 = 4;
/// Hits are noticed about this long after the sound.
pub const DELAY_S: f64 = 0.02;

#[derive(Debug, Clone, Default)]
pub struct Rhythm {
    /// Chance of a hit on each sixteenth, from the first beat of the bar.
    pub chance: [f32; SLOTS],
    /// How often it's right lately, 0..1: hits it expected, out of all hits and expected hits.
    pub accuracy: f32,
    /// Expected hits that came since one last didn't.
    in_a_row: u32,
    slot: Option<u64>,
    hit: bool,
}

impl Rhythm {
    /// Feed one analysis frame: the clock's position in beats, and whether the band hit.
    pub fn step(&mut self, pos: f64, bpm: f32, hit: bool) {
        let now = ((pos - DELAY_S * bpm as f64 / 60.0) * 4.0).round().max(0.0) as u64;
        let slot = *self.slot.get_or_insert(now);
        // The clock may be pulled back a little: wait for it. After a long gap, start afresh.
        if now > slot {
            if now - slot <= SLOTS as u64 {
                for s in slot..now {
                    self.finish(s);
                }
            }
            self.hit = false;
            self.slot = Some(now);
        }
        self.hit |= hit;
    }

    fn finish(&mut self, slot: u64) {
        let c = &mut self.chance[(slot % SLOTS as u64) as usize];
        let (expected, hit) = (*c >= EXPECTED, std::mem::take(&mut self.hit));
        *c += LEARN * (hit as u8 as f32 - *c);
        if expected {
            self.in_a_row = if hit { self.in_a_row + 1 } else { 0 };
        }
        if expected || hit {
            self.accuracy += 0.1 * ((expected && hit) as u8 as f32 - self.accuracy);
        }
    }

    /// Can the next expected hit be acted on before it's heard? Not once one has failed to
    /// come, so when a band stops, at most the hit being waited for is wrong.
    pub fn ready(&self) -> bool {
        self.in_a_row >= IN_A_ROW && self.accuracy >= RELIABLE
    }

    /// The bar moved: the beat count jumped ahead by `beats`.
    pub fn shift(&mut self, beats: u64) {
        self.chance.rotate_right((beats * 4 % SLOTS as u64) as usize);
        self.slot = self.slot.map(|s| s + beats * 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Play `bars` bars at 120 BPM, hitting on these sixteenths, 20 ms late.
    fn play(r: &mut Rhythm, from_bar: usize, bars: usize, on: &[usize]) {
        for i in from_bar * 200..(from_bar + bars) * 200 {
            // 100 frames a second, 50 to a beat
            let pos = i as f64 / 50.0;
            let hit = on.iter().any(|s| i % 200 == (s * 25 + 4) / 2);
            r.step(pos, 120.0, hit);
        }
    }

    fn expected(r: &Rhythm) -> Vec<usize> {
        (0..SLOTS).filter(|i| r.chance[*i] >= EXPECTED).collect()
    }

    #[test]
    fn learns_a_pattern_in_a_few_bars() {
        let mut r = Rhythm::default();
        play(&mut r, 0, 1, &[0, 6, 10]);
        assert!(expected(&r).is_empty(), "once isn't a pattern");
        play(&mut r, 1, 9, &[0, 6, 10]);
        assert_eq!(expected(&r), [0, 6, 10]);
        assert!(r.accuracy > 0.8, "{}", r.accuracy);
    }

    #[test]
    fn forgets_a_pattern_that_stops() {
        let mut r = Rhythm::default();
        play(&mut r, 0, 8, &[0, 4, 8, 12]);
        play(&mut r, 8, 3, &[]);
        assert!(expected(&r).is_empty());
    }

    #[test]
    fn ready_only_while_the_pattern_holds() {
        let mut r = Rhythm::default();
        play(&mut r, 0, 2, &[0, 4, 8, 12]);
        assert!(!r.ready(), "still learning");
        play(&mut r, 2, 6, &[0, 4, 8, 12]);
        assert!(r.ready());
        // One missing hit is enough to stop, even though the pattern is still remembered.
        play(&mut r, 8, 1, &[0, 4, 8]);
        play(&mut r, 9, 1, &[]);
        assert!(!r.ready() && r.chance[0] > 0.5);
        play(&mut r, 10, 4, &[0, 4, 8, 12]);
        assert!(r.ready(), "back with the kick");
    }

    #[test]
    fn follows_the_bar_when_the_one_moves() {
        let mut r = Rhythm::default();
        play(&mut r, 0, 8, &[2, 4]);
        r.shift(3);
        assert_eq!(expected(&r), [0, 14]);
    }
}

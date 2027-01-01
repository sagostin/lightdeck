//! Audio input + analysis: user-defined detection bands (each with a level and
//! onset detector), overall levels, energy trend and a beat clock with BPM.

use crate::beat::{BeatClock, Taps, TempoCmd};
use crate::model::BandDef;
use crate::punch::Punch;
use crate::rhythm::Rhythm;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rustfft::{num_complex::Complex, FftPlanner};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const FFT: usize = 2048;
const HOP: usize = 512;
pub const SPECTRUM_BINS: usize = 96;
/// Spectrum display range; bin i covers SPEC_LO * (SPEC_HI/SPEC_LO)^(i/N).
pub const SPEC_LO: f32 = 20.0;
pub const SPEC_HI: f32 = 20000.0;

#[derive(Debug, Clone, Serialize, Default)]
pub struct BandOut {
    pub id: String,
    /// 0..1 smoothed level (after band gain).
    pub level: f32,
    /// Onset strength and the threshold it must beat (same units), at the moment of the last
    /// 1/20 s when it came closest: the screen updates less often than the detector.
    pub flux: f32,
    pub threshold: f32,
    /// Monotonic hit counter.
    pub hits: u64,
    /// Chance of a hit on each sixteenth of the bar. Empty until there's a beat to follow.
    pub pattern: Vec<f32>,
    /// How often the pattern has been right lately, 0..1.
    pub accuracy: f32,
    /// The pattern is reliable enough for routes to act on before the hit.
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Features {
    pub running: bool,
    pub device: String,
    pub sample_rate: u32,
    pub error: Option<String>,
    /// 0..1 smoothed overall level.
    pub level: f32,
    /// Short-term energy relative to the long-term average (1.0 = average).
    pub energy: f32,
    pub bands: Vec<BandOut>,
    pub beats: u64,
    pub bpm: f32,
    /// How sure the beat clock is: "locked", "holding", "set" or "searching".
    pub tempo: &'static str,
    /// 0..1 position within the current beat.
    pub beat_phase: f32,
    pub spectrum: Vec<f32>,
    /// Power (mean square) of everything, the kick and bass range, and the highs, whatever
    /// bands the show has: what the section detector listens to.
    #[serde(skip)]
    pub power: f32,
    #[serde(skip)]
    pub low: f32,
    #[serde(skip)]
    pub high: f32,
}

impl Features {
    pub fn band(&self, id: &str) -> Option<&BandOut> {
        self.bands.iter().find(|b| b.id == id)
    }

    /// Nothing is being heard: no levels, no beat. Hit and beat counts stay.
    pub fn silence(&mut self) {
        self.running = false;
        (self.level, self.energy, self.tempo) = (0.0, 0.0, "searching");
        (self.power, self.low, self.high) = (0.0, 0.0, 0.0);
        self.spectrum.fill(0.0);
        for b in &mut self.bands {
            (b.level, b.flux, b.ready) = (0.0, 0.0, false);
            b.pattern.clear();
        }
    }
}

pub struct AudioParams {
    gain_bits: AtomicU32,
    sens_bits: AtomicU32,
    bands: Mutex<Vec<BandDef>>,
    bands_version: AtomicU64,
    taps: Mutex<(Instant, Taps)>,
    tempo_cmds: Mutex<Vec<TempoCmd>>,
}

impl AudioParams {
    pub fn new() -> Self {
        Self {
            gain_bits: AtomicU32::new(0),
            sens_bits: AtomicU32::new(0),
            bands: Mutex::new(vec![]),
            bands_version: AtomicU64::new(0),
            taps: Mutex::new((Instant::now(), Taps::default())),
            tempo_cmds: Mutex::new(vec![]),
        }
    }

    /// Steer the beat clock: "tap", "downbeat", "half", "double" or "auto".
    pub fn tempo(&self, op: &str) {
        let cmd = match op {
            "tap" => {
                let mut t = self.taps.lock().unwrap();
                let now = t.0.elapsed().as_secs_f64();
                t.1.tap(now).map(TempoCmd::Tap)
            }
            "downbeat" => Some(TempoCmd::Downbeat),
            "half" => Some(TempoCmd::Scale(0.5)),
            "double" => Some(TempoCmd::Scale(2.0)),
            "auto" => Some(TempoCmd::Auto),
            _ => None,
        };
        self.tempo_cmds.lock().unwrap().extend(cmd);
    }

    pub fn set(&self, gain_db: f32, sensitivity: f32, bands: &[BandDef]) {
        self.gain_bits.store(10f32.powf(gain_db / 20.0).to_bits(), Ordering::Relaxed);
        self.sens_bits.store(sensitivity.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        let mut b = self.bands.lock().unwrap();
        if b.as_slice() != bands {
            *b = bands.to_vec();
            self.bands_version.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn gain(&self) -> f32 {
        f32::from_bits(self.gain_bits.load(Ordering::Relaxed))
    }
    fn sens(&self) -> f32 {
        f32::from_bits(self.sens_bits.load(Ordering::Relaxed))
    }
}

pub struct Audio {
    pub features: Arc<Mutex<Features>>,
    pub params: Arc<AudioParams>,
    cmd: Sender<AudioCmd>,
}

pub enum AudioCmd {
    /// Listen to this input (None = the system default).
    Input(Option<String>),
    /// Let go of the input while something else feeds the analysis, or take it back.
    Hold(bool),
}

pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

impl Audio {
    pub fn start(device: Option<String>, gain_db: f32, sensitivity: f32, bands: &[BandDef]) -> Self {
        let features = Arc::new(Mutex::new(Features::default()));
        let params = Arc::new(AudioParams::new());
        params.set(gain_db, sensitivity, bands);
        let (tx, rx) = channel();
        let f = features.clone();
        let p = params.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || audio_thread(rx, f, p))
            .expect("spawn audio thread");
        let _ = tx.send(AudioCmd::Input(device));
        Self { features, params, cmd: tx }
    }

    pub fn select_device(&self, device: Option<String>) {
        let _ = self.cmd.send(AudioCmd::Input(device));
    }

    pub fn commands(&self) -> Sender<AudioCmd> {
        self.cmd.clone()
    }
}

fn audio_thread(rx: Receiver<AudioCmd>, features: Arc<Mutex<Features>>, params: Arc<AudioParams>) {
    let mut _stream: Option<cpal::Stream> = None;
    let (mut want, mut held) = (None, false);
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Input(dev) => want = dev,
            AudioCmd::Hold(h) => held = h,
        }
        _stream = None; // drop old stream first
        if held {
            continue; // a new input is opened when it's given back
        }
        match open_stream(want.clone(), features.clone(), params.clone()) {
            Ok(s) => _stream = Some(s),
            Err(e) => {
                let mut f = features.lock().unwrap();
                f.running = false;
                f.error = Some(e);
            }
        }
    }
}

fn open_stream(
    want: Option<String>,
    features: Arc<Mutex<Features>>,
    params: Arc<AudioParams>,
) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = match &want {
        Some(name) => host
            .input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.name().map(|n| &n == name).unwrap_or(false))
            .ok_or_else(|| format!("Input device \"{name}\" not found"))?,
        None => host.default_input_device().ok_or("No default input device")?,
    };
    let name = device.name().unwrap_or_default();
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let sr = config.sample_rate().0;
    let channels = config.channels() as usize;
    let mut analyzer = Analyzer::new(sr, features.clone(), params);

    let err_features = features.clone();
    let err_fn = move |e: cpal::StreamError| {
        let mut f = err_features.lock().unwrap();
        f.error = Some(e.to_string());
    };

    macro_rules! build {
        ($t:ty, $conv:expr) => {
            device.build_input_stream(
                &config.clone().into(),
                move |data: &[$t], _: &_| {
                    for frame in data.chunks(channels) {
                        let s: f32 = frame.iter().map(|x| $conv(*x)).sum::<f32>() / channels as f32;
                        analyzer.push(s);
                    }
                },
                err_fn,
                None,
            )
        };
    }
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build!(f32, |x: f32| x),
        cpal::SampleFormat::I16 => build!(i16, |x: i16| x as f32 / 32768.0),
        cpal::SampleFormat::U16 => build!(u16, |x: u16| (x as f32 - 32768.0) / 32768.0),
        cpal::SampleFormat::I32 => build!(i32, |x: i32| x as f32 / 2147483648.0),
        other => return Err(format!("Unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    {
        let mut f = features.lock().unwrap();
        f.running = true;
        f.device = name;
        f.sample_rate = sr;
        f.error = None;
    }
    Ok(stream)
}

struct Range {
    lo: usize,
    hi: usize,
    weight: f32,
    prev: Vec<f32>,
}

struct Band {
    def: BandDef,
    gain: f32,
    ranges: Vec<Range>,
    flux_hist: VecDeque<f32>,
    /// The kick detector, for "kick" bands.
    punch: Option<Punch>,
    /// Seconds of audio at the last hit.
    last_onset: f64,
    level: f32,
    above: bool,
    hits: u64,
    rhythm: Rhythm,
    /// Detector value and threshold of the last few hops.
    recent: VecDeque<(f32, f32)>,
}

impl Band {
    fn new(sr: u32, def: &BandDef, hits: u64, now: f64) -> Self {
        let bin = |hz: f32| ((hz / sr as f32) * FFT as f32).round().clamp(1.0, (FFT / 2 - 1) as f32) as usize;
        let ranges = def
            .ranges
            .iter()
            .map(|r| {
                let lo = bin(r.lo_hz.min(r.hi_hz));
                let hi = bin(r.hi_hz.max(r.lo_hz)).max(lo + 1);
                Range { lo, hi, weight: r.weight.clamp(0.0, 4.0), prev: vec![0.0; hi - lo] }
            })
            .collect();
        let punch = (def.detect == "kick").then(|| {
            let ranges: Vec<_> = def.ranges.iter().map(|r| (r.lo_hz.min(r.hi_hz), r.hi_hz.max(r.lo_hz), r.weight.clamp(0.0, 4.0))).collect();
            Punch::new(sr as f32, HOP, &ranges)
        });
        Self {
            punch,
            def: def.clone(),
            gain: 10f32.powf(def.gain_db / 20.0),
            ranges,
            flux_hist: VecDeque::new(),
            last_onset: now,
            level: 0.0,
            above: false,
            hits,
            rhythm: Rhythm::default(),
            recent: VecDeque::new(),
        }
    }

    /// Take new settings without starting over, so the detector keeps what it has learned
    /// while a knob turns. False if it has to be rebuilt: it listens elsewhere now.
    fn retune(&mut self, def: &BandDef) -> bool {
        if self.def.id != def.id || self.def.ranges != def.ranges || self.def.detect != def.detect {
            return false;
        }
        let gain = 10f32.powf(def.gain_db / 20.0);
        if gain != self.gain {
            // As if the last reading had this gain too, or the change would sound like a hit.
            let ratio = gain / self.gain;
            for v in self.ranges.iter_mut().flat_map(|r| &mut r.prev) {
                *v = (1.0 + (v.exp() - 1.0) * ratio).ln();
            }
            self.gain = gain;
        }
        self.def = def.clone();
        true
    }

    /// Returns (detector value, threshold) and counts hits. For transient bands the
    /// detector is spectral flux, for kick bands the loudness, for level bands the smoothed level.
    fn process(&mut self, mags: &[f32], global_sens: f32, now: f64) -> (f32, f32) {
        let (mut flux, mut level, mut wsum) = (0.0, 0.0, 0.0);
        for r in &mut self.ranges {
            let (mut f, mut l) = (0.0, 0.0);
            for (i, m) in mags[r.lo..r.hi].iter().enumerate() {
                let v = (1.0 + 10.0 * m * self.gain).ln();
                f += (v - r.prev[i]).max(0.0);
                l += v;
                r.prev[i] = v;
            }
            let n = (r.hi - r.lo) as f32;
            flux += f / n * r.weight;
            level += l / n * r.weight;
            wsum += r.weight;
        }
        if wsum > 0.0 {
            flux /= wsum;
            level /= wsum;
        }
        let target = (level / 0.6).clamp(0.0, 1.0);
        let rel = self.def.release.clamp(0.0, 0.98);
        self.level = if target > self.level { target } else { self.level * rel + target * (1.0 - rel) };

        // band sensitivity, nudged by the global knob (0.5 = neutral)
        let sens = (self.def.sensitivity + (global_sens - 0.5)).clamp(0.0, 1.0);
        let gap_ok = (now - self.last_onset) * 1000.0 > self.def.min_gap_ms as f64;
        let (onset, value, threshold) = if self.def.detect == "level" {
            // Hysteresis: re-arm once the level drops 15% below the threshold.
            let thr = self.def.level_threshold.clamp(0.02, 1.0);
            let crossed = self.level > thr && !self.above;
            if self.level > thr {
                self.above = true;
            } else if self.level < thr * 0.85 {
                self.above = false;
            }
            (crossed && gap_ok, self.level, thr)
        } else if let Some(p) = &mut self.punch {
            let (hit, loud, line) = p.hop(sens);
            (hit && gap_ok, loud * self.gain, line * self.gain)
        } else {
            let len = self.flux_hist.len().max(1) as f32;
            let mean = self.flux_hist.iter().sum::<f32>() / len;
            let var = self.flux_hist.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / len;
            let k = 2.6 - 2.0 * sens; // 0..1 -> 2.6..0.6 standard deviations
            let thr = (mean + k * var.sqrt()).max(0.004);
            (self.flux_hist.len() > 20 && flux > thr && gap_ok, flux, thr)
        };
        self.flux_hist.push_back(flux);
        if self.flux_hist.len() > 50 {
            self.flux_hist.pop_front();
        }
        if !self.def.enabled {
            // muted: keep tracking so un-muting is instant, but report nothing
            self.level = 0.0;
            return (0.0, threshold);
        }
        if onset {
            self.last_onset = now;
            self.hits += 1;
        }
        (value, threshold)
    }

    /// Keep the detector's last `hops` readings; returns the one closest to (or furthest past) its threshold.
    fn hold(&mut self, reading: (f32, f32), hops: usize) -> (f32, f32) {
        self.recent.push_back(reading);
        while self.recent.len() > hops {
            self.recent.pop_front();
        }
        let ratio = |r: &(f32, f32)| r.0 / r.1.max(1e-6);
        self.recent.iter().copied().max_by(|a, b| ratio(a).total_cmp(&ratio(b))).unwrap()
    }

    fn flux(&self) -> f32 {
        self.flux_hist.back().copied().unwrap_or(0.0)
    }
}

pub struct Analyzer {
    sr: u32,
    buf: Vec<f32>,
    write: usize,
    filled: usize,
    fft: Arc<dyn rustfft::Fft<f32>>,
    window: Vec<f32>,
    bands: Vec<Band>,
    bands_version: u64,
    features: Arc<Mutex<Features>>,
    params: Arc<AudioParams>,
    level: f32,
    peak: f32,
    e_short: f32,
    e_long: f32,
    clock: BeatClock,
    /// Hops analysed so far: the detectors' clock.
    hops: u64,
}

impl Analyzer {
    pub fn new(sr: u32, features: Arc<Mutex<Features>>, params: Arc<AudioParams>) -> Self {
        let window = (0..FFT)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT as f32).cos())
            .collect();
        let mut a = Self {
            sr,
            buf: vec![0.0; FFT],
            write: 0,
            filled: 0,
            fft: FftPlanner::new().plan_fft_forward(FFT),
            window,
            bands: vec![],
            bands_version: u64::MAX,
            features,
            params,
            level: 0.0,
            peak: 0.05,
            e_short: 0.0,
            e_long: 0.01,
            // A sound's onset peaks when it reaches the middle of the FFT window.
            clock: BeatClock::new(sr as f32 / HOP as f32, (FFT / 2 / HOP) as f32),
            hops: 0,
        };
        a.sync_bands();
        a
    }

    /// Seconds of audio analysed.
    fn now(&self) -> f64 {
        self.hops as f64 * HOP as f64 / self.sr as f64
    }

    /// Pass the user's edits on to the band detectors. Only bands that listen elsewhere are
    /// rebuilt, and those keep their hit counters and rhythms.
    fn sync_bands(&mut self) {
        let v = self.params.bands_version.load(Ordering::Relaxed);
        if v == self.bands_version {
            return;
        }
        self.bands_version = v;
        let now = self.now();
        let defs = self.params.bands.lock().unwrap().clone();
        let mut old: HashMap<String, Band> = self.bands.drain(..).map(|b| (b.def.id.clone(), b)).collect();
        self.bands = defs
            .iter()
            .map(|d| match old.remove(&d.id) {
                Some(mut b) => {
                    if b.retune(d) {
                        return b;
                    }
                    Band { rhythm: b.rhythm, ..Band::new(self.sr, d, b.hits, now) }
                }
                None => Band::new(self.sr, d, 0, now),
            })
            .collect();
    }

    pub fn push(&mut self, s: f32) {
        let g = self.params.gain();
        self.buf[self.write] = s * g;
        for p in self.bands.iter_mut().filter_map(|b| b.punch.as_mut()) {
            p.sample(s * g);
        }
        self.write = (self.write + 1) % FFT;
        self.filled += 1;
        if self.filled >= HOP {
            self.filled = 0;
            self.analyse();
        }
    }

    fn analyse(&mut self) {
        self.hops += 1;
        let now = self.now();
        self.sync_bands();
        let sens = self.params.sens();
        let ordered: Vec<f32> = (0..FFT).map(|i| self.buf[(self.write + i) % FFT]).collect();
        let mut spec: Vec<Complex<f32>> =
            ordered.iter().zip(&self.window).map(|(s, w)| Complex::new(s * w, 0.0)).collect();
        self.fft.process(&mut spec);
        let mags: Vec<f32> = spec[..FFT / 2].iter().map(|c| c.norm() / (FFT as f32 / 4.0)).collect();

        let mut outs = Vec::with_capacity(self.bands.len());
        let mut env = 0.0;
        // A little over the 1/20 s between screen updates.
        let hold = (0.055 * self.sr as f32 / HOP as f32).ceil() as usize;
        let before: Vec<u64> = self.bands.iter().map(|b| b.hits).collect();
        for (i, b) in self.bands.iter_mut().enumerate() {
            let reading = b.process(&mags, sens, now);
            let (value, thr) = b.hold(reading, hold);
            // The first two bands (kick and bass by default) drive the beat clock.
            if i == 0 {
                env += b.flux() * 2.0;
            } else if i == 1 {
                env += b.flux();
            }
            outs.push(BandOut { id: b.def.id.clone(), level: b.level, flux: value, threshold: thr, hits: b.hits, ..Default::default() });
        }

        let rms = (ordered.iter().map(|x| x * x).sum::<f32>() / FFT as f32).sqrt();
        self.peak = (self.peak * 0.9995).max(rms).max(0.02);
        let t = (rms / self.peak).clamp(0.0, 1.0);
        self.level = if t > self.level { t } else { self.level * 0.85 + t * 0.15 };

        self.e_short = self.e_short * 0.9 + rms * 0.1;
        self.e_long = (self.e_long * 0.999 + rms * 0.001).max(1e-4);

        for c in self.params.tempo_cmds.lock().unwrap().drain(..) {
            let beats = self.clock.beats();
            self.clock.command(c);
            for b in &mut self.bands {
                match c {
                    TempoCmd::Downbeat => b.rhythm.shift(self.clock.beats() - beats),
                    TempoCmd::Scale(_) => b.rhythm = Rhythm::default(),
                    _ => {}
                }
            }
        }
        self.clock.frame(env);
        if self.clock.state() != "searching" {
            let pos = self.clock.beats() as f64 + self.clock.phase() as f64;
            for ((b, out), before) in self.bands.iter_mut().zip(&mut outs).zip(before) {
                b.rhythm.step(pos, self.clock.bpm(), b.hits != before);
                out.pattern = b.rhythm.chance.to_vec();
                out.accuracy = b.rhythm.accuracy;
                out.ready = b.rhythm.ready();
            }
        }

        let bin = |hz: f32| ((hz / self.sr as f32 * FFT as f32) as usize).min(mags.len());
        let power = |lo: f32, hi: f32| mags[bin(lo)..bin(hi)].iter().map(|m| m * m).sum::<f32>();
        let (low, high) = (power(30.0, 160.0), power(3000.0, 16000.0));

        let mut f = self.features.lock().unwrap();
        (f.power, f.low, f.high) = (rms * rms, low, high);
        f.level = self.level;
        f.energy = self.e_short / self.e_long;
        f.bands = outs;
        f.beats = self.clock.beats();
        f.bpm = self.clock.bpm();
        f.tempo = self.clock.state();
        f.beat_phase = self.clock.phase();
        f.spectrum = log_bins(&mags, self.sr);
    }
}

fn log_bins(mags: &[f32], sr: u32) -> Vec<f32> {
    let nyq = sr as f32 / 2.0;
    let ratio = SPEC_HI / SPEC_LO;
    (0..SPECTRUM_BINS)
        .map(|i| {
            let f0 = SPEC_LO * ratio.powf(i as f32 / SPECTRUM_BINS as f32);
            let f1 = SPEC_LO * ratio.powf((i + 1) as f32 / SPECTRUM_BINS as f32);
            let b0 = (((f0 / nyq) * mags.len() as f32) as usize).min(mags.len() - 1);
            let b1 = (((f1 / nyq) * mags.len() as f32) as usize).max(b0 + 1).min(mags.len());
            let m = mags[b0..b1].iter().cloned().fold(0.0, f32::max);
            ((1.0 + 20.0 * m).ln() / 3.0).clamp(0.0, 1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::default_bands;

    const SR: u32 = 48000;

    fn noise(x: &mut u32) -> f32 {
        *x ^= *x << 13;
        *x ^= *x >> 17;
        *x ^= *x << 5;
        *x as f32 / 2147483648.0 - 1.0
    }

    /// One sample of a drum loop: kick on each beat, hat between, snare on 2 and 4, and
    /// optionally a bassline in eighths.
    fn sample(s: f64, bpm: f64, kick: bool, bass: bool, rng: &mut u32) -> f32 {
        use std::f64::consts::TAU;
        let t = 60.0 / bpm;
        let (p, beat) = (s % t, (s / t) as usize);
        let mut out = 0.002 * noise(rng);
        if kick {
            out += (0.6 * (-p * 18.0).exp() * (TAU * (50.0 * p + 3.0 * (1.0 - (-30.0 * p).exp()))).sin()) as f32;
        }
        out += 0.2 * (-((s + t / 2.0) % t) * 80.0).exp() as f32 * noise(rng);
        if beat % 2 == 1 {
            out += 0.25 * (-p * 25.0).exp() as f32 * noise(rng);
        }
        if bass && (s % (t / 2.0)) / (t / 2.0) < 0.8 {
            let note = [55.0, 65.4, 49.0, 73.4][(beat * 2 + (p > t / 2.0) as usize) % 4];
            out += (0.25 * (TAU * note * s).sin()) as f32;
        }
        out
    }

    fn analyser() -> Analyzer {
        let p = Arc::new(AudioParams::new());
        p.set(0.0, 0.5, &default_bands());
        Analyzer::new(SR, Arc::new(Mutex::new(Features::default())), p)
    }

    fn play(a: &mut Analyzer, from: f64, secs: f64, bpm: f64, kick: bool, bass: bool) {
        let mut rng = 12345;
        for i in 0..(secs * SR as f64) as usize {
            a.push(sample(from + i as f64 / SR as f64, bpm, kick, bass, &mut rng));
        }
    }

    /// How far the beat is from the kick, in ms.
    fn beat_offset(a: &Analyzer, t: f64, bpm: f64) -> f64 {
        let d = (a.clock.phase() as f64 - (t * bpm / 60.0).fract()).rem_euclid(1.0);
        d.min(1.0 - d) * 60000.0 / bpm
    }

    #[test]
    fn hears_tempo_beat_and_kicks() {
        for (bpm, bass) in [(85.0, false), (100.0, true), (124.0, true), (126.0, false), (174.0, true)] {
            let mut a = analyser();
            play(&mut a, 0.0, 14.0, bpm, true, bass);
            let f = a.features.lock().unwrap().clone();
            assert_eq!(f.tempo, "locked", "{bpm} {bass}");
            assert!((f.bpm - bpm as f32).abs() < 0.4, "{bpm} {bass}: heard {}", f.bpm);
            assert!(beat_offset(&a, 14.0, bpm) < 15.0, "{bpm} {bass}: {} ms off", beat_offset(&a, 14.0, bpm));
            let want = (14.0 * bpm / 60.0) as i64;
            assert!((f.bands[0].hits as i64 - want).abs() <= 3, "{bpm} {bass}: {} kicks of {want}", f.bands[0].hits);
        }
    }

    /// Turning a sensitivity knob sends dozens of small changes a second.
    #[test]
    fn keeps_hearing_while_a_knob_turns() {
        let mut still = analyser();
        play(&mut still, 0.0, 12.0, 124.0, true, true);
        let mut a = analyser();
        let mut bands = default_bands();
        let snare = bands.iter().position(|b| b.id == "snare").unwrap();
        let mut rng = 12345;
        for i in 0..12 * SR as usize {
            if i % 800 == 0 {
                bands[snare].sensitivity = 0.5 + (i / 800 % 10) as f32 / 1000.0;
                bands[snare].gain_db = (i / 800 % 2) as f32 * 0.5;
                a.params.set(0.0, 0.5, &bands);
            }
            a.push(sample(i as f64 / SR as f64, 124.0, true, true, &mut rng));
        }
        for (b, want) in a.bands.iter().zip(&still.bands) {
            assert!(b.hits.abs_diff(want.hits) <= 2, "{}: {} hits, {} with the knob still", b.def.id, b.hits, want.hits);
        }
        assert!(a.bands[0].hits > 20);
    }

    /// 85 BPM with a steady bass in eighths sounds just like 170: the half button settles it.
    #[test]
    fn half_time_fixes_a_busy_bassline() {
        let mut a = analyser();
        play(&mut a, 0.0, 8.0, 85.0, true, true);
        assert!((a.clock.bpm() - 170.0).abs() < 0.6);
        a.params.tempo("half");
        play(&mut a, 8.0, 8.0, 85.0, true, true);
        assert!((a.clock.bpm() - 85.0).abs() < 0.3, "heard {}", a.clock.bpm());
    }

    #[test]
    fn keeps_time_through_a_breakdown() {
        for bass in [false, true] {
            let mut a = analyser();
            play(&mut a, 0.0, 14.0, 126.0, true, bass);
            play(&mut a, 14.0, 15.0, 126.0, false, bass);
            let off = beat_offset(&a, 29.0, 126.0);
            assert!(off < 25.0, "bass {bass}: {off} ms off, {} BPM", a.clock.bpm());
        }
    }

    #[test]
    fn learns_the_rhythm_of_each_band() {
        let mut a = analyser();
        play(&mut a, 0.0, 22.0, 124.0, true, true);
        let expected = |a: &Analyzer, band: usize| -> Vec<usize> {
            let f = a.features.lock().unwrap();
            f.bands[band].pattern.iter().enumerate().filter(|(_, c)| **c >= 0.5).map(|(i, _)| i).collect()
        };
        assert_eq!(expected(&a, 0), [0, 4, 8, 12], "kick on every beat");
        assert!(a.features.lock().unwrap().bands[0].accuracy > 0.8);
        // Moving the 1 moves the rhythm with it.
        let snare = a.bands[2].rhythm.chance;
        let beats = a.clock.beats();
        a.params.tempo("downbeat");
        a.analyse();
        let moved = (a.clock.beats() - beats) as usize * 4 % 16;
        assert!((0..16).all(|i| (a.bands[2].rhythm.chance[(i + moved) % 16] - snare[i]).abs() < 0.4));
    }

    /// The whole chain: audio in, a predicted kick route's firing times out, as the engine
    /// sees it (a snapshot every 25 ms).
    #[test]
    fn predicted_routes_fire_ahead_of_the_kick() {
        use crate::engine::{fire_ahead, FPS};
        for lead_ms in [0, 80] {
            let (bpm, stop) = (124.0, 24.0);
            let route = crate::model::Route { source: "kick".into(), predict: true, lead_ms, ..Default::default() };
            let mut a = analyser();
            let mut rng = 12345;
            let (mut fired, mut hits, mut out, mut ready_at) = (VecDeque::new(), 0, vec![], f64::MAX);
            let step = SR as usize / FPS as usize;
            for i in 0..(28.0 * SR as f64) as usize {
                let t = i as f64 / SR as f64;
                a.push(sample(t, bpm, t < stop, true, &mut rng));
                if i % step == 0 {
                    let f = a.features.lock().unwrap().clone();
                    if f.band("kick").is_some_and(|b| b.ready) {
                        ready_at = ready_at.min(t);
                    }
                    let h = f.band("kick").map_or(0, |b| b.hits);
                    if fire_ahead(&route, &f, &mut fired, h != hits) {
                        out.push(t);
                    }
                    hits = h;
                }
            }
            // Once it knows the pattern: one firing for each kick, at the time asked for.
            assert!(ready_at < 14.0, "ready after {ready_at} s");
            let beat = 60.0 / bpm;
            let first = (14.0 / beat).ceil() as usize;
            let kicks: Vec<f64> = (first..).map(|k| k as f64 * beat).take_while(|t| *t < stop - 0.2).collect();
            for k in &kicks {
                let near: Vec<f64> = out.iter().map(|t| (t - k) * 1000.0).filter(|d| d.abs() < 240.0).collect();
                assert!(near.len() == 1 && (near[0] + lead_ms as f64).abs() < 25.0, "lead {lead_ms}: {near:?} ms from the kick at {k}");
            }
            let after = out.iter().filter(|t| **t > stop + 0.1).count();
            assert!(after <= 1, "{after} after the kick stopped");
        }
    }

    #[test]
    fn no_rhythm_without_a_beat() {
        let mut a = analyser();
        play(&mut a, 0.0, 2.0, 124.0, true, false);
        assert!(a.features.lock().unwrap().bands[0].pattern.is_empty());
    }

    #[test]
    fn tempo_commands_reach_the_clock() {
        let mut a = analyser();
        a.params.tempo("double");
        a.push(0.0);
        play(&mut a, 0.0, 0.1, 120.0, false, false);
        assert_eq!(a.features.lock().unwrap().bpm, 240.0);
    }
}

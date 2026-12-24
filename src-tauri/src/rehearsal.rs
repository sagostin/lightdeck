//! Rehearsal mode: plays audio files through the speakers and into the analysis, in place of
//! the live input. The real lights stay dark meanwhile, unless you switch them on.

use crate::audio::{Analyzer, AudioCmd, AudioParams, Features};
use crate::deck::{probe, Deck, Queue};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct Track {
    #[serde(skip)]
    pub path: PathBuf,
    pub name: String,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Status {
    /// Playing files (or paused) instead of listening to the input.
    pub active: bool,
    pub playing: bool,
    pub tracks: Vec<Track>,
    pub current: usize,
    pub position: f64,
    pub volume: f32,
    /// Send the show to the real lights too.
    pub lights: bool,
    pub error: Option<String>,
}

enum Cmd {
    Play(usize),
    Pause(bool),
    Seek(f64),
    Remove(usize),
    Close,
}

pub struct Rehearsal {
    status: Arc<Mutex<Status>>,
    volume: Arc<AtomicU32>,
    dark: Arc<AtomicBool>,
    cmd: Sender<Cmd>,
}

struct Output {
    stream: cpal::Stream,
    rate: u32,
    analysis: JoinHandle<()>,
}

struct Player {
    status: Arc<Mutex<Status>>,
    volume: Arc<AtomicU32>,
    dark: Arc<AtomicBool>,
    features: Arc<Mutex<Features>>,
    params: Arc<AudioParams>,
    input: Sender<AudioCmd>,
    queue: Arc<Mutex<Queue>>,
    out: Option<Output>,
    deck: Option<Deck>,
}

impl Rehearsal {
    /// `dark` is set while the real lights should stay off.
    pub fn start(features: Arc<Mutex<Features>>, params: Arc<AudioParams>, input: Sender<AudioCmd>, dark: Arc<AtomicBool>) -> Self {
        let status = Arc::new(Mutex::new(Status { volume: 0.8, ..Default::default() }));
        let volume = Arc::new(AtomicU32::new(0.8f32.to_bits()));
        let (tx, rx) = channel();
        let (s, v, d) = (status.clone(), volume.clone(), dark.clone());
        std::thread::Builder::new()
            .name("rehearsal".into())
            .spawn(move || {
                Player { status: s, volume: v, dark: d, features, params, input, queue: Default::default(), out: None, deck: None }.run(rx)
            })
            .expect("spawn rehearsal thread");
        Self { status, volume, dark, cmd: tx }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// Add files to the playlist. Ones that can't be played are left out and named in the error.
    pub fn add(&self, paths: Vec<PathBuf>) {
        let (mut good, mut bad) = (vec![], vec![]);
        for path in paths {
            let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match probe(&path) {
                Ok(duration) => good.push(Track { path, name, duration }),
                Err(e) => bad.push(format!("{name}: {e}")),
            }
        }
        let mut s = self.status.lock().unwrap();
        s.tracks.extend(good);
        s.error = (!bad.is_empty()).then(|| bad.join("; "));
    }

    /// "play" (a track), "pause", "resume", "seek" (seconds), "remove" (a track),
    /// "volume" (0..1), "lights" (0 or 1) or "close".
    pub fn command(&self, op: &str, value: f64) {
        let cmd = match op {
            "play" => Cmd::Play(value.max(0.0) as usize),
            "pause" => Cmd::Pause(true),
            "resume" => Cmd::Pause(false),
            "seek" if value.is_finite() => Cmd::Seek(value),
            "remove" => Cmd::Remove(value.max(0.0) as usize),
            "close" => Cmd::Close,
            "volume" => {
                let v = (value as f32).clamp(0.0, 1.0);
                self.volume.store(v.to_bits(), Ordering::Relaxed);
                self.status.lock().unwrap().volume = v;
                return;
            }
            "lights" => {
                let mut s = self.status.lock().unwrap();
                s.lights = value > 0.0;
                self.dark.store(s.active && !s.lights, Ordering::Relaxed);
                return;
            }
            _ => return,
        };
        let _ = self.cmd.send(cmd);
    }
}

impl Player {
    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            // While a track is loaded, keep it topped up; otherwise wait to be told something.
            let cmd = if self.deck.is_some() {
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            };
            match cmd {
                Some(Cmd::Play(i)) => self.play(i),
                Some(Cmd::Pause(p)) => self.set_playing(!p),
                Some(Cmd::Seek(t)) => {
                    if let Some(d) = &mut self.deck {
                        d.seek(t);
                    }
                }
                Some(Cmd::Remove(i)) => self.remove(i),
                Some(Cmd::Close) => self.close(),
                None => {}
            }
            let Some(d) = &mut self.deck else { continue };
            d.fill();
            if d.finished() {
                self.next();
            } else {
                let at = d.position();
                self.status.lock().unwrap().position = at;
            }
        }
    }

    fn set_playing(&self, on: bool) {
        let on = on && self.deck.is_some();
        self.queue.lock().unwrap().playing = on;
        self.status.lock().unwrap().playing = on;
    }

    fn play(&mut self, i: usize) {
        let Some(track) = self.status.lock().unwrap().tracks.get(i).cloned() else { return };
        // Dark before anything can sound.
        {
            let mut s = self.status.lock().unwrap();
            s.active = true;
            s.current = i;
            s.position = 0.0;
            s.error = None;
            self.dark.store(!s.lights, Ordering::Relaxed);
        }
        if self.out.is_none() {
            let _ = self.input.send(AudioCmd::Hold(true));
            match open_output(self.queue.clone(), self.volume.clone(), self.status.clone(), self.features.clone(), self.params.clone()) {
                Ok(o) => self.out = Some(o),
                Err(e) => {
                    self.close();
                    self.status.lock().unwrap().error = Some(format!("Can't play sound: {e}"));
                    return;
                }
            }
        }
        let rate = self.out.as_ref().unwrap().rate;
        match Deck::open(&track.path, self.queue.clone(), rate) {
            Ok(d) => {
                // The length may only be known now.
                if let Some(t) = self.status.lock().unwrap().tracks.get_mut(i) {
                    t.duration = d.duration().or(t.duration);
                }
                self.deck = Some(d);
                let mut f = self.features.lock().unwrap();
                f.running = true;
                f.device = format!("Rehearsal: {}", track.name);
                f.sample_rate = rate;
                f.error = None;
                drop(f);
                self.set_playing(true);
            }
            Err(e) => {
                self.deck = None;
                self.set_playing(false);
                self.status.lock().unwrap().error = Some(format!("{}: {e}", track.name));
            }
        }
    }

    /// A track ended: play the next one, or stop at the start of the last.
    fn next(&mut self) {
        let (i, n) = {
            let s = self.status.lock().unwrap();
            (s.current + 1, s.tracks.len())
        };
        if i < n {
            self.play(i);
        } else {
            self.set_playing(false);
            if let Some(d) = &mut self.deck {
                d.seek(0.0);
            }
            self.status.lock().unwrap().position = 0.0;
        }
    }

    fn remove(&mut self, i: usize) {
        let (was_current, left, playing, active) = {
            let mut s = self.status.lock().unwrap();
            if i >= s.tracks.len() {
                return;
            }
            s.tracks.remove(i);
            let was = i == s.current;
            if i < s.current {
                s.current -= 1;
            }
            (was, s.tracks.len(), s.playing, s.active)
        };
        if left == 0 {
            self.close();
        } else if was_current && active {
            self.play(i.min(left - 1));
            self.set_playing(playing);
        } else if was_current {
            self.status.lock().unwrap().current = i.min(left - 1);
        }
    }

    /// Back to the live input, with an empty playlist.
    fn close(&mut self) {
        self.deck = None;
        if let Some(Output { stream, analysis, .. }) = self.out.take() {
            drop(stream);
            // Let the analysis finish what it was sent, so it can't write over what follows.
            for _ in 0..50 {
                if analysis.is_finished() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        *self.queue.lock().unwrap() = Queue::default();
        let was_active = {
            let mut s = self.status.lock().unwrap();
            let was = s.active;
            *s = Status { volume: s.volume, ..Default::default() };
            was
        };
        if was_active {
            // Opening the input can take seconds: don't leave real lights on the last levels.
            let mut f = self.features.lock().unwrap();
            f.silence();
            f.device.clear();
        }
        self.dark.store(false, Ordering::Relaxed);
        if was_active {
            let _ = self.input.send(AudioCmd::Hold(false));
        }
    }
}

fn open_output(
    queue: Arc<Mutex<Queue>>,
    volume: Arc<AtomicU32>,
    status: Arc<Mutex<Status>>,
    features: Arc<Mutex<Features>>,
    params: Arc<AudioParams>,
) -> Result<Output, String> {
    let device = cpal::default_host().default_output_device().ok_or("no sound output found")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let (rate, channels) = (config.sample_rate().0, config.channels() as usize);

    // Analyse on a thread of its own, so it can't make the sound stutter. It ends with the stream.
    let (tx, rx) = channel::<Vec<f32>>();
    let mut analyser = Analyzer::new(rate, features, params);
    let analysis = std::thread::Builder::new()
        .name("rehearsal-analysis".into())
        .spawn(move || {
            while let Ok(samples) = rx.recv() {
                samples.into_iter().for_each(|s| analyser.push(s));
            }
        })
        .map_err(|e| e.to_string())?;

    let err_fn = move |e: cpal::StreamError| status.lock().unwrap().error = Some(format!("Sound output: {e}"));
    macro_rules! build {
        ($t:ty, $conv:expr) => {
            device.build_output_stream(
                &config.clone().into(),
                move |data: &mut [$t], _: &_| {
                    let frames = queue.lock().unwrap().take(data.len() / channels);
                    let v = f32::from_bits(volume.load(Ordering::Relaxed));
                    for (i, out) in data.chunks_mut(channels).enumerate() {
                        let f = frames.get(i).copied().unwrap_or_default();
                        for (c, o) in out.iter_mut().enumerate() {
                            let s = match (channels, c) {
                                (1, _) => (f[0] + f[1]) * 0.5,
                                (_, 0 | 1) => f[c],
                                _ => 0.0,
                            };
                            *o = $conv((s * v).clamp(-1.0, 1.0));
                        }
                    }
                    // The analysis hears the file itself, whatever the volume.
                    if !frames.is_empty() {
                        let _ = tx.send(frames.iter().map(|f| (f[0] + f[1]) * 0.5).collect());
                    }
                },
                err_fn,
                None,
            )
        };
    }
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build!(f32, |x: f32| x),
        cpal::SampleFormat::I16 => build!(i16, |x: f32| (x * 32767.0) as i16),
        cpal::SampleFormat::U16 => build!(u16, |x: f32| (x * 32767.0 + 32768.0) as u16),
        cpal::SampleFormat::I32 => build!(i32, |x: f32| (x as f64 * 2147483647.0) as i32),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output { stream, rate, analysis })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::tests::Wav;

    fn wait(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(secs);
        while !ok() {
            assert!(std::time::Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Plays (silently) through the real sound output, so it isn't run by default:
    /// cargo test rehearses_through_the_speakers -- --ignored
    #[test]
    #[ignore = "needs a sound output"]
    fn rehearses_through_the_speakers() {
        let kick = |t: f64| {
            let since = t % (60.0 / 124.0);
            ((-since * 25.0).exp() * (since * 55.0 * std::f64::consts::TAU).sin()) as f32 * 0.8
        };
        let (a, b) = (Wav::new("speakers-a", 44100, 14.0, kick), Wav::new("speakers-b", 44100, 3.0, kick));
        let (features, params) = (Arc::new(Mutex::new(Features::default())), Arc::new(AudioParams::new()));
        params.set(0.0, 0.5, &crate::model::AudioSettings::default().bands);
        let (tx, input) = channel();
        let dark = Arc::new(AtomicBool::new(false));
        let r = Rehearsal::start(features.clone(), params, tx, dark.clone());
        r.command("volume", 0.0);
        r.add(vec![a.0.clone(), PathBuf::from("/nowhere/x.mp3"), b.0.clone()]);
        assert!(r.status().tracks.len() == 2 && r.status().error.is_some());
        r.command("play", 0.0);
        wait("plays", 5, || r.status().position > 0.5);
        assert!(dark.load(Ordering::Relaxed), "real lights dark");
        assert!(matches!(input.try_recv(), Ok(AudioCmd::Hold(true))));
        r.command("lights", 1.0);
        assert!(!dark.load(Ordering::Relaxed));
        wait("finds the tempo", 13, || {
            let f = features.lock().unwrap();
            f.tempo == "locked" && (f.bpm - 124.0).abs() < 0.5
        });
        r.command("pause", 0.0);
        wait("pauses", 1, || !r.status().playing);
        let at = r.status().position;
        std::thread::sleep(Duration::from_millis(300));
        assert!((r.status().position - at).abs() < 0.1);
        r.command("resume", 0.0);
        r.command("seek", 13.0);
        wait("goes on to the next track", 4, || r.status().current == 1 && r.status().position > 0.2);
        wait("stops at the end of the last", 6, || !r.status().playing);
        assert!(r.status().error.is_none(), "{:?}", r.status().error);
        r.command("close", 0.0);
        wait("gives the input back", 2, || matches!(input.try_recv(), Ok(AudioCmd::Hold(false))));
        assert!(!r.status().active && r.status().tracks.is_empty());
        let f = features.lock().unwrap();
        assert!(!f.running && f.level == 0.0 && f.bands.iter().all(|b| b.level == 0.0), "left at {}", f.level);
    }
}

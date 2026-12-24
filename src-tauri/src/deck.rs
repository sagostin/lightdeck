//! Decodes an audio file into a short queue of stereo frames for playback, as it's needed,
//! so hour-long mixes don't have to fit in memory. Knows nothing about audio devices.

use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Mutex};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// File types offered in the file dialog.
pub const EXTENSIONS: [&str; 8] = ["mp3", "m4a", "flac", "wav", "aif", "aiff", "ogg", "mp4"];
/// Seconds kept decoded ahead of what's playing.
const AHEAD_S: f64 = 0.3;

/// A file being read, as stereo frames at its own sample rate.
struct Source {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    rate: u32,
    duration: Option<f64>,
}

impl Source {
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut hint = Hint::new();
        if let Some(e) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(e);
        }
        let format = symphonia::default::get_probe()
            .format(&hint, MediaSourceStream::new(Box::new(file), Default::default()), &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
            .map_err(|_| "not an audio file LightDeck can read".to_string())?
            .format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
            .ok_or("no audio in this file")?;
        let (id, p) = (track.id, track.codec_params.clone());
        let decoder = symphonia::default::get_codecs()
            .make(&p, &DecoderOptions::default())
            .map_err(|_| "this kind of audio isn't supported".to_string())?;
        let rate = p.sample_rate.unwrap().max(1);
        let duration = p.n_frames.map(|n| n as f64 / rate as f64);
        Ok(Self { format, decoder, track: id, rate, duration })
    }

    /// The next piece of audio; None at the end.
    fn next(&mut self) -> Option<Vec<[f32; 2]>> {
        loop {
            let packet = self.format.next_packet().ok()?;
            if packet.track_id() != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(audio) => {
                    let spec = *audio.spec();
                    let channels = spec.channels.count().max(1);
                    let mut buf = SampleBuffer::<f32>::new(audio.capacity() as u64, spec);
                    buf.copy_interleaved_ref(audio);
                    return Some(buf.samples().chunks_exact(channels).map(|c| [c[0], c[1.min(channels - 1)]]).collect());
                }
                Err(Error::DecodeError(_)) => continue, // a damaged bit: skip it
                Err(_) => return None,
            }
        }
    }

    /// Returns the position it reached, in seconds.
    fn seek(&mut self, secs: f64) -> Option<f64> {
        let to = SeekTo::Time { time: Time::from(secs.max(0.0)), track_id: Some(self.track) };
        let at = self.format.seek(SeekMode::Accurate, to).ok()?;
        self.decoder.reset();
        let base = self.format.tracks().iter().find(|t| t.id == self.track)?.codec_params.time_base;
        Some(base.map_or(secs, |b| {
            let t = b.calc_time(at.actual_ts);
            t.seconds as f64 + t.frac
        }))
    }
}

/// Length of a file in seconds, if it says; an error if it can't be played.
pub fn probe(path: &Path) -> Result<Option<f64>, String> {
    Source::open(path).map(|s| s.duration)
}

/// Go through a whole file as fast as it decodes: `f` gets the sample rate and each frame.
#[cfg(test)]
pub fn each_frame(path: &Path, mut f: impl FnMut(u32, [f32; 2])) -> Result<(), String> {
    let mut s = Source::open(path)?;
    let rate = s.rate;
    while let Some(frames) = s.next() {
        frames.into_iter().for_each(|x| f(rate, x));
    }
    Ok(())
}

/// Decoded audio on its way to the speakers, at the output's sample rate.
#[derive(Default)]
pub struct Queue {
    frames: VecDeque<[f32; 2]>,
    pub playing: bool,
    /// Frames taken since `start`.
    taken: u64,
    /// Seconds into the file where the first frame taken was.
    start: f64,
    /// Nothing more will be added.
    ended: bool,
}

impl Queue {
    /// Take up to `n` frames to play. Fewer (or none) when paused or out of audio.
    pub fn take(&mut self, n: usize) -> Vec<[f32; 2]> {
        let n = if self.playing { n.min(self.frames.len()) } else { 0 };
        self.taken += n as u64;
        self.frames.drain(..n).collect()
    }
}

pub struct Deck {
    source: Source,
    queue: Arc<Mutex<Queue>>,
    rate: u32,
    /// Resampling: position of the next output frame after `last`, in source frames.
    frac: f64,
    last: Option<[f32; 2]>,
}

impl Deck {
    /// Open a file to play through `queue`, which is emptied, at `rate` samples a second.
    pub fn open(path: &Path, queue: Arc<Mutex<Queue>>, rate: u32) -> Result<Self, String> {
        let source = Source::open(path)?;
        let mut d = Self { source, queue, rate, frac: 0.0, last: None };
        d.restart(0.0);
        Ok(d)
    }

    fn restart(&mut self, at: f64) {
        self.frac = 0.0;
        self.last = None;
        let mut q = self.queue.lock().unwrap();
        q.frames.clear();
        (q.taken, q.start, q.ended) = (0, at, false);
    }

    pub fn duration(&self) -> Option<f64> {
        self.source.duration
    }

    /// Seconds into the file now playing.
    pub fn position(&self) -> f64 {
        let q = self.queue.lock().unwrap();
        q.start + q.taken as f64 / self.rate as f64
    }

    pub fn finished(&self) -> bool {
        let q = self.queue.lock().unwrap();
        q.ended && q.frames.is_empty()
    }

    pub fn seek(&mut self, secs: f64) {
        // Seeking to the very end fails in some formats: stay a moment before it.
        let secs = self.source.duration.map_or(secs, |d| secs.min(d - 0.5)).max(0.0);
        if let Some(at) = self.source.seek(secs) {
            self.restart(at);
        }
    }

    /// Top up the queue.
    pub fn fill(&mut self) {
        loop {
            {
                let q = self.queue.lock().unwrap();
                if q.ended || q.frames.len() as f64 >= AHEAD_S * self.rate as f64 {
                    return;
                }
            }
            match self.source.next() {
                Some(audio) => {
                    let out = self.resample(&audio);
                    self.queue.lock().unwrap().frames.extend(out);
                }
                None => self.queue.lock().unwrap().ended = true,
            }
        }
    }

    fn resample(&mut self, audio: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let step = self.source.rate as f64 / self.rate as f64;
        let mut out = Vec::with_capacity((audio.len() as f64 / step) as usize + 2);
        for &next in audio {
            if let Some(last) = self.last {
                while self.frac < 1.0 {
                    let f = self.frac as f32;
                    out.push([last[0] + (next[0] - last[0]) * f, last[1] + (next[1] - last[1]) * f]);
                    self.frac += step;
                }
                self.frac -= 1.0;
            }
            self.last = Some(next);
        }
        out
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Write a 16-bit stereo WAV to the temp folder; deleted when dropped.
    pub struct Wav(pub PathBuf);
    impl Wav {
        pub fn new(name: &str, rate: u32, secs: f64, f: impl Fn(f64) -> f32) -> Self {
            let n = (secs * rate as f64) as u32;
            let mut b = vec![];
            b.extend(b"RIFF");
            b.extend((36 + n * 4).to_le_bytes());
            b.extend(b"WAVEfmt ");
            b.extend(16u32.to_le_bytes());
            b.extend([1, 0, 2, 0]);
            b.extend(rate.to_le_bytes());
            b.extend((rate * 4).to_le_bytes());
            b.extend([4, 0, 16, 0]);
            b.extend(b"data");
            b.extend((n * 4).to_le_bytes());
            for i in 0..n {
                let v = (f(i as f64 / rate as f64) * 32000.0) as i16;
                b.extend(v.to_le_bytes());
                b.extend(v.to_le_bytes());
            }
            let p = std::env::temp_dir().join(format!("lightdeck-test-{}-{name}.wav", std::process::id()));
            std::fs::write(&p, b).unwrap();
            Self(p)
        }
    }
    impl Drop for Wav {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn play_all(d: &mut Deck, q: &Arc<Mutex<Queue>>) -> Vec<f32> {
        let mut out = vec![];
        loop {
            d.fill();
            let got = q.lock().unwrap().take(1000);
            if got.is_empty() {
                assert!(d.finished());
                return out;
            }
            out.extend(got.iter().map(|f| f[0]));
        }
    }

    #[test]
    fn plays_a_file_at_the_outputs_rate() {
        let w = Wav::new("rate", 44100, 2.0, |t| (t * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5);
        assert!((probe(&w.0).unwrap().unwrap() - 2.0).abs() < 0.001);
        let q = Arc::new(Mutex::new(Queue { playing: true, ..Default::default() }));
        let mut d = Deck::open(&w.0, q.clone(), 48000).unwrap();
        let out = play_all(&mut d, &q);
        assert!((out.len() as i64 - 96000).abs() < 5, "{}", out.len());
        // still 440 Hz
        let ups = out.windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count();
        assert!((ups as i64 - 880).abs() <= 1, "{ups}");
        assert!((d.position() - 2.0).abs() < 0.001);
    }

    #[test]
    fn decodes_only_a_little_ahead_and_holds_when_paused() {
        let w = Wav::new("ahead", 48000, 5.0, |_| 0.1);
        let q = Arc::new(Mutex::new(Queue::default()));
        let mut d = Deck::open(&w.0, q.clone(), 48000).unwrap();
        d.fill();
        assert!(q.lock().unwrap().frames.len() < 24000);
        assert!(q.lock().unwrap().take(100).is_empty(), "paused");
        assert_eq!(d.position(), 0.0);
    }

    #[test]
    fn seeks() {
        // Loudness tells the time: 0.1 per second.
        let w = Wav::new("seek", 44100, 6.0, |t| t as f32 * 0.1);
        let q = Arc::new(Mutex::new(Queue { playing: true, ..Default::default() }));
        let mut d = Deck::open(&w.0, q.clone(), 48000).unwrap();
        d.fill();
        q.lock().unwrap().take(500);
        d.seek(4.0);
        assert!((d.position() - 4.0).abs() < 0.1, "{}", d.position());
        let at = d.position();
        d.fill();
        let v = q.lock().unwrap().take(10)[0][0];
        assert!((v as f64 * 32768.0 / 32000.0 - at * 0.1).abs() < 0.003, "{v} at {at}");
        d.seek(99.0);
        assert!(!play_all(&mut d, &q).is_empty(), "past the end plays the last moment");
    }

    #[test]
    fn says_when_a_file_is_not_audio() {
        let p = std::env::temp_dir().join(format!("lightdeck-test-{}.mp3", std::process::id()));
        std::fs::write(&p, "not music").unwrap();
        assert!(probe(&p).is_err());
        let _ = std::fs::remove_file(&p);
        assert!(probe(Path::new("/nowhere/x.mp3")).is_err());
    }
}

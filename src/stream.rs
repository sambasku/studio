//! Sounds and videos decoded by ffmpeg and played by the app itself, for systems without AVFoundation.
//! The sound is decoded whole, in the background; pictures come one after another. What is heard sets the time.
use crate::system;
use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::cell::{Cell, RefCell};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Instant;

/// Pictures a second, enough for a preview.
const FPS: f64 = 30.;
/// The longest side of a picture. More would only be shrunk again by the window.
const SIDE: f64 = 1280.;
/// Pictures decoded ahead.
const AHEAD: usize = 6;

/// $SAMBASKU_PLAYER=ffmpeg uses this player on macOS too, to try it without another computer.
pub fn forced() -> bool {
    std::env::var("SAMBASKU_PLAYER").is_ok_and(|p| p == "ffmpeg")
}

/// What ffprobe says about a file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub length: f64,
    pub sound: bool,
    /// width and height as it is shown, already shrunk to SIDE; None without a picture
    pub size: Option<(u32, u32)>,
}

pub fn probe(path: &Path) -> Result<Info, String> {
    let out = system::program("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,width,height:stream_side_data=rotation", "-of", "json"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    let said: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let length = said["format"]["duration"].as_str().and_then(|t| t.parse::<f64>().ok()).filter(|l| *l > 0.);
    let length = length.ok_or_else(|| format!("ffprobe: {}", String::from_utf8_lossy(&out.stderr).trim()))?;
    let streams = said["streams"].as_array().cloned().unwrap_or_default();
    let kind = |k: &str| streams.iter().find(|s| s["codec_type"] == k);
    let size = kind("video").and_then(|v| {
        let (w, h) = (v["width"].as_f64()?, v["height"].as_f64()?);
        let turned = v["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64());
        // a phone stores a portrait recording lying down
        let (w, h) = if turned.is_some_and(|r| r.abs() % 180. == 90.) { (h, w) } else { (w, h) };
        let part = (SIDE / w.max(h)).min(1.);
        let even = |n: f64| ((n * part / 2.).round() * 2.).max(2.) as u32;
        Some((even(w), even(h)))
    });
    Ok(Info { length, sound: kind("audio").is_some(), size })
}

/// Samples for the speaker, two for every moment: left and right.
#[derive(Default)]
struct Sound {
    samples: Mutex<Vec<i16>>,
    /// everything has been decoded
    whole: AtomicBool,
    /// the moment that is heard next
    at: AtomicUsize,
    playing: AtomicBool,
    /// the device went away; time goes on by the clock
    lost: AtomicBool,
}

struct Speaker {
    sound: Arc<Sound>,
    rate: u32,
    _stream: cpal::Stream,
}

impl Speaker {
    fn open() -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("no sound device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let sound = Arc::new(Sound::default());
        let s = sound.clone();
        let (format, config) = (config.sample_format(), config.config());
        let stream = match format {
            SampleFormat::I16 => play::<i16>(&device, config, s),
            SampleFormat::U16 => play::<u16>(&device, config, s),
            SampleFormat::I32 => play::<i32>(&device, config, s),
            SampleFormat::F32 => play::<f32>(&device, config, s),
            other => Err(format!("sound format {other}")),
        }?;
        Ok(Self { sound, rate: config.sample_rate, _stream: stream })
    }
}

fn play<T: SizedSample + FromSample<i16>>(device: &cpal::Device, config: cpal::StreamConfig, sound: Arc<Sound>) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let lost = sound.clone();
    let fill = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        out.fill(T::from_sample(0));
        if !sound.playing.load(SeqCst) {
            return;
        }
        // busy for a moment while more is decoded: silence, and go on where it was
        let Ok(samples) = sound.samples.try_lock() else { return };
        let (at, all) = (sound.at.load(SeqCst), samples.len() / 2);
        for (i, frame) in out.chunks_mut(channels).enumerate().take_while(|(i, _)| at + i < all) {
            let (left, right) = (samples[(at + i) * 2], samples[(at + i) * 2 + 1]);
            match frame {
                [only] => *only = T::from_sample(left / 2 + right / 2),
                // front left and right; the others stay silent
                [l, r, ..] => (*l, *r) = (T::from_sample(left), T::from_sample(right)),
                [] => {}
            }
        }
        // after its last sample a sound is silent, while the pictures may go on
        let next = at + out.len() / channels;
        let next = if sound.whole.load(SeqCst) { next } else { next.min(all) };
        // a jump in the meantime wins
        let _ = sound.at.compare_exchange(at, next, SeqCst, SeqCst);
    };
    let failed = move |e: cpal::Error| {
        log::warn!("sound device: {e}");
        if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable) {
            lost.lost.store(true, SeqCst);
        }
    };
    let stream = device.build_output_stream(config, fill, failed, None).map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

/// Decode the whole sound of a file. It stops by itself when nobody listens any more.
fn decode_sound(path: PathBuf, rate: u32, to: Arc<Sound>) {
    thread::spawn(move || {
        let child = system::program("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args(["-vn", "-ac", "2", "-ar", &rate.to_string(), "-f", "s16le", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                let mut pipe = child.stdout.take().unwrap();
                let mut part = vec![0; 64 * 1024];
                let mut kept = 0;
                while Arc::strong_count(&to) > 1
                    && let Ok(n @ 1..) = pipe.read(&mut part[kept..])
                {
                    let have = kept + n;
                    let new: Vec<i16> = part[..have].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
                    to.samples.lock().unwrap().extend(new);
                    // half a sample waits for its other half
                    kept = have % 2;
                    part[0] = part[have - 1];
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            Err(e) => log::warn!("ffmpeg: {e}"),
        }
        to.whole.store(true, SeqCst);
    });
}

/// One picture: its moment, and its pixels as blue, green, red and opacity.
pub struct Frame {
    pub at: f64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct Pictures {
    next: Receiver<Frame>,
    /// decoded but still in the future
    early: Option<Frame>,
    shown: bool,
}

/// Decode from one moment on. It waits when AHEAD pictures are ready, and ends when the receiver is gone.
fn decode_pictures(path: PathBuf, (width, height): (u32, u32), from: f64) -> Pictures {
    let (tx, next) = sync_channel(AHEAD);
    thread::spawn(move || {
        let child = system::program("ffmpeg")
            .args(["-v", "error", "-ss", &format!("{from:.3}"), "-i"])
            .arg(&path)
            .args(["-an", "-vf", &format!("fps={FPS},scale={width}:{height}"), "-pix_fmt", "bgra", "-f", "rawvideo", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => return log::warn!("ffmpeg: {e}"),
        };
        let mut pipe = child.stdout.take().unwrap();
        for n in 0.. {
            let mut pixels = vec![0; (width * height * 4) as usize];
            let frame = pipe.read_exact(&mut pixels).map(|()| Frame { at: from + n as f64 / FPS, width, height, pixels });
            if frame.ok().and_then(|f| tx.send(f).ok()).is_none() {
                break;
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    Pictures { next, early: None, shown: false }
}

/// One file, playing or paused. Dropping it stops it.
pub struct Stream {
    path: PathBuf,
    /// read in the background
    info: Arc<OnceLock<Result<Info, String>>>,
    with_pictures: bool,
    speaker: RefCell<Option<Speaker>>,
    pictures: RefCell<Option<Pictures>>,
    /// what is needed to play has been started
    ready: Cell<bool>,
    wanted: Cell<bool>,
    /// the clock, for a file or a computer without sound: where it was, and since when it runs
    base: Cell<f64>,
    since: Cell<Option<Instant>>,
}

impl Stream {
    /// Open a file, paused at its start.
    pub fn open(path: &Path, with_pictures: bool) -> Self {
        let info = Arc::new(OnceLock::new());
        let (slot, file) = (info.clone(), path.to_path_buf());
        thread::spawn(move || {
            let found = probe(&file);
            if let Err(why) = &found {
                log::warn!("cannot play {}: {why}", file.display());
            }
            slot.set(found)
        });
        Self {
            path: path.into(),
            info,
            with_pictures,
            speaker: RefCell::default(),
            pictures: RefCell::default(),
            ready: Cell::new(false),
            wanted: Cell::new(false),
            base: Cell::new(0.),
            since: Cell::new(None),
        }
    }

    fn info(&self) -> Option<Info> {
        self.info.get()?.as_ref().ok().copied()
    }

    /// The file cannot be read.
    pub fn broken(&self) -> bool {
        matches!(self.info.get(), Some(Err(_)))
    }

    /// Start decoding as soon as the file is known, and playing as soon as there is something to play. Called on every
    /// look at the stream, because nothing here has a loop of its own.
    fn go_on(&self) {
        let Some(info) = self.info() else { return };
        if !self.ready.replace(true) {
            if info.sound {
                match Speaker::open() {
                    Ok(s) => {
                        s.sound.at.store((self.base.get() * f64::from(s.rate)) as usize, SeqCst);
                        decode_sound(self.path.clone(), s.rate, s.sound.clone());
                        *self.speaker.borrow_mut() = Some(s);
                    }
                    Err(e) => log::warn!("playing without sound: {e}"),
                }
            }
            if let Some(size) = info.size.filter(|_| self.with_pictures) {
                *self.pictures.borrow_mut() = Some(decode_pictures(self.path.clone(), size, self.base.get()));
            }
        }
        let now = self.now();
        if now >= info.length - 0.02 && self.wanted.get() && self.since.get().is_some() {
            self.halt(info.length);
            self.wanted.set(false);
        } else if self.wanted.get() && self.since.get().is_none() && self.can_start(now) {
            self.base.set(now);
            self.since.set(Some(Instant::now()));
            if let Some(s) = &*self.speaker.borrow() {
                s.sound.playing.store(true, SeqCst);
            }
        }
    }

    /// The first sound and picture are there, so nothing of the beginning is lost.
    fn can_start(&self, now: f64) -> bool {
        let sound = self.speaker.borrow().as_ref().is_none_or(|s| {
            s.sound.whole.load(SeqCst) || s.sound.samples.lock().unwrap().len() / 2 > ((now + 0.3) * f64::from(s.rate)) as usize
        });
        let mut pictures = self.pictures.borrow_mut();
        let picture = pictures.as_mut().is_none_or(|p| {
            if !p.shown && p.early.is_none() {
                match p.next.try_recv() {
                    Ok(f) => p.early = Some(f),
                    Err(TryRecvError::Disconnected) => return true,
                    Err(_) => {}
                }
            }
            p.shown || p.early.is_some()
        });
        sound && picture
    }

    fn now(&self) -> f64 {
        match &*self.speaker.borrow() {
            Some(s) if !s.sound.lost.load(SeqCst) => s.sound.at.load(SeqCst) as f64 / f64::from(s.rate),
            _ => self.base.get() + self.since.get().map_or(0., |t| t.elapsed().as_secs_f64()),
        }
    }

    fn halt(&self, at: f64) {
        self.base.set(at);
        self.since.set(None);
        if let Some(s) = &*self.speaker.borrow() {
            s.sound.playing.store(false, SeqCst);
        }
    }

    pub fn playing(&self) -> bool {
        self.go_on();
        self.wanted.get()
    }

    /// Where it is and how long it is, in seconds. The length is 0 until the file has been read.
    pub fn time(&self) -> (f64, f64) {
        self.go_on();
        let length = self.info().map_or(0., |i| i.length);
        (if length > 0. { self.now().min(length) } else { 0. }, length)
    }

    pub fn play(&self) {
        let (now, length) = self.time();
        if length > 0. && now > length - 0.1 {
            self.seek(0.);
        }
        self.wanted.set(true);
        self.go_on();
    }

    pub fn pause(&self) {
        self.halt(self.now());
        self.wanted.set(false);
    }

    /// Jump to a part of the file, 0 to 1.
    pub fn seek(&self, part: f64) {
        let Some(info) = self.info() else { return };
        let to = (info.length * part.clamp(0., 1.)).min(info.length - 0.05).max(0.);
        self.halt(to);
        if let Some(s) = &*self.speaker.borrow() {
            s.sound.at.store((to * f64::from(s.rate)) as usize, SeqCst);
        }
        if let Some(size) = info.size.filter(|_| self.with_pictures) {
            *self.pictures.borrow_mut() = Some(decode_pictures(self.path.clone(), size, to));
        }
        self.go_on();
    }

    /// The picture after a jump is still being decoded.
    pub fn waiting(&self) -> bool {
        self.pictures.borrow().as_ref().map_or(self.with_pictures && self.info.get().is_none(), |p| !p.shown)
    }

    /// The picture to show now, when it is another one than the last time.
    pub fn picture(&self) -> Option<Frame> {
        self.go_on();
        let now = self.now();
        let mut pictures = self.pictures.borrow_mut();
        let p = pictures.as_mut()?;
        let mut newest = None;
        loop {
            let f = match p.early.take().map_or_else(|| p.next.try_recv(), Ok) {
                Ok(f) => f,
                Err(e) => {
                    // nothing comes any more, so there is nothing to wait for
                    p.shown |= e == TryRecvError::Disconnected;
                    break;
                }
            };
            // the first one after a jump is shown at once, also while paused
            if p.shown && f.at > now {
                p.early = Some(f);
                break;
            }
            p.shown = true;
            newest = Some(f);
        }
        newest
    }
}

/// A short sound of the app itself: a WAV file with 16-bit samples in one channel. Silent without a sound device.
pub fn chime(wav: &'static [u8]) {
    thread::spawn(move || {
        let speaker = match Speaker::open() {
            Ok(s) => s,
            Err(e) => return log::info!("no sound: {e}"),
        };
        let (rate, samples) = wav_samples(wav);
        let step = f64::from(rate) / f64::from(speaker.rate);
        let long = (samples.len() as f64 / step) as usize;
        let at = |i: usize| {
            let place = i as f64 * step;
            let (a, b) = (samples[place as usize], *samples.get(place as usize + 1).unwrap_or(&0));
            (f64::from(a) + (f64::from(b) - f64::from(a)) * place.fract()) as i16
        };
        *speaker.sound.samples.lock().unwrap() = (0..long).flat_map(|i| [at(i); 2]).collect();
        speaker.sound.whole.store(true, SeqCst);
        speaker.sound.playing.store(true, SeqCst);
        // what is handed over last still has to be heard
        thread::sleep(std::time::Duration::from_secs_f64(long as f64 / f64::from(speaker.rate) + 0.3));
    });
}

fn wav_samples(wav: &[u8]) -> (u32, Vec<i16>) {
    let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
    let body = wav.windows(4).position(|w| w == b"data").map_or(44, |at| at + 8);
    (rate, wav[body..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Two seconds, red and then blue, lying down like a phone recording, with a tone.
    fn film(dir: &Path) -> PathBuf {
        let to = dir.join("film.mp4");
        let made = system::program("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=red:s=320x180:d=1:r=30", "-f", "lavfi", "-i", "color=blue:s=320x180:d=1:r=30"])
            .args(["-f", "lavfi", "-i", "sine=440:d=2", "-filter_complex", "[0][1]concat=n=2[v]", "-map", "[v]", "-map", "2:a"])
            .args(["-pix_fmt", "yuv420p"])
            .arg(&to)
            .status();
        assert!(made.unwrap().success());
        to
    }

    fn wait<T>(what: &str, look: impl Fn() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(t) = look() {
                return t;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{what} took too long");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn color(f: &Frame) -> &'static str {
        let middle = ((f.height / 2 * f.width + f.width / 2) * 4) as usize;
        if f.pixels[middle] > f.pixels[middle + 2] { "blue" } else { "red" }
    }

    #[test]
    fn a_video_plays_pauses_jumps_and_ends() {
        let t = tempfile::tempdir().unwrap();
        let s = Stream::open(&film(t.path()), true);
        let first = wait("the first picture", || s.picture());
        assert_eq!((first.width, first.height, color(&first)), (320, 180, "red"));
        assert!(!s.playing() && s.time().0 == 0. && (s.time().1 - 2.).abs() < 0.1);

        s.play();
        wait("playing", || (s.time().0 > 0.3).then_some(()));
        let later = wait("a later picture", || s.picture());
        assert!(later.at > 0. && (later.at - s.time().0).abs() < 0.3, "picture {} at {}", later.at, s.time().0);

        s.pause();
        let here = s.time().0;
        thread::sleep(Duration::from_millis(120));
        assert!((s.time().0 - here).abs() < 0.03, "a paused video stands still");

        s.seek(0.75);
        assert!((s.time().0 - 1.5).abs() < 0.05 && !s.playing());
        assert_eq!(color(&wait("the picture after a jump", || s.picture())), "blue");

        s.play();
        wait("the end", || (!s.playing()).then_some(()));
        assert!(s.time().0 > 1.9);
        s.play();
        assert!(s.time().0 < 0.5, "it starts again after the end");
    }

    #[test]
    fn a_file_that_is_no_video() {
        let t = tempfile::tempdir().unwrap();
        let bad = t.path().join("x.mp4");
        std::fs::write(&bad, "x").unwrap();
        let s = Stream::open(&bad, true);
        wait("the answer", || s.broken().then_some(()));
        s.play();
        s.seek(0.5);
        assert!(s.picture().is_none() && s.time() == (0., 0.));
    }

    #[test]
    fn samples_of_a_wav_file() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend(48000u32.to_le_bytes());
        wav.extend([0; 8]);
        wav.extend(b"data\x04\0\0\0\x01\0\xff\xff");
        assert_eq!(wav_samples(&wav), (48000, vec![1, -1]));
    }
}

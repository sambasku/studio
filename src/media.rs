//! Length and preview pictures of media files, made with ffmpeg, and playback of sounds.
use crate::episode::{Media, VIDEO, has_ext};
use crate::stream::Stream;
use crate::system;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::fs;

/// Seconds, or None when ffprobe cannot read the file.
pub fn duration(path: &Path) -> Option<f64> {
    let out = system::program("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// A small preview in the cache folder, made once per version of the file.
pub fn thumbnail(file: &Media) -> Option<PathBuf> {
    let mut h = DefaultHasher::new();
    (&file.path, file.size, file.modified).hash(&mut h);
    let dir = system::cache();
    let out = dir.join(format!("{:016x}.png", h.finish()));
    if out.is_file() {
        return Some(out);
    }
    fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!("{:016x}.tmp.png", h.finish()));
    let make = |seek: &str| {
        let mut c: Command = system::program("ffmpeg");
        system::quiet(&mut c).args(["-v", "error", "-y", "-threads", "2"]);
        if has_ext(&file.path, &VIDEO) {
            c.args(["-ss", seek]);
        }
        c.arg("-i").arg(&file.path).args(["-frames:v", "1", "-vf", "scale=320:-2"]).arg(&tmp);
        let said = c.output();
        let ok = said.as_ref().is_ok_and(|o| o.status.success()) && tmp.is_file();
        if !ok {
            let why = said.map_or_else(|e| e.to_string(), |o| String::from_utf8_lossy(&o.stderr).trim().to_string());
            log::info!("no preview of {} at {seek} s: {why}", file.path.display());
        }
        ok
    };
    // a recording shorter than a second has no frame there
    if !make("1") && !make("0") {
        return None;
    }
    fs::rename(&tmp, &out).ok()?;
    Some(out)
}

pub fn clock(seconds: f64) -> String {
    let s = seconds.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// One sound, playing or paused. Dropping it stops the sound.
pub struct Player {
    pub path: PathBuf,
    pub paused: bool,
    sound: Sound,
}

enum Sound {
    #[cfg(target_os = "macos")]
    System(system_sound::Sound),
    Stream(Stream),
}

impl Player {
    /// Open a file, paused at its start.
    pub fn open(path: &Path) -> Self {
        #[cfg(target_os = "macos")]
        if let Some(s) = system_sound::Sound::open(path).filter(|_| !crate::stream::forced()) {
            return Self { path: path.into(), paused: true, sound: Sound::System(s) };
        }
        Self { path: path.into(), paused: true, sound: Sound::Stream(Stream::open(path, false)) }
    }

    /// It turned out to be no sound.
    pub fn broken(&self) -> bool {
        match &self.sound {
            #[cfg(target_os = "macos")]
            Sound::System(_) => false,
            Sound::Stream(s) => s.broken(),
        }
    }

    pub fn toggle(&mut self) {
        self.paused = !self.paused;
        match &self.sound {
            #[cfg(target_os = "macos")]
            Sound::System(s) => s.play(!self.paused),
            Sound::Stream(s) if self.paused => s.pause(),
            Sound::Stream(s) => s.play(),
        }
    }

    /// Where it is and how long it is, in seconds. The length can be 0 at first.
    pub fn time(&self) -> (f64, f64) {
        match &self.sound {
            #[cfg(target_os = "macos")]
            Sound::System(s) => s.time(),
            Sound::Stream(s) => s.time(),
        }
    }

    /// Jump to a part of the sound, 0 to 1.
    pub fn seek(&mut self, part: f64) {
        match &self.sound {
            #[cfg(target_os = "macos")]
            Sound::System(s) => s.seek(part),
            Sound::Stream(s) => {
                s.seek(part);
                if !self.paused {
                    s.play();
                }
            }
        }
    }

    pub fn finished(&self) -> bool {
        !self.paused
            && match &self.sound {
                #[cfg(target_os = "macos")]
                Sound::System(s) => !s.playing(),
                Sound::Stream(s) => !s.playing(),
            }
    }
}

/// What macOS brings along itself.
#[cfg(target_os = "macos")]
mod system_sound {
    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2_avf_audio::AVAudioPlayer;
    use objc2_foundation::{NSString, NSURL};
    use std::path::Path;

    pub struct Sound(Retained<AVAudioPlayer>, f64);

    impl Sound {
        /// None when macOS cannot play it.
        pub fn open(path: &Path) -> Option<Self> {
            let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
            // SAFETY: plain AVFAudio calls on an object only this thread uses
            unsafe {
                let sound = AVAudioPlayer::initWithContentsOfURL_error(AVAudioPlayer::alloc(), &url).ok()?;
                sound.prepareToPlay().then(|| Self(sound.clone(), sound.duration()))
            }
        }

        pub fn play(&self, on: bool) {
            // SAFETY: as in `open`
            unsafe {
                if on {
                    self.0.play();
                } else {
                    self.0.pause();
                }
            }
        }

        pub fn time(&self) -> (f64, f64) {
            // SAFETY: as in `open`
            (unsafe { self.0.currentTime() }.min(self.1), self.1)
        }

        pub fn seek(&self, part: f64) {
            // the very end would count as finished
            let to = (self.1 * part.clamp(0., 1.)).min(self.1 - 0.05).max(0.);
            // SAFETY: as in `open`
            unsafe { self.0.setCurrentTime(to) }
        }

        pub fn playing(&self) -> bool {
            // SAFETY: as in `open`
            unsafe { self.0.isPlaying() }
        }
    }

    impl Drop for Sound {
        fn drop(&mut self) {
            // SAFETY: as in `open`
            unsafe { self.0.stop() }
        }
    }
}

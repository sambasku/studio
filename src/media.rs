//! Length and preview pictures of media files, made with ffmpeg, and playback with afplay.
use crate::episode::{Media, VIDEO, has_ext};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;
use std::{env, fs, io};

/// PATH for the tools: an app opened from Finder only gets /usr/bin and friends.
pub fn tool_path() -> String {
    let home = env::var("HOME").unwrap_or_default();
    let own = env::var("PATH").unwrap_or_default();
    format!("/opt/homebrew/bin:/usr/local/bin:{home}/.pyenv/shims:{own}:/usr/bin:/bin:/usr/sbin:/sbin")
}

fn tool(name: &str) -> Command {
    let mut c = Command::new("/usr/bin/env");
    c.arg(name).env("PATH", tool_path()).stdin(Stdio::null());
    c
}

/// Seconds, or None when ffprobe cannot read the file.
pub fn duration(path: &Path) -> Option<f64> {
    let out = tool("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// A small preview in ~/Library/Caches, made once per version of the file.
pub fn thumbnail(file: &Media) -> Option<PathBuf> {
    let mut h = DefaultHasher::new();
    (&file.path, file.size, file.modified).hash(&mut h);
    let dir = PathBuf::from(env::var_os("HOME")?).join("Library/Caches/sambasku-studio");
    let out = dir.join(format!("{:016x}.png", h.finish()));
    if out.is_file() {
        return Some(out);
    }
    fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!("{:016x}.tmp.png", h.finish()));
    let make = |seek: &str| {
        let mut c = tool("ffmpeg");
        c.args(["-v", "error", "-y"]);
        if has_ext(&file.path, &VIDEO) {
            c.args(["-ss", seek]);
        }
        c.arg("-i").arg(&file.path).args(["-frames:v", "1", "-vf", "scale=320:-2"]).arg(&tmp);
        c.status().is_ok_and(|s| s.success()) && tmp.is_file()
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
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6).replace('.', ","),
        _ => format!("{:.1} GB", bytes as f64 / 1e9).replace('.', ","),
    }
}

/// One sound at a time. Dropping it stops the sound.
pub struct Player {
    pub path: PathBuf,
    pub started: Instant,
    child: Child,
}

impl Player {
    pub fn play(path: &Path) -> io::Result<Self> {
        let child = Command::new("/usr/bin/afplay").arg(path).stdin(Stdio::null()).stderr(Stdio::null()).spawn()?;
        Ok(Self { path: path.into(), started: Instant::now(), child })
    }

    pub fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

//! Taking audio, screenshots and recordings into an episode's input/ folder.
//! Nothing is ever overwritten: a taken name gets a number, a replaced take moves to input/asli/.
use crate::episode::{AUDIO, Audio, Episode, IMAGE, Place, VIDEO, extension, has_ext};
use crate::text::{count, fill, tr};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

/// Formats that are turned into something the engine reads.
const CONVERT: [&str; 7] = ["heic", "heif", "avif", "tiff", "tif", "gif", "bmp"];

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub added: Vec<PathBuf>,
    /// audio that became the narration in use
    pub narration: Option<PathBuf>,
    /// separate clips stored in input/asli/
    pub clips: usize,
    /// already in the episode, byte for byte
    pub same: Vec<PathBuf>,
    pub failed: Vec<(String, String)>,
}

/// Copy files into the episode. One audio file becomes the narration (the previous one moves to asli/); several at
/// once are clips of one script and go to asli/. `stem` names a single screen, e.g. after its checklist item.
pub fn import(dir: &Path, sources: &[PathBuf], stem: Option<&str>) -> Report {
    let mut report = Report::default();
    let input = dir.join("input");
    let mut list = Vec::new();
    for s in sources {
        if s.is_dir() {
            list.extend(crate::episode::files(s).into_iter().map(|f| f.path).filter(|p| known(p)));
        } else {
            list.push(s.clone());
        }
    }
    if list.is_empty() && !sources.is_empty() {
        report.failed.push((shown(&sources[0]), tr("import.empty_folder").into()));
    }
    let clips = list.iter().filter(|p| has_ext(p, &AUDIO)).count() > 1;
    let visuals = list.iter().filter(|p| known(p) && !has_ext(p, &AUDIO)).count();
    for src in list {
        let name = shown(&src);
        if !known(&src) {
            let ext = extension(&src);
            let why = if ext.is_empty() { tr("import.no_type").into() } else { fill("import.bad_type", &[("ext", &ext)]) };
            report.failed.push((name, why));
            continue;
        }
        let audio = has_ext(&src, &AUDIO);
        let target = if audio && clips { input.join("asli") } else { input.clone() };
        let stem = stem.filter(|_| !audio && visuals == 1);
        match already_in(&src, &input) {
            Ok(None) => {}
            Ok(Some(path)) => {
                report.same.push(path);
                continue;
            }
            Err(e) => {
                report.failed.push((name, reason(&e)));
                continue;
            }
        }
        match take(&src, &target, stem) {
            Ok(path) if audio && clips => {
                report.clips += 1;
                report.added.push(path);
            }
            Ok(path) => {
                if audio {
                    match retire(&input, Some(&path)) {
                        Ok(()) => report.narration = Some(path.clone()),
                        Err(e) => report.failed.push((name, reason(&e))),
                    }
                }
                report.added.push(path);
            }
            Err(e) => report.failed.push((name, reason(&e))),
        }
    }
    report
}

fn known(p: &Path) -> bool {
    [&AUDIO[..], &IMAGE, &VIDEO, &CONVERT].iter().any(|l| has_ext(p, l))
}

fn shown(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

pub fn reason(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => tr("error.not_found").into(),
        io::ErrorKind::PermissionDenied => tr("error.no_permission").into(),
        io::ErrorKind::StorageFull => tr("error.disk_full").into(),
        _ => e.to_string(),
    }
}

/// Copy a file into `target`, turned into a format the engine reads when it must be.
pub(crate) fn take(src: &Path, target: &Path, stem: Option<&str>) -> io::Result<PathBuf> {
    fs::create_dir_all(target)?;
    let ext = extension(src);
    let new_ext = match ext.as_str() {
        "heic" | "heif" | "avif" => "jpg",
        e if CONVERT.contains(&e) => "png",
        e => e,
    };
    let own = src.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = target.join(format!(".studio-{}.{new_ext}.tmp", std::process::id()));
    let copied = if new_ext == ext { fs::copy(src, &tmp).map(drop) } else { convert(src, &tmp, new_ext) };
    let placed = copied.and_then(|()| place(&tmp, target, stem.unwrap_or(&own), new_ext));
    if placed.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    placed
}

/// Give a finished temporary file its name, with a number when the name is taken, and today's time: the
/// production steps compare times to know that the audio is newer than their results.
fn place(tmp: &Path, dir: &Path, stem: &str, ext: &str) -> io::Result<PathBuf> {
    fs::File::options().write(true).open(tmp)?.set_modified(SystemTime::now())?;
    let to = free_name(dir, stem, ext);
    fs::rename(tmp, &to)?;
    Ok(to)
}

pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{stem}_{n}.{ext}"))).find(|p| !p.exists()).unwrap()
}

fn convert(src: &Path, to: &Path, ext: &str) -> io::Result<()> {
    // sips comes with macOS and knows every format of an iPhone
    let out = if crate::system::MAC {
        let format = if ext == "jpg" { "jpeg" } else { ext };
        crate::system::program("/usr/bin/sips").args(["-s", "format", format]).arg(src).arg("--out").arg(to).output()
    } else {
        let codec = if ext == "jpg" { "mjpeg" } else { "png" };
        let mut c = crate::system::program("ffmpeg");
        c.args(["-v", "error", "-y", "-i"]).arg(src);
        c.args(["-frames:v", "1", "-c:v", codec, "-q:v", "2", "-f", "image2", "-update", "1"]).arg(to).output()
    }?;
    if out.status.success() && to.is_file() {
        return Ok(());
    }
    log::warn!("{} was not converted: {}", src.display(), String::from_utf8_lossy(&out.stderr).trim());
    Err(io::Error::other(tr("error.bad_image")))
}

/// The same file, byte for byte, that the episode already has.
fn already_in(src: &Path, input: &Path) -> io::Result<Option<PathBuf>> {
    let size = fs::metadata(src)?.len();
    let mut body = None;
    for dir in [input.to_path_buf(), input.join("asli")] {
        for f in crate::episode::files(&dir).into_iter().filter(|f| f.size == size) {
            let body = match &mut body {
                Some(b) => b,
                None => body.insert(fs::read(src)?),
            };
            if fs::read(&f.path)? == *body {
                return Ok(Some(f.path));
            }
        }
    }
    Ok(None)
}

/// Save image data from the clipboard. `ext` is the format of `data`.
pub fn paste(dir: &Path, data: &[u8], ext: &str, stem: Option<&str>) -> io::Result<PathBuf> {
    keep(&dir.join("input"), data, ext, stem)
}

/// The same for any folder.
pub(crate) fn keep(input: &Path, data: &[u8], ext: &str, stem: Option<&str>) -> io::Result<PathBuf> {
    fs::create_dir_all(input)?;
    let own = chrono::Local::now().format("tempel_%Y-%m-%d_%H-%M-%S").to_string();
    let raw = input.join(format!(".studio-paste-{}.{ext}", std::process::id()));
    fs::write(&raw, data)?;
    let result = (|| {
        if IMAGE.contains(&ext) {
            return place(&raw, input, stem.unwrap_or(&own), ext);
        }
        let png = raw.with_extension("png.tmp");
        convert(&raw, &png, "png")?;
        place(&png, input, stem.unwrap_or(&own), "png")
    })();
    let _ = fs::remove_file(&raw);
    result
}

/// Move every audio file in input/ except `keep` to input/asli/, so the engine finds only one narration.
fn retire(input: &Path, keep: Option<&Path>) -> io::Result<()> {
    for f in crate::episode::files(input) {
        if has_ext(&f.path, &AUDIO) && Some(f.path.as_path()) != keep {
            move_to(&f.path, &input.join("asli"))?;
        }
    }
    Ok(())
}

fn move_to(file: &Path, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let to = free_name(dir, &stem, &file.extension().unwrap_or_default().to_string_lossy());
    fs::rename(file, &to)?;
    Ok(to)
}

/// Make a take the narration the engine uses.
pub fn use_audio(ep: &Episode, audio: &Audio) -> io::Result<()> {
    let input = ep.dir.join("input");
    match audio.place {
        // the engine only looks in voicestudio/ when input/ itself has no audio
        Place::VoiceStudio => retire(&input, None),
        Place::Input => retire(&input, Some(&audio.file.path)),
        Place::Original => {
            retire(&input, None)?;
            let to = move_to(&audio.file.path, &input)?;
            fs::File::options().write(true).open(to)?.set_modified(SystemTime::now())
        }
    }
}

/// The production file that already refers to this screen by name, if any. Renaming it would break the render.
pub fn used_in(ep_dir: &Path, name: &str) -> Option<&'static str> {
    let read = |f: &str| fs::read_to_string(ep_dir.join(f)).unwrap_or_default();
    let lower = name.to_lowercase();
    if let Ok(serde_json::Value::Object(roles)) = serde_json::from_str(&read("work/roles.json")) {
        let words = roles.values().filter_map(|v| v.as_array()).flatten().filter_map(|v| v.as_str());
        if words.into_iter().any(|w| lower.contains(&w.to_lowercase())) {
            return Some("work/roles.json");
        }
    }
    ["input/assets_meta.json", "work/scripts/render_video.py"].into_iter().find(|f| read(f).contains(name))
}

/// Rename a screen, keeping its extension. Spaces become underscores, as in the other episodes.
pub fn rename(ep_dir: &Path, file: &Path, stem: &str) -> io::Result<PathBuf> {
    let clean: String = stem
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() || matches!(c, '/' | ':' | '\\' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let clean = clean.trim_start_matches('.');
    let own = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if clean.is_empty() || clean == own {
        return Ok(file.into());
    }
    if let Some(user) = used_in(ep_dir, &shown(file)) {
        return Err(io::Error::other(fill("rename.in_use", &[("file", user)])));
    }
    let ext = file.extension().unwrap_or_default().to_string_lossy();
    let dir = file.parent().unwrap_or(ep_dir);
    // a change of case only is the same file on macOS and Windows
    let to = if clean.eq_ignore_ascii_case(&own) { dir.join(format!("{clean}.{ext}")) } else { free_name(dir, clean, &ext) };
    fs::rename(file, &to)?;
    crate::needs::renamed(&ep_dir.join("requirement.md"), &shown(file), &shown(&to))?;
    Ok(to)
}

/// Move a file to the Trash or the Recycle Bin, where it can be put back.
#[cfg(not(target_os = "macos"))]
pub fn trash(file: &Path) -> io::Result<()> {
    trash::delete(file).map_err(|e| io::Error::other(e.to_string()))
}

/// Move a file to the Trash, where it can be put back.
#[cfg(target_os = "macos")]
pub fn trash(file: &Path) -> io::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))
}

impl Report {
    /// The names of everything that is in the episode now because of these files.
    pub fn names(&self) -> Vec<String> {
        self.added.iter().chain(&self.same).map(|p| shown(p)).collect()
    }

    /// One line for the person who dropped the files, and whether something went wrong.
    pub fn message(&self) -> (String, bool) {
        let mut parts = Vec::new();
        let screens = self.added.len() - self.clips - self.narration.iter().count();
        if let Some(n) = &self.narration {
            parts.push(fill("import.in_use", &[("name", &shown(n))]));
        }
        if self.clips > 0 {
            parts.push(count("import.clips", self.clips));
        }
        match screens {
            0 => {}
            1 => {
                let one = self.added.iter().find(|p| !has_ext(p, &AUDIO));
                parts.push(fill("import.added", &[("name", &one.map(|p| shown(p)).unwrap_or_default())]));
            }
            n => parts.push(count("import.added_many", n)),
        }
        match &self.same[..] {
            [] => {}
            [one] => parts.push(fill("import.same", &[("name", &shown(one))])),
            more => parts.push(count("import.same_many", more.len())),
        }
        parts.extend(self.failed.iter().map(|(name, why)| fill("import.skipped", &[("name", name), ("why", why)])));
        (parts.join(" "), !self.failed.is_empty())
    }
}

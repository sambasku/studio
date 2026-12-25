//! One folder in videos/ read from disk: title, stage, audio, screens, checklist and finished files.
use crate::needs::{self, Need};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Narration formats engine/config.py finds (AUDIO_EXT).
pub const AUDIO: [&str; 5] = ["mp3", "wav", "m4a", "ogg", "flac"];
/// Screenshot formats engine/config.py finds (IMG_EXT).
pub const IMAGE: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
pub const VIDEO: [&str; 5] = ["mp4", "mov", "m4v", "webm", "mkv"];

/// How far an episode is. The labels are the ones engine/content.py uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Script,
    Audio,
    Screens,
    Ready,
    Video,
    Published,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Script => "Naskah",
            Stage::Audio => "Butuh suara",
            Stage::Screens => "Butuh layar",
            Stage::Ready => "Siap produksi",
            Stage::Video => "Diproduksi",
            Stage::Published => "Diunggah",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// input/ itself, the only folder where the engine looks first
    Input,
    /// input/asli/: earlier takes and separate clips
    Original,
    /// input/voicestudio/: narration made by engine/vs_generate.py
    VoiceStudio,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub file: Media,
    pub place: Place,
    /// the narration config.find_audio() picks
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub dir: PathBuf,
    pub stage: Stage,
    pub published: bool,
    pub audio: Vec<Audio>,
    pub screens: Vec<Media>,
    pub needs: Vec<Need>,
    /// the newest finished video, with captions when they exist
    pub video: Option<Media>,
    pub cover: Option<Media>,
    /// the music named in narasi.md, e.g. kapal_belon.mp3
    pub music: Option<String>,
}

pub fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn has_ext(path: &Path, list: &[&str]) -> bool {
    list.contains(&extension(path).as_str())
}

fn media(path: PathBuf) -> Option<Media> {
    let meta = fs::metadata(&path).ok().filter(|m| m.is_file())?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    (!name.starts_with('.')).then_some(Media { path, name, size: meta.len(), modified: meta.modified().ok()? })
}

/// Files directly in a folder, sorted by name like Python's sorted(os.listdir()).
pub fn files(dir: &Path) -> Vec<Media> {
    let mut all: Vec<Media> =
        fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| media(e.path())).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

fn files_below(dir: &Path) -> Vec<Media> {
    let mut all = files(dir);
    let mut sub: Vec<PathBuf> =
        fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    sub.sort();
    for d in sub {
        all.extend(files_below(&d));
    }
    all
}

/// Every episode, newest first: the oldest project ends up at the bottom.
pub fn load_all(root: &Path) -> Vec<Episode> {
    let mut all: Vec<Episode> = fs::read_dir(root.join("videos"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| load(&e.path()))
        .collect();
    all.sort_by(|a, b| b.number.cmp(&a.number).then_with(|| b.id.cmp(&a.id)));
    all
}

pub fn load(dir: &Path) -> Option<Episode> {
    let id = dir.file_name()?.to_string_lossy().into_owned();
    let (number, name) = id.split_once('_')?;
    let number = number.parse().ok()?;
    if !dir.is_dir() {
        return None;
    }
    let read = |f: &str| fs::read_to_string(dir.join(f)).unwrap_or_default();
    let script = read("narasi.md");
    let title = field(&script, "judul").unwrap_or_else(|| sentence(name));
    let music = field(&script, "backsound")
        .and_then(|v| v.split_whitespace().next().map(str::to_string))
        .filter(|v| v.ends_with(".mp3"));
    let published = serde_json::from_str::<serde_json::Value>(&read("metadata.json"))
        .is_ok_and(|v| v["status"] == serde_json::Value::Bool(true));

    let audio = list_audio(&dir.join("input"));
    let screens: Vec<Media> =
        files(&dir.join("input")).into_iter().filter(|f| has_ext(&f.path, &IMAGE) || has_ext(&f.path, &VIDEO)).collect();
    let needs = needs::parse(&read("requirement.md"));
    let work = files(&dir.join("work"));
    let video = newest_version(&work, ".mp4", |n| !n.contains("Pratinjau"));
    let cover = newest_version(&work, "cover.jpg", |_| true);

    let missing = needs.iter().any(|n| n.required && !n.done);
    let stage = if published {
        Stage::Published
    } else if video.is_some() {
        Stage::Video
    } else if read("elevenlabs.txt").trim().is_empty() {
        Stage::Script
    } else if audio.is_empty() {
        Stage::Audio
    } else if missing {
        Stage::Screens
    } else {
        Stage::Ready
    };
    Some(Episode { id, number, title, dir: dir.into(), stage, published, audio, screens, needs, video, cover, music })
}

fn list_audio(input: &Path) -> Vec<Audio> {
    let pick = |list: Vec<Media>, place| {
        list.into_iter()
            .filter(|f| has_ext(&f.path, &AUDIO))
            .map(move |file| Audio { file, place, in_use: false })
            .collect::<Vec<_>>()
    };
    let mut all = pick(files(input), Place::Input);
    let made = files(&input.join("voicestudio")).into_iter().filter(|f| f.name.starts_with("VoiceStudio_")).collect();
    all.extend(pick(made, Place::VoiceStudio));
    all.extend(pick(files_below(&input.join("asli")), Place::Original));
    if let Some(first) = all.first_mut().filter(|a| a.place != Place::Original) {
        first.in_use = true;
    }
    all
}

/// The number after the last " v" of a finished file: "SambasKu Beta v2 captions.mp4" -> 2.
pub fn version(name: &str) -> Option<u32> {
    let (_, tail) = name.rsplit_once(" v")?;
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn newest_version(work: &[Media], end: &str, keep: impl Fn(&str) -> bool) -> Option<Media> {
    work.iter()
        .filter(|f| f.name.ends_with(end) && keep(&f.name))
        .max_by_key(|f| (version(&f.name).unwrap_or(0), f.name.contains("captions"), f.modified))
        .cloned()
}

/// A value from the frontmatter of narasi.md, without quotes.
pub fn field(text: &str, key: &str) -> Option<String> {
    let body = text.strip_prefix("---\n")?;
    let head = &body[..body.find("\n---")?];
    let line = head.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?;
    let value = line.trim().trim_matches('"').trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn sentence(slug: &str) -> String {
    let text = slug.replace('_', " ");
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Mark an episode as uploaded or not, keeping whatever else metadata.json holds.
pub fn set_published(dir: &Path, value: bool) -> std::io::Result<()> {
    let path = dir.join("metadata.json");
    let mut data = match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(e),
    };
    data.insert("status".into(), value.into());
    // one line with a space after the colon, the way new_episode.py writes it
    let body = if data.len() == 1 { format!("{{\"status\": {value}}}") } else { serde_json::to_string_pretty(&data)? };
    crate::write_atomic(&path, (body + "\n").as_bytes())
}

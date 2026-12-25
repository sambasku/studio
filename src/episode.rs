//! One folder in videos/ read from disk: title, stage, audio, screens, checklist and finished files.
use crate::needs::{self, Need};
use crate::text::tr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Narration formats engine/config.py finds (AUDIO_EXT).
pub const AUDIO: [&str; 5] = ["mp3", "wav", "m4a", "ogg", "flac"];
/// Screenshot formats engine/config.py finds (IMG_EXT).
pub const IMAGE: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
pub const VIDEO: [&str; 5] = ["mp4", "mov", "m4v", "webm", "mkv"];

/// How far an episode is, the stages engine/content.py uses.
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
            Stage::Script => tr("stage.script"),
            Stage::Audio => tr("stage.audio"),
            Stage::Screens => tr("stage.screens"),
            Stage::Ready => tr("stage.ready"),
            Stage::Video => tr("stage.video"),
            Stage::Published => tr("stage.published"),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Presenter,
    /// the one the presenter mostly talks with
    Partner,
    Supporting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Role {
    /// the name of the character's folder in asset_library/sprites
    pub name: String,
    pub part: Part,
    /// what this character does in the episode, as written in narasi.md
    pub note: String,
    /// lines spoken in elevenlabs.txt
    pub lines: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub dir: PathBuf,
    pub stage: Stage,
    pub published: bool,
    /// out of sight in the list
    pub archived: bool,
    /// what the person sorts it under
    pub category: Option<String>,
    pub audio: Vec<Audio>,
    pub screens: Vec<Media>,
    pub needs: Vec<Need>,
    /// the newest finished video, with captions when they exist
    pub video: Option<Media>,
    pub cover: Option<Media>,
    /// the music named in narasi.md, e.g. kapal_belon.mp3
    pub music: Option<String>,
    /// what the episode is about: `fitur` in narasi.md
    pub about: Option<String>,
    pub cast: Vec<Role>,
    pub date: Option<chrono::NaiveDate>,
    /// length of the video in seconds, planned or real
    pub seconds: Option<f64>,
    /// what agents did for it, oldest first
    pub stints: Vec<crate::crew::Stint>,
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
/// The id of an episode whose folder the agent still has to make: only its number is known.
pub fn draft_id(number: u32) -> String {
    format!("{number:02}_")
}

pub fn number(id: &str) -> Option<u32> {
    id.split('_').next()?.parse().ok()
}

impl Episode {
    /// Shown until the agent has made the folder.
    pub fn draft(root: &Path, id: &str, clue: &str) -> Self {
        Self {
            id: id.into(),
            number: number(id).unwrap_or(0),
            title: clue.lines().next().unwrap_or_default().into(),
            dir: root.join("videos").join(id),
            stage: Stage::Script,
            published: false,
            archived: false,
            category: None,
            audio: vec![],
            screens: vec![],
            needs: vec![],
            video: None,
            cover: None,
            music: None,
            about: None,
            cast: vec![],
            date: None,
            seconds: None,
            stints: vec![],
        }
    }

    pub fn is_draft(&self) -> bool {
        self.id.ends_with('_')
    }
}

/// Newest on top.
pub fn sort(all: &mut [Episode]) {
    all.sort_by(|a, b| b.number.cmp(&a.number).then_with(|| b.id.cmp(&a.id)));
}

pub fn load_all(root: &Path) -> Vec<Episode> {
    let mut all: Vec<Episode> = fs::read_dir(root.join("videos"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| load(&e.path()))
        .collect();
    sort(&mut all);
    all
}

pub fn load(dir: &Path) -> Option<Episode> {
    let id = dir.file_name()?.to_string_lossy().into_owned();
    let (number, name) = id.split_once('_')?;
    let number = number.parse().ok()?;
    if name.is_empty() || !dir.is_dir() {
        return None;
    }
    let read = |f: &str| fs::read_to_string(dir.join(f)).unwrap_or_default();
    let script = read("narasi.md");
    let title = field(&script, "judul").unwrap_or_else(|| sentence(name));
    let music = field(&script, "backsound")
        .and_then(|v| v.split_whitespace().next().map(str::to_string))
        .filter(|v| v.ends_with(".mp3"));
    let meta: serde_json::Value = serde_json::from_str(&read("metadata.json")).unwrap_or_default();
    let (published, archived) = (meta["status"] == true, meta["archived"] == true);
    let category = meta["category"].as_str().and_then(category_name);

    let audio = list_audio(&dir.join("input"));
    let screens: Vec<Media> =
        files(&dir.join("input")).into_iter().filter(|f| has_ext(&f.path, &IMAGE) || has_ext(&f.path, &VIDEO)).collect();
    let all: Vec<&Media> = screens.iter().chain(audio.iter().map(|a| &a.file)).collect();
    let needs = needs::parse(&read("requirement.md"), &all);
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
    let sprites = dir.ancestors().nth(2).unwrap_or(dir).join("asset_library/sprites");
    let value = |key| field(&script, key);
    let cast = list_cast(value("pemeran"), value("presenter"), value("lawan"), &read("elevenlabs.txt"), |name| {
        sprites.join(name).is_dir()
    });
    let seconds = value("durasi_detik").and_then(|v| {
        // "85.8", "76.1 (one take ...)", but not "(not yet, about 82 to 88)"
        v.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()
    });
    let date = value("tanggal").and_then(|v| v.get(..10)?.parse().ok());
    let about = value("fitur");
    let stints = crate::crew::load(dir);
    let dir = dir.into();
    Some(Episode {
        id, number, title, dir, stage, published, archived, category, audio, screens, needs, video, cover, music, about, cast, date, seconds,
        stints,
    })
}

/// Labels in elevenlabs.txt that are voices of a character (ALIAS in engine/voicestudio.py).
const VOICES: [(&str, &str); 2] = [("mamaguf", "gufron"), ("narrator", "gufron")];

/// Who appears: `pemeran` when it is filled in, else `presenter` and `lawan`, else whoever speaks.
fn list_cast(
    all: Option<String>,
    presenter: Option<String>,
    partners: Option<String>,
    script: &str,
    known: impl Fn(&str) -> bool,
) -> Vec<Role> {
    let mut spoken: Vec<(String, usize)> = vec![];
    for label in script.lines().filter_map(|l| l.split_once(':')).map(|(label, _)| label.trim().to_lowercase()) {
        let name = VOICES.iter().find(|(voice, _)| *voice == label).map_or(label, |(_, name)| name.to_string());
        match spoken.iter_mut().find(|(n, _)| *n == name) {
            Some((_, n)) => *n += 1,
            // a sentence with a colon in it is not a speaker
            None if known(&name) => spoken.push((name, 1)),
            None => {}
        }
    }
    let lead = presenter.map(|p| p.to_lowercase());
    let partners: Vec<String> = partners.iter().flat_map(|p| p.split(',')).map(|p| p.trim().to_lowercase()).collect();
    let mut listed = all.map(|a| split_roles(&a)).unwrap_or_default();
    if listed.is_empty() {
        let named = lead.iter().chain(&partners).filter(|n| !n.is_empty());
        listed = named.map(|n| (n.clone(), String::new())).collect();
    }
    if listed.is_empty() {
        listed = spoken.iter().map(|(n, _)| (n.clone(), String::new())).collect();
    }
    let role = |(name, note): (String, String)| {
        let part = if lead.as_ref() == Some(&name) || (lead.is_none() && name == "gufron") {
            Part::Presenter
        } else if partners.contains(&name) {
            Part::Partner
        } else {
            Part::Supporting
        };
        let lines = spoken.iter().find(|(n, _)| *n == name).map_or(0, |(_, n)| *n);
        // the part is shown by its own label, so the note need not repeat it
        let note = match (part, note.split_once(':')) {
            (Part::Presenter, None) if note == "presenter" => String::new(),
            (_, Some((kind, rest))) if kind.starts_with("lawan bicara") => rest.trim().to_string(),
            _ => note,
        };
        Role { name, part, note, lines }
    };
    listed.into_iter().map(role).collect()
}

/// "gufron (presenter), baim (asks: a, b; c); three voices" -> the names with their notes.
fn split_roles(text: &str) -> Vec<(String, String)> {
    let mut depth = 0;
    let mut end = text.len();
    let mut cuts = vec![];
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => cuts.push(i),
            ';' if depth == 0 => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    let starts = std::iter::once(0).chain(cuts.iter().map(|c| c + 1));
    let ends = cuts.iter().copied().chain([end]);
    let one = |part: &str| {
        let (name, note) = part.trim().split_once('(').unwrap_or((part.trim(), ""));
        let name = name.trim().to_lowercase();
        (!name.is_empty()).then(|| (name, note.trim_end_matches(')').trim().to_string()))
    };
    starts.zip(ends).filter_map(|(a, b)| one(text.get(a..b)?)).collect()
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

pub fn sentence(slug: &str) -> String {
    let text = slug.replace('_', " ");
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Mark an episode as uploaded or not.
pub fn set_published(dir: &Path, value: bool) -> std::io::Result<()> {
    set_meta(dir, |data| drop(data.insert("status".into(), value.into())))
}

/// Put an episode out of sight or back. Nothing else about it changes.
pub fn set_archived(dir: &Path, value: bool) -> std::io::Result<()> {
    set_meta(dir, |data| match value {
        true => drop(data.insert("archived".into(), true.into())),
        false => drop(data.remove("archived")),
    })
}

/// Longer ones do not fit in the list.
const CATEGORY: usize = 30;

/// One line, without spaces around it; None when nothing is left.
pub fn category_name(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(CATEGORY).collect();
    Some(short.trim_end().to_string()).filter(|s| !s.is_empty())
}

/// Sort an episode under a category, or under none.
pub fn set_category(dir: &Path, name: Option<&str>) -> std::io::Result<()> {
    set_meta(dir, |data| match name {
        Some(name) => drop(data.insert("category".into(), name.into())),
        None => drop(data.remove("category")),
    })
}

/// Change metadata.json, keeping whatever else it holds.
fn set_meta(dir: &Path, change: impl Fn(&mut serde_json::Map<String, serde_json::Value>)) -> std::io::Result<()> {
    let path = dir.join("metadata.json");
    let mut data = match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(e),
    };
    change(&mut data);
    // one line with a space after the colon, the way new_episode.py writes it
    let body = match (data.len(), &data.get("status")) {
        (1, Some(status)) => format!("{{\"status\": {status}}}"),
        _ => serde_json::to_string_pretty(&data)?,
    };
    crate::write_atomic(&path, (body + "\n").as_bytes())
}

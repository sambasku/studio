//! What all episodes share in the content repository: the guides the agents follow, the characters and the songs. A
//! person changes it by telling an agent what should be different.
use crate::assets;
use crate::episode::{self, IMAGE, has_ext};
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Stands where an episode's folder name stands otherwise: its session, and what is selected in the list.
pub const ID: &str = "library";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub guides: Vec<Guide>,
    pub characters: Vec<Character>,
    pub songs: Vec<Song>,
}

/// A Markdown file with rules.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub path: PathBuf,
    /// from the content folder, the way the agents know it: skill/audio.md
    pub name: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub dir: PathBuf,
    pub name: String,
    pub picture: Option<PathBuf>,
    /// `pria` or `wanita` from asset_library/characters.json; empty when the file or the name is missing
    pub gender: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub path: PathBuf,
    pub title: String,
    /// what catalog.json says about the right to use it
    pub status: String,
}

pub fn load(root: &Path) -> Library {
    let mut guides: Vec<Guide> = ["SKILL.md", "AGENTS.md"].into_iter().filter_map(|n| guide(root, n)).collect();
    let mut more: Vec<_> = episode::files(&root.join("skill")).into_iter().filter(|f| has_ext(&f.path, &["md"])).collect();
    more.sort_by(|a, b| a.name.cmp(&b.name));
    guides.extend(more.iter().filter_map(|f| guide(root, &format!("skill/{}", f.name))));

    let genders = genders(root);
    let sprites = fs::read_dir(root.join("asset_library/sprites")).into_iter().flatten().flatten().map(|e| e.path());
    let mut characters: Vec<Character> = sprites.filter_map(|dir| character(dir, &genders)).collect();
    characters.sort_by(|a, b| a.name.cmp(&b.name));

    let music = root.join("asset_library/backsound");
    let known: serde_json::Value =
        fs::read_to_string(music.join("catalog.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let songs = episode::files(&music).into_iter().filter(|f| has_ext(&f.path, &["mp3"])).map(|f| {
        let about = &known[f.name.as_str()];
        let name = f.name.trim_end_matches(".mp3").replace('_', " ");
        let status = about["status"].as_str().unwrap_or_default().into();
        Song { path: f.path, title: episode::sentence(&name), status }
    });
    let mut songs: Vec<Song> = songs.collect();
    songs.sort_by(|a, b| a.title.cmp(&b.title));
    Library { guides, characters, songs }
}

fn guide(root: &Path, name: &str) -> Option<Guide> {
    let path = root.join(name);
    let text = fs::read_to_string(&path).ok()?;
    let title = text.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(name).trim().to_string();
    Some(Guide { path, name: name.into(), title })
}

fn character(dir: PathBuf, genders: &serde_json::Value) -> Option<Character> {
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    let name = episode::sentence(&folder);
    let mut pictures = episode::files(&dir.join("head"));
    pictures.retain(|f| has_ext(&f.path, &IMAGE));
    // the usual face first
    pictures.sort_by_key(|f| (!f.name.contains("smile"), f.name.clone()));
    let gender = genders[&folder]["gender"].as_str().filter(|g| *g == "pria" || *g == "wanita").map(str::to_string);
    dir.is_dir().then(|| Character { name, picture: pictures.into_iter().next().map(|f| f.path), dir, gender })
}

fn genders(root: &Path) -> serde_json::Value {
    fs::read_to_string(root.join("asset_library/characters.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Gender of a sprite folder (`gufron`), when the library knows it.
pub fn gender_of<'a>(library: &'a Library, folder: &str) -> Option<&'a str> {
    library.characters.iter().find(|c| c.dir.file_name().is_some_and(|n| n == folder)).and_then(|c| c.gender.as_deref())
}

/// A guide without the lines that are only for the agents' programs. Headings do not wrap in the app, so one that is
/// too long for a line becomes a bold paragraph.
pub fn text(guide: &Path) -> String {
    let all = fs::read_to_string(guide).unwrap_or_default();
    let body = all.strip_prefix("---\n").and_then(|t| t.split_once("\n---\n")).map(|(_, body)| body.to_string());
    let line = |l: &str| match l.trim_start_matches('#') {
        title if title.len() < l.len() && title.starts_with(' ') && l.chars().count() > 58 => format!("**{}**", title.trim()),
        _ => l.to_string(),
    };
    body.unwrap_or(all).split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The folder where files wait for the agent. Git never sees it.
fn tray(root: &Path) -> io::Result<PathBuf> {
    let dir = root.join("work/inbox");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(".gitignore"), "*\n")?;
    Ok(dir)
}

/// Copy files for the agent. It decides with the person where they belong.
pub fn give(root: &Path, files: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let dir = tray(root)?;
    let mut all = vec![];
    for f in files {
        let inside = if f.is_dir() { episode::files(f).into_iter().map(|f| f.path).collect() } else { vec![f.clone()] };
        for f in inside {
            all.push(assets::take(&f, &dir, None)?);
        }
    }
    Ok(all)
}

/// The same for image data from the clipboard.
pub fn give_image(root: &Path, data: &[u8], ext: &str) -> io::Result<PathBuf> {
    assets::keep(&tray(root)?, data, ext, None)
}

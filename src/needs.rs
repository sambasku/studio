//! The checklist in requirement.md: what still has to be recorded or captured for an episode, and which file in
//! input/ answers each item. The link is written in the item itself (`input/name.png`), so agents read it too.
use crate::episode::{AUDIO, IMAGE, Media, VIDEO, has_ext};
use std::path::Path;
use std::{fs, io};

#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    /// The line exactly as it stands in the file, used to find it again when ticking.
    pub line: String,
    pub title: String,
    pub detail: String,
    pub required: bool,
    pub screen: bool,
    pub done: bool,
    pub links: Vec<Link>,
}

/// A file an item names.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub name: String,
    /// None when it is no longer in the episode
    pub file: Option<Media>,
    /// linked from this app, so it can be unlinked here too
    pub ours: bool,
}

/// Starts the list of linked files at the end of an item. Episode texts are Indonesian.
const FILES: &str = " Berkas: `input/";

impl Need {
    /// File name (without extension) for a screen dropped on this item: "2. Halaman Acara" -> 02_halaman_acara.
    pub fn file_stem(&self) -> String {
        let (number, title) = split_number(&self.title);
        let mut name: String = crate::slug(title).chars().take(44).collect();
        name = name.trim_end_matches('_').to_string();
        match number {
            Some(n) => format!("{n:02}_{name}"),
            None => name,
        }
    }

    pub fn label(&self) -> &str {
        split_number(&self.title).1
    }
}

fn split_number(title: &str) -> (Option<u32>, &str) {
    match title.split_once(". ") {
        Some((n, rest)) if n.parse::<u32>().is_ok() => (n.parse().ok(), rest),
        _ => (None, title),
    }
}

/// The items of a checklist. `files` are the ones the episode has.
pub fn parse(text: &str, files: &[&Media]) -> Vec<Need> {
    let mut audio = false;
    let read = |line: &str| {
        if line.starts_with('#') {
            let section = line.trim_start_matches('#').trim().to_lowercase();
            audio = ["suara", "audio", "narasi", "voice"].iter().any(|n| section.starts_with(n));
        }
        let mut need = parse_line(line)?;
        let title = need.label().to_lowercase();
        let lower = line.to_lowercase();
        need.screen = !audio
            && !["suara", "audio", "take suara", "voice over", "dialog ", "narasi "].iter().any(|n| title.starts_with(n))
            && !["elevenlabs", "voicestudio", ".mp3", ".wav"].iter().any(|n| lower.contains(n));
        need.links = links(line, need.done, files);
        Some(need)
    };
    text.lines().filter_map(read).collect()
}

/// The item without its list of linked files, and that list.
fn split_files(line: &str) -> (&str, Vec<&str>) {
    match line.rfind(FILES) {
        Some(at) => (&line[..at], quoted(&line[at..]).filter_map(|q| q.strip_prefix("input/")).collect()),
        None => (line, vec![]),
    }
}

/// Everything between a pair of backticks.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

fn links(line: &str, done: bool, files: &[&Media]) -> Vec<Link> {
    let (item, ours) = split_files(line);
    // the voice lies one folder deeper: `input/voicestudio/x.wav`
    let find = |name: &str| files.iter().find(|f| f.name == name.rsplit('/').next().unwrap_or(name)).map(|f| (*f).clone());
    let mut all: Vec<Link> = ours.iter().map(|n| Link { name: n.to_string(), file: find(n), ours: true }).collect();
    for q in quoted(item) {
        let name = q.rsplit('/').next().unwrap_or(q);
        let media = [&AUDIO[..], &IMAGE, &VIDEO].iter().any(|l| has_ext(Path::new(name), l));
        // a name alone may be an example or a file kept elsewhere; it counts once the file is here
        let certain = done && q.starts_with("input/");
        let file = find(name);
        if media && (file.is_some() || certain) && all.iter().all(|l| l.name != name) {
            all.push(Link { name: name.into(), file, ours: false });
        }
    }
    all
}

fn with_files(line: &str, names: &[&str]) -> String {
    let (item, _) = split_files(line);
    if names.is_empty() {
        return item.to_string();
    }
    let list = names.iter().map(|n| format!("`input/{n}`")).collect::<Vec<_>>().join(", ");
    format!("{item} Berkas: {list}.")
}

fn parse_line(whole: &str) -> Option<Need> {
    let (line, _) = split_files(whole);
    let (done, body) = match line.strip_prefix("- [ ] ") {
        Some(b) => (false, b),
        None => (true, line.strip_prefix("- [x] ").or_else(|| line.strip_prefix("- [X] "))?),
    };
    let required = body.to_lowercase().contains("(wajib");
    let (title, rest) = match body.strip_prefix("**").and_then(|b| b.split_once("**")) {
        Some((t, r)) => (t.to_string(), r.trim_start()),
        None => match body.split_once(". ") {
            Some((t, r)) => (t.to_string(), r),
            None => (body.to_string(), ""),
        },
    };
    // "(wajib, beat 2): how to record it" -> only the instruction
    let detail = match (rest.starts_with('('), rest.split_once(')')) {
        (true, Some((_, after))) => after.trim_start_matches([':', '.', ' ']),
        _ => rest,
    };
    Some(Need { line: whole.to_string(), title: plain(&title), detail: plain(detail), required, screen: false, done, links: vec![] })
}

/// Markdown marks removed: bold, code, and links keep their text.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        let link = after.find("](").and_then(|mid| Some((mid, mid + after[mid..].find(')')?)));
        match link {
            Some((mid, end)) => {
                out.push_str(&after[1..mid]);
                rest = &after[end + 1..];
            }
            None => {
                out.push('[');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "").trim().to_string()
}

/// The open item that asks for the voices: the first one under the heading "Suara".
pub fn voice(text: &str) -> Option<&str> {
    let mut here = false;
    text.lines().find(|l| {
        if l.starts_with('#') {
            here = l.to_lowercase().contains("suara");
        }
        here && l.starts_with("- [ ] ")
    })
}

/// Change one line of the file. It is read again first, so edits made meanwhile are kept.
/// Returns false when the line is no longer there.
fn change(path: &Path, line: &str, new: impl Fn(&str) -> String) -> io::Result<bool> {
    let text = fs::read_to_string(path)?;
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let Some(found) = lines.iter_mut().find(|l| *l == line) else { return Ok(false) };
    *found = new(line);
    crate::write_atomic(path, lines.join("\n").as_bytes())?;
    Ok(true)
}

fn ticked(line: &str, done: bool) -> String {
    format!("- [{}] {}", if done { 'x' } else { ' ' }, line.get(6..).unwrap_or_default())
}

/// Tick or untick one item.
pub fn set_done(path: &Path, line: &str, done: bool) -> io::Result<bool> {
    change(path, line, |l| ticked(l, done))
}

/// Say which files answer an item, and tick it.
pub fn link(path: &Path, line: &str, names: &[String]) -> io::Result<bool> {
    link_files(path, line, names, &[])
}

/// Replace broken Studio links on a retake, retaining every file still in the episode.
pub fn link_capture(path: &Path, need: &Need, names: &[String]) -> io::Result<bool> {
    let lost: Vec<_> = need.links.iter().filter(|l| l.ours && l.file.is_none()).map(|l| l.name.as_str()).collect();
    link_files(path, &need.line, names, &lost)
}

fn link_files(path: &Path, line: &str, names: &[String], lost: &[&str]) -> io::Result<bool> {
    change(path, line, |l| {
        let mut all = split_files(l).1;
        all.retain(|name| !lost.contains(name));
        all.extend(names.iter().map(String::as_str).filter(|n| !n.contains('`')));
        let mut seen = std::collections::HashSet::new();
        all.retain(|n| seen.insert(*n));
        ticked(&with_files(l, &all), true)
    })
}

/// Take a file off an item. The last one leaves it open again.
pub fn unlink(path: &Path, line: &str, name: &str) -> io::Result<bool> {
    change(path, line, |l| {
        let rest: Vec<&str> = split_files(l).1.into_iter().filter(|n| *n != name).collect();
        ticked(&with_files(l, &rest), !rest.is_empty())
    })
}

/// Follow a file that got another name.
pub fn renamed(path: &Path, old: &str, new: &str) -> io::Result<()> {
    let (old, new) = (format!("`input/{old}`"), format!("`input/{new}`"));
    match fs::read_to_string(path) {
        Ok(text) if text.contains(&old) => crate::write_atomic(path, text.replace(&old, &new).as_bytes()),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

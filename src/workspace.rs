//! A workspace: a folder with episodes of its own that uses the engine, the guides, the characters and the music of the
//! main content folder. Those are only connected, so they stay up to date and nothing is copied; everything that is
//! written while an episode is made lands in the workspace.
use crate::settings::is_content;
use crate::text::{fill, tr};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::{fs, io};

/// The file that says a folder is a workspace, with its name.
const MARK: &str = "workspace.json";

/// What a workspace takes from the main folder: where it is there, and here. The rules of the main folder get another
/// name, because the workspace has an AGENTS.md of its own.
const SHARED: [(&str, &str); 7] = [
    ("engine", "engine"),
    ("skill", "skill"),
    ("SKILL.md", "SKILL.md"),
    ("AGENTS.md", RULES),
    ("style_tokens.json", "style_tokens.json"),
    (".agents", ".agents"),
    (".venv-video", ".venv-video"),
];
const RULES: &str = "AGENTS.main.md";

/// collect_assets.py writes these, so every workspace has its own.
const OWN_ASSETS: [&str; 4] = ["images", "videos", "catalog.json", "catalog.md"];

pub fn is_workspace(p: &Path) -> bool {
    p.join(MARK).is_file() && p.join("videos").is_dir()
}

pub fn name(p: &Path) -> String {
    let read = fs::read_to_string(p.join(MARK)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let own = read.and_then(|v| v["name"].as_str().map(|n| n.trim().to_string())).filter(|n| !n.is_empty());
    own.unwrap_or_else(|| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

/// The folder a new workspace gets, or why it cannot be there.
pub fn place(parent: &Path, name: &str, main: &Path) -> Result<PathBuf, String> {
    let folder = crate::slug(name);
    if folder.is_empty() {
        return Err(tr("workspace.no_name").into());
    }
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
    // Git and the scripts of the main folder would take its episodes for their own
    if real(parent).ancestors().any(|a| is_content(a) || is_workspace(a)) || real(parent).starts_with(real(main)) {
        return Err(tr("workspace.inside").into());
    }
    let to = parent.join(folder);
    match to.symlink_metadata() {
        Ok(_) => Err(fill("workspace.exists", &[("name", &crate::system::tidy(&to))])),
        Err(_) => Ok(to),
    }
}

/// Make an empty workspace.
pub fn create(parent: &Path, name: &str, main: &Path) -> Result<PathBuf, String> {
    let to = place(parent, name, main)?;
    let name = name.trim();
    let failed = |e: io::Error| fill("workspace.failed", &[("why", &crate::assets::reason(&e))]);
    fs::create_dir_all(to.join("videos")).map_err(failed)?;
    let write = |file: &str, text: String| fs::write(to.join(file), text).map_err(failed);
    let words = |text: &str| text.replace("{name}", name);
    write("AGENTS.md", words(include_str!("../assets/workspace/AGENTS.md")))?;
    write("CLAUDE.md", "@AGENTS.md\n".into())?;
    write("notes.md", words(include_str!("../assets/workspace/notes.md")))?;
    write("videos/README.md", words(include_str!("../assets/workspace/episodes.md")))?;
    write("videos/calendar.csv", "date,episode,format,channel,goal\n".into())?;
    write(".gitignore", ignored(main))?;
    // last: with it the folder counts as a workspace
    let mark = serde_json::to_string_pretty(&json!({ "name": name })).unwrap_or_default() + "\n";
    write(MARK, mark)?;
    Ok(to)
}

/// What stays out of a repository made of the workspace: what the main folder leaves out, and what belongs to it.
fn ignored(main: &Path) -> String {
    let mut text = fs::read_to_string(main.join(".gitignore")).unwrap_or_default();
    text += "\n# connected to the main content folder by SambasKu Studio\n";
    for (_, here) in SHARED {
        text += &format!("/{here}\n");
    }
    text + "/.claude/skills\n/asset_library/*\n!/asset_library/images\n!/asset_library/catalog.json\n!/asset_library/catalog.md\n/work/inbox/\n"
}

/// What of the workspace is really the main folder's.
fn shared(main: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut all: Vec<(PathBuf, PathBuf)> = SHARED.iter().map(|(there, here)| (main.join(there), PathBuf::from(here))).collect();
    all.push((main.join(".claude/skills"), ".claude/skills".into()));
    let library = Path::new("asset_library");
    for e in fs::read_dir(main.join(library)).into_iter().flatten().flatten() {
        let name = e.file_name();
        let text = name.to_string_lossy();
        if !text.starts_with('.') && !OWN_ASSETS.contains(&&*text) {
            all.push((e.path(), library.join(&name)));
        }
    }
    all.retain(|(there, _)| there.exists());
    all
}

/// The paths in the workspace that lead to the main folder.
pub fn borrowed(workspace: &Path, main: &Path) -> Vec<PathBuf> {
    shared(main).into_iter().map(|(_, here)| workspace.join(here)).collect()
}

/// Connect the workspace to the main folder, again after either has moved. A file or folder the workspace has of its
/// own under one of these names stays.
pub fn connect(workspace: &Path, main: &Path) -> io::Result<()> {
    // a link that is not absolute would start at the workspace
    let main = std::path::absolute(main)?;
    let all = shared(&main);
    for (there, here) in &all {
        let here = workspace.join(here);
        if let Some(parent) = here.parent() {
            fs::create_dir_all(parent)?;
        }
        link(there, &here)?;
    }
    // characters and music come and go in the main folder
    for e in fs::read_dir(workspace.join("asset_library")).into_iter().flatten().flatten() {
        if is_link(&e.path()) && !e.path().exists() {
            unlink(&e.path())?;
        }
    }
    Ok(())
}

fn is_link(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())
}

/// Only the link goes, never what it leads to.
fn unlink(p: &Path) -> io::Result<()> {
    fs::remove_file(p).or_else(|e| if crate::system::WINDOWS { fs::remove_dir(p) } else { Err(e) })
}

fn link(there: &Path, here: &Path) -> io::Result<()> {
    if is_link(here) {
        if fs::read_link(here).is_ok_and(|to| to == *there) {
            return Ok(());
        }
        unlink(here)?;
    }
    point(there, here)
}

#[cfg(unix)]
fn point(there: &Path, here: &Path) -> io::Result<()> {
    if here.exists() { Ok(()) } else { std::os::unix::fs::symlink(there, here) }
}

/// Windows asks for special rights for a link to a file, so a file is copied, again whenever the workspace is opened. A
/// junction does the same for a folder and needs no rights.
#[cfg(windows)]
fn point(there: &Path, here: &Path) -> io::Result<()> {
    if there.is_file() {
        return fs::copy(there, here).map(drop);
    }
    if here.exists() {
        return Ok(());
    }
    // cmd takes "/skills" for a switch, and "&" for the next command unless it is quoted
    use std::os::windows::process::CommandExt as _;
    let quoted = |p: &Path| format!("\"{}\"", p.components().collect::<PathBuf>().display());
    let out = crate::system::program("cmd").args(["/C", "mklink", "/J"]).raw_arg(quoted(here)).raw_arg(quoted(there)).output()?;
    match out.status.success() {
        true => Ok(()),
        false => Err(io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string())),
    }
}

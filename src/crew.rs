//! Which agent worked on an episode, and when. Every piece of work that changed the episode is a line in agents.jsonl in
//! its folder, so it outlives the session and goes along with Git. What is older is read from the commits, where an
//! agent signs with "Co-Authored-By".
use crate::agent::{AGENTS, Session, Sort};
use crate::text::tr;
use chrono::{DateTime, FixedOffset, Local};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::time::SystemTime;

pub const FILE: &str = "agents.jsonl";

#[derive(Clone, Debug, PartialEq)]
pub struct Stint {
    pub at: DateTime<FixedOffset>,
    pub agent: String,
    /// empty when it is not known
    pub model: String,
    /// "create", "write", "produce", "improve", "message"; empty for a commit
    pub task: String,
}

impl Stint {
    pub fn new(at: SystemTime, agent: &str, model: &str, task: &str) -> Self {
        Self { at: DateTime::<Local>::from(at).fixed_offset(), agent: agent.into(), model: model.into(), task: task.into() }
    }
}

/// The name of an agent, also of one this version does not have.
pub fn name(id: &str) -> String {
    AGENTS.iter().find(|a| a.id == id).map_or_else(|| crate::episode::sentence(id), |a| a.name.into())
}

/// Two letters for the list. Three of them begin with a C.
pub fn short(id: &str) -> String {
    match id {
        "codex" => "Cx".into(),
        _ => name(id).chars().take(2).flat_map(char::to_lowercase).enumerate().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c }).collect(),
    }
}

pub fn task_name(task: &str) -> &'static str {
    match task {
        "create" => tr("task.create"),
        "write" => tr("task.write"),
        "produce" => tr("task.produce"),
        "improve" => tr("task.improve"),
        _ => tr("task.message"),
    }
}

/// What a message is about: the words the feed shows for it.
pub fn task_of(shown: &str, draft: bool) -> &'static str {
    match ["write", "produce", "improve"].into_iter().find(|t| task_name(t) == shown) {
        _ if draft => "create",
        Some(task) => task,
        None => "message",
    }
}

/// Oldest first. A line that cannot be read is somebody else's.
pub fn load(dir: &Path) -> Vec<Stint> {
    let text = fs::read_to_string(dir.join(FILE)).unwrap_or_default();
    let one = |line: &str| {
        let v: Value = serde_json::from_str(line).ok()?;
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_string();
        let agent = Some(text("agent")).filter(|a| !a.is_empty())?;
        Some(Stint { at: DateTime::parse_from_rfc3339(v["at"].as_str()?).ok()?, agent, model: text("model"), task: text("task") })
    };
    text.lines().filter_map(one).collect()
}

pub fn add(dir: &Path, s: &Stint) -> std::io::Result<()> {
    let at = s.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    let line = json!({"at": at, "agent": s.agent, "model": s.model, "task": s.task});
    // it has the name of a real folder, or there is nothing to write to
    let mut file = fs::OpenOptions::new().create(true).append(true).open(dir.join(FILE))?;
    writeln!(file, "{line}")
}

/// Something of the episode was written since then. What the person puts in and sets does not count, nor what a render
/// leaves behind.
pub fn touched(dir: &Path, since: SystemTime) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let Ok(kind) = e.file_type() else { return false };
        if kind.is_dir() {
            let skip = name == "input" || name == "frames" || name.starts_with(['.', '_']) || name.starts_with("build") || name.starts_with("vid");
            return !skip && touched(&path, since);
        }
        !name.starts_with('.')
            && name != FILE
            && name != "metadata.json"
            && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= since)
    })
}

/// It has changed files in this session.
pub fn has_edited(session: &Session) -> bool {
    use crate::agent::{Item, Work};
    session.own().iter().any(|i| matches!(i, Item::Used(t) if t.sort() == Sort::Edit && t.work == Work::Done))
}

/// The agents that signed commits of each episode.
pub fn from_git(root: &Path) -> HashMap<String, Vec<Stint>> {
    let out = crate::system::program("git")
        .arg("-C")
        .arg(root)
        .args(["log", "--no-renames", "--name-only", "--relative", "--format=%x1e%aI%x1f%an%n%b%x1f", "--", "videos"])
        .output();
    let mut all: HashMap<String, Vec<Stint>> = HashMap::new();
    let Ok(out) = out else { return all };
    for commit in String::from_utf8_lossy(&out.stdout).split('\x1e') {
        let mut parts = commit.split('\x1f');
        let (Some(at), Some(said), Some(files)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(at) = DateTime::parse_from_rfc3339(at.trim()) else { continue };
        let agents = signed(said);
        if agents.is_empty() {
            continue;
        }
        let mut ids: Vec<&str> = files.lines().filter_map(|f| f.strip_prefix("videos/")?.split_once('/').map(|(id, _)| id)).collect();
        ids.dedup();
        for id in ids {
            let list = all.entry(id.into()).or_default();
            list.extend(agents.iter().map(|a| Stint { at, agent: a.to_string(), model: String::new(), task: String::new() }));
        }
    }
    all
}

/// The author, and everybody who is thanked at the end.
fn signed(said: &str) -> Vec<&'static str> {
    let thanked = said.lines().skip(1).filter(|l| l.to_lowercase().starts_with("co-authored-by:"));
    let names: Vec<String> = said.lines().take(1).chain(thanked).map(|l| l.split('<').next().unwrap_or(l).to_lowercase()).collect();
    AGENTS.iter().map(|a| a.id).filter(|id| names.iter().any(|n| n.contains(id))).collect()
}

/// Every agent once, the latest one first.
pub fn agents<'a>(all: impl Iterator<Item = &'a Stint>) -> Vec<String> {
    let mut all: Vec<&Stint> = all.collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.at));
    let mut out: Vec<String> = vec![];
    for s in all {
        if !out.contains(&s.agent) {
            out.push(s.agent.clone());
        }
    }
    out
}

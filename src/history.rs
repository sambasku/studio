//! What was improved in an episode, newest first: its entries in notes.md (one per evaluated version) together
//! with the commits of its folder.
use crate::crew::{Stint, task_name};
use crate::text::fill;
use chrono::NaiveDate;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Improved,
    /// written down in notes.md but not done yet
    Open,
    Commit,
    /// what an agent did on one day
    Agent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// the rule in SKILL.md it belongs to, or empty
    pub rule: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub title: String,
    pub date: Option<NaiveDate>,
    /// the version of the video, or the short hash of the commit
    pub label: String,
    pub who: String,
    pub points: Vec<Point>,
}

pub fn load(root: &Path, episode: &str) -> Vec<Entry> {
    let notes = std::fs::read_to_string(root.join("notes.md")).unwrap_or_default();
    let mut all = from_notes(&notes, episode);
    all.extend(by_agents(&crate::crew::load(&root.join("videos").join(episode))));
    all.extend(commits(root, episode));
    // what is still open stays on top; the sort keeps the order of entries with the same date
    all.sort_by_key(|e| (e.kind != Kind::Open, std::cmp::Reverse(e.date)));
    all
}

const MONTHS: [&str; 12] = [
    "januari", "februari", "maret", "april", "mei", "juni", "juli", "agustus", "september", "oktober", "november", "desember",
];

/// "24 Desember 2026", the way dates are written in notes.md
fn date(text: &str) -> Option<NaiveDate> {
    let mut words = text.split_whitespace();
    let day = words.next()?.parse().ok()?;
    let month = words.next()?.to_lowercase();
    let year = words.next()?.get(..4)?.parse().ok()?;
    NaiveDate::from_ymd_opt(year, MONTHS.iter().position(|m| *m == month)? as u32 + 1, day)
}

/// Entries under a heading that links to the episode, and single points elsewhere that name it.
pub fn from_notes(notes: &str, episode: &str) -> Vec<Entry> {
    let folder = format!("videos/{episode}/");
    let number: Option<u32> = episode.split('_').next().and_then(|n| n.parse().ok());
    let mut all: Vec<Entry> = vec![];
    let (mut mine, mut day) = (false, None);
    for line in notes.lines() {
        if line.starts_with('#') {
            mine = line.starts_with("### [") && line.contains(&folder);
            // "### [19 · Usaha · v5](link) · 23 Desember 2026" or "### 24 Desember 2026"
            let text = crate::needs::plain(line.trim_start_matches(['#', ' ']));
            let parts: Vec<&str> = text.split(" · ").collect();
            day = date(parts.last().unwrap_or(&""));
            if mine {
                let label = parts.iter().rev().find(|p| p.starts_with('v') && p.len() < 5).unwrap_or(&"").to_string();
                all.push(Entry { kind: Kind::Improved, title: String::new(), date: day, label, who: String::new(), points: vec![] });
            }
            continue;
        }
        let Some((done, body)) = line.strip_prefix("- [").and_then(|l| l.split_once("] ")) else { continue };
        let done = done == "x";
        // "**22 Desember 2026 · Episode 14 dan 15.** text"
        let (lead, rest) = body.strip_prefix("**").and_then(|b| b.split_once("**")).unwrap_or(("", body));
        let dated = lead.split_once(" · Episode ").filter(|(_, list)| {
            list.split(|c: char| !c.is_ascii_digit()).any(|n| n.parse().ok() == number && number.is_some())
        });
        if mine {
            let entry = all.last_mut().expect("the heading was added");
            let point = point(body);
            entry.title = [entry.title.as_str(), &point.rule].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(", ");
            entry.points.push(point);
            if !done {
                entry.kind = Kind::Open;
            }
        } else if dated.is_some() || body.contains(&folder) {
            let mut point = if dated.is_some() { point(rest) } else { point(body) };
            let title = std::mem::take(&mut point.rule);
            let date = dated.and_then(|(d, _)| date(d)).or(day);
            let kind = if done { Kind::Improved } else { Kind::Open };
            all.push(Entry { kind, title, date, label: String::new(), who: String::new(), points: vec![point] });
        }
    }
    all
}

/// "[Rule](SKILL.md#x). What changed." or "**Task.** What to do."
fn point(body: &str) -> Point {
    let text = crate::needs::plain(body);
    let marked = body.trim_start().starts_with(['[', '*']);
    match text.split_once(". ").filter(|(rule, _)| marked && rule.chars().count() < 80) {
        Some((rule, rest)) => Point { rule: rule.trim().into(), text: rest.trim().into() },
        None => Point { rule: String::new(), text },
    }
}

/// One entry for each agent and day, with everything it did then.
pub fn by_agents(stints: &[Stint]) -> Vec<Entry> {
    let mut all: Vec<Entry> = vec![];
    for s in stints.iter().rev() {
        let (day, who) = (s.at.date_naive(), crate::crew::name(&s.agent));
        let task = task_name(&s.task);
        let parts = [s.at.format("%H:%M").to_string(), task.into(), s.model.clone()];
        let text = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
        let point = Point { rule: String::new(), text };
        match all.iter_mut().find(|e| e.date == Some(day) && e.title == who) {
            Some(e) => {
                if !e.who.split(", ").any(|t| t == task) {
                    e.who = format!("{}, {task}", e.who);
                }
                e.points.push(point);
            }
            None => all.push(Entry { kind: Kind::Agent, title: who, date: Some(day), label: String::new(), who: task.into(), points: vec![point] }),
        }
    }
    all.iter_mut().filter(|e| e.points.len() > 1).for_each(|e| e.label = format!("{}x", e.points.len()));
    all
}

fn commits(root: &Path, episode: &str) -> Vec<Entry> {
    let out = crate::system::program("git")
        .arg("-C")
        .arg(root)
        .args(["log", "-n", "60", "--no-renames", "--name-only", "--format=%x1e%h%x1f%an%x1f%as%x1f%s%x1f%b%x1f", "--"])
        .arg(format!("videos/{episode}"))
        .output();
    let Ok(out) = out else { return vec![] };
    String::from_utf8_lossy(&out.stdout).split('\x1e').filter_map(|c| commit(c, episode)).collect()
}

fn commit(text: &str, episode: &str) -> Option<Entry> {
    let mut parts = text.split('\x1f');
    let mut next = || parts.next().map(str::trim);
    let (hash, author, day, title, body, files) = (next()?, next()?, next()?, next()?, next()?, next()?);
    let helper = body.lines().find_map(|l| l.strip_prefix("Co-Authored-By: ")?.split(" <").next());
    let who = match helper {
        Some(agent) => fill("history.with", &[("who", author), ("agent", agent)]),
        None => author.to_string(),
    };
    let said = body.lines().filter(|l| !l.contains("-By: ") && !l.trim().is_empty()).collect::<Vec<_>>().join(" ");
    let folder = format!("videos/{episode}/");
    let files = files.lines().filter(|l| !l.is_empty()).map(|f| f.trim_start_matches(&folder).to_string());
    let points = Some(said).filter(|s| !s.is_empty()).into_iter().chain(files);
    Some(Entry {
        kind: Kind::Commit,
        title: title.into(),
        date: day.parse().ok(),
        label: hash.into(),
        who,
        points: points.map(|text| Point { rule: String::new(), text }).collect(),
    })
}

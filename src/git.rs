//! Pull and push of the content repository. Other agents may be working in the same folder, so nothing here
//! commits a file that was not chosen, moves unsaved work out of the way without need, or forces a push.
use crate::text::{count, fill, tr};
use std::collections::HashSet;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, io};

pub const CONTENT: &str = "https://github.com/sambasku/content.git";
/// GitHub refuses larger files, and a commit holding one cannot be sent at all.
const TOO_LARGE: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    /// not in git yet
    pub new: bool,
    /// the folder differs from what is already staged
    unstaged: bool,
}

impl Change {
    /// What it belongs to: an episode, a top folder, or the file itself.
    pub fn group(&self) -> &str {
        let mut parts = self.path.split('/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("videos"), Some(episode), Some(_)) => episode,
            (Some(top), ..) => top,
            _ => &self.path,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub branch: String,
    /// "origin/main"
    pub upstream: Option<String>,
    /// commits only here, and only there
    pub ahead: usize,
    pub behind: usize,
    pub changes: Vec<Change>,
    conflict: bool,
}

pub fn is_repo(root: &Path) -> bool {
    root.join(".git").exists()
}

fn command(root: &Path) -> Command {
    let mut c = crate::system::program("git");
    c.arg("-C").arg(root);
    for (name, value) in ENV {
        c.env(name, value);
    }
    c
}

/// Never wait for a password nobody can type, never open an editor, and give up on a dead connection.
pub const ENV: [(&str, &str); 7] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_EDITOR", "true"),
    ("GIT_LITERAL_PATHSPECS", "1"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_HTTP_LOW_SPEED_LIMIT", "1000"),
    ("GIT_HTTP_LOW_SPEED_TIME", "30"),
    ("LC_ALL", "C"),
];

fn run(root: &Path, args: &[&str]) -> Result<String, String> {
    run_on(root, args, &[])
}

/// `paths` are handed over on stdin, so their number and their characters do not matter.
fn run_on(root: &Path, args: &[&str], paths: &[String]) -> Result<String, String> {
    let mut c = command(root);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if !paths.is_empty() {
        c.args(["--pathspec-from-file=-", "--pathspec-file-nul"]).stdin(Stdio::piped());
    }
    let mut go = || -> io::Result<std::process::Output> {
        let mut child = c.spawn()?;
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(paths.join("\0").as_bytes())?;
        }
        child.wait_with_output()
    };
    let out = go().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let said = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(explain(&said))
}

/// The reason in words that say what to do, else git's own last line.
fn explain(said: &str) -> String {
    let low = said.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| low.contains(w));
    if has(&["authentication failed", "could not read username", "permission denied", "error: 403", "repository not found"]) {
        tr("git.no_access").into()
    } else if has(&["could not resolve", "unable to access", "timed out", "connection", "low speed"]) {
        tr("git.offline").into()
    } else if has(&["index.lock", "cannot lock ref"]) {
        tr("git.busy").into()
    } else if has(&["[rejected]", "fetch first", "non-fast-forward"]) {
        tr("git.newer").into()
    } else {
        let last = said.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with("hint:"));
        last.unwrap_or("git").trim_start_matches("fatal: ").trim_start_matches("error: ").to_string()
    }
}

pub fn status(root: &Path) -> Result<Status, String> {
    let list = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--no-renames"];
    Ok(parse(&run(root, &list)?))
}

fn parse(text: &str) -> Status {
    let mut s = Status::default();
    for line in text.split('\0') {
        let (kind, rest) = line.split_once(' ').unwrap_or_default();
        // the path is the last field and may hold spaces
        let mut add = |fields: usize, new: bool| {
            if let Some(path) = rest.splitn(fields, ' ').last().filter(|p| !p.is_empty()) {
                let unstaged = new || rest.as_bytes().get(1) != Some(&b'.');
                s.changes.push(Change { path: path.into(), new: new || rest.starts_with('A'), unstaged });
            }
        };
        match kind {
            "1" => add(8, false),
            "?" => add(1, true),
            "u" => {
                add(10, false);
                s.conflict = true;
            }
            "#" => match rest.split_once(' ') {
                Some(("branch.head", name)) => s.branch = name.into(),
                Some(("branch.upstream", name)) => s.upstream = Some(name.into()),
                Some(("branch.ab", both)) => {
                    let n = |sign| both.split(' ').find_map(|p| p.strip_prefix(sign)?.parse().ok()).unwrap_or(0);
                    (s.ahead, s.behind) = (n('+'), n('-'));
                }
                _ => {}
            },
            _ => {}
        }
    }
    s
}

/// Learn what is new on GitHub; no file of the project changes.
pub fn fetch(root: &Path) -> Result<(), String> {
    run(root, &["fetch", "--quiet"]).map(drop)
}

/// Bring in what is new on GitHub. Returns how many commits came in.
/// `at_work`: somebody reads and writes the files right now, so none may change under them.
pub fn pull(root: &Path, at_work: bool) -> Result<usize, String> {
    ready(root, true)?;
    fetch(root)?;
    match status(root)?.behind {
        n if at_work && n > 0 => Err(count("sync.wait", n)),
        _ => integrate(root),
    }
}

/// The status, unless the folder is in the middle of something that has to be finished by hand.
fn ready(root: &Path, require_upstream: bool) -> Result<Status, String> {
    let s = status(root)?;
    let git = root.join(run(root, &["rev-parse", "--git-dir"])?.trim());
    if s.conflict || ["rebase-merge", "rebase-apply", "MERGE_HEAD", "CHERRY_PICK_HEAD"].iter().any(|f| git.join(f).exists()) {
        return Err(tr("git.unfinished").into());
    }
    if require_upstream && s.upstream.is_none() {
        return Err(fill("git.no_upstream", &[("branch", &s.branch)]));
    }
    Ok(s)
}

fn integrate(root: &Path) -> Result<usize, String> {
    let s = status(root)?;
    if s.behind == 0 {
        return Ok(0);
    }
    let there = run(root, &["diff", "--name-only", "--no-renames", "-z", "HEAD...@{upstream}"])?;
    let there: HashSet<&str> = there.split('\0').collect();
    if let Some(both) = s.changes.iter().find(|c| there.contains(c.path.as_str())) {
        return Err(fill("git.both_changed", &[("file", &both.path)]));
    }
    if s.ahead == 0 {
        // moves the branch forward and leaves every other changed file exactly where it is
        run(root, &["merge", "--ff-only", "--quiet", "@{upstream}"])?;
    } else if let Err(why) = run(root, &["rebase", "--quiet", "--autostash", "@{upstream}"]) {
        let clash = status(root).ok().filter(|s| s.conflict);
        let _ = run(root, &["rebase", "--abort"]);
        return Err(if clash.is_some() { tr("git.clash").into() } else { why });
    }
    Ok(s.behind)
}

/// Record only the selected paths, even when other files are staged.
pub fn commit(root: &Path, message: &str, paths: &[String]) -> Result<(), String> {
    let s = ready(root, false)?;
    let chosen: Vec<&Change> = s.changes.iter().filter(|c| paths.contains(&c.path)).collect();
    if chosen.is_empty() {
        return Err(tr("sync.no_changes").into());
    }
    let large = |c: &&&Change| fs::metadata(root.join(&c.path)).is_ok_and(|m| m.len() > TOO_LARGE);
    if let Some(c) = chosen.iter().find(large) {
        return Err(fill("git.too_large", &[("file", &c.path)]));
    }
    let names = |list: Vec<&&Change>| list.into_iter().map(|c| c.path.clone()).collect::<Vec<_>>();
    let unstaged = names(chosen.iter().filter(|c| c.unstaged).collect());
    if !unstaged.is_empty() {
        run_on(root, &["add", "--all"], &unstaged)?;
    }
    // --only leaves what someone else has staged out of this commit
    run_on(root, &["commit", "--quiet", "--only", "--message", message], &names(chosen.iter().collect()))?;
    Ok(())
}

/// What a commit of these files would change, for somebody who writes its message. Long files are cut short.
pub fn changes_text(root: &Path, paths: &[String]) -> String {
    const NAMES: usize = 200;
    const FILE: usize = 6_000;
    const ALL: usize = 40_000;
    let status = status(root).unwrap_or_default();
    let chosen: Vec<&Change> = status.changes.iter().filter(|c| paths.contains(&c.path)).collect();
    let recent = run(root, &["log", "-8", "--format=- %s"]).unwrap_or_default();
    let mut text = format!("The latest commits:\n{recent}\nThe files:\n");
    for c in chosen.iter().take(NAMES) {
        let kind = if c.new { "new" } else if root.join(&c.path).exists() { "changed" } else { "deleted" };
        text += &format!("- {} ({kind})\n", c.path);
    }
    if chosen.len() > NAMES {
        text += &format!("- and {} more\n", chosen.len() - NAMES);
    }
    for c in &chosen {
        if text.len() > ALL {
            text += "\n(the rest is left out)\n";
            break;
        }
        let body = if c.new { beginning(&root.join(&c.path), FILE) } else { run(root, &["diff", "--no-ext-diff", "--no-color", "HEAD", "--", &c.path]).ok() };
        let Some(body) = body.filter(|b| !b.trim().is_empty()) else { continue };
        let cut = body.char_indices().nth(FILE).map_or(body.len(), |(i, _)| i);
        let more = if cut < body.len() { "\n(cut short)" } else { "" };
        text += &format!("\n=== {}\n{}{more}\n", c.path, &body[..cut]);
    }
    text
}

/// The first characters of a text file; nothing for a picture or a recording.
fn beginning(path: &Path, most: usize) -> Option<String> {
    let mut start = vec![];
    // one character takes up to four bytes, and one more tells that there is more
    fs::File::open(path).ok()?.take(4 * (most as u64 + 1)).read_to_end(&mut start).ok()?;
    match String::from_utf8(start) {
        Ok(t) => Some(t),
        // the last character may be cut in two
        Err(e) if e.utf8_error().error_len().is_none() => {
            let whole = e.utf8_error().valid_up_to();
            Some(String::from_utf8_lossy(&e.as_bytes()[..whole]).into_owned())
        }
        Err(_) => None,
    }
    .filter(|t| !t.contains('\0'))
}

/// Publish existing commits without pulling or staging working files.
pub fn push(root: &Path) -> Result<(), String> {
    let s = ready(root, true)?;
    let upstream = s.upstream.as_deref().unwrap_or_default();
    let (remote, branch) = upstream.split_once('/').unwrap_or(("origin", &s.branch));
    run(root, &["push", "--quiet", remote, &format!("HEAD:refs/heads/{branch}")]).map(drop)
}

/// Integrate upstream first. Never include uncommitted changes.
pub fn sync(root: &Path, at_work: bool) -> Result<(), String> {
    pull(root, at_work)?;
    if status(root)?.ahead > 0 {
        push(root)?;
    }
    Ok(())
}

// -------------------------------------------------------------------- where the repository lives

/// The address of origin, without a name or token that may be written in it.
pub fn remote(root: &Path) -> Option<String> {
    let url = run(root, &["remote", "get-url", "origin"]).ok()?;
    let url = url.trim();
    Some(match url.split_once("://").and_then(|(kind, rest)| Some((kind, rest.split_once('@')?.1))) {
        Some((kind, rest)) if kind.starts_with("http") => format!("{kind}://{rest}"),
        _ => url.to_string(),
    })
}

/// "sambasku/content" from an address.
pub fn short_name(url: &str) -> String {
    let path = url.trim_end_matches('/').trim_end_matches(".git").replace(':', "/");
    let parts: Vec<&str> = path.rsplit('/').take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

/// Only addresses git fetches from; a token does not belong in a file anyone can read.
pub fn check_address(url: &str) -> Result<(), String> {
    let known = ["https://", "ssh://", "git@", "/"].iter().any(|p| url.starts_with(p)) && !url.contains(char::is_whitespace);
    match url.strip_prefix("https://") {
        Some(rest) if rest.split('/').next().is_some_and(|host| host.contains('@')) => Err(tr("git.token_in_address").into()),
        _ if known => Ok(()),
        _ => Err(tr("git.bad_address").into()),
    }
}

/// Point origin somewhere else. An address that cannot be read is not kept.
pub fn set_remote(root: &Path, url: &str) -> Result<(), String> {
    check_address(url)?;
    let old = run(root, &["remote", "get-url", "origin"]).ok();
    run(root, &["remote", if old.is_some() { "set-url" } else { "add" }, "origin", url])?;
    fetch(root).inspect_err(|_| {
        let _ = match &old {
            Some(o) => run(root, &["remote", "set-url", "origin", o.trim()]),
            None => run(root, &["remote", "remove", "origin"]),
        };
    })?;
    let s = status(root)?;
    if s.upstream.is_none() {
        // stays unset when the new repository has no such branch; push then says so
        let _ = run(root, &["branch", "--quiet", &format!("--set-upstream-to=origin/{}", s.branch)]);
    }
    Ok(())
}

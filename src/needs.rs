//! The checklist in requirement.md: what still has to be recorded or captured for an episode.
use std::path::Path;
use std::{fs, io};

#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    /// The line exactly as it stands in the file, used to find it again when ticking.
    pub line: String,
    pub title: String,
    pub detail: String,
    pub required: bool,
    pub done: bool,
}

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

pub fn parse(text: &str) -> Vec<Need> {
    text.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Need> {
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
    Some(Need { line: line.to_string(), title: plain(&title), detail: plain(detail), required, done })
}

/// Markdown marks removed: bold, code, and links keep their text.
fn plain(text: &str) -> String {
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

/// Tick or untick one item. The file is read again first, so edits made meanwhile are kept.
/// Returns false when the line is no longer there.
pub fn set_done(path: &Path, line: &str, done: bool) -> io::Result<bool> {
    let text = fs::read_to_string(path)?;
    let mut found = false;
    let new: Vec<String> = text
        .split('\n')
        .map(|l| {
            if found || l != line {
                return l.to_string();
            }
            found = true;
            format!("- [{}] {}", if done { 'x' } else { ' ' }, l.get(6..).unwrap_or_default())
        })
        .collect();
    if found {
        crate::write_atomic(path, new.join("\n").as_bytes())?;
    }
    Ok(found)
}

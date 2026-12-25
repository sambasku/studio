//! Everything SambasKu Studio does without drawing: reading episodes, taking in assets, running the engine.
//! The window lives in `main.rs` and `ui/`.
pub mod acp;
pub mod agent;
pub mod assets;
pub mod chime;
pub mod codex;
pub mod crew;
pub mod episode;
pub mod form;
pub mod git;
pub mod history;
pub mod job;
pub mod library;
pub mod maestro;
pub mod media;
pub mod models;
pub mod needs;
pub mod pasteboard;
pub mod pipeline;
pub mod report;
pub mod sessions;
pub mod settings;
pub mod stream;
pub mod system;
pub mod text;
pub mod tools;
pub mod update;
pub mod workspace;

use std::path::Path;
use std::{fs, io};

/// Write a whole file through a temporary one, so another agent never reads half of it.
pub fn write_atomic(path: &Path, body: &[u8]) -> io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, body)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Lower-case words joined by underscores, for folder and file names.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

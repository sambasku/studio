//! Everything SambasKu Studio does without drawing: reading episodes, taking in assets, running the engine.
//! The window lives in `main.rs` and `ui/`.
pub mod assets;
pub mod episode;
pub mod job;
pub mod media;
pub mod needs;
pub mod pasteboard;
pub mod pipeline;

use std::path::{Path, PathBuf};
use std::{fs, io};

/// The content_video folder: $SAMBASKU_ROOT, else the first folder above the program or the working
/// directory that holds engine/ and videos/.
pub fn find_root() -> Option<PathBuf> {
    let is_root = |p: &Path| p.join("engine/config.py").is_file() && p.join("videos").is_dir();
    if let Some(p) = std::env::var_os("SAMBASKU_ROOT").map(PathBuf::from) {
        return is_root(&p).then_some(p);
    }
    [std::env::current_exe().ok(), std::env::current_dir().ok()]
        .into_iter()
        .flatten()
        .find_map(|p| p.ancestors().find(|a| is_root(a)).map(Path::to_path_buf))
}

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

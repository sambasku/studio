//! What the agent did for an episode, kept on this computer so it is still there after the app was closed. Never in the
//! content repository: it holds paths and whatever the agent read.
use crate::agent::{Session, keep};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

pub struct Log(PathBuf);

impl Log {
    /// `home` is the folder of the settings; every content folder has its own logs.
    pub fn new(home: &Path, root: &Path, ep: &str) -> Self {
        Self(folder(home, root).join(format!("{ep}.jsonl")))
    }

    /// The episodes that have one.
    pub fn all(home: &Path, root: &Path) -> Vec<String> {
        let files = fs::read_dir(folder(home, root)).into_iter().flatten().flatten();
        files.filter_map(|f| f.file_name().to_string_lossy().strip_suffix(".jsonl").map(String::from)).collect()
    }

    /// A log that cannot be written is no reason to stop the agent.
    pub fn add(&self, line: &str) {
        let Some(line) = keep(line) else { return };
        let _ = fs::create_dir_all(self.0.parent().unwrap_or(Path::new("/")));
        let file = fs::OpenOptions::new().create(true).append(true).open(&self.0);
        let _ = file.and_then(|mut f| writeln!(f, "{line}"));
    }

    pub fn file(&self) -> &Path {
        &self.0
    }

    pub fn load(&self) -> Session {
        Session::replay(&fs::read_to_string(&self.0).unwrap_or_default())
    }

    /// The episode's folder got another name.
    pub fn rename(&mut self, ep: &str) {
        let to = self.0.with_file_name(format!("{ep}.jsonl"));
        let _ = fs::rename(&self.0, &to);
        self.0 = to;
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn folder(home: &Path, root: &Path) -> PathBuf {
    home.join("sessions").join(crate::slug(&root.to_string_lossy()))
}

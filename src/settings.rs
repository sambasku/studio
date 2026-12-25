//! What the app remembers between runs: where the content is and how the agent may work.
use crate::agent::{self, Agent, Mode};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub struct Settings {
    file: PathBuf,
    /// the content repository on this computer
    pub content: Option<PathBuf>,
    pub agent: &'static Agent,
    pub mode: Mode,
    /// a sound when long work is done
    pub sounds: bool,
}

impl Settings {
    /// $SAMBASKU_SETTINGS, else the usual place of this system.
    pub fn usual_file() -> PathBuf {
        env::var_os("SAMBASKU_SETTINGS").map(PathBuf::from).unwrap_or_else(|| crate::system::data().join("settings.json"))
    }

    /// A missing or broken file gives the defaults, so the app always opens.
    pub fn load(file: PathBuf) -> Self {
        let read: Value = fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Self {
            file,
            content: read["content"].as_str().map(PathBuf::from),
            agent: agent::by_id(read["agent"].as_str().unwrap_or_default()),
            mode: Mode::from_id(read["mode"].as_str().unwrap_or_default()),
            sounds: read["sounds"].as_bool().unwrap_or(true),
        }
    }

    /// The folder of this file, for whatever else the app keeps.
    pub fn home(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("/"))
    }

    pub fn save(&self) -> io::Result<()> {
        let body = json!({ "content": self.content, "agent": self.agent.id, "mode": self.mode.id(), "sounds": self.sounds });
        fs::create_dir_all(self.home())?;
        crate::write_atomic(&self.file, (serde_json::to_string_pretty(&body)? + "\n").as_bytes())
    }

    /// The folder to open: $SAMBASKU_ROOT for a trial run, else the chosen one while it still holds the content.
    pub fn root(&self) -> Option<PathBuf> {
        let trial = env::var_os("SAMBASKU_ROOT").map(PathBuf::from);
        trial.or_else(|| self.content.clone()).filter(|p| is_content(p))
    }
}

pub fn is_content(p: &Path) -> bool {
    p.join("engine/config.py").is_file() && p.join("videos").is_dir()
}

/// A content folder next to this program, offered the first time the app opens.
pub fn nearby() -> Option<PathBuf> {
    let program = env::current_exe().ok()?;
    let beside = |a: &Path| ["content_video", "content"].map(|name| a.join(name)).into_iter().find(|p| is_content(p));
    program.ancestors().skip(1).take(6).find_map(beside)
}

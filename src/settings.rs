//! What the app remembers between runs: where the content is and how the agent may work.
use crate::agent::{self, Agent, Mode};
use crate::models::Pick;
use crate::workspace::is_workspace;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

pub struct Settings {
    file: PathBuf,
    /// the content repository on this computer
    pub content: Option<PathBuf>,
    /// the other places with episodes, as they were added
    pub workspaces: Vec<PathBuf>,
    /// the one that is open; None is the content repository itself
    pub workspace: Option<PathBuf>,
    /// the code of the mobile app on this computer, when it was chosen
    pub mobile: Option<PathBuf>,
    pub agent: &'static Agent,
    /// what each agent may do without asking
    modes: BTreeMap<String, Mode>,
    /// the model and the effort of each agent, where one was chosen
    picks: BTreeMap<String, Pick>,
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
        let mode = |v: &Value| Mode::from_id(v.as_str().unwrap_or_default());
        let mut modes: BTreeMap<String, Mode> =
            read["modes"].as_object().into_iter().flatten().map(|(id, v)| (id.clone(), mode(v))).collect();
        // before there were others, the one mode was Claude's
        modes.entry(agent::AGENTS[0].id.into()).or_insert_with(|| mode(&read["mode"]));
        Self {
            file,
            content: read["content"].as_str().map(PathBuf::from),
            workspaces: read["workspaces"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(PathBuf::from)).collect(),
            workspace: read["workspace"].as_str().map(PathBuf::from),
            mobile: read["mobile"].as_str().map(PathBuf::from),
            agent: agent::by_id(read["agent"].as_str().unwrap_or_default()),
            modes,
            picks: read["picks"].as_object().into_iter().flatten().map(|(id, v)| (id.clone(), Pick::read(v))).collect(),
            sounds: read["sounds"].as_bool().unwrap_or(true),
        }
    }

    pub fn mode_of(&self, agent: &Agent) -> Mode {
        self.modes.get(agent.id).copied().unwrap_or(Mode::Ask)
    }

    /// The mode of the chosen agent.
    pub fn mode(&self) -> Mode {
        self.mode_of(self.agent)
    }

    pub fn set_mode_of(&mut self, agent: &Agent, mode: Mode) {
        self.modes.insert(agent.id.into(), mode);
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.set_mode_of(self.agent, mode);
    }

    pub fn pick_of(&self, agent: &Agent) -> Pick {
        self.picks.get(agent.id).cloned().unwrap_or_default()
    }

    pub fn set_pick_of(&mut self, agent: &Agent, pick: Pick) {
        self.picks.insert(agent.id.into(), pick);
    }

    /// The folder of this file, for whatever else the app keeps.
    pub fn home(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("/"))
    }

    pub fn save(&self) -> io::Result<()> {
        let modes: BTreeMap<&String, &str> = self.modes.iter().map(|(id, m)| (id, m.id())).collect();
        let picks: BTreeMap<&String, Value> = self.picks.iter().map(|(id, p)| (id, p.write())).collect();
        let body = json!({ "content": self.content, "workspaces": self.workspaces, "workspace": self.workspace, "mobile": self.mobile, "agent": self.agent.id, "modes": modes, "picks": picks, "sounds": self.sounds });
        fs::create_dir_all(self.home())?;
        crate::write_atomic(&self.file, (serde_json::to_string_pretty(&body)? + "\n").as_bytes())
    }

    /// The folder to open: the chosen workspace while it is there, else the content repository.
    pub fn root(&self) -> Option<PathBuf> {
        let main = self.main()?;
        Some(self.workspace.clone().filter(|w| is_workspace(w)).unwrap_or(main))
    }

    /// The content repository: $SAMBASKU_ROOT for a trial run, else the chosen one while it still holds the content.
    pub fn main(&self) -> Option<PathBuf> {
        let trial = env::var_os("SAMBASKU_ROOT").map(PathBuf::from);
        trial.or_else(|| self.content.clone()).filter(|p| is_content(p))
    }
}

/// The code of the mobile app: the chosen folder while it is still there, else the one beside the content, which is
/// what the guides call ../mobile.
pub fn mobile(chosen: Option<&Path>, root: &Path) -> Option<PathBuf> {
    let beside = root.parent().map(|p| p.join("mobile"));
    chosen.map(PathBuf::from).into_iter().chain(beside).find(|p| is_mobile(p))
}

pub fn is_mobile(p: &Path) -> bool {
    p.join("pubspec.yaml").is_file() && p.join("lib").is_dir()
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

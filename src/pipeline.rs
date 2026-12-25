//! The production order of engine/README.md as steps that can be run, with their state read from the files
//! each step leaves in work/. The commands are the documented ones; no engine logic is repeated here.
use crate::chime::Chime;
use crate::episode::{Episode, Place, files, version};
use crate::job::Cmd;
use crate::system;
use crate::text::tr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Tighten,
    Transcribe,
    Pauses,
    Hook,
    Marks,
    Render,
    Assemble,
    Captions,
    /// the narration by VoiceStudio, for an episode without a recording
    Voice,
    /// not part of the order: buttons in the script tab
    CheckScript,
    VoiceText,
}

pub const VOICE: [Step; 3] = [Step::Tighten, Step::Transcribe, Step::Pauses];
pub const FILM: [Step; 5] = [Step::Hook, Step::Marks, Step::Render, Step::Assemble, Step::Captions];

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Done,
    /// there is a result, but something it was made from is newer
    Stale(&'static str),
    Ready,
    Blocked(&'static str),
}

impl Step {
    pub fn title(self) -> &'static str {
        match self {
            Step::Tighten => tr("step.tighten"),
            Step::Transcribe => tr("step.transcribe"),
            Step::Pauses => tr("step.pauses"),
            Step::Hook => tr("step.hook"),
            Step::Marks => tr("step.marks"),
            Step::Render => tr("step.render"),
            Step::Assemble => tr("step.assemble"),
            Step::Captions => tr("step.captions"),
            Step::Voice => tr("step.voice"),
            Step::CheckScript => tr("step.check_script"),
            Step::VoiceText => tr("step.voice_text"),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Step::Tighten => tr("step.tighten.tip"),
            Step::Transcribe => tr("step.transcribe.tip"),
            Step::Pauses => tr("step.pauses.tip"),
            Step::Hook => tr("step.hook.tip"),
            Step::Marks => tr("step.marks.tip"),
            Step::Render => tr("step.render.tip"),
            Step::Assemble => tr("step.assemble.tip"),
            Step::Captions => tr("step.captions.tip"),
            Step::Voice => tr("step.voice.tip"),
            Step::CheckScript => tr("step.check_script.tip"),
            Step::VoiceText => tr("step.voice_text.tip"),
        }
    }

    pub fn state(self, ep: &Episode) -> State {
        use State::*;
        let work = ep.dir.join("work");
        if self == Step::Voice {
            let script = ep.dir.join("elevenlabs.txt");
            return match ep.audio.first() {
                _ if fs::read_to_string(&script).unwrap_or_default().trim().is_empty() => Blocked(tr("blocked.no_script")),
                // a recording is the voice of the episode; nothing takes its place
                Some(_) if ep.audio.iter().any(|a| a.place != Place::VoiceStudio) => Blocked(tr("blocked.has_audio")),
                Some(a) if modified(&script) > Some(a.file.modified) => Stale(tr("stale.script")),
                Some(_) => Done,
                None => Ready,
            };
        }
        let voice = ep.audio.iter().find(|a| a.in_use).map(|a| &a.file);
        let Some(voice) = voice.filter(|_| !matches!(self, Step::CheckScript | Step::VoiceText)) else {
            return match self {
                Step::CheckScript | Step::VoiceText => Ready,
                _ if ep.audio.is_empty() => Blocked(tr("blocked.no_audio")),
                _ => Blocked(tr("blocked.pick_audio")),
            };
        };
        let scenes = modified(&work.join("targets.json")).and(modified(&work.join("scripts/render_video.py")));
        let from_voice = |result: &str| match modified(&work.join(result)) {
            Some(t) if t >= voice.modified => Done,
            Some(_) => Stale(tr("stale.audio")),
            None => Ready,
        };
        match self {
            Step::Tighten if voice.name.contains("_rapat") || voice.name.contains("_jeda") => Done,
            // vs_generate.py already set the pauses
            Step::Tighten if voice.name.starts_with("VoiceStudio_") => Done,
            Step::Tighten => Ready,
            Step::Transcribe => from_voice("asr.json"),
            Step::Pauses => from_voice("pauses.json"),
            _ if modified(&work.join("pauses.json")).is_none() => Blocked(tr("blocked.voice")),
            _ if scenes.is_none() => Blocked(tr("blocked.scenes")),
            Step::Hook | Step::Marks => Ready,
            Step::Render => match (built(&work), modified(&work.join("sfx.json"))) {
                (None, _) => Ready,
                // sfx.json is written when every scene is finished
                (Some(first), Some(end)) if end >= first => {
                    if scenes > Some(end) { Stale(tr("stale.scenes")) } else { Done }
                }
                _ => Ready,
            },
            Step::Assemble => {
                let plain = plain_video(&work);
                match (Step::Render.state(ep), plain.and_then(|p| modified(&p))) {
                    (_, Some(t)) if built(&work).is_none_or(|_| Some(t) >= modified(&work.join("sfx.json"))) => Done,
                    (Done, _) if ep.music.is_none() => Blocked(tr("blocked.music")),
                    (Done, Some(_)) => Stale(tr("stale.render")),
                    (Done, None) => Ready,
                    _ => Blocked(tr("blocked.render")),
                }
            }
            Step::Captions => match plain_video(&work) {
                None => Blocked(tr("blocked.assemble")),
                Some(_) if !work.join("script.txt").is_file() => Blocked(tr("blocked.script_txt")),
                Some(p) => match modified(&captioned(&p)) {
                    Some(t) if Some(t) >= modified(&p) => Done,
                    Some(_) => Stale(tr("stale.captions")),
                    None => Ready,
                },
            },
            Step::CheckScript | Step::VoiceText | Step::Voice => Ready,
        }
    }

    pub fn command(self, root: &Path, ep: &Episode) -> Result<Cmd, String> {
        let engine = |f: &str| format!("../../engine/{f}");
        let work = ep.dir.join("work");
        let mut program = python(root)?;
        let args: Vec<String> = match self {
            Step::Tighten => vec![engine("tighten.py")],
            Step::Transcribe => {
                program = whisper_python(root).unwrap_or(program);
                vec![engine("transcribe.py")]
            }
            // cuts what it makes into lines with Whisper
            Step::Voice => {
                program = whisper_python(root).unwrap_or(program);
                vec![engine("vs_generate.py"), ".".into(), "--speed".into(), "1.1".into()]
            }
            Step::Pauses => vec![engine("analyze_audio.py")],
            Step::Hook => scene_script("hook"),
            Step::Marks => scene_script("marks"),
            Step::Render => scene_script("all"),
            Step::Assemble => {
                let music = ep.music.clone().ok_or(tr("blocked.music"))?;
                vec![engine("assemble.py"), next_video(ep), "--music".into(), music]
            }
            Step::Captions => {
                let video = plain_video(&work).ok_or(tr("blocked.assemble"))?;
                let local = |p: &Path| format!("work/{}", p.file_name().unwrap_or_default().to_string_lossy());
                vec![engine("capt.py"), "work/script.txt".into(), local(&video), local(&captioned(&video))]
            }
            Step::CheckScript => vec![engine("check_narasi.py"), "narasi.md".into()],
            Step::VoiceText => vec![engine("voicestudio.py"), "narasi.md".into()],
        };
        Ok(Cmd { program, args, cwd: ep.dir.clone(), env: vec![] })
    }
}

fn scene_script(what: &str) -> Vec<String> {
    vec!["work/scripts/render_video.py".into(), what.into()]
}

impl Step {
    /// The sound for a step at the end of a run: a video is there, or the voice is ready.
    pub fn sound(self) -> Option<Chime> {
        match self {
            Self::Render | Self::Assemble | Self::Captions => Some(Chime::Render),
            Self::Pauses | Self::Voice => Some(Chime::Narration),
            _ => None,
        }
    }
}

pub fn python(root: &Path) -> Result<PathBuf, String> {
    let p = system::venv_python(&root.join(".venv-video"));
    p.is_file().then_some(p).ok_or_else(|| tr("blocked.python").into())
}

/// The Python with openai-whisper: $SAMBASKU_WHISPER_PYTHON, the project's own, else a pyenv version that has it.
pub(crate) fn whisper_python(root: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SAMBASKU_WHISPER_PYTHON") {
        return Some(p.into());
    }
    let venv = root.join(".venv-video");
    let mut libs: Vec<PathBuf> = fs::read_dir(venv.join("lib")).into_iter().flatten().flatten().map(|d| d.path()).collect();
    libs.push(venv.join("Lib"));
    if libs.iter().any(|l| l.join("site-packages/whisper").is_dir()) {
        return python(root).ok();
    }
    if system::WINDOWS {
        let versions = system::home().join(".pyenv/pyenv-win/versions");
        let mut all = fs::read_dir(versions).ok()?.flatten();
        return all.find(|v| v.path().join("Lib/site-packages/whisper").is_dir()).map(|v| v.path().join("python.exe"));
    }
    fs::read_dir(system::home().join(".pyenv/versions")).ok()?.flatten().find_map(|v| {
        let lib = fs::read_dir(v.path().join("lib")).ok()?.flatten();
        lib.into_iter()
            .any(|d| d.path().join("site-packages/whisper").is_dir())
            .then(|| v.path().join("bin/python"))
    })
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).ok()?.modified().ok()
}

/// Rendered scenes in work/build: sNN.mp4 and their parts.
pub fn scene_files(work: &Path) -> Vec<PathBuf> {
    files(&work.join("build"))
        .into_iter()
        .filter(|f| f.name.starts_with('s') && f.name[1..].starts_with(|c: char| c.is_ascii_digit()))
        .map(|f| f.path)
        .collect()
}

fn built(work: &Path) -> Option<SystemTime> {
    scene_files(work).iter().filter_map(|p| modified(p)).min()
}

/// A finished scene is never rendered again by `render_video.py all`, so a new render starts by removing them.
pub fn clear_scenes(ep: &Episode) -> std::io::Result<()> {
    scene_files(&ep.dir.join("work")).iter().try_for_each(fs::remove_file)
}

fn plain_video(work: &Path) -> Option<PathBuf> {
    files(work)
        .into_iter()
        .filter(|f| f.name.ends_with(".mp4") && !f.name.ends_with(" captions.mp4") && version(&f.name).is_some())
        .max_by_key(|f| (version(&f.name), f.modified))
        .map(|f| f.path)
}

fn captioned(video: &Path) -> PathBuf {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    video.with_file_name(format!("{stem} captions.mp4"))
}

/// "SambasKu Level Gelar v2.mp4": the name of the last version with the next number, so nothing is overwritten.
pub fn next_video(ep: &Episode) -> String {
    let done = files(&ep.dir.join("work"));
    let last = done
        .iter()
        .filter(|f| f.name.ends_with(".mp4") || f.name.ends_with(" cover.jpg"))
        .filter_map(|f| Some((version(&f.name)?, f.name.rsplit_once(" v")?.0)))
        .max();
    match last {
        Some((n, name)) => format!("{name} v{}.mp4", n + 1),
        None => {
            let words = ep.id.split('_').skip(1).filter_map(|w| {
                let mut c = w.chars();
                Some(c.next()?.to_uppercase().chain(c).collect::<String>())
            });
            format!("SambasKu {} v1.mp4", words.collect::<Vec<_>>().join(" "))
        }
    }
}

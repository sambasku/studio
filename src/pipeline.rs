//! The production order of engine/README.md as steps that can be run, with their state read from the files
//! each step leaves in work/. The commands are the documented ones; no engine logic is repeated here.
use crate::episode::{Episode, files, version};
use crate::job::Cmd;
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
            Step::Tighten => "Rapatkan jeda",
            Step::Transcribe => "Transkripsi",
            Step::Pauses => "Cari jeda",
            Step::Hook => "Cek pembuka",
            Step::Marks => "Cek penanda",
            Step::Render => "Render",
            Step::Assemble => "Gabung + QA",
            Step::Captions => "Caption",
            Step::CheckScript => "Cek naskah",
            Step::VoiceText => "Buat voicestudio.txt",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Step::Tighten => "Jeda panjang dipotong, rekaman asli pindah ke input/asli.",
            Step::Transcribe => "Whisper mencatat waktu tiap kata untuk caption dan gerak mulut.",
            Step::Pauses => "Jeda bicara dicatat sebagai tempat memotong adegan.",
            Step::Hook => "Gerak, lawan bicara, dan teks pembuka ada sejak awal.",
            Step::Marks => "Semua sorotan dan ketukan dicek tepat di targetnya.",
            Step::Render => "Bagian terlama. Kalau terhenti, bisa dilanjutkan.",
            Step::Assemble => "Suara, musik, efek, dan cover digabung, lalu diperiksa otomatis.",
            Step::Captions => "Teks karaoke dipasang di video akhir, lalu diperiksa lagi.",
            Step::CheckScript => "Aturan naskah dicek dengan check_narasi.py.",
            Step::VoiceText => "Teks bersih dibuat ulang dari elevenlabs.txt.",
        }
    }

    pub fn state(self, ep: &Episode) -> State {
        use State::*;
        let work = ep.dir.join("work");
        let voice = ep.audio.iter().find(|a| a.in_use).map(|a| &a.file);
        let Some(voice) = voice.filter(|_| !matches!(self, Step::CheckScript | Step::VoiceText)) else {
            return match self {
                Step::CheckScript | Step::VoiceText => Ready,
                _ if ep.audio.is_empty() => Blocked("Belum ada suara"),
                _ => Blocked("Pilih suaranya dulu"),
            };
        };
        let scenes = modified(&work.join("targets.json")).and(modified(&work.join("scripts/render_video.py")));
        let from_voice = |result: &str| match modified(&work.join(result)) {
            Some(t) if t >= voice.modified => Done,
            Some(_) => Stale("Suaranya lebih baru dari hasil ini"),
            None => Ready,
        };
        match self {
            Step::Tighten if voice.name.contains("_rapat") || voice.name.contains("_jeda") => Done,
            // vs_generate.py already set the pauses
            Step::Tighten if voice.name.starts_with("VoiceStudio_") => Done,
            Step::Tighten => Ready,
            Step::Transcribe => from_voice("asr.json"),
            Step::Pauses => from_voice("pauses.json"),
            _ if modified(&work.join("pauses.json")).is_none() => Blocked("Siapkan suaranya dulu"),
            _ if scenes.is_none() => Blocked("Adegannya belum ditulis"),
            Step::Hook | Step::Marks => Ready,
            Step::Render => match (built(&work), modified(&work.join("sfx.json"))) {
                (None, _) => Ready,
                // sfx.json is written when every scene is finished
                (Some(first), Some(end)) if end >= first => {
                    if scenes > Some(end) { Stale("Adegannya diubah sesudah render") } else { Done }
                }
                _ => Ready,
            },
            Step::Assemble => {
                let plain = plain_video(&work);
                match (Step::Render.state(ep), plain.and_then(|p| modified(&p))) {
                    (_, Some(t)) if built(&work).is_none_or(|_| Some(t) >= modified(&work.join("sfx.json"))) => Done,
                    (Done, _) if ep.music.is_none() => Blocked("Isi backsound di narasi.md dulu"),
                    (Done, Some(_)) => Stale("Ada render yang lebih baru"),
                    (Done, None) => Ready,
                    _ => Blocked("Render adegannya dulu"),
                }
            }
            Step::Captions => match plain_video(&work) {
                None => Blocked("Gabungkan videonya dulu"),
                Some(_) if !work.join("script.txt").is_file() => Blocked("work/script.txt belum ada"),
                Some(p) => match modified(&captioned(&p)) {
                    Some(t) if Some(t) >= modified(&p) => Done,
                    Some(_) => Stale("Videonya lebih baru dari caption"),
                    None => Ready,
                },
            },
            Step::CheckScript | Step::VoiceText => Ready,
        }
    }

    pub fn command(self, root: &Path, ep: &Episode) -> Result<Cmd, String> {
        let engine = |f: &str| format!("../../engine/{f}");
        let work = ep.dir.join("work");
        let mut program = python(root)?;
        let args: Vec<String> = match self {
            Step::Tighten => vec![engine("tighten.py")],
            Step::Transcribe => {
                program = whisper_python().unwrap_or(program);
                vec![engine("transcribe.py")]
            }
            Step::Pauses => vec![engine("analyze_audio.py")],
            Step::Hook => scene_script("hook"),
            Step::Marks => scene_script("marks"),
            Step::Render => scene_script("all"),
            Step::Assemble => {
                let music = ep.music.clone().ok_or("Isi backsound di narasi.md dulu")?;
                vec![engine("assemble.py"), next_video(ep), "--music".into(), music]
            }
            Step::Captions => {
                let video = plain_video(&work).ok_or("Gabungkan videonya dulu")?;
                let local = |p: &Path| format!("work/{}", p.file_name().unwrap_or_default().to_string_lossy());
                vec![engine("capt.py"), "work/script.txt".into(), local(&video), local(&captioned(&video))]
            }
            Step::CheckScript => vec![engine("check_narasi.py"), "narasi.md".into()],
            Step::VoiceText => vec![engine("voicestudio.py"), "narasi.md".into()],
        };
        Ok(Cmd { program, args, cwd: ep.dir.clone() })
    }
}

fn scene_script(what: &str) -> Vec<String> {
    vec!["work/scripts/render_video.py".into(), what.into()]
}

pub fn python(root: &Path) -> Result<PathBuf, String> {
    let p = root.join(".venv-video/bin/python");
    p.is_file().then_some(p).ok_or_else(|| "Python .venv-video belum ada di folder proyek".into())
}

/// The Python with openai-whisper: $SAMBASKU_WHISPER_PYTHON, else a pyenv version that has it.
fn whisper_python() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SAMBASKU_WHISPER_PYTHON") {
        return Some(p.into());
    }
    let versions = PathBuf::from(std::env::var_os("HOME")?).join(".pyenv/versions");
    fs::read_dir(versions).ok()?.flatten().find_map(|v| {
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

/// What to paste into Claude Code for the part only an agent can do: writing the scenes.
pub fn agent_prompt(ep: &Episode) -> String {
    format!(
        "Produksi episode {id} sampai QA PASS. Baca SKILL.md, lalu videos/{id}/narasi.md dan requirement.md. \
         Bahannya sudah ada di videos/{id}/input. Tulis targets.json dan adegan di work/scripts/render_video.py.",
        id = ep.id
    )
}

//! What a production needs on this computer: programs, Python packages, and files the content repository does not hold.
use crate::agent::Agent;
use crate::episode::has_ext;
use crate::pipeline;
use crate::system::{self, tidy};
use crate::text::{count, fill, tr};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, net};

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: &'static str,
    /// what it is for
    pub about: &'static str,
    /// a production cannot be finished without it
    pub required: bool,
    pub ok: bool,
    /// which one was found, or what is missing
    pub detail: String,
    /// a command that puts it right, run from the content folder
    pub fix: Option<&'static str>,
}

/// How many of the required ones are there, and how many there are.
pub fn ready(all: &[Check]) -> (usize, usize) {
    let required = all.iter().filter(|c| c.required);
    (required.clone().filter(|c| c.ok).count(), required.count())
}

/// What engine/ imports. The names of the packages are in FIX_PYTHON.
const MODULES: [&str; 6] = ["numpy", "scipy", "PIL", "cv2", "shapely", "skia"];
const FIX_PYTHON: &str = match system::WINDOWS {
    true => "py -3 -m venv .venv-video; .venv-video/Scripts/pip install numpy scipy pillow opencv-python-headless shapely skia-python",
    false => "python3 -m venv .venv-video && .venv-video/bin/pip install numpy scipy pillow opencv-python-headless shapely skia-python",
};
const FIX_WHISPER: &str = match system::WINDOWS {
    true => ".venv-video/Scripts/pip install openai-whisper",
    false => ".venv-video/bin/pip install openai-whisper",
};
/// The port VoiceStudio listens on while it is open.
const VOICESTUDIO: u16 = 3900;

/// The command that installs something, on each system.
const fn install(mac: &'static str, windows: &'static str, linux: &'static str) -> Option<&'static str> {
    Some(if system::MAC { mac } else if system::WINDOWS { windows } else { linux })
}
const FIX_GIT: Option<&str> = install("xcode-select --install", "winget install Git.Git", "sudo apt install git");
const FIX_FFMPEG: Option<&str> = install("brew install ffmpeg", "winget install Gyan.FFmpeg", "sudo apt install ffmpeg");
const FIX_TESSERACT: Option<&str> = install(
    "brew install tesseract tesseract-lang",
    "winget install UB-Mannheim.TesseractOCR",
    "sudo apt install tesseract-ocr tesseract-ocr-ind",
);

pub fn check(root: &Path, agent: &Agent) -> Vec<Check> {
    let new = |name, about, required, found: Result<String, String>, fix| {
        let ok = found.is_ok();
        let detail = found.unwrap_or_else(|missing| missing);
        Check { name, about, required, ok, detail, fix: fix_if(!ok, fix) }
    };
    vec![
        new(agent.name, tr("setup.agent.tip"), true, agent.find().map(|p| tidy(&p)).ok_or_else(none), None),
        new("git", tr("setup.git.tip"), true, version("git", "--version"), FIX_GIT),
        new(
            "ffmpeg",
            tr("setup.ffmpeg.tip"),
            true,
            version("ffmpeg", "-version").and_then(|v| version("ffprobe", "-version").map(|_| v)),
            FIX_FFMPEG,
        ),
        new(tr("setup.python"), tr("setup.python.tip"), true, python(root), Some(FIX_PYTHON)),
        new("Whisper", tr("setup.whisper.tip"), true, whisper(root), Some(FIX_WHISPER)),
        new(tr("setup.music"), tr("setup.music.tip"), true, music(root), None),
        new("Maestro", tr("setup.maestro.tip"), false, crate::maestro::missing_tool()
            .map_or_else(|| Ok(tr("setup.maestro.ok").into()), |tool| Err(fill("setup.maestro.missing", &[("tool", tool)]))),
            (system::MAC && system::find("maestro").is_none()).then_some("brew install mobile-dev-inc/tap/maestro")),
        new("VoiceStudio", tr("setup.voicestudio.tip"), false, voicestudio(), None),
        new("Tesseract", tr("setup.tesseract.tip"), false, tesseract(), FIX_TESSERACT),
        new(tr("setup.map"), tr("setup.map.tip"), false, map(root), None),
    ]
}

fn fix_if(missing: bool, fix: Option<&'static str>) -> Option<&'static str> {
    fix.filter(|_| missing)
}

fn none() -> String {
    tr("setup.missing").into()
}

fn output(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Option<String> {
    let out = system::program(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// "ffmpeg version 8.0 Copyright ..." -> "8.0"
fn version(program: &str, flag: &str) -> Result<String, String> {
    let said = output(program, &[flag]).ok_or_else(none)?;
    let number = said.split_whitespace().find(|w| w.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit()));
    Ok(number.unwrap_or_default().trim_start_matches('v').to_string())
}

/// The packages this Python cannot import.
fn lacks(python: &Path, modules: &[&str]) -> Option<String> {
    let code = "import sys, importlib.util as u; print(*[m for m in sys.argv[1:] if not u.find_spec(m)], sep=', ')";
    output(python, &[&["-c", code], modules].concat())
}

fn python(root: &Path) -> Result<String, String> {
    let python = pipeline::python(root).map_err(|_| none())?;
    match lacks(&python, &MODULES) {
        Some(missing) if missing.is_empty() => version(&python.to_string_lossy(), "--version"),
        Some(missing) => Err(fill("setup.lacks", &[("what", &missing)])),
        None => Err(tr("setup.broken").into()),
    }
}

fn whisper(root: &Path) -> Result<String, String> {
    let own = || pipeline::python(root).ok().filter(|p| lacks(p, &["whisper"]).is_some_and(|m| m.is_empty()));
    let python = pipeline::whisper_python(root).filter(|p| p.is_file()).or_else(own).ok_or_else(none)?;
    version(&python.to_string_lossy(), "--version").map(|v| format!("Python {v}"))
}

fn music(root: &Path) -> Result<String, String> {
    let songs = fs::read_dir(root.join("asset_library/backsound")).into_iter().flatten().flatten();
    match songs.filter(|f| has_ext(&f.path(), &["mp3"])).count() {
        0 => Err(tr("setup.music.none").into()),
        n => Ok(count("setup.music.n", n)),
    }
}

/// Whether VoiceStudio is open and takes work.
pub fn voicestudio_answers() -> bool {
    net::TcpStream::connect_timeout(&([127, 0, 0, 1], VOICESTUDIO).into(), Duration::from_millis(200)).is_ok()
}

/// Open it behind the window. Returns false where that is not possible.
pub fn open_voicestudio() -> bool {
    system::MAC && system::program("open").args(["-g", "-a", "VoiceStudio"]).status().is_ok_and(|s| s.success())
}

fn voicestudio() -> Result<String, String> {
    let app = |dir: PathBuf| dir.join("VoiceStudio.app").is_dir();
    let open = voicestudio_answers();
    // where it is installed is only known on macOS
    if !open && !app("/Applications".into()) && !app(system::home().join("Applications")) {
        return Err(none());
    }
    Ok(tr(if open { "setup.voicestudio.open" } else { "setup.voicestudio.closed" }).into())
}

fn tesseract() -> Result<String, String> {
    let languages = output("tesseract", &["--list-langs"]).ok_or_else(none)?;
    match ["ind", "eng"].iter().find(|l| !languages.lines().any(|have| have == **l)) {
        Some(missing) => Err(fill("setup.lacks", &[("what", missing)])),
        None => version("tesseract", "--version"),
    }
}

fn map(root: &Path) -> Result<String, String> {
    let missing = ["kabupaten_kalbar.geojson", "kecamatan_sambas.geojson"].into_iter().find(|f| !root.join("engine/geo").join(f).is_file());
    missing.map_or_else(|| Ok(tr("setup.map.ok").into()), |f| Err(fill("setup.lacks", &[("what", f)])))
}

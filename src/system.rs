//! What differs between macOS, Windows and Linux outside the window: where the app keeps its files, where programs
//! are, and how they are started.
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::{env, fs};

pub const MAC: bool = cfg!(target_os = "macos");
pub const WINDOWS: bool = cfg!(target_os = "windows");

/// A build of our own. It has another name, icon and folders than the release people download, so that both can be
/// installed and open at the same time. $STUDIO_RELEASE makes a release, see build.rs.
pub const DEV: bool = !cfg!(flavor_release);
pub const NAME: &str = if DEV { "SambasKu Studio Dev" } else { "SambasKu Studio" };
pub const ID: &str = if DEV { "com.sambasku.studio.dev" } else { "com.sambasku.studio" };

/// The folders of this app are called this.
const FOLDER: &str = folder(DEV);
const fn folder(dev: bool) -> &'static str {
    match (cfg!(any(target_os = "macos", target_os = "windows")), dev) {
        (true, false) => "SambasKu Studio",
        (true, true) => "SambasKu Studio Dev",
        (false, false) => "sambasku-studio",
        (false, true) => "sambasku-studio-dev",
    }
}

pub fn home() -> PathBuf {
    env::home_dir().unwrap_or_default()
}

/// A path as people write it: ~/content instead of /Users/name/content.
pub fn tidy(path: &Path) -> String {
    let (path, home) = (path.to_string_lossy(), home());
    match path.strip_prefix(&*home.to_string_lossy()) {
        Some(rest) if !home.as_os_str().is_empty() => format!("~{rest}"),
        _ => path.into_owned(),
    }
}

/// The folder $name points to, else one inside the home folder.
fn place(name: &str, usual: &str) -> PathBuf {
    let set = env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| home().join(usual)).join(FOLDER)
}

/// Settings and agent sessions.
pub fn data() -> PathBuf {
    match env::consts::OS {
        "macos" => home().join("Library/Application Support").join(FOLDER),
        "windows" => place("APPDATA", "AppData/Roaming"),
        _ => place("XDG_CONFIG_HOME", ".config"),
    }
}

/// The first time our own build opens, it begins with the settings and sessions of the release, as a copy.
pub fn begin_like_the_release() {
    if DEV {
        begin_like(&data().with_file_name(folder(false)), &data());
    }
}

/// Copy the folder of the release once, as long as there is none of our own.
pub fn begin_like(release: &Path, own: &Path) {
    if !own.exists() && release.is_dir() {
        match copy_folder(release, own) {
            Ok(()) => log::info!("settings and sessions copied from the release"),
            Err(e) => log::warn!("the settings of the release were not copied: {e}"),
        }
    }
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for f in fs::read_dir(from)? {
        let f = f?;
        match f.file_type()? {
            t if t.is_dir() => copy_folder(&f.path(), &to.join(f.file_name()))?,
            _ => drop(fs::copy(f.path(), to.join(f.file_name()))?),
        }
    }
    Ok(())
}

/// Preview pictures; they can be made again.
pub fn cache() -> PathBuf {
    match env::consts::OS {
        "macos" => home().join("Library/Caches").join(FOLDER),
        "windows" => place("LOCALAPPDATA", "AppData/Local").join("cache"),
        _ => place("XDG_CACHE_HOME", ".cache"),
    }
}

pub fn logs() -> PathBuf {
    match env::consts::OS {
        "macos" => home().join("Library/Logs").join(FOLDER),
        "windows" => place("LOCALAPPDATA", "AppData/Local").join("logs"),
        _ => place("XDG_STATE_HOME", ".local/state").join("logs"),
    }
}

/// PATH for the tools. An app opened from Finder only gets /usr/bin and friends, and one opened from the Start menu
/// does not see what was installed since the last sign-in.
pub fn tool_path() -> OsString {
    let home = home();
    let own = env::var_os("PATH").unwrap_or_default();
    let own = env::split_paths(&own);
    let all: Vec<PathBuf> = if WINDOWS {
        let more = [
            ("USERPROFILE", ".local/bin"),
            ("USERPROFILE", ".pyenv/pyenv-win/shims"),
            ("USERPROFILE", "scoop/shims"),
            ("APPDATA", "npm"),
            ("LOCALAPPDATA", "Microsoft/WinGet/Links"),
            ("ProgramFiles", "Git/cmd"),
            ("ProgramFiles", "Tesseract-OCR"),
            ("ProgramData", "chocolatey/bin"),
        ];
        let more = more.into_iter().filter_map(|(base, rest)| Some(PathBuf::from(env::var_os(base)?).join(rest)));
        own.chain(more).collect()
    } else {
        let first = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from).into_iter();
        let user = [".pyenv/shims", ".local/bin"].map(|p| home.join(p)).into_iter();
        let last = ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/snap/bin"].map(PathBuf::from).into_iter();
        first.chain(user).chain(own).chain(last).collect()
    };
    let sdk = env::var_os("ANDROID_HOME").or_else(|| env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(if MAC { "Library/Android/sdk" } else if WINDOWS { "AppData/Local/Android/Sdk" } else { "Android/Sdk" }));
    let android = [home.join(".maestro/bin"), sdk.join("platform-tools"), sdk.join("emulator")];
    let all = all.into_iter().chain(android).filter(|p| !p.as_os_str().is_empty());
    env::join_paths(all).unwrap_or_else(|_| env::var_os("PATH").unwrap_or_default())
}

/// The program called `name`, or None when it is not installed.
pub fn find(name: &str) -> Option<PathBuf> {
    // programs installed by npm are .cmd files on Windows
    let endings: &[&str] = if WINDOWS { &[".exe", ".cmd", ".bat"] } else { &[""] };
    env::split_paths(&tool_path())
        // Windows puts stand-ins there that only open its store
        .filter(|dir| !(WINDOWS && dir.ends_with("Microsoft/WindowsApps") && name.starts_with("python")))
        .flat_map(|dir| endings.iter().map(move |e| dir.join(format!("{name}{e}"))))
        .find(|p| p.is_file())
}

/// A program by name or by path, ready for its arguments: it finds other tools, asks nothing and opens no window.
pub fn program(name: impl AsRef<OsStr>) -> Command {
    let name = name.as_ref();
    let found = name.to_str().filter(|n| !n.contains(['/', '\\'])).and_then(find);
    let mut c = Command::new(found.as_deref().map_or(name, Path::as_os_str));
    c.env("PATH", tool_path()).stdin(Stdio::null());
    no_window(&mut c);
    c
}

/// Without this every command flashes a black window on Windows.
pub fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = c;
}

/// Let a helper take its time, so that the window stays quick while it works.
pub fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: setpriority is a plain system call and allowed between fork and exec
        unsafe {
            c.pre_exec(|| {
                libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
        c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    c
}

/// The Python inside a virtual environment.
pub fn venv_python(venv: &Path) -> PathBuf {
    venv.join(if WINDOWS { "Scripts/python.exe" } else { "bin/python" })
}

/// The system and its version, for a report: "macOS 27.2, aarch64".
pub fn describe() -> &'static str {
    static SAID: LazyLock<String> = LazyLock::new(look);
    &SAID
}

fn look() -> String {
    let said = |name: &str, args: &[&str]| {
        let out = program(name).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|t| !t.is_empty())
    };
    let name = match env::consts::OS {
        "macos" => format!("macOS {}", said("sw_vers", &["-productVersion"]).unwrap_or_default()),
        "windows" => said("cmd", &["/c", "ver"]).unwrap_or_else(|| "Windows".into()),
        other => {
            let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
            let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or(other).trim_matches('"').to_string();
            let desk = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"].map(|v| env::var(v).unwrap_or_default());
            format!("{name}, {} {}", desk[0], desk[1]).trim_end().to_string()
        }
    };
    format!("{name}, {}", env::consts::ARCH)
}

/// Tell something while there is no window to show it in.
pub fn alert(text: &str) {
    eprintln!("{text}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(text), wide("SambasKu Studio"));
        // SAFETY: two strings that end in zero and live until the box is closed
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
    }
    #[cfg(target_os = "linux")]
    if find("zenity").is_some() {
        let _ = program("zenity").args(["--error", "--no-markup", "--title=SambasKu Studio", "--text"]).arg(text).status();
    } else if find("kdialog").is_some() {
        let _ = program("kdialog").args(["--title", "SambasKu Studio", "--error"]).arg(text).status();
    }
    #[cfg(target_os = "macos")]
    {
        let script = "on run argv\ndisplay alert \"SambasKu Studio\" message (item 1 of argv) as critical\nend run";
        let _ = program("osascript").args(["-e", script]).arg(text).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_and_started() {
        assert!(find("git").is_some_and(|p| p.is_absolute()));
        assert_eq!(find("no-such-program-here"), None);
        let out = program("git").arg("--version").output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("git version"));
    }

    #[test]
    fn every_folder_is_in_the_home_folder() {
        for dir in [data(), cache(), logs()] {
            assert!(dir.is_absolute(), "{}", dir.display());
        }
        assert_eq!(tidy(&home().join("content")), format!("~{}content", std::path::MAIN_SEPARATOR));
        assert!(!describe().is_empty());
    }
}

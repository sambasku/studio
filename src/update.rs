//! A newer release on GitHub: look for it, download it, and put it in the place of this app.
use crate::system;
use crate::text::{fill, tr};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::env::consts::ARCH;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{env, fs, io};

const LATEST: &str = "https://api.github.com/repos/sambasku/studio/releases/latest";
/// Files of our releases are here and nowhere else.
const FILES: &str = "https://github.com/sambasku/studio/releases/download/";
pub const PAGE: &str = "https://github.com/sambasku/studio/releases/latest";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The folder next to the app where the new one is prepared. Moving it from there cannot stop halfway.
const DESK: &str = ".sambasku-studio-update";
/// A desk this old belongs to nobody any more.
const LEFT: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    pub size: u64,
    sha256: String,
}

/// 0.10.2 of "v0.10.2"; nothing for a version we do not make.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.strip_prefix('v').unwrap_or(version).split('.').map(|n| n.parse().ok()).collect();
    parts?.try_into().ok()
}

pub fn newer(than: &str, version: &str) -> bool {
    matches!((numbers(than), numbers(version)), (Some(a), Some(b)) if b > a)
}

/// What packaging/package.sh calls the file for this system.
fn file_name(version: &str) -> String {
    let end = match env::consts::OS {
        "macos" => "macos.zip".into(),
        "windows" => format!("windows-{ARCH}.zip"),
        _ => format!("linux-{ARCH}.tar.gz"),
    };
    format!("SambasKu-Studio-{version}-{end}")
}

/// Read what GitHub says about a release. None when it has nothing for this system.
pub fn read(said: &Value) -> Option<Release> {
    let version = numbers(said["tag_name"].as_str()?)?.map(|n| n.to_string()).join(".");
    let name = file_name(&version);
    let file = said["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?;
    let url = file["browser_download_url"].as_str().filter(|u| u.starts_with(FILES))?;
    let sha256 = file["digest"].as_str()?.strip_prefix("sha256:").filter(|d| d.len() == 64)?;
    Some(Release { version, url: url.into(), size: file["size"].as_u64()?, sha256: sha256.to_lowercase() })
}

/// curl comes with macOS and Windows, and with nearly every Linux.
fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    if system::find("curl").is_none() {
        return Err(tr("update.no_curl").into());
    }
    let safe = ["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15", "-A", "sambasku-studio"];
    let out = system::program("curl").args(safe).args(args).output().map_err(|e| e.to_string())?;
    match out.status.success() {
        true => Ok(out.stdout),
        false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

/// The release after this one, or None when this is the newest.
pub fn look() -> Result<Option<Release>, String> {
    let body = curl(&["--max-time", "30", "-H", "Accept: application/vnd.github+json", LATEST])?;
    let said: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if !newer(VERSION, said["tag_name"].as_str().unwrap_or_default()) {
        return Ok(None);
    }
    read(&said).map(Some).ok_or_else(|| tr("update.no_file").into())
}

/// What a person opens: the bundle on macOS, the program elsewhere. Asked before anything is moved, because a running
/// program is told its new place on Linux.
pub fn this_app() -> Option<PathBuf> {
    app_of(&env::current_exe().ok()?)
}

fn app_of(program: &Path) -> Option<PathBuf> {
    if !system::MAC {
        return Some(program.into());
    }
    program.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
}

/// Why this app cannot replace itself, or nothing when it can.
pub fn blocked(app: Option<&Path>) -> Option<&'static str> {
    if system::DEV {
        return Some(tr("update.own_build"));
    }
    let Some(app) = app else { return Some(tr("update.not_movable")) };
    // macOS runs a download that was never moved from a hidden, read-only copy
    if app.components().any(|c| c.as_os_str() == "AppTranslocation") {
        return Some(tr("update.move_first"));
    }
    let desk = desk(app);
    let there = desk.exists();
    match fs::create_dir_all(&desk) {
        Ok(()) if there => None,
        Ok(()) => fs::remove_dir(&desk).err().map(|_| tr("update.not_movable")),
        Err(_) => Some(tr("update.not_movable")),
    }
}

fn desk(app: &Path) -> PathBuf {
    app.with_file_name(DESK)
}

/// Where the download of this release grows, to tell how far it is.
pub fn archive(app: &Path, release: &Release) -> PathBuf {
    desk(app).join(file_name(&release.version))
}

/// Remove what an earlier update left. On Windows that is the app before it, which could not be removed while it ran.
pub fn tidy_up(app: &Path) {
    let desk = desk(app);
    let age = fs::metadata(&desk).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    if age.is_some_and(|a| a > LEFT) {
        let _ = fs::remove_dir_all(desk);
    }
}

/// Download the release and put it in the place of `app`. The app that runs is not disturbed; the new one opens next time.
pub fn update(app: &Path, release: &Release) -> Result<(), String> {
    let desk = desk(app);
    let work = || {
        let _ = fs::remove_dir_all(&desk);
        fs::create_dir_all(&desk).map_err(|e| e.to_string())?;
        let archive = archive(app, release);
        // it may take long, but not stand still
        curl(&["--speed-limit", "1000", "--speed-time", "30", "-o", &archive.to_string_lossy(), &release.url])?;
        check(&archive, &release.sha256)?;
        install(&archive, app)
    };
    let done = work();
    // Windows keeps the app that runs; tidy_up takes it later
    let _ = fs::remove_dir_all(&desk);
    done
}

/// The file is the one GitHub has.
fn check(file: &Path, sha256: &str) -> Result<(), String> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(file).map_err(|e| e.to_string())?, &mut hash).map_err(|e| e.to_string())?;
    match format!("{:x}", hash.finalize()) == sha256 {
        true => Ok(()),
        false => Err(tr("update.damaged").into()),
    }
}

/// Unpack next to the archive and change places with `app`. When that fails, `app` is what it was.
pub fn install(archive: &Path, app: &Path) -> Result<(), String> {
    let desk = archive.parent().unwrap_or(Path::new("."));
    let new = desk.join("new");
    fs::create_dir_all(&new).map_err(|e| e.to_string())?;
    let mut unpack = match env::consts::OS {
        "macos" => system::program("/usr/bin/ditto"),
        // the one of Windows reads zip; the one that comes with Git does not
        "windows" => system::program(PathBuf::from(env::var_os("SystemRoot").unwrap_or_default()).join("System32/tar.exe")),
        _ => system::program("tar"),
    };
    match system::MAC {
        true => unpack.args(["-x", "-k"]).arg(archive).arg(&new),
        false => unpack.arg("-xf").arg(archive).arg("-C").arg(&new),
    };
    let out = unpack.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let inside = match env::consts::OS {
        "macos" => new.join("SambasKu Studio.app"),
        "windows" => new.join("SambasKu Studio.exe"),
        _ => {
            let name = archive.file_name().unwrap_or_default().to_string_lossy();
            new.join(name.trim_end_matches(".tar.gz")).join("sambasku-studio")
        }
    };
    let program = if system::MAC { inside.join("Contents/MacOS/sambasku-studio") } else { inside.clone() };
    if !program.is_file() {
        return Err(tr("update.damaged").into());
    }
    let old = desk.join("old");
    fs::rename(app, &old).map_err(|e| e.to_string())?;
    fs::rename(&inside, app).map_err(|e| match fs::rename(&old, app) {
        Ok(()) => e.to_string(),
        Err(back) => fill("update.lost", &[("why", &back.to_string()), ("folder", &system::tidy(&old))]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(tag: &str, url: &str, digest: &str) -> Value {
        let name = file_name(tag.trim_start_matches('v'));
        json!({ "tag_name": tag, "assets": [
            { "name": "SambasKu-Studio-other.zip", "size": 1, "digest": null, "browser_download_url": "" },
            { "name": name, "size": 12, "digest": digest, "browser_download_url": format!("{url}{tag}/{name}") },
        ]})
    }

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(newer("0.0.1", "v0.0.2") && newer("0.9.0", "v0.10.0") && newer("0.10.9", "1.0.0"));
        assert!(!newer("0.0.1", "v0.0.1") && !newer("0.2.0", "v0.1.9"));
        for odd in ["", "v2", "nightly", "v1.0.0-beta", "1.2.3.4"] {
            assert!(!newer("0.0.1", odd), "{odd}");
        }
    }

    #[test]
    fn only_our_own_files_with_a_digest_are_taken() {
        let sum = format!("sha256:{}", "AB".repeat(32));
        let r = read(&said("v1.2.3", FILES, &sum)).unwrap();
        assert_eq!((r.version.as_str(), r.size, r.sha256), ("1.2.3", 12, "ab".repeat(32)));
        assert_eq!(read(&said("v1.2.3", "https://example.com/", &sum)), None);
        assert_eq!(read(&said("v1.2.3", FILES, "")), None);
        assert_eq!(read(&json!({ "tag_name": "v1.2.3", "assets": [] })), None);
        assert_eq!(read(&json!({ "message": "Not Found" })), None);
    }

    #[test]
    fn a_changed_download_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, "abc").unwrap();
        assert_eq!(check(&file, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), Ok(()));
        assert!(check(&file, &"0".repeat(64)).is_err());
    }

    /// The app at `app` and the archive of a new one, packed the way package.sh does.
    fn bench(dir: &Path, whole: bool) -> (PathBuf, PathBuf) {
        let program = |app: &Path| if system::MAC { app.join("Contents/MacOS/sambasku-studio") } else { app.into() };
        let put = |app: &Path, text: &str| {
            let p = program(app);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        let app = dir.join(if system::MAC { "My Studio.app" } else { "my studio" });
        put(&app, "old");
        let desk = desk(&app);
        let pack = dir.join("pack");
        let archive = desk.join(file_name("9.9.9"));
        fs::create_dir_all(&desk).unwrap();
        fs::create_dir_all(&pack).unwrap();
        let top = match env::consts::OS {
            "macos" => "SambasKu Studio.app".to_string(),
            "windows" => "SambasKu Studio.exe".into(),
            _ => file_name("9.9.9").trim_end_matches(".tar.gz").into(),
        };
        match (whole, env::consts::OS) {
            (false, "windows") => fs::write(pack.join(&top).with_extension("txt"), "").unwrap(),
            (false, _) => fs::create_dir_all(pack.join(&top)).unwrap(),
            (true, "linux") => put(&pack.join(&top).join("sambasku-studio"), "new"),
            (true, _) => put(&pack.join(&top), "new"),
        }
        let mut c = match env::consts::OS {
            "macos" => system::program("ditto"),
            "windows" => system::program(PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32/tar.exe")),
            _ => system::program("tar"),
        };
        match env::consts::OS {
            "macos" => c.args(["-c", "-k", "--keepParent"]).arg(pack.join(&top)).arg(&archive),
            "windows" => c.args(["-a", "-cf"]).arg(&archive).arg("-C").arg(&pack).arg("."),
            _ => c.arg("-czf").arg(&archive).arg("-C").arg(&pack).arg(&top),
        };
        let out = c.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        (archive, app)
    }

    fn content(app: &Path) -> String {
        fs::read_to_string(if system::MAC { app.join("Contents/MacOS/sambasku-studio") } else { app.into() }).unwrap()
    }

    #[test]
    fn the_new_app_takes_the_place_of_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, app) = bench(dir.path(), true);
        install(&archive, &app).unwrap();
        assert_eq!(content(&app), "new");
        tidy_up(&app);
        assert!(desk(&app).exists(), "somebody may be at work there");
    }

    #[test]
    fn an_archive_without_the_app_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, app) = bench(dir.path(), false);
        assert!(install(&archive, &app).is_err());
        assert_eq!(content(&app), "old");
        fs::write(&archive, "not an archive").unwrap();
        assert!(install(&archive, &app).is_err());
        assert_eq!(content(&app), "old");
    }

    #[test]
    fn the_app_is_the_bundle_on_macos() {
        let program = Path::new("/Applications/SambasKu Studio.app/Contents/MacOS/sambasku-studio");
        let app = if system::MAC { Path::new("/Applications/SambasKu Studio.app") } else { program };
        assert_eq!(app_of(program).as_deref(), Some(app));
        assert_eq!(blocked(Some(app)).is_some(), system::DEV);
    }
}

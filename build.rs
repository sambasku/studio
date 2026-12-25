//! The commit this is built from, for reports; and the icon of the program on Windows.
use std::process::Command;

fn main() {
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "no commit".into());
    println!("cargo:rustc-env=STUDIO_COMMIT={commit}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={log}");
    }
    #[cfg(windows)]
    {
        let mut about = winresource::WindowsResource::new();
        about.set_icon_with_id("assets/icon.ico", "1");
        about.compile().expect("the icon of the program");
    }
}

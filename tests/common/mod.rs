//! What tests share. Not every test file uses all of it.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::{env, fs, process};

/// Put a program from stand_in.rs at `to`, without its ending. Returns where it is.
pub fn stand_in(to: &Path) -> PathBuf {
    static MADE: LazyLock<PathBuf> = LazyLock::new(|| {
        let to = env::current_exe().unwrap().with_file_name(format!("stand_in-{}{}", process::id(), env::consts::EXE_SUFFIX));
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/stand_in.rs");
        let ok = process::Command::new("rustc").args(["--edition=2024", "-Cdebuginfo=0", from, "-o"]).arg(&to).status();
        assert!(ok.unwrap().success());
        to
    });
    let to = to.with_extension(env::consts::EXE_EXTENSION);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(&*MADE, &to).unwrap();
    to
}

/// The folder by its real name; the one Windows gives back is not understood by every program.
pub fn real(dir: &Path) -> PathBuf {
    if cfg!(windows) { dir.into() } else { dir.canonicalize().unwrap() }
}

/// A silent WAV file.
pub fn silence(seconds: u32) -> Vec<u8> {
    let (rate, data) = (8000u32, 8000 * seconds);
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(rate.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend(b"\x01\0\x08\0data");
    wav.extend(data.to_le_bytes());
    wav.resize(wav.len() + data as usize, 128);
    wav
}

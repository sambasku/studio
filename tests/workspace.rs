//! A workspace borrows from the main folder and leaves it as it is.
use std::fs;
use std::path::{Path, PathBuf};
use studio::agent::{Mode, Start, by_id};
use studio::settings::Settings;
use studio::workspace::{self, borrowed, connect, create, is_workspace};

mod common;

fn main_folder(at: &Path) -> PathBuf {
    let main = at.join("content");
    for (file, text) in [
        ("engine/config.py", "here"),
        ("skill/naskah.md", "# Naskah"),
        ("SKILL.md", "# Skill"),
        ("AGENTS.md", "# Main rules"),
        (".gitignore", "*.mp4\n"),
        (".claude/settings.local.json", "{}"),
        (".claude/skills/one/SKILL.md", "one"),
        ("asset_library/sprites/gufron/a.png", "png"),
        ("asset_library/images/old.png", "png"),
        ("asset_library/catalog.json", "[]"),
        ("asset_library/characters.json", "{}"),
        ("videos/01_satu/narasi.md", ""),
    ] {
        let p = main.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    main
}

/// Every file below a folder with what is in it.
fn all(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = vec![];
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(all(&p)) } else { out.push((p.clone(), fs::read_to_string(p).unwrap())) }
    }
    out.sort();
    out
}

#[test]
fn a_workspace_borrows_and_the_main_folder_stays_as_it_is() {
    let t = tempfile::tempdir().unwrap();
    let at = common::real(t.path());
    // a name that a command line could misread
    let at = at.join("kerja & rumah");
    let main = main_folder(&at);
    let before = all(&main);
    let ws = create(&at, " Kelas Sambas! ", &main).unwrap();
    connect(&ws, &main).unwrap();
    assert_eq!((ws.clone(), workspace::name(&ws)), (at.join("kelas_sambas"), "Kelas Sambas!".into()));
    let read = |f: &str| fs::read_to_string(ws.join(f)).unwrap();
    assert_eq!((read("engine/config.py"), read("SKILL.md"), read("AGENTS.main.md")), ("here".into(), "# Skill".into(), "# Main rules".into()));
    assert!(read("AGENTS.md").starts_with("# AGENTS.md (Kelas Sambas!)") && read(".gitignore").contains("*.mp4\n"));
    assert!(ws.join("asset_library/sprites/gufron/a.png").is_file() && ws.join(".claude/skills/one/SKILL.md").is_file());
    // its own: episodes, collected images, and no permissions from the main folder
    assert!(!ws.join("videos/01_satu").exists() && !ws.join("asset_library/images").exists());
    assert!(!ws.join("asset_library/catalog.json").exists() && !ws.join(".claude/settings.local.json").exists());
    assert!(is_workspace(&ws) && !is_workspace(&main));

    // what is new or gone in the main folder is so here the next time, and what the workspace has itself stays
    fs::create_dir(main.join("asset_library/sfx")).unwrap();
    fs::remove_dir_all(main.join("asset_library/sprites")).unwrap();
    fs::create_dir(ws.join("asset_library/backsound")).unwrap();
    fs::create_dir(main.join("asset_library/backsound")).unwrap();
    fs::write(main.join("asset_library/backsound/a.mp3"), "").unwrap();
    connect(&ws, &main).unwrap();
    assert!(ws.join("asset_library/sfx").is_dir() && ws.join("asset_library/sprites").symlink_metadata().is_err());
    assert!(!ws.join("asset_library/backsound/a.mp3").exists());

    // the main folder moved
    let moved = at.join("content two");
    fs::rename(&main, &moved).unwrap();
    connect(&ws, &moved).unwrap();
    assert_eq!(read("engine/config.py"), "here");

    // removing the workspace leaves what it borrowed
    fs::remove_dir_all(&ws).unwrap();
    let kept = |list: &[(PathBuf, String)], from: &Path| {
        let own = list.iter().filter(|(p, _)| !p.components().any(|c| ["sprites", "backsound"].iter().any(|n| c.as_os_str() == *n)));
        own.map(|(p, text)| (p.strip_prefix(from).unwrap().to_path_buf(), text.clone())).collect::<Vec<_>>()
    };
    assert_eq!(kept(&all(&moved), &moved), kept(&before, &main));
}

#[test]
fn a_workspace_is_not_made_in_the_wrong_place() {
    let t = tempfile::tempdir().unwrap();
    let at = common::real(t.path());
    let main = main_folder(&at);
    let ws = create(&at, "satu", &main).unwrap();
    for (parent, name) in [(&at, "satu"), (&at, " ?! "), (&main, "dua"), (&main.join("videos"), "dua"), (&ws, "dua")] {
        assert!(create(parent, name, &main).is_err(), "{} {name}", parent.display());
    }
    assert!(!at.join("dua").exists() && !main.join("dua").exists());
}

#[test]
fn the_chosen_workspace_is_opened_again_and_the_main_folder_when_it_is_gone() {
    let t = tempfile::tempdir().unwrap();
    let at = common::real(t.path());
    let main = main_folder(&at);
    let ws = create(&at, "satu", &main).unwrap();
    let mut s = Settings::load(at.join("settings.json"));
    assert_eq!(s.root(), None);
    (s.content, s.workspaces, s.workspace) = (Some(main.clone()), vec![ws.clone()], Some(ws.clone()));
    s.save().unwrap();
    let s = Settings::load(at.join("settings.json"));
    assert_eq!((s.root(), s.main(), &s.workspaces), (Some(ws.clone()), Some(main.clone()), &vec![ws.clone()]));
    fs::remove_dir_all(&ws).unwrap();
    assert_eq!(s.root(), Some(main));
}

#[test]
fn the_agent_may_read_what_is_borrowed_and_not_change_it() {
    let t = tempfile::tempdir().unwrap();
    let at = common::real(t.path());
    let main = main_folder(&at);
    let ws = create(&at, "satu", &main).unwrap();
    connect(&ws, &main).unwrap();
    let all = borrowed(&ws, &main);
    assert!(all.contains(&ws.join("engine")) && all.contains(&ws.join("AGENTS.main.md")) && all.contains(&ws.join("asset_library/sprites")));
    assert!(!all.contains(&ws.join("AGENTS.md")) && !all.contains(&ws.join("asset_library")));
    let pick = Default::default();
    let start = Start { root: &ws, main: Some(&main), mobile: None, ep: "01_a", mode: Mode::Edits, pick: &pick, resume: None };
    let args = by_id("claude").command("claude".into(), &start).args;
    let after = |name: &str| args[args.iter().position(|a| a == name).unwrap() + 1].clone();
    let rules: serde_json::Value = serde_json::from_str(&after("--settings")).unwrap();
    let deny: Vec<&str> = rules["permissions"]["deny"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for end in ["content/**)", "satu/engine/**)", "satu/SKILL.md)"] {
        assert!(deny.iter().any(|d| d.starts_with("Edit(//") && d.ends_with(end)), "{end}: {deny:?}");
    }
    let said = after("--append-system-prompt");
    assert!(said.contains(&main.display().to_string()) && !said.contains("{main}"));
}

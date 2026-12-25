//! Pull, push and history against a real git, with a bare repository in a temporary folder standing in for GitHub.
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use studio::git;
use studio::history::{self, Kind};
use studio::text::tr;

fn run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, path: &str, body: &str) {
    let to = dir.join(path);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(to, body).unwrap();
}

struct Pair {
    _dir: tempfile::TempDir,
    /// this computer, and somebody else's
    here: PathBuf,
    there: PathBuf,
}

fn pair() -> Pair {
    let dir = tempfile::tempdir().unwrap();
    let root = common::real(dir.path());
    let hub = root.join("hub/content.git");
    fs::create_dir_all(&hub).unwrap();
    run(&hub, &["init", "--quiet", "--bare", "--initial-branch=main"]);
    let (here, there) = (root.join("here"), root.join("there"));
    for (i, d) in [&here, &there].into_iter().enumerate() {
        // Git for Windows would check the files out with other line endings
        run(&root, &["clone", "--quiet", "--config", "core.autocrlf=false", hub.to_str().unwrap(), d.to_str().unwrap()]);
        for (k, v) in [("user.name", "Tes"), ("user.email", "tes@example.com"), ("commit.gpgsign", "false")] {
            run(d, &["config", k, v]);
        }
        if i == 0 {
            run(d, &["checkout", "--quiet", "-B", "main"]);
            write(d, "videos/27_acara/narasi.md", "satu\n");
            write(d, "notes.md", "a\n");
            run(d, &["add", "."]);
            run(d, &["commit", "--quiet", "-m", "Start"]);
            run(d, &["push", "--quiet", "-u", "origin", "main"]);
        }
    }
    Pair { _dir: dir, here, there }
}

impl Pair {
    /// A commit by somebody else, already on GitHub.
    fn there_writes(&self, path: &str, body: &str) {
        run(&self.there, &["pull", "--quiet", "--rebase"]);
        write(&self.there, path, body);
        run(&self.there, &["add", "."]);
        run(&self.there, &["commit", "--quiet", "-m", &format!("Change {path}")]);
        run(&self.there, &["push", "--quiet"]);
    }
}

#[test]
fn pull_leaves_unsaved_work_alone() {
    let p = pair();
    p.there_writes("videos/28_sorotan/narasi.md", "baru\n");
    write(&p.here, "notes.md", "punyaku\n");
    git::fetch(&p.here).unwrap();
    let s = git::status(&p.here).unwrap();
    assert_eq!((s.branch.as_str(), s.behind, s.ahead, s.changes.len()), ("main", 1, 0, 1));
    assert_eq!(git::pull(&p.here, false), Ok(1));
    assert!(p.here.join("videos/28_sorotan/narasi.md").is_file());
    assert_eq!(fs::read_to_string(p.here.join("notes.md")).unwrap(), "punyaku\n");
    assert_eq!(git::pull(&p.here, false), Ok(0));

    // the same file changed on both sides: nothing moves, and the file is named
    p.there_writes("notes.md", "punya orang\n");
    let why = git::pull(&p.here, false).unwrap_err();
    assert!(why.contains("notes.md"), "{why}");
    assert_eq!(fs::read_to_string(p.here.join("notes.md")).unwrap(), "punyaku\n");
}

#[test]
fn push_sends_only_the_chosen_files() {
    let p = pair();
    p.there_writes("videos/28_sorotan/narasi.md", "baru\n");
    write(&p.here, "videos/27_acara/narasi.md", "dua\n");
    write(&p.here, "videos/27_acara/input/layar satu [x].png", "png");
    write(&p.here, "engine/orang_lain.py", "jangan ikut\n");
    write(&p.here, "notes.md", "jangan ikut\n");
    run(&p.here, &["add", "engine/orang_lain.py"]);
    let changes = git::status(&p.here).unwrap().changes;
    let groups: Vec<(&str, bool)> = changes.iter().map(|c| (c.group(), c.new)).collect();
    assert_eq!(groups, [("engine", true), ("notes.md", false), ("27_acara", false), ("27_acara", true)]);

    let mine: Vec<String> = changes.iter().filter(|c| c.group() == "27_acara").map(|c| c.path.clone()).collect();
    git::commit(&p.here, "Update 27_acara", &mine).unwrap();
    assert_eq!(git::status(&p.here).unwrap().ahead, 1);
    assert!(git::push(&p.here).is_err(), "push must not pull or overwrite upstream");
    git::sync(&p.here, false).unwrap();
    let sent = run(&p.here, &["show", "--name-only", "--format=%s", "HEAD"]);
    assert_eq!(sent, "Update 27_acara\n\nvideos/27_acara/input/layar satu [x].png\nvideos/27_acara/narasi.md");
    let left = git::status(&p.here).unwrap();
    assert_eq!((left.ahead, left.behind), (0, 0));
    let left: Vec<&str> = left.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(left, ["engine/orang_lain.py", "notes.md"], "other work is still here, uncommitted");
    run(&p.there, &["pull", "--quiet"]);
    assert_eq!(fs::read_to_string(p.there.join("videos/27_acara/narasi.md")).unwrap(), "dua\n");
}

#[test]
fn a_deleted_file_is_sent_too() {
    let p = pair();
    fs::remove_file(p.here.join("notes.md")).unwrap();
    git::commit(&p.here, "Remove notes", &["notes.md".into()]).unwrap();
    git::push(&p.here).unwrap();
    run(&p.there, &["pull", "--quiet"]);
    assert!(!p.there.join("notes.md").exists());
}

#[test]
fn commits_that_clash_are_kept_and_nothing_is_forced() {
    let p = pair();
    p.there_writes("notes.md", "punya orang\n");
    write(&p.here, "notes.md", "punyaku\n");
    git::commit(&p.here, "Mine", &["notes.md".into()]).unwrap();
    let why = git::sync(&p.here, false).unwrap_err();
    assert!(why.contains(tr("git.clash")), "{why}");
    assert_eq!(fs::read_to_string(p.here.join("notes.md")).unwrap(), "punyaku\n");
    assert_eq!(run(&p.here, &["log", "-1", "--format=%s"]), "Mine");
    assert_eq!(run(&p.here, &["status", "--porcelain"]), "", "no half finished rebase");
    run(&p.there, &["fetch", "--quiet"]);
    assert_eq!(run(&p.there, &["log", "-1", "--format=%s", "origin/main"]), "Change notes.md");
}

#[test]
fn addresses_are_checked_and_shown_without_a_token() {
    let p = pair();
    assert_eq!(git::short_name("https://github.com/sambasku/content.git"), "sambasku/content");
    assert_eq!(git::short_name("git@github.com:sambasku/studio.git"), "sambasku/studio");
    assert_eq!(git::check_address("https://user:rahasia@github.com/a/b"), Err(tr("git.token_in_address").into()));
    assert!(git::check_address("--upload-pack=x").is_err() && git::check_address("").is_err());
    let before = git::remote(&p.here).unwrap();
    assert!(git::set_remote(&p.here, "/tidak/ada").is_err());
    assert_eq!(git::remote(&p.here).unwrap(), before, "an address that does not work is not kept");
    run(&p.here, &["remote", "set-url", "origin", "https://user:rahasia@github.com/a/b.git"]);
    assert_eq!(git::remote(&p.here).unwrap(), "https://github.com/a/b.git");
}

#[test]
fn improvements_and_commits_are_one_history() {
    let p = pair();
    let notes = "# Catatan\n\n## Riwayat\n\n### [27 · Acara · v2](videos/27_acara/narasi.md) · 24 Desember 2026\n\n\
        - [x] [Kontras teks](SKILL.md#x). Teks di kartu sekarang terbaca.\n- [x] [Transisi](skill/motion.md). Tidak ada yang sama berturut-turut.\n\n\
        ### [26 · Kata · v1](videos/26_kata/narasi.md) · 23 Desember 2026\n\n- [x] Bukan episode ini.\n\n### 22 Desember 2026\n\n\
        - [ ] **22 Desember 2026 · Episode 14 dan 27.** Ganti musiknya.\n";
    write(&p.here, "notes.md", notes);
    write(&p.here, "videos/27_acara/narasi.md", "dua\n");
    run(&p.here, &["add", "."]);
    let body = "Shorter opening\n\nThe hook is two seconds now.\n\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>";
    run(&p.here, &["commit", "--quiet", "-m", body]);

    let all = history::load(&p.here, "27_acara");
    let kinds: Vec<_> = all.iter().map(|e| e.kind).collect();
    assert_eq!(kinds.iter().filter(|k| **k == Kind::Commit).count(), 2);
    assert_eq!(kinds[0], Kind::Open, "what is still open comes first");
    assert!(all[0].points[0].text.contains("Ganti musiknya"));
    let v2 = all.iter().find(|e| e.label == "v2").unwrap();
    assert_eq!((v2.kind, v2.title.as_str(), v2.points.len()), (Kind::Improved, "Kontras teks, Transisi", 2));
    assert_eq!(v2.points[0].text, "Teks di kartu sekarang terbaca.");
    let commit = all.iter().find(|e| e.title == "Shorter opening").unwrap();
    assert_eq!(commit.who, "Tes with Claude Opus 5.6");
    let points: Vec<&str> = commit.points.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(points, ["The hook is two seconds now.", "narasi.md"]);
    assert!(all.iter().all(|e| !e.points.iter().any(|p| p.text.contains("Bukan episode"))));
}

#[test]
fn the_agents_of_an_episode_come_from_its_folder_and_from_the_commits() {
    use studio::crew::{self, Stint};
    let p = pair();
    write(&p.here, "videos/27_acara/narasi.md", "dua\n");
    write(&p.here, "videos/26_kata/narasi.md", "dua\n");
    run(&p.here, &["add", "."]);
    run(&p.here, &["commit", "--quiet", "-m", "Two at once\n\nNot by cursor.\n\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"]);
    let signed = crew::from_git(&p.here);
    assert_eq!((signed.len(), signed["27_acara"][0].agent.as_str(), signed["27_acara"].len()), (2, "claude", 1));

    let dir = p.here.join("videos/27_acara");
    let now = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    for (agent, model, task) in [("codex", "gpt", "write"), ("later-one", "", "message"), ("codex", "gpt", "produce")] {
        crew::add(&dir, &Stint::new(now, agent, model, task)).unwrap();
    }
    fs::write(dir.join(crew::FILE), fs::read_to_string(dir.join(crew::FILE)).unwrap() + "half a li").unwrap();
    let own = crew::load(&dir);
    assert_eq!(own.len(), 3);
    let mut names = crew::agents(own.iter().chain(&signed["27_acara"]));
    assert_eq!(names.pop().as_deref(), Some("claude"), "it was the first");
    names.sort();
    assert_eq!(names, ["codex", "later-one"]);
    assert_eq!((crew::short("codex"), crew::short("claude"), crew::name("later-one")), ("Cx".into(), "Cl".into(), "Later-one".into()));

    let all = history::load(&p.here, "27_acara");
    let work = all.iter().find(|e| e.title == "Codex").unwrap();
    assert_eq!((work.kind, work.who.as_str(), work.label.as_str(), work.points.len()), (Kind::Agent, "Produce, Write script", "2x", 2));
}

#[test]
fn only_the_work_on_the_episode_counts() {
    use studio::crew::touched;
    let p = pair();
    let dir = p.here.join("videos/27_acara");
    std::thread::sleep(std::time::Duration::from_millis(30));
    let since = std::time::SystemTime::now();
    std::thread::sleep(std::time::Duration::from_millis(30));
    for f in ["input/a.png", "metadata.json", "agents.jsonl", ".DS_Store", "work/build/x.png", "work/frames/1.png"] {
        write(&p.here, &format!("videos/27_acara/{f}"), "x");
    }
    assert!(!touched(&dir, since));
    write(&p.here, "videos/27_acara/work/scripts/a.py", "x");
    assert!(touched(&dir, since));
    assert!(!touched(&dir.join("gone"), since));
}

#[test]
fn work_that_goes_on_only_holds_back_what_would_change_its_files() {
    let p = pair();
    write(&p.here, "videos/27_acara/narasi.md", "dua\n");
    git::commit(&p.here, "Mine", &["videos/27_acara/narasi.md".into()]).unwrap();
    write(&p.here, "notes.md", "the agent is writing this\n");
    git::sync(&p.here, true).unwrap();
    assert_eq!(git::status(&p.here).unwrap().ahead, 0, "nothing new there, so it is sent");
    p.there_writes("lain.md", "x\n");
    assert!(git::pull(&p.here, true).unwrap_err().contains("1 new commit on GitHub"));
    assert!(!p.here.join("lain.md").exists());
    assert_eq!(git::pull(&p.here, false), Ok(1));
}

#[test]
fn who_writes_the_message_gets_the_chosen_changes() {
    let p = pair();
    write(&p.here, "videos/27_acara/narasi.md", "dua\n");
    write(&p.here, "videos/27_acara/panjang.txt", &"é".repeat(9000));
    write(&p.here, "videos/27_acara/input/a.png", "x\0y");
    write(&p.here, "lain.md", "not chosen\n");
    fs::remove_file(p.here.join("notes.md")).unwrap();
    let paths = ["videos/27_acara/narasi.md", "videos/27_acara/panjang.txt", "videos/27_acara/input/a.png", "notes.md"].map(String::from);
    let text = git::changes_text(&p.here, &paths);
    for part in ["- Start\n", "narasi.md (changed)", "a.png (new)", "notes.md (deleted)", "-satu\n+dua", "(cut short)"] {
        assert!(text.contains(part), "{part} is missing in {text}");
    }
    assert!(!text.contains("lain.md") && !text.contains("=== videos/27_acara/input/a.png") && text.chars().count() < 8000);
    assert_eq!(studio::agent::commit_message("Here:\n```text\nA\n\nB\n```").as_deref(), Some("A\n\nB"));
    assert_eq!(studio::agent::commit_message(" \n"), None);
}

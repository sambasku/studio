use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use studio::episode::{self, Episode, Place, Stage};
use studio::pipeline::{self, State, Step};
use studio::{assets, job, needs};

const NEEDS: &str = "# Requirement\n\n- [ ] **1. Tab Eksplorasi, ubin \"Acara\"** (wajib, beat 2): ubin terlihat jelas.\n\
- [x] **2. Halaman \"Acara\"** (wajib, beat 2 dan 5): gulir `pelan`.\n- [ ] **6. Usulan acara** (opsional, beat 9): boleh kosong.\n\
- [ ] Rekaman dialog dari [elevenlabs.txt](elevenlabs.txt). Satu MP3 cukup.\n";

fn new_episode(root: &Path, id: &str) -> PathBuf {
    let dir = root.join("videos").join(id);
    fs::create_dir_all(dir.join("input")).unwrap();
    fs::create_dir_all(dir.join("work/scripts")).unwrap();
    fs::write(dir.join("narasi.md"), "---\nepisode: x\njudul: \"Ketinggalan festival lagi?\"\nbacksound: kapal_belon.mp3 (izin)\n---\n").unwrap();
    fs::write(dir.join("elevenlabs.txt"), "Napi: halo\n").unwrap();
    fs::write(dir.join("requirement.md"), NEEDS).unwrap();
    fs::write(dir.join("metadata.json"), "{\"status\": false}\n").unwrap();
    dir
}

fn load(dir: &Path) -> Episode {
    episode::load(dir).unwrap()
}

fn drop_file(root: &Path, name: &str, body: &str) -> PathBuf {
    let p = root.join("luar").join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, body).unwrap();
    p
}

fn names(ep: &Episode, place: Place) -> Vec<String> {
    ep.audio.iter().filter(|a| a.place == place).map(|a| a.file.name.clone()).collect()
}

fn age(p: &Path, seconds: u64) {
    let t = SystemTime::now() - Duration::from_secs(seconds);
    fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
}

#[test]
fn oldest_episode_is_last() {
    let t = tempfile::tempdir().unwrap();
    for id in ["03_karya", "27_acara", "06_jinye", "06_pantun", "bukan_episode"] {
        fs::create_dir_all(t.path().join("videos").join(id)).unwrap();
    }
    let ids: Vec<String> = episode::load_all(t.path()).into_iter().map(|e| e.id).collect();
    assert_eq!(ids, ["27_acara", "06_pantun", "06_jinye", "03_karya"]);
}

#[test]
fn checklist_is_read_and_ticked_without_touching_other_lines() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let list = needs::parse(NEEDS);
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].file_stem(), "01_tab_eksplorasi_ubin_acara");
    assert_eq!((list[0].required, list[0].done, list[0].detail.as_str()), (true, false, "ubin terlihat jelas."));
    assert_eq!((list[1].done, list[1].detail.as_str()), (true, "gulir pelan."));
    assert!(!list[2].required);
    assert_eq!((list[3].title.as_str(), list[3].detail.as_str()), ("Rekaman dialog dari elevenlabs.txt", "Satu MP3 cukup."));

    let file = dir.join("requirement.md");
    assert!(needs::set_done(&file, &list[0].line, true).unwrap());
    assert_eq!(fs::read_to_string(&file).unwrap(), NEEDS.replacen("- [ ]", "- [x]", 1));
    assert!(!needs::set_done(&file, &list[0].line, true).unwrap(), "the old line is gone");
}

#[test]
fn a_new_take_replaces_the_narration_and_keeps_the_old_one() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    assert_eq!(load(&dir).stage, Stage::Audio);
    assets::import(&dir, &[drop_file(t.path(), "a_lama.mp3", "satu")], None);
    // sorts after the first take, which the engine would keep using if both stayed in input/
    let r = assets::import(&dir, &[drop_file(t.path(), "z_baru.mp3", "dua")], None);
    assert_eq!(r.narration, Some(dir.join("input/z_baru.mp3")));
    let ep = load(&dir);
    assert_eq!(names(&ep, Place::Input), ["z_baru.mp3"]);
    assert_eq!(names(&ep, Place::Original), ["a_lama.mp3"]);

    let old = ep.audio.iter().find(|a| a.file.name == "a_lama.mp3").unwrap();
    assert!(!old.in_use);
    assets::use_audio(&ep, old).unwrap();
    let ep = load(&dir);
    assert_eq!(ep.audio.iter().find(|a| a.in_use).unwrap().file.name, "a_lama.mp3");
    assert_eq!(names(&ep, Place::Original), ["z_baru.mp3"]);
    assert_eq!(ep.stage, Stage::Screens);
}

#[test]
fn several_clips_go_to_asli_and_leave_the_narration_alone() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "25_tutur_adat");
    assets::import(&dir, &[drop_file(t.path(), "narasi.mp3", "utama")], None);
    let clips = [drop_file(t.path(), "[warmly] Mur..._13:32:16.mp3", "a"), drop_file(t.path(), "b.mp3", "b")];
    let r = assets::import(&dir, &clips, None);
    assert_eq!((r.clips, r.narration), (2, None));
    let ep = load(&dir);
    assert_eq!(names(&ep, Place::Input), ["narasi.mp3"]);
    assert_eq!(names(&ep, Place::Original).len(), 2);
}

#[test]
fn screens_are_never_overwritten_and_copies_are_skipped() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let first = drop_file(t.path(), "home.png", "satu");
    assets::import(&dir, std::slice::from_ref(&first), None);
    assert_eq!(assets::import(&dir, &[first], None).same, ["home.png"]);
    let other = drop_file(t.path(), "lain/home.png", "dua");
    let r = assets::import(&dir, &[other, drop_file(t.path(), "catatan.pdf", "x")], None);
    assert_eq!(r.added, [dir.join("input/home_2.png")]);
    assert_eq!(r.failed, [("catatan.pdf".to_string(), "format .pdf belum didukung".to_string())]);
    assert_eq!(fs::read_to_string(dir.join("input/home.png")).unwrap(), "satu");
    assert!(!fs::read_dir(dir.join("input")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn a_screen_dropped_on_a_checklist_item_takes_its_name() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let stem = needs::parse(NEEDS)[0].file_stem();
    let r = assets::import(&dir, &[drop_file(t.path(), "IMG_0021.PNG", "x")], Some(&stem));
    assert_eq!(r.added, [dir.join("input/01_tab_eksplorasi_ubin_acara.png")]);
}

#[test]
fn a_pasted_tiff_becomes_a_png() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let logo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../asset_library/logo/logo_full.png");
    let tiff = t.path().join("x.tiff");
    let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "tiff"]).arg(logo).arg("--out").arg(&tiff).output();
    assert!(made.unwrap().status.success());
    let out = assets::paste(&dir, &fs::read(&tiff).unwrap(), "tiff", Some("form_acara")).unwrap();
    assert_eq!(out, dir.join("input/form_acara.png"));
    assert!(fs::read(&out).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(fs::read_dir(dir.join("input")).unwrap().count(), 1, "no leftovers");
}

#[test]
fn a_screen_the_production_files_name_is_not_renamed() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let file = dir.join("input/form.png");
    fs::write(&file, "x").unwrap();
    assert_eq!(assets::rename(&dir, &file, " acara form baru ").unwrap(), dir.join("input/acara_form_baru.png"));
    let file = dir.join("input/acara_form_baru.png");
    fs::write(dir.join("work/roles.json"), "{\"form\": [\"acara_form\"]}").unwrap();
    let e = assets::rename(&dir, &file, "lain").unwrap_err().to_string();
    assert!(e.contains("work/roles.json"), "{e}");
    assert!(file.exists());
}

#[test]
fn uploaded_mark_keeps_other_metadata() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    episode::set_published(&dir, true).unwrap();
    assert_eq!(fs::read_to_string(dir.join("metadata.json")).unwrap(), "{\"status\": true}\n");
    assert_eq!(load(&dir).stage, Stage::Published);
    fs::write(dir.join("metadata.json"), "{\"catatan\": \"x\", \"status\": true}").unwrap();
    episode::set_published(&dir, false).unwrap();
    assert!(fs::read_to_string(dir.join("metadata.json")).unwrap().contains("catatan"));
    fs::write(dir.join("metadata.json"), "rusak").unwrap();
    assert!(episode::set_published(&dir, true).is_err());
    assert_eq!(fs::read_to_string(dir.join("metadata.json")).unwrap(), "rusak");
}

#[test]
fn steps_open_one_after_another() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    assert_eq!(Step::Tighten.state(&load(&dir)), State::Blocked("Belum ada suara"));
    assets::import(&dir, &[drop_file(t.path(), "suara.mp3", "x")], None);
    assert_eq!(Step::Tighten.state(&load(&dir)), State::Ready);
    fs::rename(dir.join("input/suara.mp3"), dir.join("input/suara_rapat.wav")).unwrap();
    age(&dir.join("input/suara_rapat.wav"), 100);
    let ep = load(&dir);
    assert_eq!((Step::Tighten.state(&ep), Step::Transcribe.state(&ep)), (State::Done, State::Ready));
    assert_eq!(Step::Render.state(&ep), State::Blocked("Siapkan suaranya dulu"));

    let work = dir.join("work");
    fs::write(work.join("pauses.json"), "[]").unwrap();
    assert_eq!(Step::Pauses.state(&ep), State::Done);
    assert_eq!(Step::Render.state(&ep), State::Blocked("Adegannya belum ditulis"));
    fs::write(work.join("targets.json"), "[]").unwrap();
    fs::write(work.join("scripts/render_video.py"), "").unwrap();
    age(&work.join("targets.json"), 50);
    age(&work.join("scripts/render_video.py"), 50);
    assert_eq!(Step::Render.state(&ep), State::Ready);

    fs::create_dir_all(work.join("build")).unwrap();
    fs::write(work.join("build/s00.mp4"), "").unwrap();
    age(&work.join("build/s00.mp4"), 40);
    assert_eq!(Step::Render.state(&ep), State::Ready, "interrupted render");
    fs::write(work.join("sfx.json"), "[]").unwrap();
    age(&work.join("sfx.json"), 30);
    assert_eq!(Step::Render.state(&ep), State::Done);
    assert_eq!(Step::Assemble.state(&ep), State::Ready);
    fs::write(work.join("SambasKu Acara v1.mp4"), "").unwrap();
    assert_eq!(Step::Assemble.state(&ep), State::Done);
    assert_eq!(Step::Captions.state(&ep), State::Blocked("work/script.txt belum ada"));

    fs::write(work.join("scripts/render_video.py"), "baru").unwrap();
    assert!(matches!(Step::Render.state(&ep), State::Stale(_)));
    pipeline::clear_scenes(&ep).unwrap();
    assert!(!work.join("build/s00.mp4").exists() && work.join("SambasKu Acara v1.mp4").exists());

    // changed audio makes the old results out of date
    assets::import(&dir, &[drop_file(t.path(), "take_baru.mp3", "y")], None);
    age(&work.join("pauses.json"), 10);
    assert!(matches!(Step::Pauses.state(&load(&dir)), State::Stale(_)));
}

#[test]
fn a_new_version_never_overwrites_the_last_one() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "20_level_gelar");
    assert_eq!(pipeline::next_video(&load(&dir)), "SambasKu Level Gelar v1.mp4");
    fs::write(dir.join("work/SambasKu Level gelar v9 cover.jpg"), "").unwrap();
    fs::write(dir.join("work/SambasKu Level gelar v10 captions.mp4"), "").unwrap();
    assert_eq!(pipeline::next_video(&load(&dir)), "SambasKu Level gelar v11.mp4");
}

#[test]
fn a_job_reports_its_lines_and_stops_with_its_children() {
    use futures::{StreamExt, executor::block_on};
    let sh = |script: &str| job::Cmd { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], cwd: "/".into() };
    let (run, rx) = job::start(&sh("echo satu; printf 'a\\rb\\n' >&2; exit 3")).unwrap();
    let mut lines = vec![];
    let mut ok = None;
    for e in block_on(rx.collect::<Vec<_>>()) {
        match e {
            job::Event::Line(l) => lines.push(l),
            job::Event::End(good) => ok = Some(good),
        }
    }
    lines.sort();
    assert_eq!((lines, ok), (vec!["a".to_string(), "b".into(), "satu".into()], Some(false)));
    run.stop();

    let start = std::time::Instant::now();
    let (run, rx) = job::start(&sh("sleep 30 & sleep 30; wait")).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    drop(run);
    block_on(rx.collect::<Vec<_>>());
    assert!(start.elapsed() < Duration::from_secs(5), "a child kept the job open");
}

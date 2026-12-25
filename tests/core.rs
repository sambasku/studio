mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use studio::episode::{self, Episode, Place, Stage};
use studio::pipeline::{self, State, Step};
use studio::text::tr;
use studio::{assets, job, needs, system};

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
    let list = needs::parse(NEEDS, &[]);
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
    let clips = [drop_file(t.path(), "[warmly] Mur..._13-32-16.mp3", "a"), drop_file(t.path(), "b.mp3", "b")];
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
    assert_eq!(assets::import(&dir, &[first], None).same, [dir.join("input/home.png")]);
    let other = drop_file(t.path(), "lain/home.png", "dua");
    let r = assets::import(&dir, &[other, drop_file(t.path(), "catatan.pdf", "x")], None);
    assert_eq!(r.added, [dir.join("input/home_2.png")]);
    assert_eq!(r.failed, [("catatan.pdf".to_string(), "format .pdf is not supported".to_string())]);
    assert_eq!(fs::read_to_string(dir.join("input/home.png")).unwrap(), "satu");
    assert!(!fs::read_dir(dir.join("input")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn a_screen_dropped_on_a_checklist_item_takes_its_name() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let stem = needs::parse(NEEDS, &[])[0].file_stem();
    let r = assets::import(&dir, &[drop_file(t.path(), "IMG_0021.PNG", "x")], Some(&stem));
    assert_eq!(r.added, [dir.join("input/01_tab_eksplorasi_ubin_acara.png")]);
}

#[test]
fn a_pasted_tiff_becomes_a_png() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let logo = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/logo_portrait.png");
    let tiff = t.path().join("x.tiff");
    let made = studio::system::program("ffmpeg").args(["-v", "error", "-i"]).arg(logo).arg(&tiff).output();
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
    assert_eq!(Step::Tighten.state(&load(&dir)), State::Blocked(tr("blocked.no_audio")));
    assets::import(&dir, &[drop_file(t.path(), "suara.mp3", "x")], None);
    assert_eq!(Step::Tighten.state(&load(&dir)), State::Ready);
    fs::rename(dir.join("input/suara.mp3"), dir.join("input/suara_rapat.wav")).unwrap();
    age(&dir.join("input/suara_rapat.wav"), 100);
    let ep = load(&dir);
    assert_eq!((Step::Tighten.state(&ep), Step::Transcribe.state(&ep)), (State::Done, State::Ready));
    assert_eq!(Step::Render.state(&ep), State::Blocked(tr("blocked.voice")));

    let work = dir.join("work");
    fs::write(work.join("pauses.json"), "[]").unwrap();
    assert_eq!(Step::Pauses.state(&ep), State::Done);
    assert_eq!(Step::Render.state(&ep), State::Blocked(tr("blocked.scenes")));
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
    assert_eq!(Step::Captions.state(&ep), State::Blocked(tr("blocked.script_txt")));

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
    let t = tempfile::tempdir().unwrap();
    let program = common::stand_in(&t.path().join("other"));
    let to = |what: &str| job::Cmd { program: program.clone(), args: vec![what.into()], cwd: t.path().into(), env: vec![] };
    let (run, rx) = job::start(&to("talk")).unwrap();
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

    let start = Instant::now();
    let (run, rx) = job::start(&to("family")).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    drop(run);
    block_on(rx.collect::<Vec<_>>());
    assert!(start.elapsed() < Duration::from_secs(5), "a child kept the job open");
}

#[test]
fn a_file_is_linked_to_its_checklist_item_and_back() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    let file = dir.join("requirement.md");
    let text = || fs::read_to_string(&file).unwrap();
    for name in ["a.png", "b.mp4"] {
        fs::write(dir.join("input").join(name), "x").unwrap();
    }
    let link = |names: &[&str]| {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        needs::link(&file, &load(&dir).needs[0].line, &names).unwrap()
    };
    assert!(link(&["a.png"]) && link(&["b.mp4", "a.png"]));
    let line = "- [x] **1. Tab Eksplorasi, ubin \"Acara\"** (wajib, beat 2): ubin terlihat jelas. Berkas: `input/a.png`, `input/b.mp4`.\n";
    assert!(text().contains(line), "{}", text());
    let need = &load(&dir).needs[0];
    let linked: Vec<_> = need.links.iter().map(|l| (l.name.as_str(), l.file.is_some(), l.ours)).collect();
    assert_eq!(linked, [("a.png", true, true), ("b.mp4", true, true)]);
    assert_eq!(need.detail, "ubin terlihat jelas.", "the list of files is not part of the instruction");

    // a renamed file keeps its link, a deleted one is reported as missing
    assets::rename(&dir, &dir.join("input/a.png"), "tab eksplorasi").unwrap();
    assert_eq!(load(&dir).needs[0].links[0].name, "tab_eksplorasi.png");
    fs::remove_file(dir.join("input/b.mp4")).unwrap();
    assert!(load(&dir).needs[0].links[1].file.is_none());

    for name in ["b.mp4", "tab_eksplorasi.png"] {
        assert!(load(&dir).needs[0].done);
        assert!(needs::unlink(&file, &load(&dir).needs[0].line, name).unwrap());
    }
    assert_eq!(text(), NEEDS, "the item is open again and exactly as it was");
}

#[test]
fn a_file_an_agent_named_in_the_checklist_counts_as_its_link() {
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    fs::write(dir.join("input/form.png"), "x").unwrap();
    let list = "- [x] **1. Form** (wajib): sudah ada di `input/form.png`, contoh nama `lain.png`.\n- [x] **2. Peta**: `input/hilang.jpg`.\n";
    fs::write(dir.join("requirement.md"), list).unwrap();
    let found: Vec<Vec<_>> =
        load(&dir).needs.iter().map(|n| n.links.iter().map(|l| (l.name.clone(), l.file.is_some(), l.ours)).collect()).collect();
    assert_eq!(found, [vec![("form.png".to_string(), true, false)], vec![("hilang.jpg".to_string(), false, false)]]);
}

#[test]
fn the_script_says_who_appears_and_what_it_is_about() {
    use episode::Part::*;
    let t = tempfile::tempdir().unwrap();
    let dir = new_episode(t.path(), "27_acara");
    for name in ["gufron", "baim", "napi", "rino"] {
        fs::create_dir_all(t.path().join("asset_library/sprites").join(name)).unwrap();
    }
    let voices = "Mamaguf: Halo.\nBaim: Eh?\n[whispers] Catatan: bukan orang\nGufron: Ini dia.\nRino: Hadir!\n";
    fs::write(dir.join("elevenlabs.txt"), voices).unwrap();
    let cast = |script: &str| {
        fs::write(dir.join("narasi.md"), script).unwrap();
        load(&dir).cast.into_iter().map(|r| (r.name, r.part, r.note, r.lines)).collect::<Vec<_>>()
    };
    let who = |name: &str, part, note: &str, lines| (name.to_string(), part, note.to_string(), lines);

    let full = "---\njudul: \"Acara\"\nfitur: \"Cari acara, lalu simpan\"\ntanggal: 2026-12-24\ndurasi_detik: 76.1 (one take)\npresenter: gufron\n\
        lawan: baim\npemeran: gufron (presenter), baim (lawan bicara: bingung, lalu paham), rino (lewat); tiga suara\n---\n";
    let expected =
        [who("gufron", Presenter, "", 2), who("baim", Partner, "bingung, lalu paham", 1), who("rino", Supporting, "lewat", 1)];
    assert_eq!(cast(full), expected);
    let ep = load(&dir);
    assert_eq!((ep.about.as_deref(), ep.seconds), (Some("Cari acara, lalu simpan"), Some(76.1)));
    assert_eq!(ep.date.map(studio::text::day).as_deref(), Some("Dec 24, 2026"));

    // older scripts name fewer people, or nobody
    assert_eq!(cast("---\npresenter: gufron\nlawan: baim, napi\n---\n").len(), 3);
    let spoken: Vec<String> = cast("---\njudul: x\n---\n").into_iter().map(|c| c.0).collect();
    assert_eq!(spoken, ["gufron", "baim", "rino"]);
}

#[test]
fn settings_survive_a_restart_and_a_broken_file() {
    use studio::agent::Mode;
    use studio::settings::Settings;
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("baru/settings.json");
    let mut s = Settings::load(file.clone());
    assert_eq!((s.content.clone(), s.agent.id, s.mode()), (None, "claude", Mode::Ask));
    s.content = Some(t.path().join("isi"));
    s.set_mode(Mode::Edits);
    s.save().unwrap();
    let mut s = Settings::load(file.clone());
    assert_eq!(s.mode(), Mode::Edits);
    assert_eq!(s.mode_of(studio::agent::by_id("opencode")), Mode::Ask, "each agent is trusted on its own");
    assert_eq!(s.root(), None, "a folder without the engine is not opened");
    fs::create_dir_all(t.path().join("isi/engine")).unwrap();
    fs::create_dir_all(t.path().join("isi/videos")).unwrap();
    fs::write(t.path().join("isi/engine/config.py"), "").unwrap();
    assert_eq!(s.root(), Some(t.path().join("isi")));
    fs::write(&file, "{rusak").unwrap();
    s = Settings::load(file);
    assert_eq!((s.content.clone(), s.mode()), (None, Mode::Ask));
}

/// A sound can be opened, moved in and paused without a speaker being used.
#[test]
fn the_player_knows_where_it_is() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("sunyi.wav");
    fs::write(&file, common::silence(4)).unwrap();

    let mut p = studio::media::Player::open(&file);
    // where ffmpeg reads the length, that takes a moment
    let known = Instant::now();
    while p.time().1 == 0. && known.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!((p.time().1 - 4.).abs() < 0.01 && !p.broken());
    p.seek(0.5);
    assert!((p.time().0 - 2.).abs() < 0.05, "{}", p.time().0);
    assert!(p.paused && !p.finished(), "it waits until it is played");
    p.seek(9.);
    assert!(p.time().0 < 4.);

    fs::write(&file, "bukan suara").unwrap();
    let p = studio::media::Player::open(&file);
    let known = Instant::now();
    while !p.broken() && known.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(p.broken());
}

/// Every text the code asks for exists, and nothing in the file is left over.
#[test]
fn texts_and_code_agree() {
    fn sources(dir: &Path, all: &mut String) {
        for f in fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() {
                sources(&f, all);
            } else if !f.ends_with("tests.rs") {
                *all += &fs::read_to_string(f).unwrap();
            }
        }
    }
    let mut code = String::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
    let names: Vec<&str> = studio::text::names().collect();
    let unused: Vec<_> = names.iter().filter(|n| !code.contains(&format!("\"{n}\""))).collect();
    assert!(unused.is_empty(), "{unused:?}");
    let calls = ["tr(", "fill(", "count("].iter().flat_map(|call| code.match_indices(call).map(|(at, c)| (at, at + c.len())));
    // "from_str(" ends the same way
    let calls = calls.filter(|(at, _)| !code[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_'));
    let asked = calls.filter_map(|(_, end)| code[end..].trim_start().strip_prefix('"')?.split('"').next());
    let missing: Vec<_> = asked.filter(|n| !names.contains(n)).collect();
    assert!(missing.is_empty(), "{missing:?}");
    for name in names {
        assert!(!tr(name).contains(['\u{2013}', '\u{2014}']), "{name} has a long dash");
    }
}

#[test]
fn the_production_requirements_say_what_is_missing() {
    use studio::tools::{self, Check};
    let t = tempfile::tempdir().unwrap();
    let agent = studio::agent::by_id("claude");
    let find = |all: &[Check], name: &str| all.iter().find(|c| c.name == name).unwrap().clone();
    let all = tools::check(t.path(), agent);
    let python = find(&all, tr("setup.python"));
    assert!(!python.ok && python.required && python.fix.unwrap().contains(".venv-video"));
    assert_eq!(find(&all, tr("setup.music")).detail, tr("setup.music.none"));
    let map = find(&all, tr("setup.map"));
    assert!(!map.ok && !map.required && !find(&all, "VoiceStudio").required);
    let (met, needed) = tools::ready(&all);
    assert!(met < needed && needed == all.iter().filter(|c| c.required).count());

    for (path, body) in [
        ("asset_library/backsound/a.mp3", ""),
        ("engine/geo/kabupaten_kalbar.geojson", "{}"),
        ("engine/geo/kecamatan_sambas.geojson", "{}"),
    ] {
        let to = t.path().join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&to, body).unwrap();
    }
    // a Python without one of the packages, as `find_spec` would report it
    common::stand_in(&studio::system::venv_python(&t.path().join(".venv-video")));
    let all = tools::check(t.path(), agent);
    assert_eq!(find(&all, tr("setup.python")).detail, "skia missing");
    assert!(find(&all, tr("setup.music")).ok && find(&all, tr("setup.map")).ok);
    assert!(find(&all, tr("setup.music")).fix.is_none());
}

#[test]
fn the_library_knows_guides_characters_and_songs() {
    use studio::library;
    let t = tempfile::tempdir().unwrap();
    for (path, body) in [
        ("SKILL.md", "---\nname: x\n---\n# Panduan\nisi\n"),
        ("skill/audio.md", "# Suara dan musik\n"),
        ("asset_library/sprites/cut_sheet.py", ""),
        ("asset_library/sprites/gufron/head/head_calm.png", ""),
        ("asset_library/sprites/gufron/head/head_smile.png", ""),
        ("asset_library/characters.json", "{\"gufron\": {\"gender\": \"pria\"}, \"sari\": {\"gender\": \"wanita\"}}"),
        ("asset_library/backsound/kapal_belon.mp3", "x"),
        ("asset_library/backsound/catalog.json", "{\"kapal_belon.mp3\": {\"status\": \"izin\"}}"),
    ] {
        let to = t.path().join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, body).unwrap();
    }
    fs::write(t.path().join("long.md"), "---\nname: x\n---\n# A title that is much too long to fit on one line of the window at any size\n# Short\n").unwrap();
    let text = library::text(&t.path().join("long.md"));
    assert_eq!(text, "**A title that is much too long to fit on one line of the window at any size**\n# Short\n");
    let l = library::load(t.path());
    let guides: Vec<_> = l.guides.iter().map(|g| (g.name.as_str(), g.title.as_str())).collect();
    assert_eq!(guides, [("SKILL.md", "Panduan"), ("skill/audio.md", "Suara dan musik")]);
    assert_eq!(library::text(&l.guides[0].path), "# Panduan\nisi\n");
    assert_eq!(l.characters.len(), 1);
    assert!(l.characters[0].name == "Gufron" && l.characters[0].picture.as_ref().unwrap().ends_with("head_smile.png"));
    assert_eq!(l.characters[0].gender.as_deref(), Some("pria"));
    assert_eq!(library::gender_of(&l, "gufron"), Some("pria"));
    assert_eq!(library::gender_of(&l, "nobody"), None);

    fs::write(t.path().join("asset_library/characters.json"), "{\"gufron\": {\"gender\": \"wanita\"}}").unwrap();
    assert_eq!(library::load(t.path()).characters[0].gender.as_deref(), Some("wanita"));
    fs::write(t.path().join("asset_library/characters.json"), "{\"gufron\": {\"gender\": \"lain\"}}").unwrap();
    assert_eq!(library::load(t.path()).characters[0].gender, None);
    fs::write(t.path().join("asset_library/characters.json"), "not json").unwrap();
    assert_eq!(library::load(t.path()).characters[0].gender, None);
    fs::remove_file(t.path().join("asset_library/characters.json")).unwrap();
    assert_eq!(library::load(t.path()).characters[0].gender, None);
    assert_eq!((l.songs[0].title.as_str(), l.songs[0].status.as_str()), ("Kapal belon", "izin"));

    let file = drop_file(t.path(), "lagu baru.mp3", "suara");
    let given = library::give(t.path(), &[file.clone(), file.clone()]).unwrap();
    assert!(file.exists() && given.len() == 2 && given[0] != given[1], "copies, and none over another");
    assert!(given[0].starts_with(t.path().join("work/inbox")));
    assert_eq!(fs::read_to_string(t.path().join("work/inbox/.gitignore")).unwrap(), "*\n");
}

#[test]
fn our_own_build_begins_with_a_copy_and_never_touches_the_release() {
    let t = tempfile::tempdir().unwrap();
    let (release, own) = (t.path().join("SambasKu Studio"), t.path().join("SambasKu Studio Dev"));
    system::begin_like(&release, &own);
    assert!(!own.exists(), "nothing to copy yet");
    fs::create_dir_all(release.join("sessions")).unwrap();
    fs::write(release.join("settings.json"), "release").unwrap();
    fs::write(release.join("sessions/27.json"), "session").unwrap();
    system::begin_like(&release, &own);
    assert_eq!(fs::read_to_string(own.join("sessions/27.json")).unwrap(), "session");
    fs::write(own.join("settings.json"), "dev").unwrap();
    system::begin_like(&release, &own);
    assert_eq!(fs::read_to_string(own.join("settings.json")).unwrap(), "dev", "copied only once");
    assert_eq!(fs::read_to_string(release.join("settings.json")).unwrap(), "release");
    // each has its own folder for everything it writes
    for own in [system::data(), system::cache(), system::logs()] {
        assert!(own.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().ends_with("dev")), "{own:?}");
    }
}

#[test]
fn the_mobile_app_is_the_chosen_folder_or_the_one_beside_the_content() {
    use studio::settings::mobile;
    let t = tempfile::tempdir().unwrap();
    let (root, beside, own) = (t.path().join("content"), t.path().join("mobile"), t.path().join("lain"));
    assert_eq!(mobile(Some(&own), &root), None);
    for app in [&beside, &own] {
        fs::create_dir_all(app.join("lib")).unwrap();
        fs::write(app.join("pubspec.yaml"), "").unwrap();
    }
    assert_eq!(mobile(None, &root), Some(beside.clone()));
    assert_eq!(mobile(Some(&own), &root), Some(own.clone()));
    fs::remove_file(own.join("pubspec.yaml")).unwrap();
    assert_eq!(mobile(Some(&own), &root), Some(beside));
}

//! The window driven the way a person does: clicks, dropped files, keys. No real screen or clipboard is used.
use super::*;
// gpui's own `test` comes in with the glob and would expand into itself
use core::prelude::v1::test;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;

const NEEDS: &str = "# Requirement\n\n- [ ] **1. Beranda Kamus** (wajib, beat 2): chip terlihat jelas.\n- [ ] **2. Halaman Acara** (opsional, beat 5): boleh kosong.\n";
/// Stands in for the project's Python: prints its arguments, and does what each script leaves behind.
const PYTHON: &str = r#"#!/bin/sh
echo "$@"
case "$1" in
  engine/new_episode.py) mkdir -p "videos/$2/input"; printf -- '---\njudul: "%s"\n---\n' "$3" > "videos/$2/narasi.md"; printf '{"status": false}\n' > "videos/$2/metadata.json" ;;
  *check_narasi.py) [ -f gagal ] && { echo "FAIL jumlah_kata"; exit 1; }; [ -f lama ] && sleep 30; echo "PASS" ;;
esac
"#;

struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let b = Self { dir };
        for (id, title, done) in [("03_karya", "Karya", true), ("26_kata", "Kata hari ini", false), ("27_acara", "Acara", false)] {
            let e = b.ep(id);
            fs::create_dir_all(e.join("input")).unwrap();
            fs::write(e.join("narasi.md"), format!("---\njudul: \"{title}\"\n---\n")).unwrap();
            fs::write(e.join("elevenlabs.txt"), format!("Napi: {title}\n")).unwrap();
            fs::write(e.join("requirement.md"), NEEDS).unwrap();
            fs::write(e.join("metadata.json"), format!("{{\"status\": {done}}}\n")).unwrap();
        }
        let python = b.root().join(".venv-video/bin/python");
        fs::create_dir_all(python.parent().unwrap()).unwrap();
        fs::write(&python, PYTHON).unwrap();
        fs::set_permissions(&python, fs::Permissions::from_mode(0o755)).unwrap();
        b
    }

    fn root(&self) -> PathBuf {
        self.dir.path().canonicalize().unwrap()
    }

    fn ep(&self, id: &str) -> PathBuf {
        self.root().join("videos").join(id)
    }

    fn file(&self, name: &str) -> PathBuf {
        let p = self.root().join("luar").join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, name).unwrap();
        p
    }

    fn open<'a>(&self, cx: &'a mut TestAppContext) -> (Entity<Studio>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_component::init(cx);
            theme::setup(cx);
            bind_keys(cx);
        });
        let root = self.root();
        let mut studio = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Studio::new(root, window, cx));
            studio = Some(view.clone());
            Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(1080.), px(720.)));
        cx.run_until_parked();
        (studio.unwrap(), cx)
    }
}

fn at(cx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen")).center()
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let p = at(cx, name);
    cx.simulate_click(p, Modifiers::none());
}

fn drop_on(cx: &mut VisualTestContext, name: &'static str, files: &[PathBuf]) {
    let position = at(cx, name);
    // SAFETY: gpui only builds ExternalPaths from a real drag; it is a tuple struct around this one field
    let paths: ExternalPaths = unsafe { std::mem::transmute(smallvec::SmallVec::<[PathBuf; 2]>::from_vec(files.to_vec())) };
    assert_eq!(paths.paths(), files);
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Pending { position });
    cx.simulate_event(FileDropEvent::Submit { position });
}

/// Real commands report from their own threads, so give them time.
fn wait(cx: &mut VisualTestContext, studio: &Entity<Studio>, done: impl Fn(&Studio) -> bool) {
    for _ in 0..300 {
        cx.run_until_parked();
        if studio.read_with(cx, |s, _| done(s)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out: {}", notice(cx, studio));
}

fn notice(cx: &mut VisualTestContext, studio: &Entity<Studio>) -> String {
    studio.read_with(cx, |s, _| s.notice.as_ref().map(|n| n.text.to_string()).unwrap_or_default())
}

fn selected(cx: &mut VisualTestContext, studio: &Entity<Studio>) -> String {
    studio.read_with(cx, |s, _| s.selected.clone().unwrap())
}

#[gpui::test]
fn the_oldest_episode_is_at_the_bottom(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    assert!(at(cx, "27_acara").y < at(cx, "26_kata").y);
    assert!(at(cx, "26_kata").y < at(cx, "03_karya").y);
    assert_eq!(selected(cx, &studio), "27_acara");
    click(cx, "03_karya");
    assert_eq!(selected(cx, &studio), "03_karya");
    cx.simulate_keystrokes("up");
    assert_eq!(selected(cx, &studio), "26_kata");
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("acara");
    assert_eq!(studio.read_with(cx, |s, cx| s.search.read(cx).value().to_string()), "acara");
    // gpui keeps the bounds of elements that are gone, so ask for the list itself
    let shown = studio.read_with(cx, |s, cx| s.visible(cx).iter().map(|e| e.id.clone()).collect::<Vec<_>>());
    assert_eq!(shown, ["27_acara"]);
}

#[gpui::test]
fn dropped_audio_becomes_the_narration(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    drop_on(cx, "pick", &[b.file("satu.mp3")]);
    assert!(b.ep("27_acara").join("input/satu.mp3").is_file(), "{}", notice(cx, &studio));
    drop_on(cx, "pick", &[b.file("dua.wav")]);
    assert!(b.ep("27_acara").join("input/dua.wav").is_file());
    assert!(b.ep("27_acara").join("input/asli/satu.mp3").is_file());
    let used = studio.read_with(cx, |s, _| s.current().unwrap().audio.iter().find(|a| a.in_use).unwrap().file.name.clone());
    assert_eq!(used, "dua.wav");
    assert!(b.root().join("luar/satu.mp3").is_file(), "the dropped file itself stays");
}

#[gpui::test]
fn a_file_dropped_on_an_episode_goes_there(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    drop_on(cx, "26_kata", &[b.file("layar.png")]);
    assert!(b.ep("26_kata").join("input/layar.png").is_file());
    assert!(!b.ep("27_acara").join("input/layar.png").exists());
    assert_eq!(selected(cx, &studio), "26_kata");
}

#[gpui::test]
fn a_file_dropped_on_the_checklist_is_named_and_ticked(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    drop_on(cx, "need-0", &[b.file("IMG_0001.png")]);
    let names = studio.read_with(cx, |s, _| s.current().unwrap().screens.iter().map(|f| f.name.clone()).collect::<Vec<_>>());
    assert_eq!(names, ["01_beranda_kamus.png"]);
    let text = fs::read_to_string(b.ep("27_acara").join("requirement.md")).unwrap();
    assert!(text.contains("- [x] **1. Beranda") && text.contains("- [ ] **2. Halaman"));
}

#[gpui::test]
fn a_pasted_image_asks_for_its_name(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    studio.update_in(cx, |s, window, cx| s.take_clip(Clip::Image(b"png".to_vec(), "png"), None, window, cx));
    cx.run_until_parked();
    assert!(studio.read_with(cx, |s, _| s.rename.is_some()));
    cx.simulate_input("beranda baru");
    cx.simulate_keystrokes("enter");
    let names = studio.read_with(cx, |s, _| s.current().unwrap().screens.iter().map(|f| f.name.clone()).collect::<Vec<_>>());
    assert_eq!(names, ["beranda_baru.png"]);
    assert_eq!(fs::read(b.ep("27_acara").join("input/beranda_baru.png")).unwrap(), b"png");
}

#[gpui::test]
fn text_is_edited_saved_and_never_overwritten_blindly(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let file = b.ep("27_acara").join("elevenlabs.txt");
    click(cx, "Naskah");
    let type_in = |cx: &mut VisualTestContext, text: &str| {
        studio.update_in(cx, |s, window, cx| s.editor.update(cx, |e, cx| e.set_value(text.to_string(), window, cx)));
        cx.run_until_parked();
    };
    type_in(cx, "Napi: baru\n");
    cx.simulate_keystrokes("cmd-s");
    assert_eq!(fs::read_to_string(&file).unwrap(), "Napi: baru\n");

    type_in(cx, "Napi: punyaku\n");
    fs::write(&file, "Napi: punya agent\n").unwrap();
    click(cx, "26_kata");
    assert_eq!(selected(cx, &studio), "27_acara", "unsaved edits keep the episode open");
    assert_eq!(fs::read_to_string(&file).unwrap(), "Napi: punya agent\n");
    click(cx, "mine");
    assert_eq!(fs::read_to_string(&file).unwrap(), "Napi: punyaku\n");

    // without edits here, the agent's version simply appears
    fs::write(&file, "Napi: lagi\n").unwrap();
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert_eq!(studio.read_with(cx, |s, cx| s.editor.read(cx).value().to_string()), "Napi: lagi\n");
}

#[gpui::test]
fn commands_run_fail_and_stop(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "Naskah");
    let key = ("27_acara".to_string(), Step::CheckScript);
    click(cx, "check");
    wait(cx, &studio, |s| s.job.is_none());
    assert_eq!(studio.read_with(cx, |s, _| s.results.get(&key).copied()), Some(true));
    assert!(studio.read_with(cx, |s, _| s.log.iter().any(|l| l.as_ref() == "PASS")));

    fs::write(b.ep("27_acara").join("gagal"), "").unwrap();
    click(cx, "check");
    wait(cx, &studio, |s| s.job.is_none());
    assert_eq!(studio.read_with(cx, |s, _| s.results.get(&key).copied()), Some(false));

    fs::remove_file(b.ep("27_acara").join("gagal")).unwrap();
    fs::write(b.ep("27_acara").join("lama"), "").unwrap();
    click(cx, "check");
    let begin = Instant::now();
    click(cx, "stop-log");
    wait(cx, &studio, |s| s.job.is_none());
    assert!(begin.elapsed() < Duration::from_secs(5));
    assert!(notice(cx, &studio).contains("dihentikan"));
}

#[gpui::test]
fn a_new_episode_appears_on_top(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "new");
    cx.simulate_input("Mode Offline");
    click(cx, "do-create");
    wait(cx, &studio, |s| s.create.is_none());
    assert_eq!(selected(cx, &studio), "28_mode_offline");
    assert!(b.ep("28_mode_offline").join("input").is_dir());
    assert!(at(cx, "28_mode_offline").y < at(cx, "27_acara").y);
}

#[gpui::test]
fn every_page_opens_and_the_published_mark_is_kept(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    for tab in ["Produksi", "Naskah", "Bahan"] {
        click(cx, tab);
    }
    cx.simulate_keystrokes("cmd-3");
    assert!(studio.read_with(cx, |s, _| s.tab == Tab::Production));
    click(cx, "published");
    assert_eq!(fs::read_to_string(b.ep("27_acara").join("metadata.json")).unwrap().trim(), "{\"status\": true}");
    click(cx, "published");
    assert_eq!(fs::read_to_string(b.ep("27_acara").join("metadata.json")).unwrap().trim(), "{\"status\": false}");
}

#[gpui::test]
fn a_stage_below_the_list_filters_it(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let shown = |cx: &mut VisualTestContext| {
        studio.read_with(cx, |s, cx| s.visible(cx).iter().map(|e| e.id.clone()).collect::<Vec<_>>())
    };
    click(cx, "only-sent");
    assert_eq!(shown(cx), ["03_karya"]);
    click(cx, "only-mic");
    assert_eq!(shown(cx), ["27_acara", "26_kata"]);
    click(cx, "only-mic");
    assert_eq!(shown(cx).len(), 3);
    let colors: HashSet<u32> = STAGES.iter().map(|s| stage_color(*s)).collect();
    assert_eq!(colors.len(), STAGES.len(), "every stage has its own colour");
}

#[gpui::test]
fn copying_shows_on_the_button_for_a_moment(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "Naskah");
    click(cx, "copy-all");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).unwrap(), "Napi: Acara\n");
    assert_eq!(studio.read_with(cx, |s, _| s.copied), Some("copy-all"));
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(studio.read_with(cx, |s, _| s.copied), None);
}

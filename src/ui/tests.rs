//! The window driven the way a person does: clicks, dropped files, keys. No real screen or clipboard is used.
use super::*;
// gpui's own `test` comes in with the glob and would expand into itself
use core::prelude::v1::test;
use std::fs;

#[path = "../../tests/common/mod.rs"]
mod common;

const NEEDS: &str = "# Requirement\n\n- [ ] **1. Beranda Kamus** (wajib, beat 2): chip terlihat jelas.\n- [ ] **2. Halaman Acara** (opsional, beat 5): boleh kosong.\n";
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
        common::stand_in(&system::venv_python(&b.root().join(".venv-video")));
        common::stand_in(&b.root().join("agent"));
        fs::create_dir_all(b.root().join("engine")).unwrap();
        fs::write(b.root().join("engine/config.py"), "").unwrap();
        fs::write(b.root().join("stream"), include_str!("../../tests/stream.jsonl")).unwrap();
        b
    }

    fn root(&self) -> PathBuf {
        common::real(self.dir.path())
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

    /// The window on the assets page, with an agent that is not real.
    fn open<'a>(&self, cx: &'a mut TestAppContext) -> (Entity<Studio>, &'a mut VisualTestContext) {
        let (studio, cx) = self.open_first(Some(self.root()), cx);
        click(cx, "tab-assets");
        (studio, cx)
    }

    fn open_first<'a>(&self, root: Option<PathBuf>, cx: &'a mut TestAppContext) -> (Entity<Studio>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_component::init(cx);
            theme::setup(cx);
            bind_keys(cx);
        });
        let settings = Settings::load(self.root().join("settings.json"));
        let program = self.root().join("agent").with_extension(std::env::consts::EXE_EXTENSION);
        let mut studio = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Studio::new(root, settings, window, cx));
            view.update(cx, |s, _| s.agent_program = Some(program));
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

/// Click something that an opening panel may still be pushing along.
fn click_at_rest(cx: &mut VisualTestContext, name: &'static str) {
    let mut last = at(cx, name);
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(30));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if std::mem::replace(&mut last, at(cx, name)) == last {
            return click(cx, name);
        }
    }
    panic!("{name} does not come to rest");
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
fn a_right_click_on_an_episode_offers_show_in_finder(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let p = at(cx, "26_kata");
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    assert!(cx.debug_bounds("show-in-finder").is_some(), "right-click opens Show in Finder");
    click(cx, "show-in-finder");
    assert!(studio.read_with(cx, |s, _| s.row_menu.is_none()), "the menu closes after the folder is shown");
    assert_eq!(selected(cx, &studio), "26_kata");
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    cx.simulate_keystrokes("escape");
    assert!(studio.read_with(cx, |s, _| s.row_menu.is_none()), "Escape closes the menu");
}

#[gpui::test]
fn the_version_is_on_the_front_of_the_sidebar(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (_studio, cx) = b.open(cx);
    let version = cx.debug_bounds("app-version").expect("the version sits in the sidebar footer without opening Settings");
    let stage = cx.debug_bounds("only-sent").expect("the stage counts sit in the footer");
    assert!((version.center().y - stage.center().y).abs() < px(8.), "the version sits in the footer beside the stage counts");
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
    cx.simulate_keystrokes("secondary-f");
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
fn capture_missing_opens_the_episode_agent(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "capture-all");
    wait(cx, &studio, |s| s.agents.get("27_acara").is_some_and(|l| !l.session.asks.is_empty()));
    assert!(studio.read_with(cx, |s, _| s.tab == Tab::Agent && s.agents["27_acara"].clue() == tr("capture.all")));
    assert_eq!(fs::read_to_string(b.ep("27_acara").join("requirement.md")).unwrap(), NEEDS);
}

#[gpui::test]
fn capture_lets_the_agent_be_chosen_first(cx: &mut TestAppContext) {
    let b = Bench::new();
    fs::write(b.root().join("stream"), include_str!("../../tests/acp.jsonl")).unwrap();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, cx| {
        s.installed = HashSet::from(["claude", "hermes"]);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("capture-agent").is_some(), "the agent is chosen before a capture starts");
    click(cx, "capture-agent");
    cx.run_until_parked();
    click(cx, "capture-agent-hermes");
    cx.run_until_parked();
    assert!(studio.read_with(cx, |s, _| !s.picking_agent && s.settings.agent.id == "hermes"));
    assert_eq!(Settings::load(b.root().join("settings.json")).agent.id, "hermes");
    click(cx, "capture-all");
    wait(cx, &studio, |s| s.agents.get("27_acara").is_some_and(|l| !l.session.asks.is_empty()));
    assert!(studio.read_with(cx, |s, _| {
        s.tab == Tab::Agent && s.agents["27_acara"].clue() == tr("capture.all") && s.agents["27_acara"].session.agent().id == "hermes"
    }));
    click(cx, "tab-assets");
    cx.run_until_parked();
    click(cx, "capture-agent");
    cx.run_until_parked();
    assert!(studio.read_with(cx, |s, _| !s.picking_agent), "a session keeps its agent");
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
    assert!(text.contains("chip terlihat jelas. Berkas: `input/01_beranda_kamus.png`."), "{text}");

    // a screen that is already here can be dragged onto an item
    let (from, to) = (at(cx, "tile-01_beranda_kamus.png"), at(cx, "need-1"));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from + point(px(20.), px(0.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    let needs = |cx: &mut VisualTestContext| studio.read_with(cx, |s, _| s.current().unwrap().needs.clone());
    assert_eq!(needs(cx)[1].links[0].name, "01_beranda_kamus.png");
    assert!(needs(cx)[1].done && needs(cx)[1].links[0].file.is_some());

    // its text opens and closes, one by one or all at once
    click(cx, "need-text-0");
    assert_eq!(studio.read_with(cx, |s, _| s.open_needs.len()), 1);
    click(cx, "open-needs");
    assert_eq!(studio.read_with(cx, |s, _| s.open_needs.len()), 2);
    click(cx, "open-needs");
    assert_eq!(studio.read_with(cx, |s, _| s.open_needs.len()), 0);

    // a file thrown away is no longer linked
    studio.update_in(cx, |s, window, cx| {
        let need = s.current().unwrap().needs[1].clone();
        s.unlink(&need, "01_beranda_kamus.png", window, cx);
    });
    assert!(!needs(cx)[1].done && needs(cx)[1].links.is_empty() && needs(cx)[0].done);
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
    click(cx, "tab-script");
    let type_in = |cx: &mut VisualTestContext, text: &str| {
        studio.update_in(cx, |s, window, cx| s.editor.update(cx, |e, cx| e.set_value(text.to_string(), window, cx)));
        cx.run_until_parked();
    };
    type_in(cx, "Napi: baru\n");
    cx.simulate_keystrokes("secondary-s");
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
    click(cx, "tab-script");
    let key = ("27_acara".to_string(), Step::CheckScript);
    click_at_rest(cx, "check");
    wait(cx, &studio, |s| s.job.is_none());
    assert_eq!(studio.read_with(cx, |s, _| s.results.get(&key).copied()), Some(true));
    assert!(studio.read_with(cx, |s, _| s.log.iter().any(|l| l.as_ref() == "PASS")));

    fs::write(b.ep("27_acara").join("gagal"), "").unwrap();
    click_at_rest(cx, "check");
    wait(cx, &studio, |s| s.job.is_none());
    assert_eq!(studio.read_with(cx, |s, _| s.results.get(&key).copied()), Some(false));

    fs::remove_file(b.ep("27_acara").join("gagal")).unwrap();
    fs::write(b.ep("27_acara").join("lama"), "").unwrap();
    click_at_rest(cx, "check");
    let begin = Instant::now();
    click_at_rest(cx, "stop-log");
    wait(cx, &studio, |s| s.job.is_none());
    assert!(begin.elapsed() < Duration::from_secs(5));
    let said = notice(cx, &studio);
    assert!(said.contains("stopped"), "{said}");
}

#[gpui::test]
fn one_clue_makes_a_new_episode(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "new");
    // "f" and the space are also shortcuts
    cx.simulate_input("follow warga");
    cx.simulate_keystrokes("space f enter");
    assert_eq!(selected(cx, &studio), "28_", "it is in the list before its folder exists");
    assert!(at(cx, "28_").y < at(cx, "27_acara").y);
    assert!(cx.debug_bounds("tab-agent").is_some());
    wait(cx, &studio, |s| s.agents["28_"].session.asks.len() == 1);
    let heard = || fs::read_to_string(b.root().join("heard")).unwrap();
    assert!(heard().contains(r#"from this clue: \"follow warga f\""#) && heard().contains("new_episode.py 28_"));
    assert_eq!(studio.read_with(cx, |s, _| s.agents["28_"].clue().to_string()), "follow warga f");
    let file = b.file("a.png");
    drop_on(cx, "28_", &[file]);
    assert_eq!(notice(cx, &studio), tr("create.wait"));

    // the agent makes the folder: same place, same session
    fs::create_dir_all(b.ep("28_ikuti_warga")).unwrap();
    fs::write(b.ep("28_ikuti_warga").join("narasi.md"), "---\njudul: \"Ikuti dulu\"\n---\n").unwrap();
    cx.executor().advance_clock(POLL * 2);
    wait(cx, &studio, |s| s.agents.contains_key("28_ikuti_warga"));
    assert_eq!(selected(cx, &studio), "28_ikuti_warga");
    assert_eq!(studio.read_with(cx, |s, _| (s.current().unwrap().title.clone(), s.agents.len(), s.episodes.len())), ("Ikuti dulu".into(), 1, 4));
    click(cx, "tab-overview");
    click(cx, "tab-agent");
    click(cx, "allow");
    wait(cx, &studio, |s| !s.agents["28_ikuti_warga"].session.busy);

    // and a change asked for later is known to be about this one
    studio.update_in(cx, |s, window, cx| s.composer.update(cx, |i, cx| i.set_value("Lebih lucu", window, cx)));
    cx.run_until_parked();
    click(cx, "send-agent");
    wait(cx, &studio, |s| s.agents["28_ikuti_warga"].session.asks.len() == 1);
    assert!(heard().contains("Lebih lucu"));
}

#[gpui::test]
fn a_session_is_still_there_after_the_app_was_closed(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
    // the same folder is opened again, as on the next start
    let root = b.root();
    studio.update_in(cx, |s, window, cx| s.open_root(Some(root), window, cx));
    let (items, first, busy) = studio.read_with(cx, |s, _| {
        let live = &s.agents["27_acara"];
        (live.session.items.len(), live.clue().to_string(), live.session.busy)
    });
    assert!(items > 2 && !busy);
    assert_eq!(first, tr("task.produce"));
    let asked = |s: &Studio| s.agents["27_acara"].session.items.iter().filter(|i| matches!(i, studio::agent::Item::Asked(_))).count();
    assert_eq!(studio.read_with(cx, |s, _| asked(s)), 1, "the long prompt of the app is not shown");
    click(cx, "new-session");
    let root = b.root();
    studio.update_in(cx, |s, window, cx| s.open_root(Some(root), window, cx));
    assert!(studio.read_with(cx, |s, _| s.agents.is_empty()));
}

#[gpui::test]
fn a_sent_message_can_be_selected(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.items.is_empty());
    assert!(cx.debug_bounds("asked-0").is_some(), "the sent message is on screen so it can be selected and copied");
}

#[gpui::test]
fn a_sent_message_keeps_its_lines(cx: &mut TestAppContext) {
    let b = Bench::new();
    let log = studio::sessions::Log::new(&b.root(), &b.root(), "27_acara");
    for text in ["satu", "satu\ndua\n  tiga", "<!--\n&\n-->"] {
        log.add(&serde_json::json!({"type": "user", "message": {"content": text}}).to_string());
    }
    let (_studio, cx) = b.open(cx);
    click(cx, "tab-agent");
    let mut height = |name| cx.debug_bounds(name).expect("the message is on screen").size.height;
    let (one, three, tags) = (height("asked-0"), height("asked-1"), height("asked-2"));
    assert!(three > one + px(30.), "three lines are higher than one: {three} and {one}");
    assert_eq!(tags, three, "a tag in the message is text");
}

#[gpui::test]
fn always_allow_stops_the_questions(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
    click(cx, "allow-always");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    let heard = fs::read_to_string(b.root().join("heard")).unwrap();
    assert!(heard.contains("\"mode\":\"auto\"") && heard.contains("\"behavior\":\"allow\""));
    assert_eq!(Settings::load(b.root().join("settings.json")).mode(), studio::agent::Mode::Auto, "also the next time");
}

#[gpui::test]
fn every_page_opens_and_the_published_mark_is_kept(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    for tab in ["tab-production", "tab-script", "tab-agent", "tab-assets", "tab-overview"] {
        click(cx, tab);
    }
    cx.simulate_keystrokes("secondary-4");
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
    click(cx, "tab-script");
    click(cx, "copy-all");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).unwrap(), "Napi: Acara\n");
    assert_eq!(studio.read_with(cx, |s, _| s.copied), Some("copy-all"));
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(studio.read_with(cx, |s, _| s.copied), None);
}

#[gpui::test]
fn a_sound_plays_pauses_and_jumps(cx: &mut TestAppContext) {
    let b = Bench::new();
    fs::write(b.ep("27_acara").join("input/sunyi.wav"), common::silence(60)).unwrap();
    let (studio, cx) = b.open(cx);
    let state = |cx: &mut VisualTestContext| {
        studio.read_with(cx, |s, _| s.player.as_ref().map(|p| (p.paused, p.time().0.round() as u32)))
    };
    click(cx, "play-sunyi.wav");
    wait(cx, &studio, |s| s.player.as_ref().is_some_and(|p| p.time().1 > 0.));
    assert_eq!(state(cx), Some((false, 0)));
    click(cx, "track");
    assert_eq!(state(cx), Some((false, 30)), "the middle of the bar is the middle of the sound");
    click(cx, "play-sunyi.wav");
    assert_eq!(state(cx), Some((true, 30)));
    click(cx, "play-sunyi.wav");
    assert_eq!(state(cx), Some((false, 30)), "it goes on where it was");
    studio.update(cx, |s, _| s.player = None);
}

#[gpui::test]
fn a_file_already_there_is_linked_by_dragging_it(cx: &mut TestAppContext) {
    let b = Bench::new();
    let input = b.ep("27_acara").join("input");
    fs::write(input.join("a.png"), "x").unwrap();
    let (studio, cx) = b.open(cx);
    let (from, to) = (at(cx, "tile-a.png"), at(cx, "need-0"));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from + point(px(12.), px(0.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    let need = studio.read_with(cx, |s, _| s.current().unwrap().needs[0].clone());
    assert!(need.done && need.links[0].file.is_some());
    let list = fs::read_to_string(b.ep("27_acara").join("requirement.md")).unwrap();
    assert!(list.contains("- [x] **1. Beranda Kamus**") && list.contains("Berkas: `input/a.png`"));
    assert_eq!(fs::read_dir(input).unwrap().count(), 1, "nothing is copied twice");
}

#[gpui::test]
fn screens_and_videos_open_in_the_window(cx: &mut TestAppContext) {
    let b = Bench::new();
    for name in ["a.png", "b.mp4"] {
        fs::write(b.ep("27_acara").join("input").join(name), "x").unwrap();
    }
    fs::create_dir_all(b.ep("27_acara").join("work")).unwrap();
    fs::write(b.ep("27_acara").join("work/SambasKu Acara v1.mp4"), "x").unwrap();
    let (studio, cx) = b.open(cx);
    let shown = |cx: &mut VisualTestContext| {
        studio.read_with(cx, |s, _| s.viewer.as_ref().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()))
    };
    click(cx, "tile-b.mp4");
    assert_eq!(shown(cx).as_deref(), Some("b.mp4"));
    cx.simulate_keystrokes("right");
    assert_eq!(shown(cx).as_deref(), Some("a.png"));
    cx.simulate_keystrokes("escape");
    assert_eq!(shown(cx), None);
    click(cx, "tab-production");
    click(cx, "result");
    assert_eq!(shown(cx).as_deref(), Some("SambasKu Acara v1.mp4"));
    cx.simulate_keystrokes("escape");
    assert_eq!(shown(cx), None);
}

#[gpui::test]
fn a_long_page_scrolls_inside_its_place(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (_studio, cx) = b.open(cx);
    cx.simulate_keystrokes("secondary-,");
    cx.simulate_resize(size(px(1080.), px(400.)));
    cx.run_until_parked();
    let before = at(cx, "send-report");
    assert!(before.y > px(400.), "below the edge at first: {before:?}");
    cx.simulate_event(ScrollWheelEvent { position: point(px(540.), px(200.)), delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))), ..Default::default() });
    cx.run_until_parked();
    let after = at(cx, "send-report");
    assert!(after.y < px(400.), "the wheel brings the end into sight: {after:?}");
}

#[gpui::test]
fn the_agent_is_followed_and_answered(cx: &mut TestAppContext) {
    use studio::agent::Item;
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let heard = || fs::read_to_string(b.root().join("heard")).unwrap_or_default();
    let session = |s: &Studio| s.agents.get("27_acara").map(|l| (l.session.busy, l.session.asks.len())).unwrap_or_default();
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| session(s) == (true, 1));
    assert!(heard().contains("Produce episode 27_acara"));
    click(cx, "26_kata");
    assert_eq!(selected(cx, &studio), "26_kata", "it goes on while another episode is open");
    click(cx, "27_acara");
    click(cx, "tool-1");
    click(cx, "allow");
    wait(cx, &studio, |s| session(s) == (false, 0));
    let last = studio.read_with(cx, |s, _| matches!(s.agents["27_acara"].session.items.last(), Some(Item::Ended { ok: true, .. })));
    assert!(last && heard().contains("\"behavior\":\"allow\""));

    // the same program hears the next message
    studio.update_in(cx, |s, window, cx| s.composer.update(cx, |i, cx| i.set_value("Lebih pendek", window, cx)));
    cx.run_until_parked();
    click(cx, "send-agent");
    wait(cx, &studio, |s| session(s) == (true, 1));
    // two messages and an answer, and once the question what it offers
    assert_eq!((heard().lines().count(), heard().matches("\"initialize\"").count()), (4, 1));
    click(cx, "stop-agent");
    wait(cx, &studio, |s| session(s) == (false, 0));
    click(cx, "new-session");
    assert!(studio.read_with(cx, |s, _| s.agents["27_acara"].session.items.is_empty()));
}

#[gpui::test]
fn an_archived_episode_is_out_of_sight_and_comes_back(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let listed = |cx: &mut VisualTestContext| studio.update(cx, |s, cx| s.visible(cx).iter().map(|e| e.id.clone()).collect::<Vec<_>>());
    click(cx, "archive");
    assert_eq!(selected(cx, &studio), "26_kata", "the next one is open");
    assert_eq!(listed(cx), ["26_kata", "03_karya"]);
    assert!(b.ep("27_acara").join("narasi.md").is_file(), "nothing moved");
    let ep = episode::load(&b.ep("27_acara")).unwrap();
    assert!(ep.archived && !ep.published);

    // a new window does not open on it, and it still counts for the next number
    let root = b.root();
    studio.update_in(cx, |s, window, cx| s.open_root(Some(root), window, cx));
    cx.run_until_parked();
    assert_eq!(selected(cx, &studio), "26_kata");
    click(cx, "archived");
    assert_eq!(listed(cx), ["27_acara"]);
    click(cx, "27_acara");
    click(cx, "archive");
    assert_eq!(listed(cx).len(), 3, "the empty archive is closed");
    assert_eq!(fs::read_to_string(b.ep("27_acara").join("metadata.json")).unwrap(), "{\"status\": false}\n");
}

#[gpui::test]
fn a_deleted_episode_goes_to_the_trash_with_its_session(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| s.trash = |p| if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) });
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents.get("27_acara").is_some_and(|l| !l.session.asks.is_empty()));
    click(cx, "delete");
    assert_eq!(notice(cx, &studio), tr("episode.busy"));
    click(cx, "stop-agent");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    let log = studio.read_with(cx, |s, _| s.agents["27_acara"].log.file().to_path_buf());
    assert!(log.is_file());

    click(cx, "delete");
    click(cx, "cancel-delete");
    assert!(b.ep("27_acara").is_dir());
    click(cx, "delete");
    click(cx, "do-delete");
    assert!(!b.ep("27_acara").exists() && !log.exists());
    assert_eq!(selected(cx, &studio), "26_kata");
    let root = b.root();
    studio.update_in(cx, |s, window, cx| s.take(episode::load_all(&root), window, cx));
    assert!(studio.read_with(cx, |s, _| s.episodes.len() == 2 && s.agents.is_empty()));
}

#[gpui::test]
fn a_new_episode_that_failed_can_be_deleted(cx: &mut TestAppContext) {
    let b = Bench::new();
    fs::write(b.root().join("stream"), "").unwrap();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| s.trash = |p| fs::remove_file(p));
    click(cx, "new");
    studio.update_in(cx, |s, window, cx| s.create.as_ref().unwrap().clue.update(cx, |i, cx| i.set_value("Coba", window, cx)));
    cx.run_until_parked();
    click(cx, "do-create");
    wait(cx, &studio, |s| s.agents.get("28_").is_some_and(|l| !l.session.busy));
    click(cx, "delete");
    click(cx, "do-delete");
    assert_eq!(selected(cx, &studio), "27_acara");
    assert!(studio.read_with(cx, |s, _| s.episodes.len() == 3 && s.agents.is_empty()));
}

#[gpui::test]
fn enter_sends_and_shift_enter_begins_a_line(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    click(cx, "tab-agent");
    let height = |cx: &mut VisualTestContext| cx.debug_bounds("composer").unwrap().size.height;
    let one = height(cx);
    studio.update_in(cx, |s, window, cx| s.composer.update(cx, |i, cx| i.focus(window, cx)));
    cx.simulate_input("satu");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("dua");
    cx.run_until_parked();
    assert_eq!(studio.read_with(cx, |s, cx| s.composer.read(cx).value().to_string()), "satu\ndua");
    assert!(height(cx) > one);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let asked = studio.read_with(cx, |s, _| s.agents["27_acara"].session.asked.clone());
    assert_eq!(asked, [("satu\ndua".to_string(), "satu\ndua".to_string())]);
    assert_eq!(height(cx), one, "empty and small again");
    // a long line goes on below instead of out of sight
    studio.update_in(cx, |s, window, cx| s.composer.update(cx, |i, cx| i.set_value("kata ".repeat(120), window, cx)));
    cx.run_until_parked();
    assert!(height(cx) > one * 2.);
}

#[gpui::test]
fn without_content_the_app_asks_for_the_folder(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open_first(None, cx);
    assert!(cx.debug_bounds("choose-content").is_some() && cx.debug_bounds("copy-clone").is_some());
    cx.simulate_keystrokes("escape");
    assert!(studio.read_with(cx, |s, _| s.prefs.is_some()), "there is nothing behind it to go back to");
    let wrong = b.root().join("videos");
    studio.update_in(cx, |s, window, cx| s.use_content(wrong, window, cx));
    assert_eq!(notice(cx, &studio), tr("settings.not_content"));
    let root = b.root();
    studio.update_in(cx, |s, window, cx| s.use_content(root, window, cx));
    cx.run_until_parked();
    assert_eq!(selected(cx, &studio), "27_acara");
    assert_eq!(Settings::load(b.root().join("settings.json")).content, Some(b.root()));
    cx.simulate_keystrokes("secondary-,");
    assert!(studio.read_with(cx, |s, _| s.prefs.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(studio.read_with(cx, |s, _| s.prefs.is_none()));
}

#[gpui::test]
fn push_shows_and_sends_the_open_episode(cx: &mut TestAppContext) {
    let b = Bench::new();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").arg("-C").arg(b.root()).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?} {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let hub = tempfile::tempdir().unwrap();
    git(&["init", "--quiet", "--bare", "--initial-branch=main", hub.path().to_str().unwrap()]);
    git(&["init", "--quiet", "--initial-branch=main"]);
    for (k, v) in [("user.name", "Tes"), ("user.email", "tes@example.com"), ("commit.gpgsign", "false")] {
        git(&["config", k, v]);
    }
    git(&["remote", "add", "origin", hub.path().to_str().unwrap()]);
    git(&["add", "."]);
    git(&["commit", "--quiet", "-m", "Start"]);
    git(&["push", "--quiet", "-u", "origin", "main"]);
    for id in ["26_kata", "27_acara"] {
        fs::write(b.ep(id).join("caption.txt"), "Baru\n").unwrap();
    }
    // where an agent writes messages; outside of the content when it is not a test
    let folder = b.root().join("commit");
    fs::create_dir(&folder).unwrap();
    fs::copy(b.root().join("stream"), folder.join("stream")).unwrap();
    fs::write(b.root().join(".git/info/exclude"), "commit/\n").unwrap();
    let (studio, cx) = b.open(cx);
    wait(cx, &studio, |s| s.git.as_ref().is_some_and(|g| g.changes.len() == 2));
    click(cx, "push");
    let chosen = |cx: &mut VisualTestContext| studio.read_with(cx, |s, _| s.send.as_ref().map(|d| d.chosen.clone()));
    assert_eq!(chosen(cx), Some(HashSet::from(["27_acara".to_string()])), "other changes may be someone else's");
    click(cx, "group-26_kata");
    assert_eq!(chosen(cx).unwrap().len(), 2);
    click(cx, "tick-all");
    assert_eq!(chosen(cx).unwrap().len(), 0, "all were ticked");
    click(cx, "tick-all");
    assert_eq!(chosen(cx).unwrap().len(), 2);
    click(cx, "summary");
    let written = |s: &Studio| s.send.as_ref().is_some_and(|d| d.writing.is_none());
    wait(cx, &studio, written);
    // this agent wants to do more, so the files are listed instead
    assert!(notice(cx, &studio).contains(tr("sync.asked")));
    let message = studio.read_with(cx, |s, _| s.send.as_ref().unwrap().message.clone());
    assert!(message.read_with(cx, |i, _| i.value().contains("26_kata")));

    let stream = [
        r#"{"jsonrpc":"2.0","id": 1,"result":{"agentCapabilities":{}}}"#,
        r#"{"jsonrpc":"2.0","id": 2,"result":{"sessionId":"c"}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"c","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"```\nAdd two captions\n\nBoth say Baru.\n```"}}}}"#,
        r#"{"jsonrpc":"2.0","id": 3,"result":{"stopReason":"end_turn"}}"#,
    ];
    fs::write(folder.join("stream"), stream.join("\n")).unwrap();
    studio.update(cx, |s, _| s.settings.agent = studio::agent::by_id("hermes"));
    click(cx, "summary");
    wait(cx, &studio, written);
    assert_eq!(message.read_with(cx, |i, _| i.value()).as_str(), "Add two captions\n\nBoth say Baru.");
    let heard = fs::read_to_string(folder.join("heard")).unwrap();
    assert!(heard.contains("- videos/26_kata/caption.txt (new)") && heard.contains("- Start") && heard.contains("caption.txt\\nBaru"));
    click(cx, "group-26_kata");
    assert_eq!(message.read_with(cx, |i, _| i.value()).as_str(), "", "it was about both");
    click(cx, "group-26_kata");
    fs::remove_file(folder.join("stream")).unwrap();
    studio.update(cx, |s, _| s.settings.agent = studio::agent::by_id("claude"));

    message.update_in(cx, |i, window, cx| i.set_value("Custom", window, cx));
    click(cx, "group-26_kata");
    assert_eq!(message.read_with(cx, |i, _| i.value()).as_str(), "Custom");
    click(cx, "tick-all");
    click(cx, "group-26_kata");
    message.update_in(cx, |i, window, cx| i.set_value("", window, cx));
    cx.run_until_parked();
    // an agent that is at work keeps nobody from a commit or a push
    studio.update(cx, |s, cx| {
        s.new_live("27_acara");
        s.agents.get_mut("27_acara").unwrap().session.busy = true;
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "do-commit");
    wait(cx, &studio, |s| s.syncing.is_none() && s.git.as_ref().is_some_and(|g| g.ahead == 1));
    assert_eq!(notice(cx, &studio), tr("sync.committed"));
    assert_eq!(git(&["log", "-1", "--format=%s", "origin/main"]), "Start");
    click(cx, "push");
    click(cx, "do-send");
    wait(cx, &studio, |s| s.syncing.is_none() && s.git.as_ref().is_some_and(|g| g.changes.len() == 1));
    assert_eq!(notice(cx, &studio), tr("sync.sent"));
    let sent = git(&["log", "-1", "--name-only", "--format=%s", "origin/main"]);
    assert_eq!(sent, "Update 27_acara\n\nvideos/27_acara/caption.txt");
}

fn write_to_agent(cx: &mut VisualTestContext, studio: &Entity<Studio>, text: &str) {
    studio.update_in(cx, |s, window, cx| s.composer.update(cx, |i, cx| i.set_value(text.to_string(), window, cx)));
    cx.run_until_parked();
    click(cx, "send-agent");
}

/// The disk is read again after a while.
fn later(cx: &mut VisualTestContext, studio: &Entity<Studio>, done: impl Fn(&Studio) -> bool) {
    std::thread::sleep(Duration::from_millis(20));
    cx.executor().advance_clock(POLL * 2);
    wait(cx, studio, done);
}

#[gpui::test]
fn the_library_takes_feedback_and_files_for_all_episodes(cx: &mut TestAppContext) {
    let b = Bench::new();
    fs::create_dir_all(b.root().join("skill")).unwrap();
    fs::write(b.root().join("skill/audio.md"), "# Suara\n\nMusik pelan.\n").unwrap();
    let (studio, cx) = b.open(cx);
    click(cx, "library");
    wait(cx, &studio, |s| s.shelf.all.guides.len() == 1);
    click(cx, "skill/audio.md");
    assert!(studio.read_with(cx, |s, _| s.shelf.reading.as_ref().is_some_and(|(_, t)| t.contains("Musik pelan"))));
    drop_on(cx, "library", &[b.file("lagu.mp3"), b.file("sheet.png")]);
    wait(cx, &studio, |s| s.shelf.given.len() == 2);
    write_to_agent(cx, &studio, "Musiknya lebih pelan lagi");
    wait(cx, &studio, |s| s.agents["library"].session.asks.len() == 1);
    let heard = fs::read_to_string(b.root().join("heard")).unwrap();
    for part in ["Musiknya lebih pelan lagi", "skill/audio.md open", "work/inbox/lagu.mp3", "work/inbox/sheet.png"] {
        assert!(heard.contains(part), "{part}: {heard}");
    }
    assert!(studio.read_with(cx, |s, _| s.shelf.given.is_empty() && s.shelf.reading.is_none()), "the work is shown now");

    // it goes on while an episode is open, and that one is not touched
    click(cx, "27_acara");
    assert!(studio.read_with(cx, |s, _| s.tab == Tab::Assets && s.current().unwrap().audio.is_empty()));
    click(cx, "library");
    click(cx, "allow");
    wait(cx, &studio, |s| !s.agents["library"].session.busy);
    later(cx, &studio, |s| !s.played.is_empty());
    assert_eq!(studio.read_with(cx, |s, _| s.played.clone()), [Chime::Revision]);
}

#[gpui::test]
fn a_guide_is_edited_in_the_library(cx: &mut TestAppContext) {
    let b = Bench::new();
    let skill = b.root().join("SKILL.md");
    let head = "---\nname: video\n---\n";
    fs::write(&skill, format!("{head}# Inti\n\nSatu.\n")).unwrap();
    fs::write(b.root().join("AGENTS.md"), "# Aturan\n").unwrap();
    let (studio, cx) = b.open(cx);
    let read = || fs::read_to_string(&skill).unwrap();
    let shown = |cx: &mut VisualTestContext| studio.read_with(cx, |s, cx| s.editor.read(cx).value().to_string());
    let kind = |cx: &mut VisualTestContext, text: &str| {
        studio.update_in(cx, |s, window, cx| s.editor.update(cx, |e, cx| e.set_value(text.to_string(), window, cx)));
        cx.run_until_parked();
    };
    click(cx, "library");
    wait(cx, &studio, |s| s.shelf.all.guides.len() == 2);
    click(cx, "SKILL.md");
    click(cx, "edit-guide");
    // all of it, also what the reader leaves out
    assert_eq!(shown(cx), read());
    kind(cx, &format!("{head}# Inti\n\nDua.\n"));
    click(cx, "save-guide");
    assert_eq!(read(), format!("{head}# Inti\n\nDua.\n"));

    // another guide: what was typed is kept first
    kind(cx, &format!("{head}Tiga.\n"));
    click(cx, "AGENTS.md");
    assert_eq!(read(), format!("{head}Tiga.\n"));
    assert!(studio.read_with(cx, |s, _| !s.shelf.editing && s.opened.is_none()));

    // an agent changed it meanwhile: nothing is lost on either side, and the message waits
    click(cx, "SKILL.md");
    click(cx, "edit-guide");
    kind(cx, "punyaku\n");
    fs::write(&skill, "punya agent\n").unwrap();
    click(cx, "done-guide");
    assert!(studio.read_with(cx, |s, _| s.shelf.editing && s.opened.as_ref().unwrap().conflict));
    click(cx, "27_acara");
    assert_eq!(selected(cx, &studio), "library");
    write_to_agent(cx, &studio, "Tambah satu aturan");
    assert_eq!(studio.read_with(cx, |s, cx| (s.composer.read(cx).value().to_string(), s.agents.len())), ("Tambah satu aturan".into(), 0));
    assert_eq!(read(), "punya agent\n");
    click(cx, "mine");
    assert_eq!(read(), "punyaku\n");
    click(cx, "done-guide");
    assert!(studio.read_with(cx, |s, _| s.shelf.reading.as_ref().is_some_and(|(_, t)| t.contains("punyaku")) && !s.shelf.editing));

    // the script of an episode is in the editor again afterwards
    click(cx, "27_acara");
    assert!(studio.read_with(cx, |s, _| s.opened.as_ref().unwrap().path.starts_with(b.ep("27_acara"))));

    // in a workspace only its own rules can be changed
    let main = tempfile::tempdir().unwrap();
    for dir in ["videos", "engine"] {
        fs::create_dir(main.path().join(dir)).unwrap();
    }
    fs::write(main.path().join("engine/config.py"), "").unwrap();
    studio.update(cx, |s, _| s.settings.content = Some(main.path().into()));
    assert!(studio.read_with(cx, |s, _| s.main_of().is_some()));
    click(cx, "library");
    studio.update_in(cx, |s, window, cx| {
        let guide = s.shelf.all.guides.iter().find(|g| g.name == "SKILL.md").cloned();
        s.show_guide(guide, true, window, cx);
        assert!(s.shelf.reading.is_some() && !s.shelf.editing && s.opened.is_none(), "it is only read");
    });
    click(cx, "AGENTS.md");
    click(cx, "edit-guide");
    assert!(studio.read_with(cx, |s, _| s.shelf.editing));
}

#[gpui::test]
fn finished_work_is_heard(cx: &mut TestAppContext) {
    let b = Bench::new();
    fs::write(b.ep("27_acara").join("elevenlabs.txt"), "").unwrap();
    let (studio, cx) = b.open(cx);
    let played = |cx: &mut VisualTestContext| studio.update(cx, |s, _| std::mem::take(&mut s.played));
    // the agent writes this file once it is allowed to
    let round = |cx: &mut VisualTestContext, file: &str, text: &str| {
        fs::write(b.root().join("todo"), format!("videos/27_acara/{file}\n{text}")).unwrap();
        write_to_agent(cx, &studio, "Kerjakan");
        wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
        click(cx, "allow");
        wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
        later(cx, &studio, |s| s.agents["27_acara"].ended.is_none());
        played(cx)
    };
    click(cx, "tab-agent");
    assert_eq!(round(cx, "elevenlabs.txt", "Napi: halo\n"), [Chime::Narration], "the first script");
    assert_eq!(round(cx, "elevenlabs.txt", "Napi: hai\n"), [Chime::Revision]);
    assert_eq!(round(cx, "lain.txt", "x"), [], "an answer without a result makes no sound");
    fs::create_dir_all(b.ep("27_acara").join("work")).unwrap();
    assert_eq!(round(cx, "work/SambasKu Acara v1.mp4", "x"), [Chime::Render]);
}

#[gpui::test]
fn a_failed_step_can_be_reported(cx: &mut TestAppContext) {
    let b = Bench::new();
    fs::write(b.ep("27_acara").join("gagal"), "").unwrap();
    let (studio, cx) = b.open(cx);
    click(cx, "tab-script");
    click(cx, "check");
    wait(cx, &studio, |s| s.job.is_none() && !s.log.is_empty());
    assert!(studio.read_with(cx, |s, _| s.notice.as_ref().is_some_and(|n| n.bad && n.report)));
    click(cx, "notice-report");
    assert!(cx.opened_url().unwrap().starts_with("mailto:mail@sambasku.com?subject="));
    // what is in it, tests/report.rs knows: here other tests write into the same memory
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.contains("page: ") && copied.contains("== Error"));
    assert_eq!(notice(cx, &studio), fill("report.opened", &[("mail", report::MAIL)]));
}

#[gpui::test]
fn signing_in_starts_from_the_error_it_ended_with(cx: &mut TestAppContext) {
    use studio::agent::by_id;
    let b = Bench::new();
    let refused = [
        r#"{"jsonrpc":"2.0","id": 1,"result":{"agentCapabilities":{}}}"#,
        r#"{"jsonrpc":"2.0","id": 2,"error":{"code":-32602,"message":"Invalid params"}}"#,
    ];
    fs::write(b.root().join("stream"), refused.join("\n")).unwrap();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| s.settings.agent = by_id("cursor"));
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents["27_acara"].session.items.len() > 1 && !s.agents["27_acara"].session.busy);
    click(cx, "sign-in");
    wait(cx, &studio, |s| s.signing.is_none());
    assert_eq!(notice(cx, &studio), fill("agent.sign_in.done", &[("agent", "Cursor")]));
    studio.read_with(cx, |s, _| assert!(s.agents["27_acara"].run.is_none(), "the next message starts it afresh"));
}

#[gpui::test]
fn a_failed_turn_is_tried_again_or_given_to_another_agent(cx: &mut TestAppContext) {
    use studio::agent::by_id;
    let b = Bench::new();
    let answers = [
        r#"{"jsonrpc":"2.0","id": 1,"result":{"agentCapabilities":{}}}"#,
        r#"{"jsonrpc":"2.0","id": 2,"error":{"code":-32603,"message":"Connection error."}}"#,
    ];
    fs::write(b.root().join("stream"), answers.join("\n")).unwrap();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| {
        s.settings.agent = by_id("hermes");
        // the other one is looked up on this computer; any name will do as long as it is in the list
        s.installed = HashSet::from(["hermes", "claude"]);
    });
    click(cx, "tab-agent");
    click(cx, "task-produce");
    let ends = |s: &Studio| s.agents["27_acara"].session.items.iter().filter(|i| matches!(i, studio::agent::Item::Ended { ok: false, .. })).count();
    wait(cx, &studio, |s| ends(s) == 1);
    click(cx, "retry");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asked.len() == 2);
    studio.read_with(cx, |s, _| {
        let asked = &s.agents["27_acara"].session.asked;
        assert!(asked[0] == asked[1] && asked[0].0 == tr("task.produce") && asked[0].1.contains("Produce episode 27_acara"));
    });

    // after a restart it still knows what it had said
    let root = b.root();
    studio.update_in(cx, |s, window, cx| {
        s.agents.clear();
        s.open_root(Some(root), window, cx);
        assert!(s.agents["27_acara"].session.asked[1].1.contains("Produce episode 27_acara"));
        s.settings.agent = by_id("claude");
    });
    cx.run_until_parked();
    click(cx, "tab-agent");
    click(cx, "retry-claude");
    studio.read_with(cx, |s, _| {
        let session = &s.agents["27_acara"].session;
        assert_eq!((session.agent().id, session.asked.len()), ("claude", 3), "it goes on in the same session");
    });
}

#[gpui::test]
fn the_model_and_the_effort_are_kept_for_the_agent(cx: &mut TestAppContext) {
    use studio::agent::by_id;
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let level = |v: &str| serde_json::json!({"value": v, "name": v});
    let options = serde_json::json!([
        {"id": "model", "currentValue": "m0", "options": (0..30).map(|i| level(&format!("m{i}"))).collect::<Vec<_>>()},
        {"id": "effort", "category": "thought_level", "currentValue": "low", "options": [level("low"), level("high")]},
    ]);
    let menu = studio::models::Menu::of_session(&serde_json::json!({ "configOptions": options }));
    studio.update(cx, |s, _| drop(s.menus.insert("claude", menu)));
    click(cx, "tab-agent");
    click(cx, "choose-model");
    cx.run_until_parked();
    studio.update_in(cx, |s, window, cx| {
        let find = s.choosing.as_ref().unwrap().find.clone();
        find.update(cx, |i, cx| i.set_value("M27", window, cx));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-2").is_none(), "only what was looked for, under the default");
    click(cx, "model-1");
    click(cx, "effort-2");
    let settings = Settings::load(b.root().join("settings.json"));
    let pick = settings.pick_of(by_id("claude"));
    assert_eq!((pick.model.as_deref(), pick.effort.as_deref()), (Some("m27"), Some("high")));
    assert_eq!(settings.pick_of(by_id("hermes")), Default::default());
    click(cx, "effort-0");
    cx.simulate_keystrokes("escape");
    assert!(studio.read_with(cx, |s, _| s.choosing.is_none()));
    assert_eq!(Settings::load(b.root().join("settings.json")).pick_of(by_id("claude")).effort, None);
}

#[gpui::test]
fn another_agent_is_followed_and_keeps_its_session(cx: &mut TestAppContext) {
    use studio::agent::{Item, by_id};
    let b = Bench::new();
    fs::write(b.root().join("stream"), include_str!("../../tests/acp.jsonl")).unwrap();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| s.settings.agent = by_id("hermes"));
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
    let heard = || fs::read_to_string(b.root().join("heard")).unwrap();
    assert!(heard().contains("Produce episode 27_acara") && heard().contains("session/new"));
    click(cx, "allow");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    assert!(heard().contains("\"optionId\":\"allow_once\""));
    studio.read_with(cx, |s, _| {
        assert!(matches!(s.agents["27_acara"].session.items.last(), Some(Item::Ended { ok: true, .. })));
    });

    // the choice is for new sessions, also after a restart
    let root = b.root();
    studio.update_in(cx, |s, window, cx| {
        s.settings.agent = by_id("claude");
        s.open_root(Some(root), window, cx);
        assert_eq!((s.agent_here().id, s.agents["27_acara"].session.id.as_deref()), ("hermes", Some("session-h")));
    });
    click(cx, "26_kata");
    assert_eq!(studio.read_with(cx, |s, _| s.agent_here().id), "claude");
}

#[gpui::test]
fn the_mobile_app_is_found_beside_the_content_or_chosen(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    cx.simulate_keystrokes("secondary-,");
    assert!(cx.debug_bounds("choose-mobile").is_some());
    studio.update_in(cx, |s, window, cx| s.use_mobile(b.root().join("videos"), window, cx));
    assert_eq!(notice(cx, &studio), tr("settings.not_mobile"));
    let app = b.root().join("aplikasi");
    fs::create_dir_all(app.join("lib")).unwrap();
    fs::write(app.join("pubspec.yaml"), "").unwrap();
    studio.update_in(cx, |s, window, cx| s.use_mobile(app.clone(), window, cx));
    assert_eq!(Settings::load(b.root().join("settings.json")).mobile, Some(app));
}

#[gpui::test]
fn a_new_version_shows_a_button_until_it_is_installed(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    assert!(cx.debug_bounds("update").is_none(), "nothing to do, nothing to see");
    let files = ["macos.zip", "windows-x86_64.zip", "linux-x86_64.tar.gz", "linux-aarch64.tar.gz"].map(|end| {
        let name = format!("SambasKu-Studio-9.9.9-{end}");
        let url = format!("https://github.com/sambasku/studio/releases/download/v9.9.9/{name}");
        serde_json::json!({ "name": name, "size": 100, "digest": format!("sha256:{}", "0".repeat(64)), "browser_download_url": url })
    });
    let release = studio::update::read(&serde_json::json!({ "tag_name": "v9.9.9", "assets": files })).unwrap();
    studio.update(cx, |s, cx| {
        s.update = Update::New(release);
        cx.notify();
    });
    cx.run_until_parked();
    // a build of our own never replaces itself
    click(cx, "update");
    assert_eq!(cx.opened_url().as_deref(), Some(studio::update::PAGE));
    studio.update(cx, |s, cx| {
        assert!(matches!(s.update, Update::New(_)));
        s.update = Update::Installed("9.9.9".into());
        s.syncing = Some((sync::Way::Pull, Instant::now()));
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "update");
    studio.read_with(cx, |s, _| assert!(s.notice.as_ref().unwrap().bad, "not while something is running"));
    cx.simulate_keystrokes("secondary-,");
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-here").is_some() && cx.debug_bounds("check-update").is_none());
}

#[gpui::test]
fn episodes_are_sorted_under_a_category(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let listed = |cx: &mut VisualTestContext| studio.update(cx, |s, cx| s.visible(cx).iter().map(|e| e.id.clone()).collect::<Vec<_>>());
    let saved = |id: &str| episode::load(&b.ep(id)).unwrap().category;
    click(cx, "category");
    cx.simulate_input("  Budaya   Sambas ");
    cx.simulate_keystrokes("enter");
    assert_eq!(saved("27_acara").as_deref(), Some("Budaya Sambas"));
    // the same word in other letters is the same category
    click(cx, "26_kata");
    click(cx, "category");
    cx.simulate_input("budaya sambas");
    click(cx, "save-category");
    assert_eq!(saved("26_kata").as_deref(), Some("Budaya Sambas"));

    click(cx, "category-Budaya Sambas");
    assert_eq!(listed(cx), ["27_acara", "26_kata"]);
    click(cx, "category");
    click(cx, "no-category");
    assert_eq!(listed(cx), ["27_acara"]);
    assert_eq!(fs::read_to_string(b.ep("26_kata").join("metadata.json")).unwrap(), "{\"status\": false}\n");
    click(cx, "category-Budaya Sambas");
    assert_eq!(listed(cx).len(), 3);
}

#[gpui::test]
fn a_workspace_has_its_own_episodes(cx: &mut TestAppContext) {
    let b = Bench::new();
    let other = tempfile::tempdir().unwrap();
    let parent = common::real(other.path());
    let (studio, cx) = b.open(cx);
    let main = b.root();
    studio.update(cx, |s, _| s.settings.content = Some(main.clone()));
    click(cx, "workspace");
    studio.update(cx, |s, cx| {
        s.spaces.as_mut().unwrap().parent = parent.clone();
        cx.notify();
    });
    studio.update_in(cx, |s, window, cx| s.spaces.as_ref().unwrap().name.update(cx, |i, cx| i.set_value("Kelas Sambas", window, cx)));
    cx.run_until_parked();
    click(cx, "make-space");
    let ws = parent.join("kelas_sambas");
    studio.read_with(cx, |s, _| assert_eq!((s.root.as_ref(), s.episodes.len(), s.main_of()), (Some(&ws), 0, Some(main.clone()))));
    assert_eq!(notice(cx, &studio), fill("workspace.opened", &[("name", "Kelas Sambas")]));
    assert!(ws.join("engine/config.py").is_file());
    fs::copy(main.join("stream"), ws.join("stream")).unwrap();

    // the first episode there is number one, and it is made there
    click(cx, "first-episode");
    cx.simulate_input("sapaan pagi");
    click(cx, "do-create");
    assert_eq!(selected(cx, &studio), "01_");
    wait(cx, &studio, |s| s.agents.get("01_").is_some_and(|l| !l.session.asks.is_empty()));
    click(cx, "workspace");
    click(cx, "space-0");
    assert_eq!(notice(cx, &studio), tr("settings.busy"), "the agent still works");
    cx.simulate_keystrokes("escape");
    click(cx, "stop-agent");
    wait(cx, &studio, |s| !s.agents["01_"].session.busy);

    // and the main content is as it was
    click(cx, "workspace");
    click(cx, "space-0");
    assert_eq!(studio.read_with(cx, |s, _| (s.root.clone(), s.episodes.len())), (Some(main), 3));
    assert_eq!(studio.read_with(cx, |s, _| s.settings.workspaces.clone()), [ws]);
}

#[gpui::test]
fn an_agent_that_only_answers_the_clue_is_told_to_make_the_episode(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let idle = |s: &Studio| s.agents.get("28_").is_some_and(|l| !l.session.busy);
    let allow = |cx: &mut VisualTestContext| {
        wait(cx, &studio, |s| s.agents.get("28_").is_some_and(|l| !l.session.asks.is_empty()));
        click(cx, "allow");
        wait(cx, &studio, idle);
    };
    click(cx, "new");
    cx.simulate_input("wilayah");
    click(cx, "do-create");
    allow(cx);
    // it ended well, and there is no folder
    click(cx, "make-episode");
    allow(cx);
    let task = |cx: &mut VisualTestContext| studio.read_with(cx, |s, _| s.agents["28_"].session.asked.last().unwrap().clone());
    let whole = task(cx);
    assert!(whole.0 == "wilayah" && whole.1.starts_with("Make a new episode from this clue: \"wilayah\"") && whole.1.contains("28_short_name"));

    // Studio 0.0.1 had written down the clue alone
    studio.update_in(cx, |s, window, cx| {
        s.agents.get_mut("28_").unwrap().session.asked.iter_mut().for_each(|a| a.1 = a.0.clone());
        s.retry(Some(studio::agent::by_id("claude")), window, cx);
    });
    assert_eq!(task(cx), whole);
}

#[gpui::test]
fn the_questions_of_an_agent_are_answered_in_the_window(cx: &mut TestAppContext) {
    let b = Bench::new();
    let option = |v: &str| serde_json::json!({"const": v, "title": v});
    let fields = serde_json::json!({
        "q0": {"type": "string", "description": "Colour?", "oneOf": [option("Red"), option("Blue")]},
        "q0_custom": {"type": "string"},
        "q1": {"type": "array", "description": "Fruits?", "items": {"anyOf": [option("Apple"), option("Pear")]}},
    });
    let schema = serde_json::json!({"type": "object", "properties": fields, "required": ["q1"]});
    let ask = |id: u8| format!(r#"{{"jsonrpc":"2.0","id": {id},"method":"elicitation/create","params":{{"message":"x","requestedSchema":{schema}}}}}"#);
    let stream = [
        r#"{"jsonrpc":"2.0","id": 1,"result":{"agentCapabilities":{}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id": 2,"result":{"sessionId":"s"}}"#.into(),
        ask(50),
        ask(51),
        r#"{"jsonrpc":"2.0","id": 3,"result":{"stopReason":"end_turn"}}"#.into(),
    ];
    fs::write(b.root().join("stream"), stream.join("\n")).unwrap();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| s.settings.agent = studio::agent::by_id("opencode"));
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
    let heard = || fs::read_to_string(b.root().join("heard")).unwrap();
    let before = heard().lines().count();
    click(cx, "option-0-0");
    click(cx, "reply");
    assert_eq!(heard().lines().count(), before, "one answer is still missing");
    click(cx, "option-1-0");
    click(cx, "option-1-1");
    click(cx, "own-0");
    cx.simulate_input("green");
    click(cx, "reply");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1 && heard().lines().count() > before);
    assert!(heard().lines().last().unwrap().contains(r#"{"q0_custom":"green","q1":["Apple","Pear"]}"#), "{}", heard());

    // the next one begins empty
    click(cx, "option-1-1");
    click(cx, "reply");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    assert!(heard().lines().last().unwrap().contains(r#""content":{"q1":["Pear"]}"#), "{}", heard());
}

#[gpui::test]
fn the_agent_that_worked_on_an_episode_is_written_down(cx: &mut TestAppContext) {
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    let list = || studio::crew::load(&b.ep("27_acara"));
    let round = |cx: &mut VisualTestContext, file: &str| {
        fs::write(b.root().join("todo"), format!("{file}\nx")).unwrap();
        wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
        click(cx, "allow");
        wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
        later(cx, &studio, |s| s.unwritten().is_empty());
    };
    click(cx, "tab-agent");
    assert!(cx.debug_bounds("crew-26_kata").is_none());
    click(cx, "task-produce");
    round(cx, "videos/27_acara/work.txt");
    let first = list();
    assert_eq!((first.len(), first[0].agent.as_str(), first[0].task.as_str()), (1, "claude", "produce"));
    assert!(!first[0].model.is_empty());

    // an answer that changes nothing is no work on the episode
    write_to_agent(cx, &studio, "Apa isinya?");
    round(cx, "elsewhere.txt");
    assert_eq!(list().len(), 1);

    // it stays when the session goes
    click(cx, "new-session");
    later(cx, &studio, |s| s.current().is_some_and(|e| e.stints.len() == 1));
    assert!(cx.debug_bounds("crew-27_acara").is_some());
    studio.read_with(cx, |s, _| {
        assert!(!s.agents["27_acara"].session.has_agent());
        assert_eq!(s.crew_of(s.current().unwrap()), ["claude"]);
    });
    assert_eq!(list().len(), 1);
}

#[gpui::test]
fn another_agent_goes_on_with_the_work(cx: &mut TestAppContext) {
    use studio::agent::Item;
    let b = Bench::new();
    let (studio, cx) = b.open(cx);
    studio.update(cx, |s, _| s.installed = HashSet::from(["claude", "hermes"]));
    fs::write(b.root().join("todo"), "videos/27_acara/work.txt\nx").unwrap();
    click(cx, "tab-agent");
    click(cx, "task-produce");
    wait(cx, &studio, |s| s.agents["27_acara"].session.asks.len() == 1);
    click(cx, "allow");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    later(cx, &studio, |s| s.unwritten().is_empty());

    let answers = [
        r#"{"jsonrpc":"2.0","id": 1,"result":{"agentCapabilities":{}}}"#,
        r#"{"jsonrpc":"2.0","id": 2,"result":{"sessionId":"new"}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"new","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Lanjut"}}}}"#,
        r#"{"jsonrpc":"2.0","id": 3,"result":{"stopReason":"end_turn"}}"#,
        r#"{"jsonrpc":"2.0","id": 4,"result":{"stopReason":"end_turn"}}"#,
    ];
    fs::write(b.root().join("stream"), answers.join("\n")).unwrap();
    fs::remove_file(b.root().join("heard")).unwrap();
    click(cx, "switch-agent");
    click(cx, "hermes");
    let session = |cx: &mut VisualTestContext, f: &dyn Fn(&studio::agent::Session) -> bool| studio.read_with(cx, |s, _| f(&s.agents["27_acara"].session));
    assert!(session(cx, &|s| s.agent().id == "hermes" && s.id.is_none() && matches!(s.items.last(), Some(Item::Handed(n)) if n == "Hermes")));
    write_to_agent(cx, &studio, "Teruskan");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    let heard = || fs::read_to_string(b.root().join("heard")).unwrap();
    let first = heard();
    assert!(!first.contains("session/resume"), "the session of the other one is not its own");
    for part in ["Another agent worked on this", "- Produce", "hasil.txt", "What the user wants from you:\\n\\nTeruskan"] {
        assert!(first.contains(part), "{part} is missing in {first}");
    }
    // it knows by now
    write_to_agent(cx, &studio, "Lagi");
    wait(cx, &studio, |s| !s.agents["27_acara"].session.busy);
    assert_eq!(heard().matches("Another agent worked on this").count(), 1);

    // all of it is there again after a restart, and what each has done stays apart
    let root = b.root();
    studio.update_in(cx, |s, window, cx| {
        s.open_root(Some(root), window, cx);
        let live = &s.agents["27_acara"].session;
        assert_eq!((live.agent().id, live.id.as_deref(), live.asked.len()), ("hermes", Some("new"), 3));
        assert!(!studio::crew::has_edited(live));
        assert_eq!(s.crew_of(s.episodes.iter().find(|e| e.id == "27_acara").unwrap()), ["claude"]);
    });
}

#[gpui::test]
fn the_voice_is_made_here_and_answers_its_item(cx: &mut TestAppContext) {
    let b = Bench::new();
    // the Python of the project has Whisper, so no other one on this computer is started
    for lib in ["lib/python3.9", "Lib"] {
        fs::create_dir_all(b.root().join(".venv-video").join(lib).join("site-packages/whisper")).unwrap();
    }
    let needs = b.ep("27_acara").join("requirement.md");
    fs::write(&needs, format!("{NEEDS}\n## Suara\n\n- [ ] Dialog Napi dari [elevenlabs.txt](elevenlabs.txt), satu take utuh.\n")).unwrap();
    let (studio, cx) = b.open(cx);
    click(cx, "make-voice");
    // the work stays with its episode
    click(cx, "26_kata");
    let made = b.ep("27_acara").join("input/voicestudio/VoiceStudio_27_jeda.wav");
    wait(cx, &studio, |s| made.is_file() && s.job.is_none() && !s.opening_voice);
    let log = studio.read_with(cx, |s, _| s.log.join("\n"));
    assert!(log.contains("voicestudio.py narasi.md") && log.contains("check_narasi.py") && log.contains("vs_generate.py . --speed 1.1"), "{log}");
    let text = fs::read_to_string(&needs).unwrap();
    assert!(text.contains("- [x] Dialog Napi") && text.contains("Berkas: `input/voicestudio/VoiceStudio_27_jeda.wav`."), "{text}");
    assert!(text.contains("- [ ] **1. Beranda Kamus**"));
    assert!(!b.ep("26_kata").join("input/voicestudio").exists());

    click(cx, "27_acara");
    studio.update_in(cx, |s, window, cx| {
        s.reload(cx);
        let ep = s.current().unwrap().clone();
        assert!(ep.audio[0].in_use && ep.needs[2].links[0].file.is_some());
        assert!(s.voice_button(&ep, cx).is_none(), "it is there");
        // without the file the item is open again
        s.trash = |p| fs::remove_file(p);
        s.throw_away(&made, window, cx);
        let ep = s.current().unwrap().clone();
        assert!(!ep.needs[2].done && s.voice_button(&ep, cx).is_some());
        // a recording is never replaced
        fs::write(ep.dir.join("input/ElevenLabs.mp3"), "x").unwrap();
        s.reload(cx);
        let ep = s.current().unwrap().clone();
        assert!(s.voice_button(&ep, cx).is_none());
    });
}

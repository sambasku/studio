//! The window: what is selected, what is running, and the actions behind the pages.
mod assets_page;
mod motion;
mod production_page;
mod script_page;
mod sidebar;
#[cfg(test)]
mod tests;
mod theme;
mod widgets;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::Root;
use gpui_component::input::{self, Input, InputEvent, InputState};
use script_page::{Doc, Opened};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use studio::episode::{self, Episode, Media, Stage};
use studio::media::{self, Player};
use studio::needs::{self, Need};
use studio::pasteboard::{self, Clip};
use studio::pipeline::{self, State, Step};
use studio::{assets, job};
use motion::*;
use theme::*;
use widgets::*;

actions!(
    studio,
    [Quit, NewEpisode, Find, Save, Previous, Next, ShowAssets, ShowScript, ShowProduction, Close]
);

/// height of the log under a page
const LOG: f32 = 190.;
const POLL: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Assets,
    Script,
    Production,
}

/// A file as it is now; a changed file gets a new preview and length.
type Stamp = (PathBuf, SystemTime);

fn stamp(f: &Media) -> Stamp {
    (f.path.clone(), f.modified)
}

struct Rename {
    path: PathBuf,
    input: Entity<InputState>,
    _sub: Subscription,
}

struct Create {
    title: Entity<InputState>,
    name: Entity<InputState>,
    busy: bool,
    _subs: [Subscription; 2],
}

const STAGES: [Stage; 6] =
    [Stage::Script, Stage::Audio, Stage::Screens, Stage::Ready, Stage::Video, Stage::Published];

fn stage_color(stage: Stage) -> u32 {
    match stage {
        Stage::Script => DIM,
        Stage::Audio => PINK,
        Stage::Screens => ORANGE,
        Stage::Ready => TEXT,
        Stage::Video => YELLOW,
        Stage::Published => GREEN,
    }
}

/// How far an episode is, as a picture.
fn stage_icon(stage: Stage) -> &'static str {
    match stage {
        Stage::Script => "script",
        Stage::Audio => "mic",
        Stage::Screens => "phone",
        Stage::Ready => "clapper",
        Stage::Video => "film",
        Stage::Published => "sent",
    }
}

struct ActiveJob {
    ep: String,
    step: Step,
    queue: VecDeque<Step>,
    started: Instant,
    /// where this step's output begins in the log
    first_line: usize,
    stopped: bool,
    run: job::Running,
}

struct Notice {
    text: SharedString,
    bad: bool,
}

pub struct Studio {
    root: PathBuf,
    episodes: Vec<Episode>,
    selected: Option<String>,
    tab: Tab,
    focus: FocusHandle,
    logo: Arc<Image>,
    /// show only the episodes of this stage
    only: Option<Stage>,
    /// the copy button that was just used
    copied: Option<&'static str>,
    episode_scroll: ScrollHandle,
    search: Entity<InputState>,
    editor: Entity<InputState>,
    doc: Doc,
    opened: Option<Opened>,
    rename: Option<Rename>,
    create: Option<Create>,
    viewer: Option<PathBuf>,
    all_audio: bool,
    asked: HashSet<Stamp>,
    thumbs: HashMap<Stamp, PathBuf>,
    lengths: HashMap<Stamp, f64>,
    player: Option<Player>,
    job: Option<ActiveJob>,
    results: HashMap<(String, Step), bool>,
    log: Vec<SharedString>,
    log_title: String,
    log_list: ListState,
    log_open: bool,
    notice: Option<Notice>,
    notice_count: usize,
    _subs: Vec<Subscription>,
}

fn bind_keys(cx: &mut App) {
    let here = Some("Studio");
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-n", NewEpisode, None),
        KeyBinding::new("cmd-f", Find, here),
        KeyBinding::new("cmd-s", Save, None),
        KeyBinding::new("cmd-v", input::Paste, here),
        KeyBinding::new("cmd-1", ShowAssets, None),
        KeyBinding::new("cmd-2", ShowScript, None),
        KeyBinding::new("cmd-3", ShowProduction, None),
        KeyBinding::new("up", Previous, here),
        KeyBinding::new("down", Next, here),
        KeyBinding::new("escape", Close, here),
    ]);
}

pub fn run() {
    Application::new().with_assets(Icons).run(|cx: &mut App| {
        gpui_component::init(cx);
        theme::setup(cx);
        bind_keys(cx);
        cx.set_menus(vec![
            Menu { name: "SambasKu Studio".into(), items: vec![MenuItem::action("Keluar", Quit)] },
            Menu {
                name: "Episode".into(),
                items: vec![
                    MenuItem::action("Episode baru", NewEpisode),
                    MenuItem::action("Cari episode", Find),
                    MenuItem::separator(),
                    MenuItem::action("Simpan teks", Save),
                ],
            },
            Menu {
                name: "Edit".into(),
                items: vec![
                    MenuItem::os_action("Urungkan", input::Undo, OsAction::Undo),
                    MenuItem::os_action("Ulangi", input::Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action("Potong", input::Cut, OsAction::Cut),
                    MenuItem::os_action("Salin", input::Copy, OsAction::Copy),
                    MenuItem::os_action("Tempel", input::Paste, OsAction::Paste),
                    MenuItem::os_action("Pilih semua", input::SelectAll, OsAction::SelectAll),
                ],
            },
            Menu {
                name: "Tampilan".into(),
                items: vec![
                    MenuItem::action("Bahan", ShowAssets),
                    MenuItem::action("Naskah", ShowScript),
                    MenuItem::action("Produksi", ShowProduction),
                ],
            },
        ]);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1080.), px(720.)), cx))),
            window_min_size: Some(size(px(860.), px(520.))),
            titlebar: Some(TitlebarOptions {
                title: Some("SambasKu Studio".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.), px(12.))),
            }),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let view: AnyView = match studio::find_root() {
                Some(root) => {
                    let view = cx.new(|cx| Studio::new(root, window, cx));
                    let args: Vec<String> = std::env::args().skip(1).collect();
                    view.update(cx, |s, cx| s.open_at(&args, window, cx));
                    let weak = view.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        weak.update(cx, |s, cx| s.save(window, cx)).unwrap_or(true)
                    });
                    view.into()
                }
                None => cx.new(|_| NoRoot(logo_portrait())).into(),
            };
            cx.new(|cx| Root::new(view, window, cx))
        })
        .expect("a window");
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// Shown when the app was moved away from the project.
struct NoRoot(Arc<Image>);

impl Render for NoRoot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().items_center().justify_center().gap(px(10.)).bg(rgb(BACK)).text_color(rgb(TEXT))
            .child(img(self.0.clone()).h(px(140.)).w(px(105.)).mb(px(10.)))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Folder content_video tidak ditemukan"))
            .child(note("Simpan aplikasi ini di dalam folder content_video/studio, atau isi SAMBASKU_ROOT dengan lokasi foldernya."))
    }
}

impl Studio {
    fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Cari episode"));
        let editor = cx.new(|cx| InputState::new(window, cx).multi_line(true).soft_wrap(true));
        let subs = vec![
            cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.subscribe(&editor, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            }),
            cx.on_app_quit(|s, _| {
                (s.job, s.player) = (None, None);
                async {}
            }),
        ];
        let episodes = episode::load_all(&root);
        // open on the newest episode that still needs work
        let selected = episodes.iter().find(|e| e.stage != Stage::Published).or(episodes.first()).map(|e| e.id.clone());
        let focus = cx.focus_handle();
        focus.focus(window);
        let mut s = Self {
            root,
            episodes,
            selected,
            tab: Tab::Assets,
            focus,
            logo: logo_horizontal(),
            only: None,
            copied: None,
            episode_scroll: ScrollHandle::new(),
            search,
            editor,
            doc: Doc::Eleven,
            opened: None,
            rename: None,
            create: None,
            viewer: None,
            all_audio: false,
            asked: HashSet::new(),
            thumbs: HashMap::new(),
            lengths: HashMap::new(),
            player: None,
            job: None,
            results: HashMap::new(),
            log: vec![],
            log_title: String::new(),
            log_list: ListState::new(0, ListAlignment::Bottom, px(300.)),
            log_open: false,
            notice: None,
            notice_count: 0,
            _subs: subs,
        };
        s.load_doc(window, cx);
        s.inspect_media(cx);
        s.watch(window, cx);
        s
    }

    /// `sambasku-studio 25 produksi` opens on that episode and page.
    fn open_at(&mut self, args: &[String], window: &mut Window, cx: &mut Context<Self>) {
        for a in args {
            match a.as_str() {
                "bahan" => self.tab = Tab::Assets,
                "naskah" => self.tab = Tab::Script,
                "produksi" => self.tab = Tab::Production,
                name => {
                    let hit = |e: &&Episode| e.id == name || name.parse() == Ok(e.number);
                    if let Some(id) = self.episodes.iter().find(hit).map(|e| e.id.clone()) {
                        self.select(id, window, cx);
                    }
                }
            }
        }
    }

    /// Agents and Finder change the same folders, so the disk is read again all the time.
    fn watch(&self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let root = root.clone();
                let all = cx.background_executor().spawn(async move { episode::load_all(&root) }).await;
                let alive = this.update_in(cx, |s, window, cx| {
                    if s.player.as_mut().is_some_and(Player::finished) {
                        s.player = None;
                        cx.notify();
                    }
                    if s.player.is_some() || s.job.is_some() {
                        cx.notify();
                    }
                    if all != s.episodes {
                        s.episodes = all;
                        cx.notify();
                    }
                    s.inspect_media(cx);
                    s.follow_disk(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn current(&self) -> Option<&Episode> {
        let id = self.selected.as_ref()?;
        self.episodes.iter().find(|e| e.id == *id)
    }

    /// Read the selected episode again right after changing it.
    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(fresh) = self.current().and_then(|e| episode::load(&e.dir)) else { return };
        if let Some(e) = self.episodes.iter_mut().find(|e| e.id == fresh.id) {
            *e = fresh;
        }
        self.inspect_media(cx);
        cx.notify();
    }

    fn visible(&self, cx: &App) -> Vec<&Episode> {
        let find = self.search.read(cx).value().trim().to_lowercase();
        let hit = |e: &&Episode| {
            e.title.to_lowercase().contains(&find) || e.id.to_lowercase().replace('_', " ").contains(&find.replace('_', " "))
        };
        self.episodes.iter().filter(|e| self.only.is_none_or(|s| s == e.stage)).filter(hit).collect()
    }

    /// Returns false when unsaved edits keep the current episode open.
    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.selected.as_ref() == Some(&id) {
            return true;
        }
        if !self.save(window, cx) {
            return false;
        }
        self.selected = Some(id);
        (self.rename, self.viewer, self.all_audio) = (None, None, false);
        self.load_doc(window, cx);
        self.inspect_media(cx);
        cx.notify();
        true
    }

    fn step_episode(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.viewer.is_some() || self.create.is_some() {
            return;
        }
        let ids: Vec<String> = self.visible(cx).iter().map(|e| e.id.clone()).collect();
        let now = ids.iter().position(|i| Some(i) == self.selected.as_ref());
        let to = now.map_or(0, |i| i.saturating_add_signed(by).min(ids.len().saturating_sub(1)));
        if let Some(id) = ids.get(to) {
            self.select(id.clone(), window, cx);
            self.episode_scroll.scroll_to_item(to);
        }
    }

    /// Previews and lengths of the selected episode, made in the background one after another.
    fn inspect_media(&mut self, cx: &mut Context<Self>) {
        let Some(ep) = self.current() else { return };
        let pictures = ep.screens.iter().chain(&ep.cover).map(|f| (f.clone(), false));
        let sounds = ep.audio.iter().map(|a| (a.file.clone(), true));
        let todo: Vec<(Media, bool)> = sounds.chain(pictures).filter(|(f, _)| !self.asked.contains(&stamp(f))).collect();
        if todo.is_empty() {
            return;
        }
        self.asked.extend(todo.iter().map(|(f, _)| stamp(f)));
        cx.spawn(async move |this, cx| {
            for (file, sound) in todo {
                let key = stamp(&file);
                let work = cx.background_executor().spawn(async move {
                    if sound { (media::duration(&file.path), None) } else { (None, media::thumbnail(&file)) }
                });
                let (length, thumb) = work.await;
                let alive = this.update(cx, |s, cx| {
                    if let Some(l) = length {
                        s.lengths.insert(key.clone(), l);
                    }
                    if let Some(t) = thumb {
                        s.thumbs.insert(key, t);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn tell(&mut self, text: String, bad: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.notice = Some(Notice { text: text.into(), bad });
        self.notice_count += 1;
        let mine = self.notice_count;
        let time = Duration::from_secs(if bad { 14 } else { 5 });
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(time).await;
            let _ = this.update(cx, |s, cx| {
                if s.notice_count == mine {
                    s.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Copy, and let the button itself say so for a moment.
    fn copy(&mut self, id: &'static str, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(id);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |s, cx| {
                s.copied = s.copied.filter(|c| *c != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn copy_button(&self, id: &'static str, label: &'static str, look: Look) -> Stateful<Div> {
        let done = self.copied == Some(id);
        button(id, if done { "Tersalin" } else { label }, Some(if done { "check" } else { "copy" }), look)
    }

    // ---------------------------------------------------------------- assets

    fn import(&mut self, files: Vec<PathBuf>, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.current().map(|e| e.dir.clone()) else { return };
        self.tab = Tab::Assets;
        self.tell("Memasukkan file...".into(), false, window, cx);
        let stem = need.as_ref().map(Need::file_stem);
        let target = dir.clone();
        let work = cx.background_executor().spawn(async move { assets::import(&target, &files, stem.as_deref()) });
        cx.spawn_in(window, async move |this, cx| {
            let report = work.await;
            this.update_in(cx, |s, window, cx| {
                if let Some(n) = need.filter(|n| !report.added.is_empty() && !n.done) {
                    s.tick_in(&dir, &n, true, window, cx);
                }
                let (text, bad) = report.message();
                s.tell(text, bad, window, cx);
                s.reload(cx);
            })
        })
        .detach();
    }

    /// ⌘V and the paste buttons. Returns false when the clipboard holds no file or image.
    fn paste(&mut self, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let clip = pasteboard::read();
        let found = clip.is_some();
        if let Some(clip) = clip {
            self.take_clip(clip, need, window, cx);
        }
        found
    }

    fn take_clip(&mut self, clip: Clip, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        let (data, ext) = match clip {
            Clip::Files(files) => return self.import(files, need, window, cx),
            Clip::Image(data, ext) => (data, ext),
        };
        let Some(dir) = self.current().map(|e| e.dir.clone()) else { return };
        self.tab = Tab::Assets;
        let stem = need.as_ref().map(Need::file_stem);
        let target = dir.clone();
        let work = cx.background_executor().spawn(async move { assets::paste(&target, &data, ext, stem.as_deref()) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |s, window, cx| match result {
                Ok(path) => {
                    s.reload(cx);
                    match need {
                        Some(n) => {
                            if !n.done {
                                s.tick_in(&dir, &n, true, window, cx);
                            }
                            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            s.tell(format!("Gambar disimpan sebagai {name}."), false, window, cx);
                        }
                        None => {
                            s.tell("Gambar masuk. Beri nama layarnya, lalu Enter.".into(), false, window, cx);
                            s.start_rename(path, true, window, cx);
                        }
                    }
                }
                Err(e) => s.tell(format!("Gambar gagal disimpan: {}", assets::reason(&e)), true, window, cx),
            })
        })
        .detach();
    }

    fn paste_button(&mut self, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.paste(need, window, cx) {
            self.tell("Belum ada gambar di clipboard. Salin gambarnya dulu.".into(), true, window, cx);
        }
    }

    fn pick_files(&mut self, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        let options =
            PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Masukkan".into()) };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(files))) = chosen.await {
                let _ = this.update_in(cx, |s, window, cx| s.import(files, need, window, cx));
            }
        })
        .detach();
    }

    fn tick(&mut self, need: &Need, done: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dir) = self.current().map(|e| e.dir.clone()) {
            self.tick_in(&dir, need, done, window, cx);
        }
    }

    fn tick_in(&mut self, dir: &Path, need: &Need, done: bool, window: &mut Window, cx: &mut Context<Self>) {
        // unsaved edits of requirement.md go first, or ticking would make them a conflict
        if self.doc == Doc::Needs && !self.save(window, cx) {
            return;
        }
        match needs::set_done(&dir.join("requirement.md"), &need.line, done) {
            Ok(true) => {}
            Ok(false) => self.tell("Baris itu baru saja berubah di requirement.md. Coba lagi.".into(), true, window, cx),
            Err(e) => self.tell(format!("requirement.md gagal disimpan: {}", assets::reason(&e)), true, window, cx),
        }
        self.reload(cx);
        self.follow_disk(window, cx);
    }

    fn use_audio(&mut self, audio: &episode::Audio, window: &mut Window, cx: &mut Context<Self>) {
        self.player = None;
        let Some(ep) = self.current() else { return };
        match assets::use_audio(ep, audio) {
            Ok(()) => self.tell(format!("{} dipakai produksi.", audio.file.name), false, window, cx),
            Err(e) => self.tell(format!("Suara gagal dipindahkan: {}", assets::reason(&e)), true, window, cx),
        }
        self.reload(cx);
    }

    fn toggle_play(&mut self, path: &Path, cx: &mut Context<Self>) {
        let same = self.player.as_ref().is_some_and(|p| p.path == path);
        self.player = None;
        if !same {
            self.player = Player::play(path).ok();
        }
        cx.notify();
    }

    fn throw_away(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.player.as_ref().is_some_and(|p| p.path == path) {
            self.player = None;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match assets::trash(path) {
            Ok(()) => self.tell(format!("{name} dipindahkan ke Trash."), false, window, cx),
            Err(e) => self.tell(format!("{name} gagal dibuang: {e}"), true, window, cx),
        }
        self.reload(cx);
    }

    fn start_rename(&mut self, path: PathBuf, empty: bool, window: &mut Window, cx: &mut Context<Self>) {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let input = cx.new(|cx| {
            let i = InputState::new(window, cx).placeholder("Nama layar");
            if empty { i } else { i.default_value(stem) }
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |s, _, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                s.finish_rename(window, cx);
            }
        });
        self.rename = Some(Rename { path, input, _sub: sub });
        cx.notify();
    }

    fn finish_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.rename.take() else { return };
        let Some(dir) = self.current().map(|e| e.dir.clone()) else { return };
        let stem = r.input.read(cx).value();
        if let Err(e) = assets::rename(&dir, &r.path, &stem) {
            self.tell(format!("Nama tidak bisa diganti: {}", assets::reason(&e)), true, window, cx);
        }
        self.focus.focus(window);
        self.reload(cx);
    }

    fn step_viewer(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(ep) = self.current() else { return };
        let pictures: Vec<&Media> =
            ep.screens.iter().filter(|f| !episode::has_ext(&f.path, &episode::VIDEO)).collect();
        let Some(now) = pictures.iter().position(|f| Some(&f.path) == self.viewer.as_ref()) else { return };
        let to = (now as isize + by).rem_euclid(pictures.len() as isize) as usize;
        self.viewer = Some(pictures[to].path.clone());
        cx.notify();
    }

    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.create.as_ref().is_some_and(|c| c.busy) {
            return;
        }
        (self.viewer, self.create, self.rename) = (None, None, None);
        self.focus.focus(window);
        cx.notify();
    }

    fn toggle_published(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((dir, to)) = self.current().map(|e| (e.dir.clone(), !e.published)) else { return };
        match episode::set_published(&dir, to) {
            Ok(()) if to => self.tell(
                "Ditandai sudah diunggah.".into(),
                false,
                window,
                cx,
            ),
            Ok(()) => self.tell("Tanda sudah diunggah dilepas.".into(), false, window, cx),
            Err(e) => self.tell(format!("metadata.json gagal disimpan: {}", assets::reason(&e)), true, window, cx),
        }
        self.reload(cx);
    }

    // ---------------------------------------------------------------- new episode

    fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.create.is_some() || !self.save(window, cx) {
            return;
        }
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Sinyal hilang, talok itu apa?"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Mode offline"));
        name.update(cx, |i, cx| i.focus(window, cx));
        let listen = |input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>| {
            cx.subscribe_in(input, window, |s, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => s.finish_create(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
        };
        let subs = [listen(&title, window, cx), listen(&name, window, cx)];
        self.viewer = None;
        self.create = Some(Create { title, name, busy: false, _subs: subs });
        cx.notify();
    }

    fn next_id(&self, name: &str) -> Option<String> {
        let slug = studio::slug(name);
        let number = self.episodes.iter().map(|e| e.number).max().unwrap_or(0) + 1;
        (!slug.is_empty()).then(|| format!("{number:02}_{slug}"))
    }

    fn finish_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = &self.create else { return };
        let name = c.name.read(cx).value();
        let Some(id) = self.next_id(&name).filter(|_| !c.busy) else { return };
        let typed = c.title.read(cx).value().trim().replace('"', "'");
        let title = if typed.is_empty() { name.trim().to_string() } else { typed };
        let python = match pipeline::python(&self.root) {
            Ok(p) => p,
            Err(e) => return self.tell(e, true, window, cx),
        };
        let mut command = std::process::Command::new(python);
        command.args(["engine/new_episode.py", &id, &title]).current_dir(&self.root).env("PATH", media::tool_path());
        if let Some(c) = &mut self.create {
            c.busy = true;
        }
        let root = self.root.clone();
        let work = cx.background_executor().spawn(async move {
            let out = command.output();
            (out, episode::load_all(&root))
        });
        cx.spawn_in(window, async move |this, cx| {
            let (out, all) = work.await;
            this.update_in(cx, |s, window, cx| {
                s.create = None;
                s.episodes = all;
                s.focus.focus(window);
                if s.episodes.iter().any(|e| e.id == id) {
                    s.only = None;
                    s.search.update(cx, |i, cx| i.set_value("", window, cx));
                    s.select(id.clone(), window, cx);
                    s.episode_scroll.scroll_to_item(0);
                }
                match out {
                    Ok(o) if o.status.success() => s.tell(format!("Folder {id} siap diisi."), false, window, cx),
                    Ok(o) => {
                        let why = String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("").to_string();
                        s.tell(format!("Episode gagal dibuat: {why}"), true, window, cx)
                    }
                    Err(e) => s.tell(format!("Episode gagal dibuat: {e}"), true, window, cx),
                }
            })
        })
        .detach();
        cx.notify();
    }

    fn create_dialog(&self, c: &Create, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = self.next_id(&c.name.read(cx).value());
        let label = |text: &'static str| div().text_size(px(12.)).child(text);
        let card = div()
                .id("create-card")
                .w(px(360.))
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .rounded(px(10.))
                .bg(rgb(SIDE))
                .border_1()
                .border_color(rgb(LINE))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Episode baru"))
                .child(
                    div().flex().flex_col().gap(px(6.)).child(label("Nama fitur")).child(Input::new(&c.name).h(px(28.)).text_size(px(12.5))).child(
                        note(match &id {
                            Some(id) => format!("videos/{id}"),
                            None => "Jadi nama folder, pendek saja.".into(),
                        }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(label("Judul video"))
                        .child(Input::new(&c.title).h(px(28.)).text_size(px(12.5)))
                        .child(note("Boleh menyusul.")),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("cancel-create", "Batal", None, Look::Quiet)
                                .click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx))),
                        )
                        .child(
                            button("do-create", if c.busy { "Membuat..." } else { "Buat" }, Some("plus"), Look::Main)
                                .click_if(
                                    id.is_some() && !c.busy,
                                    cx.listener(|s, _, window, cx| s.finish_create(window, cx)),
                                ),
                        ),
                );
        assets_page::overlay("create", cx).child(rise(card, "create-card-in", 10.))
    }

    // ---------------------------------------------------------------- production

    /// One step by hand. A finished render is made again from the start; anything else just runs.
    fn run_one(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ep) = self.current() else { return };
        if step == Step::Render
            && step.state(ep) == State::Done
            && self.job.is_none()
            && let Err(e) = pipeline::clear_scenes(ep)
        {
            return self.tell(format!("Hasil render lama gagal dibersihkan: {e}"), true, window, cx);
        }
        self.run_steps(vec![step], window, cx);
    }

    fn run_steps(&mut self, steps: Vec<Step>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(j) = &self.job {
            let text = format!("{} di {} masih berjalan. Tunggu selesai atau hentikan dulu.", j.step.title(), j.ep);
            return self.tell(text, true, window, cx);
        }
        // the commands read the files, not the editor
        if !self.save(window, cx) {
            return;
        }
        let Some(id) = self.selected.clone() else { return };
        self.player = None;
        self.log.clear();
        self.log_list.reset(0);
        self.log_open = true;
        let one = steps.len() == 1;
        self.start_next(id, steps.into(), one, window, cx);
    }

    /// Start the first step that has something to do. `always` runs it even when its result is up to date.
    fn start_next(
        &mut self,
        id: String,
        mut queue: VecDeque<Step>,
        always: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ep) = self.episodes.iter().find(|e| e.id == id).and_then(|e| episode::load(&e.dir)) else { return };
        let step = loop {
            let Some(step) = queue.pop_front() else {
                self.log_title = format!("Selesai di {id}");
                return self.tell("Semua selesai.".into(), false, window, cx);
            };
            match step.state(&ep) {
                State::Blocked(why) => {
                    self.log_title = format!("{} belum bisa jalan", step.title());
                    self.push_log(format!("{}: {why}", step.title()));
                    return self.tell(format!("{} belum bisa jalan. {why}.", step.title()), true, window, cx);
                }
                State::Done if !always => self.push_log(format!("{}: sudah selesai, dilewati", step.title())),
                State::Stale(_) if step == Step::Render => match pipeline::clear_scenes(&ep) {
                    Ok(()) => break step,
                    Err(e) => return self.tell(format!("Hasil render lama gagal dibersihkan: {e}"), true, window, cx),
                },
                _ => break step,
            }
        };
        let started = step.command(&self.root, &ep).and_then(|c| {
            self.push_log(format!("{}: {}", step.title(), c.args.join(" ")));
            job::start(&c).map_err(|e| e.to_string())
        });
        let (run, mut events) = match started {
            Ok(r) => r,
            Err(e) => {
                self.log_title = format!("{} gagal dimulai", step.title());
                return self.tell(format!("{} gagal dimulai: {e}", step.title()), true, window, cx);
            }
        };
        self.results.remove(&(id.clone(), step));
        let first_line = self.log.len();
        let started_at = Instant::now();
        self.job = Some(ActiveJob { ep: id, step, queue, started: started_at, first_line, stopped: false, run });
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(event) = events.next().await {
                let alive = this.update_in(cx, |s, window, cx| match event {
                    job::Event::Line(line) => {
                        s.push_log(line);
                        cx.notify();
                    }
                    job::Event::End(ok) => s.step_ended(ok, window, cx),
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SPIN).await;
                let on = this.update(cx, |s, cx| {
                    cx.notify();
                    s.job.as_ref().is_some_and(|j| j.started == started_at)
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn push_log(&mut self, line: String) {
        let n = self.log.len();
        self.log.push(line.into());
        self.log_list.splice(n..n, 1);
    }

    fn step_ended(&mut self, exit_ok: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(j) = self.job.take() else { return };
        // assemble.py and capt.py print their QA result but do not pass it on as an exit code
        let qa = matches!(j.step, Step::Assemble | Step::Captions);
        let qa_fail = qa && self.log[j.first_line..].iter().any(|l| l.trim_start().starts_with("FAIL"));
        let ok = exit_ok && !qa_fail && !j.stopped;
        let took = media::clock(j.started.elapsed().as_secs_f64());
        self.reload(cx);
        self.follow_disk(window, cx);
        if j.stopped {
            self.log_title = format!("{} dihentikan setelah {took}", j.step.title());
            return self.tell(format!("{} dihentikan.", j.step.title()), false, window, cx);
        }
        self.results.insert((j.ep.clone(), j.step), ok);
        if ok && !j.queue.is_empty() {
            return self.start_next(j.ep, j.queue, false, window, cx);
        }
        let title = j.step.title();
        (self.log_title, _) = if ok {
            (format!("{title} selesai dalam {took}"), self.tell(format!("{title} selesai."), false, window, cx))
        } else if qa_fail {
            (format!("{title}: QA menemukan FAIL"), self.tell("QA menemukan FAIL. Lihat log.".into(), true, window, cx))
        } else {
            (format!("{title} gagal setelah {took}"), self.tell(format!("{title} gagal. Lihat log."), true, window, cx))
        };
    }

    fn stop_job(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(j) = &mut self.job {
            j.stopped = true;
            j.queue.clear();
            j.run.stop();
            cx.notify();
        }
    }

    // ---------------------------------------------------------------- frame

    fn header(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let dir = ep.dir.clone();
        let missing = ep.needs.iter().filter(|n| n.required && !n.done).count();
        let stage = match ep.stage {
            Stage::Screens => format!("Butuh {missing} layar"),
            s => s.label().to_string(),
        };
        let files = ep.audio.len() + ep.screens.len();
        div()
            .px(px(20.))
            .pt(px(20.))
            .pb(px(8.))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div().flex_1().min_w_0().child(
                            div()
                                .one_line()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(ep.title.clone()),
                        ),
                    )
                    .child(
                        div()
                            .id("published")
                            .debug_selector(|| "published".into())
                            .h(px(22.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(rgb(if ep.published { TEXT } else { DIM }))
                            .child(checkbox(ep.published))
                            .child("Diunggah")
                            .tip("Centang kalau videonya sudah diunggah. Sesudah itu clean.sh boleh menghapus build dan videonya, covernya tetap ada.")
                            .click(cx.listener(|s, _, window, cx| s.toggle_published(window, cx))),
                    )
                    .child(
                        icon_button("open-folder", "folder", "Buka folder episode")
                            .click(move |_, _, cx| cx.open_with_system(&dir)),
                    ),
            )
            .child(
                div()
                    .ml(px(-8.))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children([
                        (Tab::Assets, "tray", "Bahan"),
                        (Tab::Script, "script", "Naskah"),
                        (Tab::Production, "clapper", "Produksi"),
                    ].map(
                        |(t, glyph, name)| {
                            pill(name, glyph, name, t == self.tab)
                                .when(t == Tab::Assets && files > 0, |d| {
                                    d.child(div().text_color(rgb(DIM)).child(files.to_string()))
                                })
                                .click(cx.listener(move |s, _, _, cx| s.show(t, cx)))
                        },
                    ))
                    .child(div().flex_1())
                    .child(note(ep.id.clone()))
                    .when(!ep.published, |d| {
                        d.child(icon(stage_icon(ep.stage), 12., stage_color(ep.stage)).ml(px(12.)))
                            .child(note(stage).ml(px(3.)).text_color(rgb(stage_color(ep.stage))))
                    }),
            )
    }

    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn notice_bar(&self, n: &Notice, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = div()
                .id("notice")
                .max_w(px(560.))
                .px(px(10.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(7.))
                .rounded(px(8.))
                .bg(rgb(ACTIVE))
                .border_1()
                .border_color(rgb(if n.bad { RED } else { LINE }))
                .text_size(px(12.))
                .line_height(px(16.))
                .child(if n.bad { pop("alert", 14., RED) } else { pop("check", 14., GREEN) })
                .child(div().min_w_0().child(n.text.clone()))
                .click(cx.listener(|s, _, _, cx| {
                    s.notice = None;
                    cx.notify();
                }));
        self.above_footer().child(rise(bar, ("notice-in", self.notice_count), 10.))
    }

    fn drop_hint(&self) -> Div {
        let hint = div()
            .px(px(12.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .bg(rgb(YELLOW))
            .text_color(rgb(INK))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(pop("tray", 14., INK))
            .child("Lepas di sini");
        self.above_footer().child(rise(hint, "drop-in", 10.))
    }

    fn above_footer(&self) -> Div {
        let under = FOOTER + 10. + if self.log_open { LOG } else { 0. };
        div().absolute().left_0().right_0().bottom(px(under)).flex().justify_center()
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ep = self.current().cloned();
        let page = ep.as_ref().map(|ep| match self.tab {
            Tab::Assets => self.assets_page(ep, cx),
            Tab::Script => self.script_page(ep, cx),
            Tab::Production => self.production_page(ep, cx),
        });
        let viewer = self.viewer.clone().zip(ep.as_ref()).map(|(p, ep)| fade(self.viewer(ep, &p, cx), "viewer-in"));
        let dialog = self.create.as_ref().map(|c| fade(self.create_dialog(c, cx), "create-in"));
        div()
            .key_context("Studio")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .bg(rgb(BACK))
            .text_color(rgb(TEXT))
            .font_family(".SystemUIFont")
            // files and images are taken before a focused text field sees the paste
            .capture_action(cx.listener(|s, _: &input::Paste, window, cx| {
                if s.create.is_none() && s.paste(None, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|s, _: &Quit, window, cx| {
                if s.save(window, cx) {
                    cx.quit()
                }
            }))
            .on_action(cx.listener(|s, _: &NewEpisode, window, cx| s.start_create(window, cx)))
            .on_action(cx.listener(|s, _: &Find, window, cx| s.search.update(cx, |i, cx| i.focus(window, cx))))
            .on_action(cx.listener(|s, _: &Save, window, cx| {
                s.save(window, cx);
            }))
            .on_action(cx.listener(|s, _: &Previous, window, cx| s.step_episode(-1, window, cx)))
            .on_action(cx.listener(|s, _: &Next, window, cx| s.step_episode(1, window, cx)))
            .on_action(cx.listener(|s, _: &ShowAssets, _, cx| s.show(Tab::Assets, cx)))
            .on_action(cx.listener(|s, _: &ShowScript, _, cx| s.show(Tab::Script, cx)))
            .on_action(cx.listener(|s, _: &ShowProduction, _, cx| s.show(Tab::Production, cx)))
            .on_action(cx.listener(|s, _: &Close, window, cx| s.close_overlay(window, cx)))
            .child(self.sidebar(cx))
            .child(
                div()
                    .id("main")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .flex()
                    .flex_col()
                    .border_2()
                    .border_color(rgba(0x00000000))
                    .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(YELLOW)))
                    .on_drop(cx.listener(|s, files: &ExternalPaths, window, cx| {
                        s.import(files.paths().to_vec(), None, window, cx)
                    }))
                    .children(ep.as_ref().map(|ep| self.header(ep, cx)))
                    .child(div().flex_1().min_h_0().children(page))
                    .when(self.log_open, |d| d.child(self.log_panel(cx)))
                    .map(|d| match &self.notice {
                        _ if cx.has_active_drag() => d.child(self.drop_hint()),
                        Some(n) => d.child(self.notice_bar(n, cx)),
                        None => d,
                    }),
            )
            .children(viewer)
            .children(dialog)
    }
}

//! The window: what is selected, what is running, and the actions behind the pages.
mod agent_page;
mod assets_page;
mod category;
mod library_page;
mod model_page;
mod motion;
mod overview_page;
mod production_page;
mod script_page;
mod settings_page;
mod shelving;
mod sidebar;
mod sync;
#[cfg(test)]
mod tests;
mod theme;
mod trouble;
mod updates;
mod video;
#[cfg(target_os = "macos")]
mod video_mac;
mod widgets;
mod workspaces;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::{Root, TitleBar};
use gpui_component::input::{self, Input, InputEvent, InputState};
use agent_page::{Live, Task};
use category::Sorting;
use script_page::{Doc, Opened};
use library_page::Shelf;
use model_page::Choosing;
use settings_page::Prefs;
use updates::Update;
use workspaces::Spaces;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use studio::episode::{self, Episode, Media, Stage};
use studio::media::{self, Player};
use studio::needs::{self, Need};
use studio::pasteboard::{self, Clip};
use studio::pipeline::{self, State, Step};
use studio::settings::{self, Settings};
use studio::text::{fill, tr};
use studio::chime::Chime;
use studio::{assets, git, history, job, library, report, system, tools};
use motion::*;
use theme::*;
use widgets::*;

actions!(
    studio,
    [
        Quit, NewEpisode, Find, Save, Previous, Next, ShowLibrary, ShowOverview, ShowAssets, ShowScript, ShowProduction, ShowAgent,
        Close, OpenSettings, Pull, Push, PreviousFile, NextFile, PlayPause, FullScreen
    ]
);

/// height of the log under a page
const LOG: f32 = 190.;
const POLL: Duration = Duration::from_millis(1200);
/// Nobody waits for the sound of work that is over sooner.
const LONG: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Assets,
    Script,
    Production,
    Agent,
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
    clue: Entity<InputState>,
    _sub: Subscription,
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
    /// something failed that is worth a report
    report: bool,
}

pub struct Studio {
    /// the content repository; None until one is chosen
    root: Option<PathBuf>,
    settings: Settings,
    episodes: Vec<Episode>,
    selected: Option<String>,
    tab: Tab,
    focus: FocusHandle,
    logo: Arc<Image>,
    portrait: Arc<Image>,
    /// show only the episodes of this stage
    only: Option<Stage>,
    /// and of this category
    category: Option<String>,
    /// the copy button that was just used
    copied: Option<&'static str>,
    episode_scroll: UniformListScrollHandle,
    search: Entity<InputState>,
    editor: Entity<InputState>,
    doc: Doc,
    opened: Option<Opened>,
    rename: Option<Rename>,
    create: Option<Create>,
    viewer: Option<PathBuf>,
    /// the video the viewer shows
    video: Option<Rc<video::Video>>,
    /// pictures of videos the window can let go: now, and after the next drawing
    used: (Vec<Arc<RenderImage>>, video::Used),
    /// the viewer filled the screen, and gives it back when it closes
    full: bool,
    all_audio: bool,
    /// checklist items shown with their whole text
    open_needs: HashSet<String>,
    history: Vec<history::Entry>,
    /// the agents that signed commits, by episode
    signed: HashMap<String, Vec<studio::crew::Stint>>,
    open_entries: HashSet<String>,
    git: Option<git::Status>,
    /// the address of the content repository
    remote: String,
    syncing: Option<(sync::Way, Instant)>,
    send: Option<sync::Send>,
    prefs: Option<Prefs>,
    agent_program: Option<PathBuf>,
    /// ids of the agents on this computer
    installed: HashSet<&'static str>,
    /// what a person opens to start this app, as it was when it started
    app: Option<PathBuf>,
    update: Update,
    /// what a production needs on this Mac; empty until it has been checked
    tools: Vec<tools::Check>,
    /// what all episodes share
    shelf: Shelf,
    /// by episode
    agents: HashMap<String, Live>,
    /// what each agent offers, by its id, as far as it was asked
    menus: HashMap<&'static str, studio::models::Menu>,
    choosing: Option<Choosing>,
    /// the other agents are shown in place of the one that works here
    switching: bool,
    /// Maestro asks which agent should capture, before the session starts
    picking_agent: bool,
    /// right-click on an episode: where the menu is, and which folder it opens
    row_menu: Option<sidebar::RowMenu>,
    /// VoiceStudio was asked to open
    opening_voice: bool,
    /// the episode that goes to the Trash when the person says so
    deleting: Option<String>,
    sorting: Option<Sorting>,
    spaces: Option<Spaces>,
    /// how; a test must not fill the real Trash
    trash: fn(&Path) -> std::io::Result<()>,
    /// the list shows the archived ones
    archive: bool,
    /// a program that waits for the person to sign in
    signing: Option<(usize, job::Running)>,
    /// how many programs of the agent were started
    turns: usize,
    composer: Entity<InputState>,
    /// something on screen moves by itself
    drawing: bool,
    asked: HashSet<Stamp>,
    thumbs: HashMap<Stamp, PathBuf>,
    lengths: HashMap<Stamp, f64>,
    player: Option<Player>,
    /// where the progress bar of the sound is, to turn a click into a time
    track: Rc<Cell<Bounds<Pixels>>>,
    job: Option<ActiveJob>,
    results: HashMap<(String, Step), bool>,
    log: Vec<SharedString>,
    log_title: String,
    log_list: ListState,
    log_open: bool,
    notice: Option<Notice>,
    notice_count: usize,
    /// what the log said last about where the person is
    moment: [(&'static str, String); 5],
    /// the sounds a test would have heard
    played: Vec<Chime>,
    _subs: Vec<Subscription>,
}

/// For a widget that only knows the app: do this with the window's page.
fn done(cx: &mut Context<Studio>, f: fn(&mut Studio, &mut Window, &mut Context<Studio>)) -> impl Fn(&mut Window, &mut App) + 'static {
    let page = cx.weak_entity();
    move |window, cx| drop(page.update(cx, |s, cx| f(s, window, cx)))
}

fn bind_keys(cx: &mut App) {
    let here = Some("Studio");
    cx.bind_keys([
        KeyBinding::new("secondary-q", Quit, None),
        KeyBinding::new("secondary-n", NewEpisode, None),
        KeyBinding::new("secondary-f", Find, here),
        KeyBinding::new("secondary-s", Save, None),
        KeyBinding::new("secondary-v", input::Paste, here),
        KeyBinding::new("secondary-0", ShowLibrary, None),
        KeyBinding::new("secondary-1", ShowOverview, None),
        KeyBinding::new("secondary-2", ShowAssets, None),
        KeyBinding::new("secondary-3", ShowScript, None),
        KeyBinding::new("secondary-4", ShowProduction, None),
        KeyBinding::new("secondary-5", ShowAgent, None),
        KeyBinding::new("secondary-,", OpenSettings, None),
        KeyBinding::new("secondary-shift-l", Pull, None),
        KeyBinding::new("secondary-shift-p", Push, None),
        KeyBinding::new("up", Previous, here),
        KeyBinding::new("down", Next, here),
        KeyBinding::new("left", PreviousFile, here),
        KeyBinding::new("right", NextFile, here),
        KeyBinding::new("space", PlayPause, here),
        KeyBinding::new("f", FullScreen, here),
        KeyBinding::new("escape", Close, here),
        new_line_key(),
    ]);
}

pub fn run() {
    let settings = Settings::usual_file();
    // a trial run with its own settings keeps its log next to them
    let own = std::env::var_os("SAMBASKU_SETTINGS").and(settings.parent()).map(|d| d.join("logs"));
    if let Err(e) = report::start(&own.unwrap_or_else(system::logs)) {
        eprintln!("no log: {e}");
    }
    if std::env::var_os("SAMBASKU_SETTINGS").is_none() {
        system::begin_like_the_release();
    }
    Application::new().with_assets(Icons).run(|cx: &mut App| {
        gpui_component::init(cx);
        theme::setup(cx);
        bind_keys(cx);
        cx.set_menus(vec![
            Menu {
                name: system::NAME.into(),
                items: vec![
                    MenuItem::action(tr("menu.settings"), OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action(tr("menu.quit"), Quit),
                ],
            },
            Menu {
                name: tr("menu.episode").into(),
                items: vec![
                    MenuItem::action(tr("menu.new"), NewEpisode),
                    MenuItem::action(tr("menu.find"), Find),
                    MenuItem::separator(),
                    MenuItem::action(tr("menu.save"), Save),
                ],
            },
            Menu {
                name: tr("menu.edit").into(),
                items: vec![
                    MenuItem::os_action(tr("menu.undo"), input::Undo, OsAction::Undo),
                    MenuItem::os_action(tr("menu.redo"), input::Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action(tr("menu.cut"), input::Cut, OsAction::Cut),
                    MenuItem::os_action(tr("menu.copy"), input::Copy, OsAction::Copy),
                    MenuItem::os_action(tr("menu.paste"), input::Paste, OsAction::Paste),
                    MenuItem::os_action(tr("menu.select_all"), input::SelectAll, OsAction::SelectAll),
                ],
            },
            Menu {
                name: tr("menu.view").into(),
                items: vec![
                    MenuItem::action(tr("library.title"), ShowLibrary),
                    MenuItem::separator(),
                    MenuItem::action(tr("tab.overview"), ShowOverview),
                    MenuItem::action(tr("tab.assets"), ShowAssets),
                    MenuItem::action(tr("tab.script"), ShowScript),
                    MenuItem::action(tr("tab.production"), ShowProduction),
                    MenuItem::action(tr("tab.agent"), ShowAgent),
                ],
            },
            Menu {
                name: tr("menu.content").into(),
                items: vec![MenuItem::action(tr("menu.pull"), Pull), MenuItem::action(tr("menu.push"), Push)],
            },
        ]);
        // room for a taskbar on a small screen
        let screen = cx.primary_display().map_or(size(px(1440.), px(900.)), |d| d.bounds().size);
        let whole = size(px(1080.).min(screen.width * 0.94), px(720.).min(screen.height * 0.86));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, whole, cx))),
            window_min_size: Some(size(px(860.), px(520.))),
            // Windows and Linux get our own bar, see `title_bar`
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some(system::ID.into()),
            titlebar: Some(TitlebarOptions {
                title: Some(system::NAME.into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.), px(12.))),
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            report::window_open();
            let mut settings = Settings::load(Settings::usual_file());
            if settings.content.is_none() && settings.root().is_none() {
                settings.content = settings::nearby();
                let _ = settings.save();
            }
            let view = cx.new(|cx| Studio::new(settings.root(), settings, window, cx));
            let args: Vec<String> = std::env::args().skip(1).collect();
            view.update(cx, |s, cx| {
                s.watch_stalls(cx);
                s.open_at(&args, window, cx);
                s.first_look(cx);
                s.watch_updates(cx);
            });
            let weak = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |s, cx| s.save(window, cx)).unwrap_or(true)
            });
            cx.new(|cx| Root::new(view, window, cx))
        });
        if let Err(e) = opened {
            report::give_up(&format!("{e:#}"));
            return cx.quit();
        }
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.activate(true);
    });
}

impl Studio {
    fn new(root: Option<PathBuf>, settings: Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("sidebar.find")));
        let hint = fill("agent.message", &[("agent", settings.agent.name)]);
        let composer = cx.new(|cx| InputState::new(window, cx).auto_grow(1, LINES).placeholder(hint));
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
                (s.job, s.player, s.video) = (None, None, None);
                s.agents.clear();
                log::info!("closed");
                async {}
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window);
        let mut s = Self {
            root: None,
            agent_program: settings.agent.find(),
            installed: studio::agent::AGENTS.iter().filter(|a| a.find().is_some()).map(|a| a.id).collect(),
            settings,
            episodes: vec![],
            selected: None,
            tab: Tab::Overview,
            focus,
            logo: logo_horizontal(),
            portrait: logo_portrait(),
            only: None,
            category: None,
            copied: None,
            episode_scroll: UniformListScrollHandle::new(),
            search,
            editor,
            doc: Doc::Eleven,
            opened: None,
            rename: None,
            create: None,
            viewer: None,
            video: None,
            used: Default::default(),
            full: false,
            all_audio: false,
            open_needs: HashSet::new(),
            history: vec![],
            signed: HashMap::new(),
            open_entries: HashSet::new(),
            git: None,
            remote: String::new(),
            syncing: None,
            send: None,
            prefs: None,
            app: studio::update::this_app(),
            update: Update::default(),
            tools: vec![],
            shelf: Shelf::default(),
            agents: HashMap::new(),
            menus: HashMap::new(),
            choosing: None,
            switching: false,
            picking_agent: false,
            row_menu: None,
            opening_voice: false,
            deleting: None,
            sorting: None,
            spaces: None,
            trash: assets::trash,
            archive: false,
            signing: None,
            turns: 0,
            composer,
            drawing: false,
            asked: HashSet::new(),
            thumbs: HashMap::new(),
            lengths: HashMap::new(),
            player: None,
            track: Rc::default(),
            job: None,
            results: HashMap::new(),
            log: vec![],
            log_title: String::new(),
            log_list: ListState::new(0, ListAlignment::Bottom, px(300.)),
            log_open: false,
            notice: None,
            notice_count: 0,
            moment: Default::default(),
            played: vec![],
            _subs: subs,
        };
        s.listen_composer(cx);
        s.open_root(root, window, cx);
        s.watch(window, cx);
        s
    }

    /// Show the episodes of this folder; without one, ask for it.
    fn open_root(&mut self, root: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let all = root.as_deref().map(episode::load_all).unwrap_or_default();
        self.root = root;
        // the engine and the guides of a workspace are those of the main folder
        let connected = match (&self.root, self.main_of()) {
            (Some(space), Some(main)) => studio::workspace::connect(space, &main),
            _ => Ok(()),
        };
        self.shelf = Shelf::default();
        self.agents.clear();
        self.load_agents();
        self.episodes.clear();
        self.take(all, window, cx);
        // open on the newest episode that still needs work
        let mut seen = self.episodes.iter().filter(|e| !e.archived);
        let first = seen.clone().next().or(self.episodes.first());
        let next = seen.find(|e| e.stage != Stage::Published).or(first);
        self.selected = next.map(|e| e.id.clone());
        (self.only, self.category, self.rename, self.player, self.archive) = (None, None, None, None, false);
        (self.git, self.remote) = (None, String::new());
        self.close_dialogs();
        self.results.clear();
        self.history.clear();
        self.signed.clear();
        self.log_open = false;
        if self.root.is_none() {
            self.open_settings(window, cx);
        }
        self.hint(window, cx);
        self.load_doc(window, cx);
        self.inspect_media(cx);
        self.load_history(cx);
        self.look_at_git(cx);
        self.look_at_github(cx);
        self.check_tools(cx);
        if let Err(e) = connected {
            self.fail(fill("workspace.not_connected", &[("why", &assets::reason(&e))]), "", cx);
        }
        cx.notify();
    }

    /// Close whatever lies over the page. A dialog about to open calls this first.
    fn close_dialogs(&mut self) {
        (self.viewer, self.video, self.create, self.send) = (None, None, None, None);
        (self.choosing, self.deleting, self.sorting, self.spaces) = (None, None, None, None);
        self.picking_agent = false;
        self.row_menu = None;
        // on the first page the settings are the page
        if self.root.is_some() {
            self.prefs = None;
        }
    }

    fn dialog_open(&self) -> bool {
        let small = self.create.is_some() || self.send.is_some() || self.choosing.is_some() || self.deleting.is_some() || self.picking_agent;
        small || self.sorting.is_some() || self.spaces.is_some() || self.viewer.is_some() || self.prefs.is_some() || self.row_menu.is_some()
    }

    /// Draw again and again while something moves. Not at the full rate of the screen: a render needs the processor.
    fn keep_drawing(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.drawing, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut pause = SPIN;
            loop {
                cx.background_executor().timer(pause).await;
                let on = this.update(cx, |s, cx| {
                    if s.player.as_ref().is_some_and(Player::broken) {
                        s.player = None;
                        s.fail(tr("audio.cannot_play").into(), "", cx);
                    }
                    if s.player.as_ref().is_some_and(Player::finished) {
                        s.player = None;
                    }
                    let pictures = s.video.as_ref().is_some_and(|v| v.needs_drawing());
                    pause = if pictures { video::PICTURE } else { SPIN };
                    let sound = s.player.as_ref().is_some_and(|p| !p.paused);
                    let video = pictures || s.video.as_ref().is_some_and(|v| v.playing());
                    s.drawing = sound || video || s.job.is_some() || s.syncing.is_some() || s.send.as_ref().is_some_and(|d| d.writing.is_some()) || s.agent_busy() || matches!(s.update, Update::Loading(..)) || s.choosing.as_ref().is_some_and(Choosing::waits);
                    cx.notify();
                    s.drawing
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// `sambasku-studio 25 production` opens on that episode and page.
    fn open_at(&mut self, args: &[String], window: &mut Window, cx: &mut Context<Self>) {
        for a in args {
            match a.as_str() {
                "overview" => self.tab = Tab::Overview,
                "assets" => self.tab = Tab::Assets,
                "script" => self.tab = Tab::Script,
                "production" => self.tab = Tab::Production,
                "agent" => self.tab = Tab::Agent,
                "library" => self.open_library(window, cx),
                "settings" => self.open_settings(window, cx),
                file if self.current().is_some_and(|e| e.screens.iter().any(|f| f.name == file)) => {
                    let path = self.current().and_then(|e| e.screens.iter().find(|f| f.name == file)).map(|f| f.path.clone());
                    path.into_iter().for_each(|p| self.show_file(p, cx));
                }
                name => {
                    let hit = |e: &&Episode| e.id == name || name.parse() == Ok(e.number);
                    if let Some(id) = self.episodes.iter().find(hit).map(|e| e.id.clone()) {
                        self.select(id, window, cx);
                    }
                }
            }
        }
    }

    /// Agents and other programs change the same folders, so the disk is read again all the time.
    fn watch(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let (mut looked, mut fetched) = (Instant::now(), Instant::now());
            loop {
                cx.background_executor().timer(POLL).await;
                let Ok((root, busy)) = this.read_with(cx, |s, _| (s.root.clone(), s.unwritten())) else { break };
                let Some(root) = root else { continue };
                let (asked, began) = (root.clone(), Instant::now());
                let all = cx.background_executor().spawn(async move {
                    // before it is read, so that what is new is written down already
                    let written: Vec<_> = busy.into_iter().filter(|(id, w)| w.write_down(&root.join("videos").join(id))).map(|(id, w)| (id, w.since)).collect();
                    (episode::load_all(&root), written)
                });
                let (all, written) = all.await;
                let alive = this.update_in(cx, |s, window, cx| {
                    if s.root.as_ref() != Some(&asked) {
                        return;
                    }
                    s.take(all, window, cx);
                    s.hear_agents(began);
                    s.is_written(&written, began);
                    s.look_at_library(cx);
                    s.inspect_media(cx);
                    s.follow_disk(window, cx);
                    if looked.elapsed() > sync::LOOK {
                        looked = Instant::now();
                        s.look_at_git(cx);
                        s.load_history(cx);
                    }
                    if fetched.elapsed() > sync::FETCH {
                        fetched = Instant::now();
                        s.look_at_github(cx);
                    }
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

    /// Show what is on disk now. An agent's session stays with its episode when the folder gets a name or a new one.
    fn take(&mut self, mut all: Vec<Episode>, window: &mut Window, cx: &mut Context<Self>) {
        let lost: Vec<String> = self.agents.keys().filter(|id| !all.iter().any(|e| e.id == **id)).cloned().collect();
        for old in lost {
            let known = |id: &String| self.agents.contains_key(id) || self.episodes.iter().any(|e| e.id == *id);
            let number = episode::number(&old);
            let new = all.iter().find(|e| Some(e.number) == number && !known(&e.id)).map(|e| e.id.clone());
            if let Some(new) = new {
                let mut live = self.agents.remove(&old).expect("listed above");
                live.log.rename(&new);
                self.agents.insert(new.clone(), live);
                if self.selected.as_ref() == Some(&old) {
                    self.selected = Some(new);
                    self.episodes = std::mem::take(&mut all);
                    self.load_doc(window, cx);
                    self.load_history(cx);
                    all = std::mem::take(&mut self.episodes);
                }
            } else if old.ends_with('_')
                && let Some(root) = &self.root
            {
                all.push(Episode::draft(root, &old, self.agents[&old].clue()));
            }
        }
        episode::sort(&mut all);
        if all != self.episodes {
            self.episodes = all;
            cx.notify();
        }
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
        let sorted = |e: &&Episode| self.category.is_none() || self.category == e.category;
        let shown = |e: &&Episode| e.archived == self.archive && self.only.is_none_or(|s| s == e.stage);
        self.episodes.iter().filter(shown).filter(sorted).filter(hit).collect()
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
        self.hint(window, cx);
        (self.rename, self.all_audio, self.switching) = (None, false, false);
        self.close_dialogs();
        self.open_needs.clear();
        self.open_entries.clear();
        self.history.clear();
        self.load_doc(window, cx);
        self.inspect_media(cx);
        self.load_history(cx);
        cx.notify();
        true
    }

    fn step_episode(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog_open() {
            return;
        }
        let ids: Vec<String> = self.visible(cx).iter().map(|e| e.id.clone()).collect();
        let now = ids.iter().position(|i| Some(i) == self.selected.as_ref());
        let to = now.map_or(0, |i| i.saturating_add_signed(by).min(ids.len().saturating_sub(1)));
        if let Some(id) = ids.get(to) {
            self.select(id.clone(), window, cx);
            self.episode_scroll.scroll_to_item(to, ScrollStrategy::Center);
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

    fn tell(&mut self, text: String, bad: bool, _: &mut Window, cx: &mut Context<Self>) {
        if bad {
            log::info!("said: {text}");
        }
        self.notice(Notice { text: text.into(), bad, report: false }, cx);
    }

    /// Something went wrong that should not. `trace` is the last a program said about it.
    fn fail(&mut self, text: String, trace: &str, cx: &mut Context<Self>) {
        report::problem(&text, trace);
        self.notice(Notice { text: text.into(), bad: true, report: true }, cx);
    }

    fn notice(&mut self, n: Notice, cx: &mut Context<Self>) {
        let time = Duration::from_secs(if n.report { 60 } else if n.bad { 14 } else { 5 });
        self.notice = Some(n);
        self.notice_count += 1;
        let mine = self.notice_count;
        cx.spawn(async move |this, cx| {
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

    /// A sound for work that took a while.
    fn chime(&mut self, sound: Chime) {
        if cfg!(test) {
            self.played.push(sound);
        } else if self.settings.sounds {
            sound.play();
        }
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
        button(id, if done { tr("copied") } else { label }, Some(if done { "check" } else { "copy" }), look)
    }

    // ---------------------------------------------------------------- assets

    fn import(&mut self, files: Vec<PathBuf>, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.current().map(|e| e.dir.clone()) else { return };
        if self.current().is_some_and(Episode::is_draft) {
            return self.tell(tr("create.wait").into(), true, window, cx);
        }
        self.tab = Tab::Assets;
        self.tell(tr("import.busy").into(), false, window, cx);
        let stem = need.as_ref().map(Need::file_stem);
        let target = dir.clone();
        let work = cx.background_executor().spawn(async move { assets::import(&target, &files, stem.as_deref()) });
        cx.spawn_in(window, async move |this, cx| {
            let report = work.await;
            this.update_in(cx, |s, window, cx| {
                if let Some(n) = need {
                    s.link_in(&dir, &n, &report.names(), window, cx);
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
        if self.current().is_some_and(Episode::is_draft) {
            return self.tell(tr("create.wait").into(), true, window, cx);
        }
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
                            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            s.link_in(&dir, &n, std::slice::from_ref(&name), window, cx);
                            s.tell(fill("paste.saved", &[("name", &name)]), false, window, cx);
                        }
                        None => {
                            s.tell(tr("paste.name_it").into(), false, window, cx);
                            s.start_rename(path, true, window, cx);
                        }
                    }
                }
                Err(e) => s.fail(fill("paste.failed", &[("why", &assets::reason(&e))]), "", cx),
            })
        })
        .detach();
    }

    fn paste_button(&mut self, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.paste(need, window, cx) {
            self.tell(tr("paste.empty").into(), true, window, cx);
        }
    }

    fn pick_files(&mut self, need: Option<Need>, window: &mut Window, cx: &mut Context<Self>) {
        let options =
            PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(tr("import.pick").into()) };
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
            self.change_needs(&dir, window, cx, |file| needs::set_done(file, &need.line, done));
        }
    }

    /// Write down which files answer an item.
    fn link_in(&mut self, dir: &Path, need: &Need, names: &[String], window: &mut Window, cx: &mut Context<Self>) {
        if !names.is_empty() {
            self.change_needs(dir, window, cx, |file| needs::link(file, &need.line, names));
        }
    }

    fn link(&mut self, need: &Need, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dir) = self.current().map(|e| e.dir.clone()) {
            self.link_in(&dir, need, &[name], window, cx);
        }
    }

    fn unlink(&mut self, need: &Need, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dir) = self.current().map(|e| e.dir.clone()) {
            self.change_needs(&dir, window, cx, |file| needs::unlink(file, &need.line, name));
        }
    }

    fn change_needs(
        &mut self,
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Path) -> std::io::Result<bool>,
    ) {
        // unsaved edits of requirement.md go first, or this would make them a conflict
        if self.doc == Doc::Needs && !self.save(window, cx) {
            return;
        }
        match change(&dir.join("requirement.md")) {
            Ok(true) => {}
            Ok(false) => self.tell(tr("needs.changed").into(), true, window, cx),
            Err(e) => {
                self.tell(fill("save.failed", &[("name", "requirement.md"), ("why", &assets::reason(&e))]), true, window, cx)
            }
        }
        self.reload(cx);
        self.follow_disk(window, cx);
    }

    fn use_audio(&mut self, audio: &episode::Audio, window: &mut Window, cx: &mut Context<Self>) {
        self.player = None;
        let Some(ep) = self.current() else { return };
        match assets::use_audio(ep, audio) {
            Ok(()) => self.tell(fill("import.in_use", &[("name", &audio.file.name)]), false, window, cx),
            Err(e) => self.fail(fill("audio.move_failed", &[("why", &assets::reason(&e))]), "", cx),
        }
        self.reload(cx);
    }

    /// Play, pause, or go on; another sound that plays stops.
    fn toggle_play(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.player.as_ref().is_none_or(|p| p.path != path) {
            self.player = Some(Player::open(path));
        }
        if let Some(p) = &mut self.player {
            p.toggle();
        }
        self.keep_drawing(cx);
        cx.notify();
    }

    fn toggle_video(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &self.video {
            v.toggle();
            self.keep_drawing(cx);
            cx.notify();
        }
    }

    /// Jump to the place on the progress bar under the pointer.
    fn seek_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let track = self.track.get();
        if track.size.width <= px(0.) {
            return;
        }
        let part = ((x - track.origin.x) / track.size.width) as f64;
        match (&self.video, &mut self.player) {
            (Some(v), _) => v.seek(part),
            (None, Some(p)) => p.seek(part),
            _ => {}
        }
        self.keep_drawing(cx);
        cx.notify();
    }

    /// The viewer over the whole screen, and back.
    fn toggle_full(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.full = !window.is_fullscreen();
        window.toggle_fullscreen();
        cx.notify();
    }

    /// Show a picture or play a video, large and over everything.
    fn view_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save(window, cx) {
            return;
        }
        self.close_dialogs();
        self.show_file(path, cx);
        self.focus.focus(window);
    }

    fn show_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // the last video goes first, or both would be heard
        self.video = None;
        if episode::has_ext(&path, &episode::VIDEO) {
            self.player = None;
            // tests have no real window to lay a view over
            self.video = (!cfg!(test)).then(|| Rc::new(video::Video::open(&path, &self.used.1)));
            self.keep_drawing(cx);
        }
        self.viewer = Some(path);
        cx.notify();
    }

    fn throw_away(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.player.as_ref().is_some_and(|p| p.path == path) {
            self.player = None;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match (self.trash)(path) {
            Ok(()) => {
                for need in &self.current().map(|e| e.needs.clone()).unwrap_or_default() {
                    if let Some(l) = need.links.iter().find(|l| l.ours && l.name.rsplit('/').next() == Some(&name)) {
                        self.unlink(need, &l.name, window, cx);
                    }
                }
                self.tell(fill("trash.done", &[("name", &name)]), false, window, cx)
            }
            Err(e) => self.fail(fill("trash.failed", &[("name", &name), ("why", &e.to_string())]), "", cx),
        }
        self.reload(cx);
    }

    fn start_rename(&mut self, path: PathBuf, empty: bool, window: &mut Window, cx: &mut Context<Self>) {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let input = cx.new(|cx| {
            let i = InputState::new(window, cx).placeholder(tr("rename.hint"));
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
            self.tell(fill("rename.failed", &[("why", &assets::reason(&e))]), true, window, cx);
        }
        self.focus.focus(window);
        self.reload(cx);
    }

    fn step_viewer(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(ep) = self.current() else { return };
        let Some(now) = ep.screens.iter().position(|f| Some(&f.path) == self.viewer.as_ref()) else { return };
        let to = (now as isize + by).rem_euclid(ep.screens.len() as isize) as usize;
        self.show_file(ep.screens[to].path.clone(), cx);
    }

    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.full) && window.is_fullscreen() {
            window.toggle_fullscreen();
            // Escape goes back one step at a time
            return cx.notify();
        }
        if self.row_menu.take().is_some() {
            self.focus.focus(window);
            return cx.notify();
        }
        // it can lie over another dialog
        if self.choosing.take().is_none() {
            self.picking_agent = false;
            self.close_dialogs();
            self.rename = None;
        }
        self.focus.focus(window);
        cx.notify();
    }

    fn toggle_published(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((dir, to)) = self.current().map(|e| (e.dir.clone(), !e.published)) else { return };
        match episode::set_published(&dir, to) {
            Ok(()) => self.tell(tr(if to { "published.on" } else { "published.off" }).into(), false, window, cx),
            Err(e) => {
                self.fail(fill("save.failed", &[("name", "metadata.json"), ("why", &assets::reason(&e))]), "", cx)
            }
        }
        self.reload(cx);
    }

    // ---------------------------------------------------------------- new episode

    fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.root.is_none() || self.create.is_some() || !self.save(window, cx) {
            return;
        }
        let clue = cx.new(|cx| InputState::new(window, cx).auto_grow(1, LINES).placeholder(tr("create.clue.hint")));
        clue.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe(&clue, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        self.close_dialogs();
        self.create = Some(Create { clue, _sub: sub });
        cx.notify();
    }

    /// A new workspace has nothing to show but the way to begin.
    fn no_episodes(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(note(tr("create.first")).text_center())
            .child(
                button("first-episode", tr("create.heading"), Some("plus"), Look::Main)
                    .click(cx.listener(|s, _, window, cx| s.start_create(window, cx))),
            )
    }

    /// Hand the clue to the agent. Its session has a place in the list at once; the folder follows.
    fn finish_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clue) = self.create.as_ref().map(|c| c.clue.read(cx).value().trim().to_string()) else { return };
        if clue.is_empty() || self.agent_program.is_none() {
            return;
        }
        let number = self.episodes.iter().map(|e| e.number).max().unwrap_or(0) + 1;
        let id = episode::draft_id(number);
        let Some(root) = &self.root else { return };
        let draft = Episode::draft(root, &id, &clue);
        self.new_live(&id);
        self.episodes.insert(0, draft);
        (self.only, self.category, self.archive) = (None, None, false);
        self.search.update(cx, |i, cx| i.set_value("", window, cx));
        self.select(id, window, cx);
        self.episode_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.focus.focus(window);
        self.ask_agent(&clue, studio::agent::new_prompt(number, &clue), window, cx);
    }

    fn create_dialog(&self, c: &Create, cx: &mut Context<Self>) -> Stateful<Div> {
        let ready = !c.clue.read(cx).value().trim().is_empty() && self.agent_program.is_some();
        let agent = [("agent", self.settings.agent.name)];
        let tip = if self.agent_program.is_some() { fill("create.tip", &agent) } else { fill("agent.missing", &agent) };
        let card = div()
            .id("create-card")
            .w(px(420.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(LINE))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("create.heading")))
            .child(writing(&c.clue, done(cx, Self::finish_create)))
            .child(note(tip))
            .child(div().flex().flex_wrap().gap(px(2.)).children(self.agent_pills(cx)))
            .child(div().flex().child(self.model_button("create-model", self.settings.agent, None, cx)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("cancel-create", tr("cancel"), None, Look::Quiet)
                            .click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx))),
                    )
                    .child(
                        button("do-create", tr("create.go"), Some("spark"), Look::Main)
                            .click_if(ready, cx.listener(|s, _, window, cx| s.finish_create(window, cx))),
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
            return self.fail(fill("job.not_cleared", &[("why", &e.to_string())]), "", cx);
        }
        self.run_steps(vec![step], window, cx);
    }

    fn run_steps(&mut self, steps: Vec<Step>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected.clone() {
            self.run_steps_of(id, steps, window, cx);
        }
    }

    fn run_steps_of(&mut self, id: String, steps: Vec<Step>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(j) = &self.job {
            let text = fill("job.still_running", &[("step", j.step.title()), ("episode", &j.ep)]);
            return self.tell(text, true, window, cx);
        }
        // the commands read the files, not the editor
        if !self.save(window, cx) {
            return;
        }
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
                self.log_title = fill("job.all_done_in", &[("episode", &id)]);
                return self.tell(tr("job.all_done").into(), false, window, cx);
            };
            match step.state(&ep) {
                State::Blocked(why) => {
                    self.log_title = fill("job.blocked", &[("step", step.title()), ("why", why)]);
                    self.push_log(self.log_title.clone());
                    return self.tell(self.log_title.clone(), true, window, cx);
                }
                State::Done if !always => self.push_log(fill("job.skipped", &[("step", step.title())])),
                State::Stale(_) if step == Step::Render => match pipeline::clear_scenes(&ep) {
                    Ok(()) => break step,
                    Err(e) => return self.fail(fill("job.not_cleared", &[("why", &e.to_string())]), "", cx),
                },
                _ => break step,
            }
        };
        let Some(root) = self.root.clone() else { return };
        let started = step.command(&root, &ep).and_then(|c| {
            self.push_log(format!("{}: {}", step.title(), c.args.join(" ")));
            log::info!("{id}: {} starts: {} {}", step.title(), c.program.display(), c.args.join(" "));
            job::start(&c).map_err(|e| e.to_string())
        });
        let (run, mut events) = match started {
            Ok(r) => r,
            Err(e) => {
                self.log_title = fill("job.not_started", &[("step", step.title()), ("why", &e)]);
                return self.fail(self.log_title.clone(), "", cx);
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
        self.keep_drawing(cx);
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
        log::info!("{}: {} ended after {took}, {}", j.ep, j.step.title(), if ok { "good" } else { "not good" });
        self.reload(cx);
        self.follow_disk(window, cx);
        if j.stopped {
            self.log_title = fill("job.stopped", &[("step", j.step.title()), ("time", &took)]);
            return self.tell(self.log_title.clone(), false, window, cx);
        }
        self.results.insert((j.ep.clone(), j.step), ok);
        if ok && j.step == Step::Voice {
            self.voice_answers(&j.ep, window, cx);
        }
        if ok && !j.queue.is_empty() {
            return self.start_next(j.ep, j.queue, false, window, cx);
        }
        let name = if ok { "job.done" } else if qa_fail { "job.qa_failed" } else { "job.failed" };
        self.log_title = fill(name, &[("step", j.step.title()), ("time", &took)]);
        if ok {
            if let Some(sound) = j.step.sound() {
                self.chime(sound);
            }
            return self.tell(self.log_title.clone(), false, window, cx);
        }
        if j.started.elapsed() > LONG {
            self.chime(Chime::Failed);
        }
        let said = &self.log[j.first_line..];
        let end = said[said.len().saturating_sub(40)..].join("\n");
        self.fail(self.log_title.clone(), &end, cx);
    }

    /// The item of requirement.md that asks for the voices has its file now.
    fn voice_answers(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // read from the disk, as another episode may be open by now
        let Some(ep) = self.episodes.iter().find(|e| e.id == id).and_then(|e| episode::load(&e.dir)) else { return };
        let Some(made) = ep.audio.iter().find(|a| a.place == episode::Place::VoiceStudio).map(|a| format!("voicestudio/{}", a.file.name)) else { return };
        let dir = ep.dir.clone();
        let text = std::fs::read_to_string(dir.join("requirement.md")).unwrap_or_default();
        if let Some(line) = needs::voice(&text) {
            self.change_needs(&dir, window, cx, |file| needs::link(file, line, &[made]));
        }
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
        let (dir, shelved, binned) = (ep.dir.clone(), ep.id.clone(), ep.id.clone());
        let missing = ep.needs.iter().filter(|n| n.required && !n.done).count();
        let stage = match ep.stage {
            Stage::Screens => studio::text::count("stage.screens.n", missing),
            s => s.label().to_string(),
        };
        let files = ep.audio.len() + ep.screens.len();
        // before the agent has made the folder only its session is there
        let draft = ep.is_draft();
        let asks = self.agents.get(&ep.id).is_some_and(|l| !l.session.asks.is_empty());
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
                    .when(!draft, |d| d.child(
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
                            .child(tr("stage.published"))
                            .tip(tr("published.tip"))
                            .click(cx.listener(|s, _, window, cx| s.toggle_published(window, cx))),
                    ).child(
                        icon_button("open-folder", "folder", tr("episode.open_folder"))
                            .click(move |_, _, cx| cx.open_with_system(&dir)),
                    ).child(
                        icon_button("archive", if ep.archived { "upload" } else { "archive" }, tr(if ep.archived { "archive.back" } else { "archive.do" }))
                            .click(cx.listener(move |s, _, window, cx| s.toggle_archived(&shelved, window, cx))),
                    ))
                    .child(
                        icon_button("delete", "trash", tr("episode.delete"))
                            .click(cx.listener(move |s, _, window, cx| s.ask_delete(binned.clone(), window, cx))),
                    ),
            )
            .child(
                div()
                    .ml(px(-8.))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children([
                        (Tab::Overview, "tab-overview", "home", tr("tab.overview")),
                        (Tab::Assets, "tab-assets", "tray", tr("tab.assets")),
                        (Tab::Script, "tab-script", "script", tr("tab.script")),
                        (Tab::Production, "tab-production", "clapper", tr("tab.production")),
                        (Tab::Agent, "tab-agent", "spark", tr("tab.agent")),
                    ].into_iter().filter(|(t, ..)| !draft || *t == Tab::Agent).map(
                        |(t, id, glyph, name)| {
                            pill(id, glyph, name, draft || t == self.tab)
                                .when(t == Tab::Assets && files > 0, |d| {
                                    d.child(div().text_color(rgb(DIM)).child(files.to_string()))
                                })
                                .when(t == Tab::Agent && asks, |d| d.child(div().size(px(6.)).rounded_full().bg(rgb(ORANGE))))
                                .click(cx.listener(move |s, _, _, cx| s.show(t, cx)))
                        },
                    ))
                    .child(div().flex_1())
                    .when(!draft, |d| d.child(self.category_button(ep, cx)).child(note(ep.id.clone())))
                    .when(!ep.published && !draft, |d| {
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
                .when(n.report, |d| {
                    d.child(
                        button("notice-report", tr("report.send"), Some("mail"), Look::Plain).ml(px(4.)).tip(tr("report.send.tip")).click(
                            cx.listener(|s, _, window, cx| {
                                cx.stop_propagation();
                                s.send_report(window, cx)
                            }),
                        ),
                    )
                })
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
            .child(tr(if self.in_library() { "library.drop_here" } else { "import.drop_here" }));
        self.above_footer().child(rise(hint, "drop-in", 10.))
    }

    /// The bar with the buttons of the window; macOS has its own.
    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let close = cx.listener(|s, _: &ClickEvent, window, cx| {
            if s.save(window, cx) {
                window.remove_window()
            }
        });
        TitleBar::new().on_close_window(close).child(note(system::NAME))
    }

    fn above_footer(&self) -> Div {
        let under = FOOTER + 10. + if self.log_open { LOG } else { 0. };
        div().absolute().left_0().right_0().bottom(px(under)).flex().justify_center()
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for picture in std::mem::take(&mut self.used.0) {
            let _ = window.drop_image(picture);
        }
        self.used.0 = self.used.1.take();
        self.note_moment();
        let ep = self.current().cloned();
        let page = ep.as_ref().map(|ep| match self.tab {
            // there is nothing else to see before the folder exists
            _ if ep.is_draft() => self.agent_page(ep, cx),
            Tab::Overview => self.overview_page(ep, cx),
            Tab::Agent => self.agent_page(ep, cx),
            Tab::Assets => self.assets_page(ep, cx),
            Tab::Script => self.script_page(ep, cx),
            Tab::Production => self.production_page(ep, cx),
        });
        let page = if self.in_library() { Some(self.library_page(window, cx)) } else { page };
        let page = page.or_else(|| self.episodes.is_empty().then(|| self.no_episodes(cx).into_any_element()));
        let viewer = self.viewer.clone().zip(ep.as_ref()).map(|(p, ep)| fade(self.viewer(ep, &p, window.is_fullscreen(), cx), "viewer-in"));
        let first = self.root.is_none();
        let dialog = if let Some(c) = &self.create {
            Some(fade(self.create_dialog(c, cx), "create-in"))
        } else if let Some(s) = &self.send {
            Some(fade(self.send_dialog(s, cx), "send-in"))
        } else if let Some(id) = &self.deleting {
            self.delete_dialog(id, cx).map(|d| fade(d, "delete-in"))
        } else if let Some(s) = &self.sorting {
            Some(fade(self.category_dialog(s, cx), "sorting-in"))
        } else if let Some(s) = &self.spaces {
            Some(fade(self.spaces_dialog(s, cx), "spaces-in"))
        } else {
            self.prefs.as_ref().filter(|_| !first).map(|p| fade(self.settings_dialog(p, cx), "settings-fade"))
        };
        let choosing = self.choosing.as_ref().map(|c| fade(self.model_dialog(c, cx), "model-fade"));
        let picking_agent = self.picking_agent.then(|| fade(self.capture_agent_dialog(cx), "capture-agent-fade"));
        div()
            .key_context("Studio")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACK))
            .text_color(rgb(TEXT))
            .font_family(letters())
            // files and images are taken before a focused text field sees the paste
            .capture_action(cx.listener(|s, _: &input::Paste, window, cx| {
                let taken = match s.dialog_open() {
                    true => false,
                    false if s.in_library() => pasteboard::read().map(|c| s.give(c, cx)).is_some(),
                    false => s.current().is_some() && s.paste(None, window, cx),
                };
                if taken {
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
            .on_action(cx.listener(|s, _: &PreviousFile, _, cx| s.step_viewer(-1, cx)))
            .on_action(cx.listener(|s, _: &NextFile, _, cx| s.step_viewer(1, cx)))
            // these two are also letters: a text field gets them when nothing here wants them
            .on_action(cx.listener(|s, _: &PlayPause, window, cx| match (&s.video, &s.player) {
                (Some(_), _) => s.toggle_video(cx),
                (None, Some(p)) if s.focus.is_focused(window) => s.toggle_play(&p.path.clone(), cx),
                _ => cx.propagate(),
            }))
            .on_action(cx.listener(|s, _: &FullScreen, window, cx| {
                if s.viewer.is_some() { s.toggle_full(window, cx) } else { cx.propagate() }
            }))
            .on_action(cx.listener(|s, _: &OpenSettings, window, cx| s.open_settings(window, cx)))
            .on_action(cx.listener(|s, _: &Pull, window, cx| s.pull(window, cx)))
            .on_action(cx.listener(|s, _: &Push, window, cx| s.open_send(window, cx)))
            .on_action(cx.listener(|s, _: &ShowLibrary, window, cx| s.open_library(window, cx)))
            .on_action(cx.listener(|s, _: &ShowOverview, _, cx| s.show(Tab::Overview, cx)))
            .on_action(cx.listener(|s, _: &ShowAgent, _, cx| s.show(Tab::Agent, cx)))
            .on_action(cx.listener(|s, _: &ShowAssets, _, cx| s.show(Tab::Assets, cx)))
            .on_action(cx.listener(|s, _: &ShowScript, _, cx| s.show(Tab::Script, cx)))
            .on_action(cx.listener(|s, _: &ShowProduction, _, cx| s.show(Tab::Production, cx)))
            .on_action(cx.listener(|s, _: &Close, window, cx| s.close_overlay(window, cx)))
            .when(!system::MAC && !window.is_fullscreen(), |d| d.child(self.title_bar(cx)))
            .child(div().flex_1().min_h_0().relative().flex()
            .when(first, |d| d.child(self.welcome(cx)))
            .when(!first, |d| d.child(self.sidebar(cx)))
            .when(!first, |d| d.child(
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
                        let files = files.paths().to_vec();
                        if s.in_library() { s.give(Clip::Files(files), cx) } else { s.import(files, None, window, cx) }
                    }))
                    .children(ep.as_ref().map(|ep| self.header(ep, cx)))
                    .child(div().flex_1().min_h_0().children(page))
                    .when(self.log_open, |d| d.child(self.log_panel(cx)))
                    .map(|d| match &self.notice {
                        _ if cx.has_active_drag() => d.child(self.drop_hint()),
                        Some(n) => d.child(self.notice_bar(n, cx)),
                        None => d,
                    }),
            ))
            .children(viewer)
            .children(dialog)
            .children(choosing)
            .children(picking_agent)
            .children(self.row_menu(window, cx)))
    }
}

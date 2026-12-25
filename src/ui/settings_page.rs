//! Settings: where the content is, which repository it belongs to, and the agent. The same card is the first page
//! of the app when there is no content yet.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::agent::Mode;
use studio::settings::is_content;
use studio::text::{fill, tr};
use studio::git;

pub struct Prefs {
    address: Entity<InputState>,
    /// a clone in progress: its last line, and the process
    clone: Option<(SharedString, job::Running)>,
    checking: bool,
    /// the production requirements are being checked
    looking: bool,
    _sub: Subscription,
}

impl Studio {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.is_some() || !self.save(window, cx) {
            return;
        }
        self.close_dialogs();
        self.check_tools(cx);
        // right after the start the folder was not compared with git yet
        if let Some(root) = self.root.as_ref().filter(|_| self.remote.is_empty()) {
            self.remote = git::remote(root).unwrap_or_default();
        }
        let shown = if self.root.is_some() { self.remote.clone() } else { git::CONTENT.to_string() };
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(git::CONTENT).default_value(shown));
        let sub = cx.subscribe_in(&address, window, |s, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } if s.root.is_some() => s.change_address(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.prefs = Some(Prefs { address, clone: None, checking: false, looking: self.root.is_some(), _sub: sub });
        cx.notify();
    }

    /// Look again at what a production needs, in the background.
    pub(super) fn check_tools(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let agent = self.settings.agent;
        if let Some(p) = &mut self.prefs {
            p.looking = true;
        }
        let work = cx.background_executor().spawn(async move { studio::tools::check(&root, agent) });
        cx.spawn(async move |this, cx| {
            let all = work.await;
            let _ = this.update(cx, |s, cx| {
                s.tools = all;
                if let Some(p) = &mut s.prefs {
                    p.looking = false;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Which of the production requirements this computer meets.
    fn tools_field(&self, p: &Prefs, cx: &mut Context<Self>) -> Div {
        let (met, all) = studio::tools::ready(&self.tools);
        let holes = [("n", met.to_string()), ("all", all.to_string())];
        let holes = holes.each_ref().map(|(k, v)| (*k, v.as_str()));
        let status = match met == all {
            _ if p.looking || self.tools.is_empty() => note(tr("setup.checking")),
            true => note(fill("setup.ready", &holes)).text_color(rgb(GREEN)),
            false => note(fill("setup.not_ready", &holes)).text_color(rgb(ORANGE)),
        };
        let rows = self.tools.iter().enumerate().map(|(i, c)| {
            let (glyph, color) = match (c.ok, c.required) {
                (true, _) => ("check", GREEN),
                (false, true) => ("alert", ORANGE),
                (false, false) => ("close", DIM),
            };
            div()
                .id(("tool-check", i))
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(glyph, 12., color))
                .child(div().id("tool-name").text_size(px(12.)).tip(c.about).child(c.name))
                .when(!c.required, |d| d.child(chip(tr("setup.optional"))))
                .child(div().flex_1())
                .child(note(c.detail.clone()).when(!c.ok, |d| d.text_color(rgb(color))))
                .children(c.fix.map(|command| {
                    icon_button("copy-fix", "copy", fill("setup.copy", &[("command", command)]))
                        .click(cx.listener(move |s, _, _, cx| s.copy("copy-fix", command.into(), cx)))
                }))
        });
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(heading("list", tr("setup.title"), tr("setup.title.tip")))
            .child(div().flex_1())
            .child(status)
            .child(icon_button("check-tools", "redo", tr("setup.again")).click(cx.listener(|s, _, _, cx| s.check_tools(cx))));
        div().flex().flex_col().gap(px(3.)).child(head).children(rows)
    }

    pub(super) fn save_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.settings.save() {
            self.fail(fill("settings.not_saved", &[("why", &assets::reason(&e))]), "", cx);
        }
    }

    fn pick_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_folder(tr("settings.choose"), window, cx, |s, folder, window, cx| s.use_content(folder, window, cx));
    }

    fn pick_folder(
        &self,
        prompt: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(prompt.into()) };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(folders))) = chosen.await
                && let Some(folder) = folders.into_iter().next()
            {
                let _ = this.update_in(cx, |s, window, cx| then(s, folder, window, cx));
            }
        })
        .detach();
    }

    /// Open another content folder and remember it.
    pub(super) fn use_content(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !is_content(&folder) {
            return self.tell(tr("settings.not_content").into(), true, window, cx);
        }
        if self.job.is_some() || self.agent_busy() || self.syncing.is_some() {
            return self.tell(tr("settings.busy").into(), true, window, cx);
        }
        self.settings.content = Some(folder.clone());
        self.save_settings(cx);
        self.open_root(Some(folder), window, cx);
        self.prefs = None;
        self.focus.focus(window);
        self.tell(tr("settings.opened").into(), false, window, cx);
    }

    fn typed_address(&self, cx: &App) -> String {
        self.prefs.as_ref().map(|p| p.address.read(cx).value().trim().to_string()).unwrap_or_default()
    }

    fn change_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (url, Some(root)) = (self.typed_address(cx), self.root.clone()) else { return };
        let Some(p) = self.prefs.as_mut().filter(|p| !p.checking && url != self.remote) else { return };
        p.checking = true;
        let work = cx.background_executor().spawn(async move { git::set_remote(&root, &url) });
        cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            this.update_in(cx, |s, window, cx| {
                if let Some(p) = &mut s.prefs {
                    p.checking = false;
                }
                s.look_at_git(cx);
                match done {
                    Ok(()) => s.tell(tr("settings.address_saved").into(), false, window, cx),
                    Err(why) => s.tell(why, true, window, cx),
                }
            })
        })
        .detach();
        cx.notify();
    }

    fn start_clone(&mut self, parent: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let started = git::clone(&self.typed_address(cx), &parent)
            .and_then(|(cmd, to)| job::start(&cmd).map(|(run, events)| (run, events, to)).map_err(|e| e.to_string()));
        let (run, mut events, to) = match started {
            Ok(s) => s,
            Err(why) => return self.tell(why, true, window, cx),
        };
        let Some(p) = &mut self.prefs else { return };
        p.clone = Some((tr("settings.cloning").into(), run));
        self.keep_drawing(cx);
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(event) = events.next().await {
                let alive = this.update_in(cx, |s, window, cx| {
                    let Some(p) = &mut s.prefs else { return };
                    match event {
                        job::Event::Line(line) => {
                            if let Some((text, _)) = &mut p.clone {
                                *text = line.into();
                            }
                        }
                        job::Event::End(ok) => {
                            let last = p.clone.take().map(|(text, _)| text).unwrap_or_default();
                            if ok {
                                s.use_content(to.clone(), window, cx);
                            } else {
                                s.fail(fill("settings.clone_failed", &[("why", &last)]), "", cx);
                            }
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// The first page: nothing to show until the content is chosen.
    pub(super) fn welcome(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(img(self.portrait.clone()).h(px(120.)).w(px(90.)))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("welcome.title")))
            .children(self.prefs.as_ref().map(|p| rise(self.settings_card(p, cx), "welcome-in", 10.)))
            .children(self.notice.as_ref().map(|n| self.notice_bar(n, cx)))
    }

    pub(super) fn settings_dialog(&self, p: &Prefs, cx: &mut Context<Self>) -> Stateful<Div> {
        assets_page::overlay("settings", cx).child(rise(self.settings_card(p, cx), "settings-in", 10.))
    }

    fn settings_card(&self, p: &Prefs, cx: &mut Context<Self>) -> Stateful<Div> {
        let field = |glyph, title, tip| div().flex().flex_col().gap(px(5.)).child(heading(glyph, title, tip));
        let line = || div().flex().items_center().gap(px(8.)).min_h(px(28.));
        let typed = p.address.read(cx).value().trim().to_string();
        let folder = self.root.as_ref().map(|r| system::tidy(r));

        let content = field("folder", tr("settings.folder"), tr("settings.folder.tip")).child(
            line()
                .child(
                    div()
                        .id("content-path")
                        .flex_1()
                        .min_w_0()
                        .when_some(folder.clone(), |d, f| d.tip(f))
                        .child(note(folder.unwrap_or_else(|| tr("settings.no_folder").into())).text_color(rgb(TEXT)).one_line()),
                )
                .when(!self.episodes.is_empty(), |d| d.child(chip(studio::text::count("settings.episodes", self.episodes.len()))))
                .child(
                    button("choose-content", tr("settings.choose"), Some("folder"), Look::Plain)
                        .click_if(p.clone.is_none(), cx.listener(|s, _, window, cx| s.pick_content(window, cx))),
                ),
        );
        let repo_button = match (&p.clone, self.root.is_some()) {
            (Some(_), _) => button("stop-clone", tr("settings.stop"), Some("stop"), Look::Plain).click(cx.listener(|s, _, _, cx| {
                if let Some(p) = &mut s.prefs {
                    p.clone = None;
                }
                cx.notify();
            })),
            (None, false) => button("clone", tr("settings.clone"), Some("download"), Look::Main).tip(tr("settings.clone.tip")).click(
                cx.listener(|s, _, window, cx| {
                    if let Err(why) = git::check_address(&s.typed_address(cx)) {
                        return s.tell(why, true, window, cx);
                    }
                    s.pick_folder(tr("settings.clone_here"), window, cx, |s, parent, window, cx| s.start_clone(parent, window, cx));
                }),
            ),
            (None, true) => button("save-address", if p.checking { tr("settings.checking") } else { tr("settings.save") }, Some("check"), Look::Plain)
                .click_if(!p.checking && !typed.is_empty() && typed != self.remote, cx.listener(|s, _, window, cx| s.change_address(window, cx))),
        };
        let repo = field("branch", tr("settings.repo"), tr("settings.repo.tip"))
            .child(
                line()
                    .child(div().flex_1().min_w_0().child(Input::new(&p.address).h(px(28.)).text_size(px(12.))))
                    .child(repo_button),
            )
            .children(p.clone.as_ref().map(|(text, _)| note(text.clone()).one_line()));

        let found = self.agent_program.is_some();
        let agents = studio::agent::AGENTS.iter().map(|a| {
            let on = a.id == self.settings.agent.id;
            pill(a.id, "spark", a.name, on).click(cx.listener(move |s, _, _, cx| {
                s.settings.agent = a;
                s.agent_program = a.find();
                s.check_tools(cx);
                s.save_settings(cx);
                cx.notify();
            }))
        });
        let modes = Mode::ALL.map(|m| {
            pill(m.id(), "target", m.label(), m == self.settings.mode).tip(m.about()).click(cx.listener(move |s, _, _, cx| {
                s.settings.mode = m;
                s.save_settings(cx);
                cx.notify();
            }))
        });
        let agent = field("spark", tr("settings.agent"), tr("settings.agent.tip"))
            .child(
                line().children(agents).child(div().flex_1()).child(if found {
                    note(tr("settings.installed")).text_color(rgb(GREEN))
                } else {
                    note(tr("settings.not_installed")).text_color(rgb(ORANGE))
                }),
            )
            .child(line().child(note(tr("settings.mode")).w(px(80.))).children(modes));

        div()
            .id("settings-card")
            .w(px(500.))
            .max_h(relative(0.92))
            .overflow_y_scroll()
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .rounded(px(10.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(LINE))
            .on_click(|_, _, cx| cx.stop_propagation())
            .when(self.root.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("settings.title")))
                        .child(
                            icon_button("close-settings", "close", tr("close"))
                                .click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx))),
                        ),
                )
            })
            .child(content)
            .child(repo)
            .child(agent)
            .when(self.root.is_some(), |d| d.child(self.tools_field(p, cx)))
            .children(self.help_fields(cx))
    }
}

impl Prefs {
    pub fn cloning(&self) -> bool {
        self.clone.is_some()
    }
}

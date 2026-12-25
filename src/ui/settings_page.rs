//! Settings: where the content is, which repository it belongs to, and the agent. The same card is the first page
//! of the app when there is no content yet.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::agent::Mode;
use studio::settings::{is_content, is_mobile};
use studio::text::{fill, tr};
use studio::git;

pub struct Prefs {
    address: Entity<InputState>,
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
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(git::CONTENT).default_value(self.remote.clone()));
        let sub = cx.subscribe_in(&address, window, |s, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } if s.root.is_some() => s.change_address(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.prefs = Some(Prefs { address, checking: false, looking: self.root.is_some(), _sub: sub });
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

    pub(super) fn pick_folder(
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
        (self.settings.content, self.settings.workspace) = (Some(folder.clone()), None);
        self.save_settings(cx);
        self.open_root(Some(folder), window, cx);
        self.prefs = None;
        self.focus.focus(window);
        self.tell(tr("settings.opened").into(), false, window, cx);
    }

    pub(super) fn use_mobile(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !is_mobile(&folder) {
            return self.tell(tr("settings.not_mobile").into(), true, window, cx);
        }
        self.settings.mobile = Some(folder);
        self.save_settings(cx);
        cx.notify();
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

    fn settings_card(&self, p: &Prefs, cx: &mut Context<Self>) -> Div {
        let field = |glyph, title, tip| div().flex().flex_col().gap(px(5.)).child(heading(glyph, title, tip));
        let line = || div().flex().items_center().gap(px(8.)).min_h(px(28.));
        let typed = p.address.read(cx).value().trim().to_string();
        let folder = self.settings.main().or(self.root.clone()).map(|r| system::tidy(&r));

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
                        .click(cx.listener(|s, _, window, cx| s.pick_content(window, cx))),
                ),
        );
        let save = button("save-address", if p.checking { tr("settings.checking") } else { tr("settings.save") }, Some("check"), Look::Plain)
            .click_if(!p.checking && !typed.is_empty() && typed != self.remote, cx.listener(|s, _, window, cx| s.change_address(window, cx)));
        let repo = field("branch", tr("settings.repo"), tr("settings.repo.tip"))
            .child(line().child(div().flex_1().min_w_0().child(Input::new(&p.address).h(px(28.)).text_size(px(12.)))).child(save));
        // a workspace need not be a repository, and must not change the one around it
        let own_repo = self.main_of().is_none() || self.root.as_deref().is_some_and(git::is_repo);
        // nothing chosen yet: how to get the folder
        let command = format!("git clone --config core.autocrlf=false {}", git::CONTENT);
        let get = div().flex().flex_col().gap(px(5.)).child(note(tr("settings.get_content"))).child(
            line()
                .child(div().flex_1().min_w_0().child(note(command.clone()).text_color(rgb(TEXT)).one_line()))
                .child(
                    icon_button("copy-clone", "copy", tr("settings.copy_command"))
                        .click(cx.listener(move |s, _, _, cx| s.copy("copy-clone", command.clone(), cx))),
                ),
        );
        let app = self.settings.main().or(self.root.clone()).as_ref().and_then(|r| studio::settings::mobile(self.settings.mobile.as_deref(), r)).map(|m| system::tidy(&m));
        let mobile = field("phone", tr("settings.mobile"), tr("settings.mobile.tip")).child(
            line()
                .child(
                    div()
                        .id("mobile-path")
                        .flex_1()
                        .min_w_0()
                        .when_some(app.clone(), |d, f| d.tip(f))
                        .child(match app {
                            Some(f) => note(f).text_color(rgb(TEXT)).one_line(),
                            None => note(tr("settings.no_mobile")),
                        }),
                )
                .child(button("choose-mobile", tr("settings.choose"), Some("folder"), Look::Plain).click(cx.listener(
                    |s, _, window, cx| s.pick_folder(tr("settings.choose"), window, cx, |s, folder, window, cx| s.use_mobile(folder, window, cx)),
                ))),
        );

        let found = self.agent_program.is_some();
        let agents = studio::agent::AGENTS.iter().map(|a| {
            pill(a.id, "spark", a.name, a.id == self.settings.agent.id)
                .click(cx.listener(move |s, _, window, cx| s.choose_agent(a, window, cx)))
        });
        let modes = Mode::ALL.map(|m| {
            pill(m.id(), "target", m.label(), m == self.settings.mode()).tip(m.about(self.settings.agent)).click(cx.listener(move |s, _, _, cx| {
                s.set_mode_of(s.settings.agent, m, cx);
            }))
        });
        let agent = field("spark", tr("settings.agent"), tr("settings.agent.tip"))
            .child(
                line().children(agents)).child(
                line().child(note(tr("settings.agent.more")).flex_1().min_w_0()).child(if found {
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
            .map(|d| if self.root.is_some() { d.when(own_repo, |d| d.child(repo)).child(mobile) } else { d.child(get) })
            .child(agent)
            .when(self.root.is_some(), |d| d.child(self.tools_field(p, cx)))
            .child(self.update_field(cx))
            .children(self.help_fields(cx))
            .scrolls()
    }
}

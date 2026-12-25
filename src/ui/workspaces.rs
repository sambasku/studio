//! Where the episodes are: the main content folder, or a workspace that borrows its engine and guides.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::{fill, tr};
use studio::workspace;

/// The dialog with all of them and the place for a new one.
pub struct Spaces {
    pub(super) name: Entity<InputState>,
    /// the folder a new one is made in
    pub(super) parent: PathBuf,
    _sub: Subscription,
}

impl Studio {
    /// The content repository, when a workspace is open.
    pub(super) fn main_of(&self) -> Option<PathBuf> {
        self.settings.main().filter(|m| self.root.as_ref().is_some_and(|r| r != m))
    }

    fn place_name(&self) -> String {
        match (&self.root, self.main_of()) {
            (Some(root), Some(_)) => workspace::name(root),
            _ => tr("workspace.main").into(),
        }
    }

    fn open_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(main) = self.settings.main() else { return };
        self.close_dialogs();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("workspace.hint")));
        let sub = cx.subscribe_in(&name, window, |s, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => s.make_space(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        let parent = main.parent().map_or_else(system::home, PathBuf::from);
        self.spaces = Some(Spaces { name, parent, _sub: sub });
        self.focus.focus(window);
        cx.notify();
    }

    /// Open a workspace, or with None the main content folder.
    pub(super) fn use_space(&mut self, to: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.job.is_some() || self.agent_busy() || self.syncing.is_some() {
            return self.tell(tr("settings.busy").into(), true, window, cx);
        }
        if !self.save(window, cx) {
            return;
        }
        if let Some(w) = to.as_ref().filter(|w| !workspace::is_workspace(w)) {
            return self.tell(fill("workspace.gone", &[("name", &system::tidy(w))]), true, window, cx);
        }
        self.settings.workspace = to;
        self.save_settings(cx);
        let root = self.settings.root();
        self.notice = None;
        self.open_root(root, window, cx);
        self.focus.focus(window);
        if self.notice.is_some() {
            // it was not connected
            return;
        }
        self.tell(fill("workspace.opened", &[("name", &self.place_name())]), false, window, cx);
    }

    fn make_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(main)) = (&self.spaces, self.settings.main()) else { return };
        if self.job.is_some() || self.agent_busy() || self.syncing.is_some() {
            return self.tell(tr("settings.busy").into(), true, window, cx);
        }
        match workspace::create(&s.parent, &s.name.read(cx).value(), &main) {
            Ok(folder) => self.add_space(folder, window, cx),
            Err(why) => self.tell(why, true, window, cx),
        }
    }

    /// One that exists already, for example from another computer.
    fn add_space(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !workspace::is_workspace(&folder) {
            return self.tell(tr("workspace.not_one").into(), true, window, cx);
        }
        if !self.settings.workspaces.contains(&folder) {
            self.settings.workspaces.push(folder.clone());
            self.save_settings(cx);
        }
        self.use_space(Some(folder), window, cx);
    }

    /// Above the list: which one is open.
    pub(super) fn space_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let own = self.main_of().is_some();
        div()
            .id("workspace")
            .debug_selector(|| "workspace".into())
            .h(px(26.))
            .px(px(7.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .text_size(px(12.5))
            .hover(|s| s.bg(rgb(RAISED)))
            .tip(tr("workspace.tip"))
            .child(icon(if own { "folder" } else { "home" }, 13., YELLOW))
            .child(div().flex_1().min_w_0().one_line().child(self.place_name()))
            .child(icon("down", 11., DIM))
            .click(cx.listener(|s, _, window, cx| s.open_spaces(window, cx)))
    }

    pub(super) fn spaces_dialog(&self, s: &Spaces, cx: &mut Context<Self>) -> Stateful<Div> {
        let main = self.settings.main().unwrap_or_default();
        let here = self.main_of().and(self.root.clone());
        let row = |i: usize, folder: Option<PathBuf>, cx: &mut Context<Self>| {
            let (name, path) = match &folder {
                Some(w) => (workspace::name(w), system::tidy(w)),
                None => (tr("workspace.main").to_string(), system::tidy(&main)),
            };
            let on = folder == here;
            let there = folder.as_ref().is_none_or(|w| workspace::is_workspace(w));
            let (open, forget) = (folder.clone(), folder.clone().filter(|_| !on));
            div()
                .id(("space", i))
                .debug_selector(|| format!("space-{i}"))
                .px(px(9.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(6.))
                .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.bg(rgb(RAISED))) })
                .child(icon(if folder.is_none() { "home" } else { "folder" }, 13., if on { YELLOW } else { DIM }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).one_line().child(name))
                        .child(note(if there { path } else { fill("workspace.missing", &[("path", &path)]) }).one_line()),
                )
                .when(folder.is_none(), |d| d.child(chip(tr("workspace.default"))))
                .when(on, |d| d.child(icon("check", 12., YELLOW)))
                .when_some(forget, |d, w| {
                    d.child(icon_button(("forget-space", i), "close", tr("workspace.forget")).click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.settings.workspaces.retain(|o| *o != w);
                        s.save_settings(cx);
                        cx.notify();
                    })))
                })
                .when(!on, |d| d.click(cx.listener(move |s, _, window, cx| s.use_space(open.clone(), window, cx))))
        };
        let all: Vec<Option<PathBuf>> = std::iter::once(None).chain(self.settings.workspaces.iter().cloned().map(Some)).collect();
        let rows: Vec<_> = all.into_iter().enumerate().map(|(i, w)| row(i, w, cx)).collect();
        let typed = s.name.read(cx).value().trim().to_string();
        let place = workspace::place(&s.parent, &typed, &main);
        let about = match &place {
            _ if typed.is_empty() => fill("workspace.in", &[("path", &system::tidy(&s.parent))]),
            Ok(to) => fill("workspace.in", &[("path", &system::tidy(to))]),
            Err(why) => why.clone(),
        };
        let wrong = place.is_err() && !typed.is_empty();
        let card = div()
            .id("spaces-card")
            .w(px(460.))
            .max_h(relative(0.92))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(LINE))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("workspace.title")))
                    .child(icon_button("close-spaces", "close", tr("close")).click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx)))),
            )
            .child(note(tr("workspace.about")))
            .child(div().id("space-list").min_h_0().flex().flex_col().gap(px(2.)).overflow_y_scroll().children(rows))
            .child(
                div()
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(8.))
                    .child(heading("plus", tr("workspace.new"), tr("workspace.new.tip")))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(div().flex_1().min_w_0().child(Input::new(&s.name).h(px(28.)).text_size(px(12.))))
                            .child(button("space-parent", tr("workspace.where"), Some("folder"), Look::Plain).click(cx.listener(
                                |s, _, window, cx| {
                                    s.pick_folder(tr("settings.choose"), window, cx, |s, folder, _, cx| {
                                        if let Some(d) = &mut s.spaces {
                                            d.parent = folder;
                                        }
                                        cx.notify();
                                    })
                                },
                            ))),
                    )
                    .child(note(about).when(wrong, |d| d.text_color(rgb(ORANGE))))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(button("add-space", tr("workspace.open"), None, Look::Quiet).tip(tr("workspace.open.tip")).click(cx.listener(
                                |s, _, window, cx| {
                                    s.pick_folder(tr("settings.choose"), window, cx, |s, folder, window, cx| s.add_space(folder, window, cx))
                                },
                            )))
                            .child(
                                button("make-space", tr("create.go"), Some("plus"), Look::Main)
                                    .click_if(place.is_ok(), cx.listener(|s, _, window, cx| s.make_space(window, cx))),
                            ),
                    ),
            );
        assets_page::overlay("spaces", cx).child(rise(card, "spaces-card-in", 10.))
    }
}

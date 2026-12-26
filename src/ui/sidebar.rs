//! Every episode, newest on top and the oldest at the bottom.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::{fill, tr};

/// Where a right-click opened the episode menu, and which episode it is for.
#[derive(Clone)]
pub(super) struct RowMenu {
    pub id: String,
    pub at: Point<Pixels>,
}

impl Studio {
    pub(super) fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.visible(cx).len();
        // only the rows in sight are built: while a file is dragged over the window all of it is drawn at every move
        let rows = uniform_list("episodes", count, cx.processor(|s, sight: std::ops::Range<usize>, _, cx| {
            let seen: Vec<&Episode> = s.visible(cx).into_iter().skip(sight.start).take(sight.len()).collect();
            seen.into_iter().map(|e| div().w_full().pb(px(2.)).child(s.episode_row(e, cx))).collect::<Vec<_>>()
        }));
        div()
            .w(px(246.))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .bg(rgb(SIDE))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    // room for the buttons macOS puts there
                    .pt(px(if studio::system::MAC { 38. } else { 12. }))
                    .px(px(12.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(img(self.logo.clone()).w(px(104.)).h(px(30.)).flex_none())
                            .child(div().flex_1().mt(px(-2.)).font_family(TITLE).text_size(px(14.)).text_color(rgb(YELLOW)).flex().items_center().gap(px(6.)).child("Studio").when(studio::system::DEV, |d| {
                                d.child(div().font_family(letters()).child(chip("Dev")))
                            }))
                            .child(
                                icon_button("new", "plus", tr("sidebar.new"))
                                    .click(cx.listener(|s, _, window, cx| s.start_create(window, cx))),
                            ),
                    )
                    .child(self.space_row(cx).ml(px(-7.)).mr(px(-7.)))
                    .child(Input::new(&self.search).prefix(icon("search", 12., DIM)).h(px(26.)).text_size(px(12.)))
                    .children(self.category_bar(cx)),
            )
            .child(self.library_row(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px(px(6.))
                    .child(rows.size_full().track_scroll(self.episode_scroll.clone()))
                    .when(count == 0, |d| d.child(note(tr(if self.episodes.is_empty() { "sidebar.empty" } else { "sidebar.nothing" })).absolute().top_0().px(px(8.))))
                    .child(scroll_mark(&self.episode_scroll)),
            )
            .children(self.update_row(cx))
            .child(self.repo_bar(cx))
            .child(self.stage_bar(cx))
    }

    /// What the colours mean, how many there are, and a click to see only those.
    fn stage_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chips = STAGES.iter().filter_map(|stage| {
            let stage = *stage;
            let count = self.episodes.iter().filter(|e| e.stage == stage && e.archived == self.archive).count();
            let on = self.only == Some(stage);
            (count > 0 || on).then(|| {
                div()
                    .id(stage_icon(stage))
                    .debug_selector(|| format!("only-{}", stage_icon(stage)))
                    .h(px(22.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .rounded(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(if on { TEXT } else { DIM }))
                    .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.bg(rgb(RAISED))) })
                    .tip(format!("{}: {}", stage.label(), studio::text::count("settings.episodes", count)))
                    .child(icon(stage_icon(stage), 12., stage_color(stage)))
                    .child(count.to_string())
                    .click(cx.listener(move |s, _, _, cx| {
                        s.only = (s.only != Some(stage)).then_some(stage);
                        cx.notify();
                    }))
            })
        });
        let archived = self.episodes.iter().filter(|e| e.archived).count();
        let shelf = (archived > 0).then(|| {
            div()
                .id("archived")
                .debug_selector(|| "archived".into())
                .h(px(22.))
                .px(px(5.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(3.))
                .rounded(px(6.))
                .text_size(px(11.))
                .text_color(rgb(if self.archive { TEXT } else { DIM }))
                .map(|d| if self.archive { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.bg(rgb(RAISED))) })
                .tip(fill(if self.archive { "archive.leave" } else { "archive.show" }, &[("n", &archived.to_string())]))
                .child(icon("archive", 12., DIM))
                .child(archived.to_string())
                .click(cx.listener(|s, _, _, cx| {
                    (s.archive, s.only, s.category) = (!s.archive, None, None);
                    s.episode_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }))
        });
        div()
            .h(px(FOOTER))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(rgb(LINE))
            .child(div().flex().items_center().children(chips).children(shelf))
            .child(
                div()
                    .id("app-version")
                    .debug_selector(|| "app-version".into())
                    .flex_none()
                    .font_family(letters())
                    .child(chip(studio::update::VERSION)),
            )
    }

    /// What all episodes share, above them.
    fn library_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.in_library();
        let agent = self.agents.get(library::ID);
        let asks = agent.is_some_and(|l| !l.session.asks.is_empty());
        div().px(px(6.)).pb(px(5.)).mb(px(5.)).border_b_1().border_color(rgb(LINE)).child(
            div()
                .id(library::ID)
                .debug_selector(|| library::ID.into())
                .flex()
                .items_center()
                .h(px(26.))
                .px(px(7.))
                .gap(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(rgba(CLEAR))
                .text_size(px(12.5))
                .map(|d| if selected { d.bg(rgb(ACTIVE)).font_weight(FontWeight::MEDIUM) } else { d.hover(|s| s.bg(rgb(RAISED))) })
                .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(YELLOW)).bg(rgb(RAISED)))
                .on_drop(cx.listener(|s, files: &ExternalPaths, window, cx| {
                    s.open_library(window, cx);
                    if s.in_library() {
                        s.give(Clip::Files(files.paths().to_vec()), cx);
                    }
                }))
                .tip(tr("library.tip"))
                .click(cx.listener(|s, _, window, cx| s.open_library(window, cx)))
                .child(match agent.and_then(Live::working) {
                    Some(started) => spinner(13., started).into_any_element(),
                    None => icon("layers", 13., YELLOW).into_any_element(),
                })
                .child(div().flex_1().child(tr("library.title")))
                .when(asks, |d| d.child(div().size(px(6.)).flex_none().rounded_full().bg(rgb(ORANGE)))),
        )
    }

    fn episode_row(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selected.as_ref() == Some(&ep.id);
        let live = ep.stage != Stage::Published;
        let crew = self.crew_of(ep);
        let agent = self.agents.get(&ep.id);
        let asks = agent.is_some_and(|l| !l.session.asks.is_empty());
        let running = self.job.as_ref().filter(|j| j.ep == ep.id).map(|j| j.started).or(agent.and_then(Live::working));
        let (id, dropped) = (ep.id.clone(), ep.id.clone());
        div()
            .id(SharedString::from(ep.id.clone()))
            .debug_selector(|| ep.id.clone())
            .group("episode")
            .flex()
            .flex_none()
            .items_center()
            .h(px(26.))
            .px(px(7.))
            .gap(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .border_1()
            .border_color(rgba(CLEAR))
            .text_size(px(12.5))
            .text_color(rgb(if live || selected { TEXT } else { DIM }))
            .relative()
            .when(!selected, |d| d.hover(|s| s.bg(rgb(RAISED))))
            .when(selected, |d| {
                let light = div().absolute().inset(px(-1.)).rounded(px(6.)).bg(rgb(ACTIVE));
                d.child(fade(light, "selected"))
            })
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(YELLOW)).bg(rgb(RAISED)))
            .on_drop(cx.listener(move |s, files: &ExternalPaths, window, cx| {
                if s.select(dropped.clone(), window, cx) {
                    s.import(files.paths().to_vec(), None, window, cx);
                }
            }))
            .on_click(cx.listener(move |s, _, window, cx| {
                s.select(id.clone(), window, cx);
            }))
            .on_mouse_down(MouseButton::Right, {
                let id = ep.id.clone();
                cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    s.select(id.clone(), window, cx);
                    s.row_menu = Some(RowMenu { id: id.clone(), at: e.position });
                    cx.notify();
                })
            })
            .tip(match crew.is_empty() {
                true => format!("{} ({})", ep.title, ep.stage.label()),
                false => format!("{} ({}) · {}", ep.title, ep.stage.label(), overview_page::names(&crew)),
            })
            .child(if let Some(started) = running {
                spinner(13., started).into_any_element()
            } else {
                pop(stage_icon(ep.stage), 13., stage_color(ep.stage)).into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().one_line().when(selected, |d| d.font_weight(FontWeight::MEDIUM)).child(ep.title.clone())),
            )
            // who worked on it last, and how many others did
            .children(crew.first().map(|id| {
                let more = if crew.len() > 1 { format!("+{}", crew.len() - 1) } else { String::new() };
                div().debug_selector(|| format!("crew-{}", ep.id)).child(chip(format!("{}{more}", studio::crew::short(id))))
            }))
            // it cannot go on without an answer
            .when(asks, |d| d.child(div().size(px(6.)).flex_none().rounded_full().bg(rgb(ORANGE))))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(rgb(DIM))
                    .group_hover("episode", |s| s.invisible())
                    .child(format!("{:02}", ep.number)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(1.))
                    .top(px(1.))
                    .invisible()
                    .group_hover("episode", |s| s.visible())
                    .child(self.row_button(ep, cx)),
            )
    }

    /// The menu a right-click opens on an episode: show its folder.
    pub(super) fn row_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let menu = self.row_menu.clone()?;
        let dir = self.episodes.iter().find(|e| e.id == menu.id)?.dir.clone();
        let view = window.viewport_size();
        let (w, h) = (px(168.), px(34.));
        let x = menu.at.x.min(view.width - w - px(8.)).max(px(8.));
        let y = menu.at.y.min(view.height - h - px(8.)).max(px(8.));
        Some(
            div()
                .id("row-menu")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|s, _, _, cx| {
                    s.row_menu = None;
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(|s, _, _, cx| {
                    s.row_menu = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("row-menu-card")
                        .absolute()
                        .left(x)
                        .top(y)
                        .w(w)
                        .p(px(4.))
                        .rounded(px(8.))
                        .bg(rgb(SIDE))
                        .border_1()
                        .border_color(rgb(LINE))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .id("show-in-finder")
                                .debug_selector(|| "show-in-finder".into())
                                .h(px(26.))
                                .w_full()
                                .px(px(8.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .rounded(px(6.))
                                .text_size(px(12.))
                                .hover(|s| s.bg(rgb(RAISED)))
                                .child(icon("folder", 12., DIM))
                                .child(tr("show_in_finder"))
                                .click(cx.listener(move |s, _, _, cx| {
                                    s.row_menu = None;
                                    #[cfg(not(test))]
                                    cx.reveal_path(&dir);
                                    #[cfg(test)]
                                    let _ = &dir;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }
}

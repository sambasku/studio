//! Every episode, newest on top and the oldest at the bottom.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::tr;

impl Studio {
    pub(super) fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> =
            self.visible(cx).into_iter().map(|e| self.episode_row(e, cx).into_any_element()).collect();
        let empty = rows.is_empty();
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
                    .pt(px(38.))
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
                            .child(div().flex_1().mt(px(-2.)).font_family(TITLE).text_size(px(14.)).text_color(rgb(YELLOW)).child("Studio"))
                            .child(
                                icon_button("new", "plus", tr("sidebar.new"))
                                    .click(cx.listener(|s, _, window, cx| s.start_create(window, cx))),
                            ),
                    )
                    .child(Input::new(&self.search).prefix(icon("search", 12., DIM)).h(px(26.)).text_size(px(12.))),
            )
            .child(
                div().flex_1().min_h_0().child(
                    div()
                        .id("episodes")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.episode_scroll)
                        .px(px(6.))
                        .pb(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(rows)
                        .when(empty, |d| d.child(note(tr("sidebar.nothing")).px(px(8.)))),
                ),
            )
            .child(self.repo_bar(cx))
            .child(self.stage_bar(cx))
    }

    /// What the colours mean, how many there are, and a click to see only those.
    fn stage_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chips = STAGES.iter().filter_map(|stage| {
            let stage = *stage;
            let count = self.episodes.iter().filter(|e| e.stage == stage).count();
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
        div()
            .h(px(FOOTER))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(rgb(LINE))
            .children(chips)
    }

    fn episode_row(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selected.as_ref() == Some(&ep.id);
        let live = ep.stage != Stage::Published;
        let agent = self.agents.get(&ep.id);
        let asks = agent.is_some_and(|l| !l.session.asks.is_empty());
        let running = self.job.as_ref().filter(|j| j.ep == ep.id).map(|j| j.started).or(agent.and_then(Live::working));
        let (id, dropped) = (ep.id.clone(), ep.id.clone());
        div()
            .id(SharedString::from(ep.id.clone()))
            .debug_selector(|| ep.id.clone())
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
            .tip(format!("{} ({})", ep.title, ep.stage.label()))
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
            // it cannot go on without an answer
            .when(asks, |d| d.child(div().size(px(6.)).flex_none().rounded_full().bg(rgb(ORANGE))))
            .child(
                div().flex_none().text_size(px(11.)).text_color(rgb(DIM)).child(format!("{:02}", ep.number)),
            )
    }
}

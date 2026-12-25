//! One category per episode: choosing it, and seeing only the episodes of one.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::{fill, tr};

/// The dialog that chooses the category of an episode.
pub struct Sorting {
    id: String,
    name: Entity<InputState>,
    _sub: Subscription,
}

impl Studio {
    /// Every category in use among these episodes, by name, with how many have it.
    fn categories(&self, of: impl Fn(&Episode) -> bool) -> Vec<(String, usize)> {
        let mut all: std::collections::BTreeMap<String, usize> = Default::default();
        for name in self.episodes.iter().filter(|e| of(e)).filter_map(|e| e.category.clone()) {
            *all.entry(name).or_default() += 1;
        }
        let mut all: Vec<_> = all.into_iter().collect();
        all.sort_by_key(|(name, _)| name.to_lowercase());
        all
    }

    fn ask_category(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.episodes.iter().find(|e| e.id == id).and_then(|e| e.category.clone()).unwrap_or_default();
        self.close_dialogs();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("category.hint")).default_value(now));
        name.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&name, window, |s, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => s.save_typed_category(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.sorting = Some(Sorting { id, name, _sub: sub });
        cx.notify();
    }

    fn save_typed_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typed) = self.sorting.as_ref().map(|s| s.name.read(cx).value().to_string()) else { return };
        self.save_category(&typed, window, cx);
    }

    /// An empty name takes the category away. "fitur" and "Fitur" are the same one.
    fn save_category(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.sorting.take().map(|s| s.id) else { return };
        self.focus.focus(window);
        cx.notify();
        let typed = episode::category_name(typed);
        let same = |t: &String| self.categories(|_| true).into_iter().map(|c| c.0).find(|c| c.to_lowercase() == t.to_lowercase());
        let to = typed.map(|t| same(&t).unwrap_or(t));
        let Some(e) = self.episodes.iter_mut().find(|e| e.id == id) else { return };
        if let Err(why) = episode::set_category(&e.dir, to.as_deref()) {
            return self.fail(fill("save.failed", &[("name", "metadata.json"), ("why", &assets::reason(&why))]), "", cx);
        }
        e.category = to;
        self.look_at_git(cx);
    }

    /// In the header of the episode: its category, or a place to choose one.
    pub(super) fn category_button(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = ep.id.clone();
        div()
            .id("category")
            .debug_selector(|| "category".into())
            .h(px(20.))
            .max_w(px(180.))
            .px(px(6.))
            .mr(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(6.))
            .text_size(px(11.5))
            .text_color(rgb(if ep.category.is_some() { TEXT } else { DIM }))
            .hover(|s| s.bg(rgb(RAISED)))
            .tip(tr("category.tip"))
            .child(icon("hash", 11., if ep.category.is_some() { YELLOW } else { DIM }))
            .child(div().min_w_0().one_line().child(ep.category.clone().unwrap_or_else(|| tr("category.none").into())))
            .click(cx.listener(move |s, _, window, cx| s.ask_category(id.clone(), window, cx)))
    }

    /// Under the search field, once there is a category: a click shows only its episodes.
    pub(super) fn category_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let mut all = self.categories(|e| e.archived == self.archive);
        // the one that is on stays, so it can be turned off
        if let Some(on) = self.category.as_ref().filter(|on| all.iter().all(|(c, _)| c != *on)) {
            all.push((on.clone(), 0));
        }
        let chips = all.iter().map(|(name, n)| {
            let on = self.category.as_ref() == Some(name);
            let name = name.clone();
            div()
                .id(SharedString::from(format!("category-{name}")))
                .debug_selector(|| format!("category-{name}"))
                .h(px(20.))
                .max_w_full()
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(6.))
                .text_size(px(11.))
                .text_color(rgb(if on { TEXT } else { DIM }))
                .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.bg(rgb(RAISED)).hover(|s| s.text_color(rgb(TEXT))) })
                .tip(format!("{name}: {}", studio::text::count("settings.episodes", *n)))
                .child(div().min_w_0().one_line().child(name.clone()))
                .child(div().text_color(rgb(DIM)).child(n.to_string()))
                .click(cx.listener(move |s, _, _, cx| {
                    s.category = (s.category.as_ref() != Some(&name)).then(|| name.clone());
                    s.episode_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }))
        });
        (!all.is_empty()).then(|| div().flex().flex_wrap().gap(px(4.)).children(chips))
    }

    pub(super) fn category_dialog(&self, s: &Sorting, cx: &mut Context<Self>) -> Stateful<Div> {
        let had = self.episodes.iter().any(|e| e.id == s.id && e.category.is_some());
        let known = self.categories(|_| true).into_iter().map(|(name, _)| {
            button(SharedString::from(format!("choose-{name}")), name.clone(), Some("hash"), Look::Plain)
                .click(cx.listener(move |s, _, window, cx| s.save_category(&name, window, cx)))
        });
        let known: Vec<_> = known.collect();
        let card = div()
            .id("category-card")
            .w(px(380.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(LINE))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("category.title")))
            .child(Input::new(&s.name).h(px(28.)).text_size(px(12.)))
            .when(!known.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.)).children(known)))
            .child(note(tr("category.about")))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .when(had, |d| {
                        d.child(
                            button("no-category", tr("category.remove"), None, Look::Quiet)
                                .click(cx.listener(|s, _, window, cx| s.save_category("", window, cx))),
                        )
                    })
                    .child(
                        button("save-category", tr("settings.save"), Some("check"), Look::Main)
                            .click(cx.listener(|s, _, window, cx| s.save_typed_category(window, cx))),
                    ),
            );
        assets_page::overlay("category", cx).child(rise(card, "category-card-in", 10.))
    }
}

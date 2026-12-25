//! Overview: what the episode is about, who appears in it, and what was improved, shown like a list of commits.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::episode::{Part, Role};
use studio::crew;
use studio::history::{Entry, Kind};
use studio::media::clock;
use studio::text::{count, day, tr};

impl Studio {
    pub(super) fn overview_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(rise(
                div()
                    .id("overview")
                    .flex_1()
                    .min_h_0()
                    .px(px(20.))
                    .pt(px(6.))
                    .pb(px(20.))
                    .flex()
                    .items_start()
                    .child(
                        div()
                            .w(relative(0.42))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(about(ep, &self.crew_of(ep)))
                            .child(self.cast(ep)),
                    )
                    .child(self.history_section(cx))
                    .scrolls(),
                SharedString::from(format!("overview-{}", ep.id)),
                6.,
            ))
            .into_any_element()
    }

    fn cast(&self, ep: &Episode) -> impl IntoElement + use<> {
        let sprites = self.root.as_ref().map(|r| r.join("asset_library/sprites"));
        let library = self.root.as_ref().map(|root| studio::library::load(root));
        let rows: Vec<_> = ep.cast.iter().map(|r| role(r, sprites.as_deref(), library.as_ref())).collect();
        section("people", tr("overview.cast"), tr("overview.cast.tip"), ep.cast.len())
            .when(ep.cast.is_empty(), |d| d.child(note(tr("overview.no_cast"))))
            .child(div().flex().flex_col().gap(px(10.)).pt(px(4.)).children(rows))
    }

    fn history_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut groups: Vec<(Option<chrono::NaiveDate>, bool, Vec<AnyElement>)> = vec![];
        for (i, e) in self.history.iter().enumerate() {
            let (date, open) = (e.date, e.kind == Kind::Open);
            if groups.last().is_none_or(|(d, o, _)| *d != date || *o != open) {
                groups.push((date, open, vec![]));
            }
            let first = groups.last().is_none_or(|g| g.2.is_empty());
            let row = self.entry(i, e, first, cx).into_any_element();
            groups.last_mut().expect("just added").2.push(row);
        }
        let groups = groups.into_iter().map(|(date, open, rows)| {
            let when = date.map(day).unwrap_or_default();
            let title = if open { tr("history.open").to_string() } else { when };
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(note(title).text_color(rgb(if open { ORANGE } else { DIM })))
                .child(
                    div().flex().flex_col().rounded(px(8.)).border_1().border_color(rgb(LINE)).overflow_hidden().children(rows),
                )
        });
        section("commit", tr("overview.history"), tr("overview.history.tip"), self.history.len())
            // a set width: gpui 0.2 measures a growing column at zero first, and one-line text never recovers from that
            .w(relative(0.58))
            .flex_none()
            .pl(px(28.))
            .when(self.history.is_empty(), |d| d.child(note(tr("overview.no_history"))))
            .child(div().flex().flex_col().gap(px(12.)).pt(px(2.)).children(groups))
    }

    fn entry(&self, i: usize, e: &Entry, first: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = format!("{:?} {} {} {:?}", e.kind, e.label, e.title, e.date.filter(|_| e.kind == Kind::Agent));
        let open = self.open_entries.contains(&key);
        let (glyph, color) = match e.kind {
            Kind::Improved => ("spark", YELLOW),
            Kind::Open => ("target", ORANGE),
            Kind::Commit => ("commit", DIM),
            Kind::Agent => ("terminal", GREEN),
        };
        let under = match e.kind {
            Kind::Commit | Kind::Agent => e.who.clone(),
            _ if e.points.len() == 1 => e.points[0].text.clone(),
            _ => count("history.points", e.points.len()),
        };
        let more = !e.points.is_empty();
        let points = e.points.iter().map(|p| {
            div()
                .flex()
                .gap(px(8.))
                .child(div().mt(px(6.)).size(px(4.)).flex_none().rounded_full().bg(rgb(color)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .when(!p.rule.is_empty() && p.rule != e.title, |d| d.child(div().text_color(rgb(TEXT)).child(p.rule.clone())))
                        .child(
                            div()
                                .text_color(rgb(DIM))
                                .when(e.kind == Kind::Commit, |d| d.font_family(code()).text_size(px(11.)))
                                .child(p.text.clone()),
                        ),
                )
        });
        div()
            .id(("entry", i))
            .debug_selector(|| format!("entry-{i}"))
            .when(!first, |d| d.border_t_1().border_color(rgb(LINE)))
            .child(
                div()
                    .id(("entry-head", i))
                    .px(px(10.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .hover(|s| s.bg(rgb(RAISED)))
                    .child(icon(glyph, 13., color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(17.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .when(!open, |d| d.one_line())
                                    .child(e.title.clone()),
                            )
                            .child(note(under).when(!open, |d| d.one_line()).when(open && !matches!(e.kind, Kind::Commit | Kind::Agent), |d| d.hidden())),
                    )
                    .when(!e.label.is_empty(), |d| {
                        d.child(chip(e.label.clone()).when(e.kind == Kind::Commit, |d| d.font_family(code())))
                    })
                    .when(more, |d| {
                        d.child(arrow(open)).click(cx.listener(move |s, _, _, cx| {
                            if !s.open_entries.remove(&key) {
                                s.open_entries.insert(key.clone());
                            }
                            cx.notify();
                        }))
                    }),
            )
            .when(open, |d| {
                let inside = div().pl(px(32.)).pr(px(12.)).pb(px(10.)).pt(px(2.)).flex().flex_col().gap(px(7.)).children(points);
                d.child(rise(inside, ("entry-in", i), -4.))
            })
    }

    /// The agents that worked on an episode, the latest first.
    pub(super) fn crew_of(&self, ep: &Episode) -> Vec<String> {
        let mut all = crew::agents(ep.stints.iter().chain(self.signed.get(&ep.id).into_iter().flatten()));
        // begun by one that has not been written down yet
        if let Some(live) = self.agents.get(&ep.id).filter(|l| l.session.has_agent() && (ep.is_draft() || crew::has_edited(&l.session))) {
            let id = live.session.agent().id;
            if !all.iter().any(|a| a == id) {
                all.insert(0, id.into());
            }
        }
        all
    }

    /// Read the history of the selected episode again, in the background.
    pub(super) fn load_history(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(id)) = (self.root.clone(), self.selected.clone()) else { return };
        let (wanted, asked) = (id.clone(), root.clone());
        let work = cx.background_executor().spawn(async move { (studio::history::load(&root, &id), crew::from_git(&root)) });
        cx.spawn(async move |this, cx| {
            let (all, signed) = work.await;
            let _ = this.update(cx, |s, cx| {
                if s.root.as_ref() == Some(&asked) && s.signed != signed {
                    s.signed = signed;
                    cx.notify();
                }
                if s.selected.as_ref() == Some(&wanted) && s.history != all {
                    s.history = all;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

pub(super) fn names(crew: &[String]) -> String {
    crew.iter().map(|id| crew::name(id)).collect::<Vec<_>>().join(", ")
}

/// A titled part of a page with the number of things in it.
fn section(glyph: &'static str, title: &'static str, tip: &'static str, n: usize) -> Div {
    let head = div().h(px(24.)).flex().items_center().gap(px(7.)).child(heading(glyph, title, tip));
    div().flex().flex_col().gap(px(2.)).child(head.when(n > 0, |d| d.child(chip(n.to_string()))))
}

fn about(ep: &Episode, crew: &[String]) -> impl IntoElement + use<> {
    let fact = |glyph, text: String| {
        div().flex().items_center().gap(px(5.)).child(icon(glyph, 12., DIM)).child(note(text).text_color(rgb(TEXT)))
    };
    let lines: usize = ep.cast.iter().map(|r| r.lines).sum();
    let facts = [
        ep.date.map(|d| fact("calendar", day(d))),
        ep.seconds.map(|s| fact("clock", clock(s))),
        ep.music.as_ref().map(|m| fact("music", m.trim_end_matches(".mp3").replace('_', " "))),
        (lines > 0).then(|| fact("words", count("overview.lines", lines))),
        (!crew.is_empty()).then(|| fact("spark", names(crew))),
    ];
    section("book", tr("overview.about"), "", 0)
        .child(
            div()
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(rgb(if ep.about.is_some() { TEXT } else { DIM }))
                .child(ep.about.clone().unwrap_or_else(|| tr("overview.no_about").into())),
        )
        .child(div().pt(px(6.)).flex().flex_wrap().gap_x(px(14.)).gap_y(px(4.)).children(facts.into_iter().flatten()))
}

fn role(r: &Role, sprites: Option<&Path>, library: Option<&studio::library::Library>) -> impl IntoElement + use<> {
    let (part, color) = match r.part {
        Part::Presenter => (tr("cast.presenter"), YELLOW),
        Part::Partner => (tr("cast.partner"), ORANGE),
        Part::Supporting => (tr("cast.supporting"), DIM),
    };
    let gender = library.and_then(|l| studio::library::gender_of(l, &r.name)).map(|g| tr(if g == "wanita" { "cast.female" } else { "cast.male" }));
    let face = sprites.map(|s| s.join(&r.name).join("head/head_smile.png")).filter(|p| p.is_file());
    let mut letters = r.name.chars();
    let name: String = letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
    div()
        .flex()
        .items_start()
        .gap(px(10.))
        .child(
            div().size(px(38.)).flex_none().flex().items_end().justify_center().rounded(px(8.)).bg(rgb(RAISED)).overflow_hidden().map(
                |d| match face {
                    Some(f) => d.child(img(f).h(px(35.)).w(px(35.)).object_fit(ObjectFit::Contain)),
                    None => d.items_center().child(icon("user", 18., DIM)),
                },
            ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(div().text_size(px(12.5)).line_height(px(18.)).font_weight(FontWeight::MEDIUM).child(name))
                        .child(note(part).text_color(rgb(color)))
                        .children(gender.map(|g| note(g).text_color(rgb(DIM))))
                        .child(div().flex_1())
                        .when(r.lines > 0, |d| d.child(note(count("overview.lines", r.lines)))),
                )
                .when(!r.note.is_empty(), |d| d.child(note(r.note.clone()))),
        )
}

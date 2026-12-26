//! Library: what all episodes share. Feedback on the guides, a new character or song goes to an agent from here.
use super::theme::*;
use super::widgets::*;
use super::*;
use gpui_component::text::TextView;
use studio::library::{self, Character, Guide, Library, Song};
use studio::text::{fill, tr};

#[derive(Default)]
pub struct Shelf {
    pub all: Library,
    /// the guide being read, with its text
    pub reading: Option<(Guide, SharedString)>,
    /// that guide is in the editor
    pub editing: bool,
    /// copies in the inbox that go along with the next message
    pub given: Vec<PathBuf>,
}

impl Studio {
    pub(super) fn in_library(&self) -> bool {
        self.selected.as_deref() == Some(library::ID)
    }

    /// The guides, characters and songs as they are on disk, again while the page is open.
    pub(super) fn look_at_library(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone().filter(|_| self.in_library()) else { return };
        let reading = self.shelf.reading.as_ref().map(|(g, _)| g.path.clone());
        let work = cx.background_executor().spawn(async move { (library::load(&root), reading.map(|p| (library::text(&p), p))) });
        cx.spawn(async move |this, cx| {
            let (all, text) = work.await;
            let _ = this.update(cx, |s, cx| {
                let mut news = s.shelf.all != all;
                s.shelf.all = all;
                // an agent may be changing the very guide that is open
                if let (Some((g, shown)), Some((text, path))) = (&mut s.shelf.reading, text)
                    && g.path == path
                    && shown.as_ref() != text
                {
                    *shown = text.into();
                    news = true;
                }
                if news {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn open_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.root.is_some() && self.select(library::ID.into(), window, cx) {
            self.look_at_library(cx);
        }
    }

    /// The guide the editor belongs to while the library is open.
    pub(super) fn guide_in_editor(&self) -> Option<PathBuf> {
        self.shelf.reading.as_ref().filter(|_| self.shelf.editing).map(|(g, _)| g.path.clone())
    }

    /// Only the rules of its own can be changed in a workspace: the rest belongs to the main content.
    fn borrowed(&self, guide: &Guide) -> bool {
        self.main_of().is_some() && guide.name != "AGENTS.md"
    }

    /// Show a guide to read or to edit, or none. What was typed is saved first; when that cannot be, nothing changes.
    pub(super) fn show_guide(&mut self, guide: Option<Guide>, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save(window, cx) {
            return;
        }
        self.shelf.editing = edit && guide.as_ref().is_some_and(|g| !self.borrowed(g));
        self.shelf.reading = guide.map(|g| (g.clone(), library::text(&g.path).into()));
        self.load_doc(window, cx);
        if self.shelf.editing {
            self.editor.update(cx, |e, cx| e.focus(window, cx));
        }
        cx.notify();
    }

    /// Files for the agent: copied now, and sent with the next message.
    pub(super) fn give(&mut self, clip: Clip, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        let work = cx.background_executor().spawn(async move {
            match clip {
                Clip::Files(files) => library::give(&root, &files),
                Clip::Image(data, ext) => library::give_image(&root, &data, ext).map(|f| vec![f]),
            }
        });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            this.update(cx, |s, cx| match done {
                Ok(files) => {
                    s.shelf.given.extend(files);
                    cx.notify();
                }
                Err(e) => s.fail(fill("library.not_given", &[("why", &assets::reason(&e))]), "", cx),
            })
        })
        .detach();
    }

    pub(super) fn send_from_library(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone().unwrap_or_default();
        let given = std::mem::take(&mut self.shelf.given);
        let names = given.iter().map(|f| f.strip_prefix(&root).unwrap_or(f).to_string_lossy().replace('\\', "/"));
        let names: Vec<String> = names.collect();
        let guide = self.shelf.reading.as_ref().map(|(g, _)| g.name.clone());
        self.show_guide(None, false, window, cx);
        let shown: Vec<&str> = std::iter::once(text).chain(guide.as_deref()).chain(names.iter().map(String::as_str)).collect();
        let prompt = studio::agent::library_prompt(text, guide.as_deref(), &names);
        self.ask_agent(&shown.join("\n"), prompt, window, cx);
    }

    // ---------------------------------------------------------------- page

    pub(super) fn library_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let start = match self.shelf.reading.clone() {
            Some((guide, _)) if self.shelf.editing => self.guide_editor(guide, cx).into_any_element(),
            Some((guide, text)) => self.reader(&guide, text, window, cx).into_any_element(),
            None => self.library_start(cx).into_any_element(),
        };
        let reading = self.shelf.reading.is_some();
        let session = self.agent_view(library::ID, false, reading, start, cx);
        let head = div()
            .px(px(20.))
            .pt(px(20.))
            .pb(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .child(icon("layers", 14., YELLOW))
            .child(
                div()
                    .id("library-title")
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .tip(tr("library.tip"))
                    .child(tr("library.title")),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().flex_1().min_w_0().h_full().child(session))
                    .child(self.shelf_panel(cx)),
            )
            .into_any_element()
    }

    /// Nothing asked yet: what this place is for. A card begins the message, the person ends it.
    fn library_start(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let own = self.main_of().is_none();
        let card = |id: &'static str, glyph, title: &'static str, about: &'static str, begin: &'static str| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                // narrower in a small window
                .flex_1()
                .min_w_0()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(SIDE))
                .hover(|s| s.bg(rgb(RAISED)))
                .child(icon(glyph, 16., YELLOW))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(note(about))
                .click(cx.listener(move |s, _, window, cx| {
                    s.composer.update(cx, |i, cx| {
                        i.set_value(begin, window, cx);
                        i.focus(window, cx);
                    })
                }))
        };
        div()
            .size_full()
            .px(px(20.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(note(tr(if own { "library.start" } else { "library.start.workspace" })).text_center())
            .child(
                div()
                    .w_full()
                    .max_w(px(476.))
                    .flex()
                    .gap(px(10.))
                    .child(card("begin-guide", "book", tr("library.guide"), tr("library.guide.tip"), tr("library.guide.begin")))
                    // the characters and the music of a workspace are those of the main folder
                    .when(own, |d| {
                        d.child(card("begin-character", "user", tr("library.character"), tr("library.character.tip"), tr("library.character.begin")))
                            .child(card("begin-song", "music", tr("library.song"), tr("library.song.tip"), tr("library.song.begin")))
                    }),
            )
    }

    fn reader(&self, guide: &Guide, text: SharedString, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let borrowed = self.borrowed(guide);
        let edit = guide.clone();
        let id = SharedString::from(format!("guide-{}", guide.name));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(20.))
                    .h(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("book", 12., YELLOW))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(guide.name.clone()))
                    .child(div().flex_1())
                    .child(if borrowed {
                        div().id("borrowed").child(note(tr("library.borrowed"))).tip(tr("library.borrowed.tip")).into_any_element()
                    } else {
                        button("edit-guide", tr("library.edit"), Some("pencil"), Look::Plain)
                            .click(cx.listener(move |s, _, window, cx| s.show_guide(Some(edit.clone()), true, window, cx)))
                            .into_any_element()
                    })
                    .child(
                        icon_button("close-guide", "close", tr("close"))
                            .click(cx.listener(|s, _, window, cx| s.show_guide(None, false, window, cx))),
                    ),
            )
            .child(
                div().flex_1().min_h_0().px(px(20.)).pb(px(8.)).text_size(px(12.5)).line_height(px(19.)).child(
                    TextView::markdown(id, text, window, cx).style(reading(0.6)).selectable(true).scrollable(true),
                ),
            )
    }

    /// The whole file, also the lines the reader leaves out.
    fn guide_editor(&self, guide: Guide, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let dirty = self.dirty(cx);
        let conflict = self.opened.as_ref().is_some_and(|o| o.conflict);
        div()
            .size_full()
            .px(px(20.))
            .pb(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("pencil", 12., YELLOW))
                    .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(guide.name.clone()))
                    .child(div().flex_1())
                    .when(dirty, |d| {
                        d.child(note(tr("doc.unsaved"))).child(
                            button("save-guide", tr("save"), Some("check"), Look::Main).tip(tr("save.tip")).click_if(
                                !conflict,
                                cx.listener(|s, _, window, cx| {
                                    s.save(window, cx);
                                }),
                            ),
                        )
                    })
                    .child(
                        button("done-guide", tr("library.done"), None, Look::Plain)
                            .tip(tr("library.done.tip"))
                            .click(cx.listener(move |s, _, window, cx| s.show_guide(Some(guide.clone()), false, window, cx))),
                    ),
            )
            .children(conflict.then(|| self.conflict_bar(cx)))
            .child(div().flex_1().min_h_0().child(Input::new(&self.editor).h_full().text_size(px(13.)).p(px(10.))))
    }

    /// Files that go along with the next message.
    pub(super) fn given_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let guide = self.shelf.reading.as_ref().map(|(g, _)| tag("book", g.name.clone()));
        let files = self.shelf.given.iter().enumerate().map(|(i, f)| {
            tag("tray", f.file_name().unwrap_or_default().to_string_lossy().into_owned()).child(
                icon_button(("take-back", i), "close", tr("library.take_back")).size(px(16.)).click(cx.listener(move |s, _, _, cx| {
                    if i < s.shelf.given.len() {
                        // only the copy; the person's own file is where it was
                        let _ = std::fs::remove_file(s.shelf.given.remove(i));
                    }
                    cx.notify();
                })),
            )
        });
        let all: Vec<Div> = guide.into_iter().chain(files).collect();
        (!all.is_empty()).then(|| div().px(px(20.)).pb(px(8.)).flex().flex_none().flex_wrap().gap(px(6.)).children(all))
    }

    fn shelf_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Library { guides, characters, songs } = &self.shelf.all;
        let part = |glyph, title, tip, n: usize| {
            div().h(px(24.)).flex().items_center().gap(px(7.)).child(heading(glyph, title, tip)).child(chip(n.to_string()))
        };
        let guides: Vec<_> = guides.iter().map(|g| self.guide_row(g, cx).into_any_element()).collect();
        let people: Vec<_> = characters.iter().map(|c| character_tile(c).into_any_element()).collect();
        let rows: Vec<_> = songs.iter().map(|t| self.song_row(t, cx).into_any_element()).collect();
        let folder = |id: &'static str, path: &str| {
            let dir = self.root.clone().unwrap_or_default().join(path);
            icon_button(id, "folder", tr("show_in_finder")).click(move |_, _, cx| cx.open_with_system(&dir))
        };
        div()
            .id("shelf")
            .w(px(270.))
            .h_full()
            .flex_none()
            .px(px(14.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .border_l_1()
            .border_color(rgb(LINE))
            .child(
                part("book", tr("library.guides"), tr("library.guides.tip"), guides.len())
                    .child(div().flex_1())
                    .child(folder("guides-folder", "skill")),
            )
            .children(guides)
            .child(
                part("people", tr("library.characters"), tr("library.characters.tip"), people.len())
                    .mt(px(12.))
                    .child(div().flex_1())
                    .child(folder("sprites-folder", "asset_library/sprites")),
            )
            .child(div().flex().flex_wrap().gap(px(6.)).children(people))
            .child(
                part("music", tr("library.songs"), tr("library.songs.tip"), rows.len())
                    .mt(px(12.))
                    .child(div().flex_1())
                    .child(folder("songs-folder", "asset_library/backsound")),
            )
            .children(rows)
            .scrolls()
    }

    fn guide_row(&self, g: &Guide, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.shelf.reading.as_ref().is_some_and(|(r, _)| r.path == g.path);
        let guide = g.clone();
        let name = SharedString::from(g.name.clone());
        div()
            .id(name.clone())
            .debug_selector(|| name.to_string())
            .mx(px(-7.))
            .px(px(7.))
            .h(px(25.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .text_size(px(12.))
            .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.bg(rgb(RAISED))) })
            .tip(g.title.clone())
            .child(icon("script", 12., if on { YELLOW } else { DIM }))
            .child(div().one_line().child(g.name.clone()))
            .click(cx.listener(move |s, _, window, cx| {
                let shut = s.shelf.reading.as_ref().is_some_and(|(r, _)| r.path == guide.path);
                s.show_guide((!shut).then(|| guide.clone()), false, window, cx);
            }))
    }

    fn song_row(&self, song: &Song, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let playing = self.player.as_ref().filter(|p| p.path == song.path);
        let on = playing.is_some_and(|p| !p.paused);
        let path = song.path.clone();
        div()
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        lit_button(
                            SharedString::from(song.path.to_string_lossy().into_owned()),
                            if on { "pause" } else { "play" },
                            tr(if on { "audio.pause" } else { "audio.play" }),
                            if playing.is_some() { YELLOW } else { TEXT },
                        )
                        .click(cx.listener(move |s, _, _, cx| s.toggle_play(&path, cx))),
                    )
                    .child(div().flex_1().min_w_0().text_size(px(12.)).child(div().one_line().child(song.title.clone())))
                    .when(!song.status.is_empty(), |d| d.child(chip(song.status.clone()))),
            )
            .children(playing.map(|p| self.progress(p, cx)))
    }
}

/// Something that goes along with the message.
fn tag(glyph: &'static str, name: String) -> Div {
    div()
        .h(px(22.))
        .pl(px(7.))
        .pr(px(5.))
        .flex()
        .items_center()
        .gap(px(5.))
        .rounded(px(6.))
        .bg(rgb(RAISED))
        .text_size(px(11.5))
        .child(icon(glyph, 11., DIM))
        .child(name)
}

fn character_tile(c: &Character) -> impl IntoElement + use<> {
    let dir = c.dir.clone();
    let tip = match c.gender.as_deref() {
        Some("wanita") => format!("{} · {}", c.name, tr("cast.female")),
        Some("pria") => format!("{} · {}", c.name, tr("cast.male")),
        _ => c.name.clone(),
    };
    div()
        .id(SharedString::from(c.name.clone()))
        .w(px(55.))
        .py(px(5.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(3.))
        .rounded(px(8.))
        .bg(rgb(SIDE))
        .hover(|s| s.bg(rgb(RAISED)))
        // only the height: with a width too, gpui keeps the shape of the picture by making it taller
        .child(div().h(px(40.)).children(c.picture.clone().map(|p| img(p).h(px(40.)))))
        .child(div().text_size(px(11.)).text_color(rgb(DIM)).child(c.name.clone()))
        .tip(tip)
        .click(move |_, _, cx| cx.open_with_system(&dir))
}

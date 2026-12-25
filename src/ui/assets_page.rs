//! Bahan: audio, screens and the checklist. Files can be dropped anywhere on the page.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::episode::{Audio, Media, Place, VIDEO, has_ext};
use studio::media::{clock, size};
use studio::needs::Need;

const TILE: f32 = 96.;
/// Rows of separate clips shown before "Tampilkan semua".
const FEW: usize = 5;

impl Studio {
    pub(super) fn assets_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        let missing = ep.needs.iter().filter(|n| n.required && !n.done).count();
        let status = if ep.published {
            "Sudah diunggah".into()
        } else if ep.audio.is_empty() {
            "Belum ada suara".into()
        } else if missing > 0 {
            format!("Kurang {missing} layar wajib")
        } else {
            String::new()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(rise(
                div()
                    .id("assets")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .pt(px(6.))
                    .pb(px(16.))
                    .flex()
                    .items_start()
                    .gap(px(24.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(self.audio_section(ep, cx))
                            .child(self.screen_section(ep, cx)),
                    )
                    .child(self.needs_section(ep, cx)),
                SharedString::from(format!("bahan-{}", ep.id)),
                6.,
            ))
            .child(
                footer(status, "")
                    .child(
                        button("paste", "Tempel", Some("paste"), Look::Plain)
                            .tip("Tempel gambar atau file dari clipboard (⌘V).")
                            .click(cx.listener(|s, _, window, cx| s.paste_button(None, window, cx))),
                    )
                    .child(
                        button("pick", "Tambah file", Some("plus"), Look::Main)
                            .tip("Pilih suara, gambar, atau rekaman layar. File juga bisa diseret ke mana saja di halaman ini.")
                            .click(cx.listener(|s, _, window, cx| s.pick_files(None, window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn audio_section(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let clips = ep.audio.iter().filter(|a| a.place == Place::Original).count();
        let hidden = if self.all_audio { 0 } else { clips.saturating_sub(FEW) };
        let shown = ep.audio.len() - hidden;
        let rows: Vec<_> = ep.audio[..shown].iter().map(|a| self.audio_row(a, cx)).collect();
        let none_in_use = !ep.audio.is_empty() && !ep.audio.iter().any(|a| a.in_use);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(heading("wave", "Suara", "MP3, WAV, atau M4A. Suara tunggal yang baru masuk langsung dipakai, yang lama pindah ke input/asli."))
                    .when(none_in_use, |d| {
                        let (text, tip) = if clips > 1 {
                            ("Belum dirakit", "Klip-klip ini belum jadi satu narasi, jadi produksi belum bisa memakainya.")
                        } else {
                            ("Belum dipakai", "Klik Pakai kalau rekaman ini sudah cocok.")
                        };
                        d.child(
                            div()
                                .id("unused")
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.5))
                                .text_color(rgb(ORANGE))
                                .tip(tip)
                                .child(icon("alert", 11., ORANGE))
                                .child(text),
                        )
                    })
                    .child(div().flex_1())
                    .when(hidden > 0 || (self.all_audio && clips > FEW), |d| {
                        let label = if self.all_audio { "Ringkas" } else { "Semua klip" };
                        d.child(button("all-audio", label, None, Look::Quiet).mr(px(-8.)).click(cx.listener(
                            |s, _, _, cx| {
                                s.all_audio = !s.all_audio;
                                cx.notify();
                            },
                        )))
                    }),
            )
            .when(ep.audio.is_empty(), |d| {
                d.child(
                    div()
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_dashed()
                        .border_color(rgb(LINE))
                        .child(icon("mic", 14., DIM))
                        .child(note("Seret suara ke sini")),
                )
            })
            .when(!rows.is_empty(), |d| d.child(div().mx(px(-8.)).flex().flex_col().children(rows)))
    }

    fn audio_row(&self, a: &Audio, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = SharedString::from(a.file.path.to_string_lossy().into_owned());
        let playing = self.player.as_ref().filter(|p| p.path == a.file.path);
        let length = self.lengths.get(&stamp(&a.file)).copied();
        let time = match (playing, length) {
            (Some(p), Some(l)) => format!("{} / {}", clock(p.started.elapsed().as_secs_f64().min(l)), clock(l)),
            (None, Some(l)) => clock(l),
            _ => String::new(),
        };
        let place = match a.place {
            Place::Input => "input",
            Place::Original => "input/asli",
            Place::VoiceStudio => "input/voicestudio",
        };
        let (play, take, show, bin) = (a.file.path.clone(), a.clone(), a.file.path.clone(), a.file.path.clone());
        div()
            .id(key.clone())
            .group("audio")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(28.))
            .pl(px(4.))
            .pr(px(8.))
            .rounded(px(8.))
            .hover(|s| s.bg(rgb(RAISED)))
            .child(
                div()
                    .id("play")
                    .size(px(22.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .hover(|s| s.bg(rgb(LINE)))
                    .child(if playing.is_some() {
                        equalizer().into_any_element()
                    } else {
                        pop("play", 12., TEXT).into_any_element()
                    })
                    .click(cx.listener(move |s, _, _, cx| s.toggle_play(&play, cx))),
            )
            .child(
                div()
                    .id("file")
                    .flex_1()
                    .min_w_0()
                    .tip(format!("{place}/{}", a.file.name))
                    .child(div().one_line().text_size(px(12.5)).child(short_name(&a.file.name).to_string())),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .invisible()
                    .group_hover("audio", |s| s.visible())
                    .child(
                        icon_button("reveal", "folder", "Tampilkan di Finder")
                            .click(move |_, _, cx| cx.reveal_path(&show)),
                    )
                    .child(
                        icon_button("bin", "trash", "Buang ke Trash")
                            .click(cx.listener(move |s, _, window, cx| s.throw_away(&bin, window, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(12.))
                    .text_size(px(11.5))
                    .text_color(rgb(DIM))
                    .child(size(a.file.size))
                    .when(!time.is_empty(), |d| d.child(div().text_color(rgb(TEXT)).child(time))),
            )
            .child(div().w(px(64.)).flex().flex_none().justify_end().child(if a.in_use {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(rgb(GREEN))
                    .child(pop("check", 12., GREEN))
                    .child("Dipakai")
                    .into_any_element()
            } else {
                button("use", "Pakai", None, Look::Quiet)
                    .tip("Jadikan narasi untuk produksi. Yang dipakai sekarang pindah ke input/asli.")
                    .mr(px(-8.))
                    .click_if(self.job.is_none(), cx.listener(move |s, _, window, cx| s.use_audio(&take, window, cx)))
                    .into_any_element()
            }))
    }

    fn screen_section(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tiles: Vec<_> = ep.screens.iter().map(|f| self.tile(f, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().h(px(24.)).flex().items_center().child(heading("image", "Layar", "Screenshot dan rekaman layar. Klik untuk melihat besar, arahkan kursor untuk ganti nama atau membuang.")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("add-screen")
                            .w(px(TILE))
                            .h(px(TILE * 16. / 9.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .p(px(8.))
                            .rounded(px(8.))
                            .border_1()
                            .border_dashed()
                            .border_color(rgb(LINE))
                            .hover(|s| s.bg(rgb(RAISED)).border_color(rgb(DIM)))
                            .child(icon("plus", 16., YELLOW))
                            .child(note("Tambah"))
                            .tip("Klik, seret, atau tempel gambar (⌘V).")
                            .click(cx.listener(|s, _, window, cx| s.pick_files(None, window, cx))),
                    )
                    .children(tiles),
            )
    }

    fn tile(&self, f: &Media, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let movie = has_ext(&f.path, &VIDEO);
        let thumb = self.thumbs.get(&stamp(f)).cloned();
        let naming = self.rename.as_ref().filter(|r| r.path == f.path).map(|r| r.input.clone());
        let (open, name, bin) = (f.path.clone(), f.path.clone(), f.path.clone());
        div()
            .id(SharedString::from(f.path.to_string_lossy().into_owned()))
            .group("tile")
            .w(px(TILE))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .id("picture")
                    .relative()
                    .w(px(TILE))
                    .h(px(TILE * 16. / 9.))
                    .rounded(px(8.))
                    .bg(rgb(SIDE))
                    .border_1()
                    .border_color(rgb(LINE))
                    .overflow_hidden()
                    .hover(|s| s.border_color(rgb(DIM)))
                    .children(thumb.map(|t| fade(img(t).size_full().rounded(px(7.)).object_fit(ObjectFit::Contain), "thumb")))
                    .when(movie, |d| {
                        d.child(
                            div().absolute().left(px(6.)).bottom(px(6.)).p(px(4.)).rounded(px(6.)).bg(rgb(SIDE)).child(icon(
                                "film", 13., TEXT,
                            )),
                        )
                    })
                    .click(cx.listener(move |s, _, _, cx| {
                        if movie {
                            cx.open_with_system(&open);
                        } else {
                            s.viewer = Some(open.clone());
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .absolute()
                            .top(px(5.))
                            .right(px(5.))
                            .flex()
                            .rounded(px(6.))
                            .bg(rgb(SIDE))
                            .invisible()
                            .group_hover("tile", |s| s.visible())
                            .child(icon_button("name", "pencil", "Ganti nama").click(cx.listener(move |s, _, window, cx| {
                                cx.stop_propagation();
                                s.start_rename(name.clone(), false, window, cx);
                            })))
                            .child(icon_button("bin", "trash", "Buang ke Trash").click(cx.listener(
                                move |s, _, window, cx| {
                                    cx.stop_propagation();
                                    s.throw_away(&bin, window, cx);
                                },
                            ))),
                    ),
            )
            .child(match naming {
                Some(input) => Input::new(&input).h(px(24.)).text_size(px(11.)).into_any_element(),
                None => div()
                    .id("file")
                    .tip(f.name.clone())
                    .child(
                        div().one_line().text_size(px(11.)).line_height(px(14.)).text_color(rgb(DIM)).child(f.name.clone()),
                    )
                    .into_any_element(),
            })
    }

    fn needs_section(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let done = ep.needs.iter().filter(|n| n.done).count();
        let rows: Vec<_> = ep.needs.iter().enumerate().map(|(i, n)| self.need_row(i, n, cx)).collect();
        div()
            .w(px(250.))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .child(
                div().h(px(24.)).flex().items_center().justify_between().child(heading("list", "Kebutuhan", "Daftar dari requirement.md. Lepas file di baris yang cocok: namanya disesuaikan dan barisnya tercentang.")).when(
                    !ep.needs.is_empty(),
                    |d| d.child(note(format!("{done}/{}", ep.needs.len()))),
                ),
            )
            .when(ep.needs.is_empty(), |d| d.child(note("Belum ada daftar")))
            .child(div().mx(px(-8.)).flex().flex_col().children(rows))
    }

    fn need_row(&self, i: usize, n: &Need, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (tick, dropped, pasted) = (n.clone(), n.clone(), n.clone());
        div()
            .id(("need", i))
            .group("need")
            .debug_selector(|| format!("need-{i}"))
            .flex()
            .relative()
            .gap(px(8.))
            .px(px(7.))
            .py(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(CLEAR))
            .hover(|s| s.bg(rgb(RAISED)))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(YELLOW)).bg(rgb(RAISED)))
            .on_drop(cx.listener(move |s, files: &ExternalPaths, window, cx| {
                s.import(files.paths().to_vec(), Some(dropped.clone()), window, cx)
            }))
            .child(
                div()
                    .id("tick")
                    .pt(px(1.))
                    .child(checkbox(n.done))
                    .click(cx.listener(move |s, _, window, cx| s.tick(&tick, !tick.done, window, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(17.))
                            .text_color(rgb(if n.done { DIM } else { TEXT }))
                            .child(n.label().to_string()),
                    )
                    .when(!n.done && !n.detail.is_empty(), |d| {
                        d.child(div().id("detail").tip(n.detail.clone()).child(note(n.detail.clone()).one_line()))
                    }),
            )
            .when(n.required && !n.done, |d| {
                d.child(div().flex_none().text_size(px(11.)).line_height(px(17.)).text_color(rgb(YELLOW)).child("wajib"))
            })
            .when(!n.done, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(4.))
                        .bottom(px(3.))
                        .rounded(px(6.))
                        .bg(rgb(ACTIVE))
                        .invisible()
                        .group_hover("need", |s| s.visible())
                        .child(icon_button("paste-here", "paste", "Tempel gambar untuk baris ini").click(cx.listener(
                            move |s, _, window, cx| s.paste_button(Some(pasted.clone()), window, cx),
                        ))),
                )
            })
    }

    /// One screen at full size, over everything.
    pub(super) fn viewer(&self, ep: &Episode, path: &Path, cx: &mut Context<Self>) -> Stateful<Div> {
        let pictures = ep.screens.iter().filter(|f| !has_ext(&f.path, &VIDEO)).count();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let shown = path.to_path_buf();
        overlay("viewer", cx)
            .flex_col()
            .gap(px(14.))
            .p(px(28.))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        icon_button("previous", "left", "Gambar sebelumnya")
                            .click_if(pictures > 1, cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.step_viewer(-1, cx)
                            })),
                    )
                    .child(fade(
                        img(path.to_path_buf()).flex_1().min_w_0().h_full().object_fit(ObjectFit::Contain),
                        SharedString::from(name.clone()),
                    ))
                    .child(
                        icon_button("next", "right", "Gambar berikutnya")
                            .click_if(pictures > 1, cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.step_viewer(1, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().text_size(px(12.5)).child(name))
                    .child(
                        icon_button("viewer-reveal", "folder", "Tampilkan di Finder")
                            .click(move |_, _, cx| {
                                cx.stop_propagation();
                                cx.reveal_path(&shown)
                            }),
                    ),
            )
    }
}

/// ElevenLabs starts every clip's name with the same model name; what is said comes after it.
fn short_name(name: &str) -> &str {
    name.strip_prefix("ElevenLabs_audio_eleven").and_then(|rest| rest.split_once('_')).map_or(name, |(_, said)| said)
}

/// A dark layer over the window; a click outside its content closes it.
pub(super) fn overlay(id: &'static str, cx: &mut Context<Studio>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x0c0c0cf2))
        .on_click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx)))
}

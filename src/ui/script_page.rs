//! Naskah: the episode's text files, edited in place and copied out to ElevenLabs or a social post.
use super::theme::*;
use super::widgets::*;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Doc {
    Eleven,
    Voice,
    Caption,
    Script,
    Needs,
}

impl Doc {
    pub const ALL: [Doc; 5] = [Doc::Eleven, Doc::Voice, Doc::Caption, Doc::Script, Doc::Needs];

    pub fn label(self) -> &'static str {
        match self {
            Doc::Eleven => "ElevenLabs",
            Doc::Voice => "VoiceStudio",
            Doc::Caption => "Caption",
            Doc::Script => "Lengkap",
            Doc::Needs => "Kebutuhan",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Doc::Eleven => "mic",
            Doc::Voice => "wave",
            Doc::Caption => "hash",
            Doc::Script => "script",
            Doc::Needs => "phone",
        }
    }

    pub fn file(self) -> &'static str {
        match self {
            Doc::Eleven => "elevenlabs.txt",
            Doc::Voice => "voicestudio.txt",
            Doc::Caption => "caption.txt",
            Doc::Script => "narasi.md",
            Doc::Needs => "requirement.md",
        }
    }
}

/// The file in the editor: as it was on disk, and as the editor showed it right after loading.
pub struct Opened {
    pub path: PathBuf,
    pub disk: String,
    pub shown: SharedString,
    pub missing: bool,
    /// somebody else changed the file while there are unsaved edits here
    pub conflict: bool,
}

impl Studio {
    pub(super) fn dirty(&self, cx: &App) -> bool {
        self.opened.as_ref().is_some_and(|o| self.editor.read(cx).value() != o.shown)
    }

    pub(super) fn open_doc(&mut self, doc: Doc, window: &mut Window, cx: &mut Context<Self>) {
        if self.save(window, cx) {
            self.doc = doc;
            self.load_doc(window, cx);
        }
    }

    /// Show the chosen file of the selected episode as it is on disk now.
    pub(super) fn load_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current().map(|e| e.dir.join(self.doc.file())) else {
            self.opened = None;
            return;
        };
        let read = std::fs::read_to_string(&path);
        let missing = matches!(&read, Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        if let Err(e) = &read
            && !missing
        {
            self.opened = None;
            return self.tell(format!("{} tidak bisa dibuka: {e}", self.doc.file()), true, window, cx);
        }
        let disk = read.unwrap_or_default();
        self.editor.update(cx, |e, cx| e.set_value(disk.clone(), window, cx));
        let shown = self.editor.read(cx).value();
        self.opened = Some(Opened { path, disk, shown, missing, conflict: false });
        cx.notify();
    }

    /// Follow changes made by an agent or another editor, unless there are unsaved edits here.
    pub(super) fn follow_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.dirty(cx);
        let Some(o) = &mut self.opened else { return };
        let now = std::fs::read_to_string(&o.path).unwrap_or_default();
        if now == o.disk {
            return;
        }
        if dirty {
            o.conflict = true;
            cx.notify();
        } else {
            self.load_doc(window, cx);
        }
    }

    /// Save the editor. Returns false when the edits could not be kept, so the caller stays on this file.
    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.dirty(cx) {
            return true;
        }
        let text = self.editor.read(cx).value();
        let Some(o) = &mut self.opened else { return true };
        if std::fs::read_to_string(&o.path).unwrap_or_default() != o.disk {
            o.conflict = true;
            self.tab = Tab::Script;
            self.tell("File ini berubah di disk. Pilih versi yang mau dipakai dulu.".into(), true, window, cx);
            return false;
        }
        self.write_editor(text, window, cx)
    }

    fn write_editor(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(o) = &mut self.opened else { return true };
        let name = o.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match studio::write_atomic(&o.path, text.as_bytes()) {
            Ok(()) => {
                o.disk = text.to_string();
                o.shown = text;
                (o.missing, o.conflict) = (false, false);
                self.tell(format!("{name} disimpan."), false, window, cx);
                self.reload(cx);
                true
            }
            Err(e) => {
                self.tell(format!("{name} gagal disimpan: {}", assets::reason(&e)), true, window, cx);
                false
            }
        }
    }

    pub(super) fn script_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        let dirty = self.dirty(cx);
        let (missing, conflict) = self.opened.as_ref().map_or((true, false), |o| (o.missing, o.conflict));
        let idle = self.job.is_none();
        let made = self.doc == Doc::Voice;
        let empty = self.editor.read(cx).value().trim().is_empty();
        let status = if made {
            "Dibuat otomatis".to_string()
        } else if missing && !dirty {
            format!("{} belum ada", self.doc.file())
        } else if dirty {
            "Belum disimpan".into()
        } else if empty {
            format!("{} masih kosong", self.doc.file())
        } else {
            self.doc.file().into()
        };
        let tip = if made { "VoiceStudio dibuat dari elevenlabs.txt, jadi tidak diedit di sini." } else { "" };
        let page = div()
            .flex_1()
            .min_h_0()
            .px(px(20.))
            .pt(px(2.))
            .pb(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().ml(px(-8.)).flex().gap(px(2.)).children(Doc::ALL.map(|d| {
                pill(d.file(), d.icon(), d.label(), d == self.doc)
                    .tip(d.file())
                    .click(cx.listener(move |s, _, window, cx| s.open_doc(d, window, cx)))
            })))
            .when(conflict, |d| {
                d.child(
                    div()
                        .id("conflict")
                        .tip("Agent atau editor lain mengubah file ini sesudah kamu mulai mengedit. Pilih versi yang mau dipakai.")
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(RED))
                        .child(icon("alert", 14., RED))
                        .child(div().flex_1().text_size(px(12.)).child("Berubah di disk"))
                        .child(
                            button("theirs", "Versi disk", None, Look::Plain)
                                .click(cx.listener(|s, _, window, cx| s.load_doc(window, cx))),
                        )
                        .child(button("mine", "Versiku", None, Look::Plain).click(cx.listener(|s, _, window, cx| {
                            let text = s.editor.read(cx).value();
                            s.write_editor(text, window, cx);
                        }))),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(Input::new(&self.editor).h_full().disabled(made).text_size(px(13.)).p(px(10.))),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(rise(page, SharedString::from(format!("naskah-{}", ep.id)), 6.))
            .child(
                footer(status, tip)
                    .child(match self.doc {
                        Doc::Voice => button("rebuild", "Buat ulang", Some("redo"), Look::Plain)
                            .tip("Buat ulang teks bersih dari elevenlabs.txt.")
                            .click_if(idle, cx.listener(|s, _, window, cx| s.run_steps(vec![Step::VoiceText], window, cx))),
                        _ => button("check", "Cek", Some("list"), Look::Plain)
                            .tip("Periksa aturan naskah dengan check_narasi.py.")
                            .click_if(idle, cx.listener(|s, _, window, cx| s.run_steps(vec![Step::CheckScript], window, cx))),
                    })
                    .child(
                        self.copy_button("copy-all", "Salin", if dirty { Look::Plain } else { Look::Main })
                            .tip(format!("Salin seluruh isi {}.", self.doc.file()))
                            .click_if(
                                !empty,
                                cx.listener(|s, _, _, cx| {
                                    let text = s.editor.read(cx).value().to_string();
                                    s.copy("copy-all", text, cx);
                                }),
                            ),
                    )
                    .when(dirty, |d| {
                        d.child(button("save", "Simpan", Some("check"), Look::Main).tip("⌘S").click_if(
                            !conflict,
                            cx.listener(|s, _, window, cx| {
                                s.save(window, cx);
                            }),
                        ))
                    }),
            )
            .into_any_element()
    }
}

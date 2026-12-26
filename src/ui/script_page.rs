//! Script: the episode's text files, edited in place and copied out to ElevenLabs or a social post.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::{fill, tr};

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
            Doc::Caption => tr("doc.caption"),
            Doc::Script => tr("doc.script"),
            Doc::Needs => tr("doc.needs"),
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

    /// Show the chosen file of the selected episode, or the guide being edited, as it is on disk now.
    pub(super) fn load_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = if self.in_library() { self.guide_in_editor() } else { self.current().map(|e| e.dir.join(self.doc.file())) };
        let Some(path) = path else {
            self.opened = None;
            return;
        };
        let read = std::fs::read_to_string(&path);
        let missing = matches!(&read, Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        if let Err(e) = &read
            && !missing
        {
            self.opened = None;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            return self.tell(fill("doc.not_opened", &[("name", &name), ("why", &e.to_string())]), true, window, cx);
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
            if !self.in_library() {
                self.tab = Tab::Script;
            }
            self.tell(tr("doc.choose_first").into(), true, window, cx);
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
                self.tell(fill("saved", &[("name", &name)]), false, window, cx);
                self.reload(cx);
                true
            }
            Err(e) => {
                self.tell(fill("save.failed", &[("name", &name), ("why", &assets::reason(&e))]), true, window, cx);
                false
            }
        }
    }

    /// Which version to keep, when the open file changed on disk too.
    pub(super) fn conflict_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("conflict")
            .tip(tr("doc.conflict.tip"))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(RED))
            .child(icon("alert", 14., RED))
            .child(div().flex_1().text_size(px(12.)).child(tr("doc.conflict")))
            .child(button("theirs", tr("doc.theirs"), None, Look::Plain).click(cx.listener(|s, _, window, cx| s.load_doc(window, cx))))
            .child(button("mine", tr("doc.mine"), None, Look::Plain).click(cx.listener(|s, _, window, cx| {
                let text = s.editor.read(cx).value();
                s.write_editor(text, window, cx);
            })))
    }

    pub(super) fn script_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        let dirty = self.dirty(cx);
        let (missing, conflict) = self.opened.as_ref().map_or((true, false), |o| (o.missing, o.conflict));
        let idle = self.job.is_none();
        let made = self.doc == Doc::Voice;
        let empty = self.editor.read(cx).value().trim().is_empty();
        let status = if made {
            tr("doc.generated").to_string()
        } else if missing && !dirty {
            fill("doc.missing", &[("name", self.doc.file())])
        } else if dirty {
            tr("doc.unsaved").into()
        } else if empty {
            fill("doc.empty", &[("name", self.doc.file())])
        } else {
            self.doc.file().into()
        };
        let tip = if made { tr("doc.generated.tip") } else { "" };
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
            .children(conflict.then(|| self.conflict_bar(cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(Input::new(&self.editor).h_full().disabled(made).text_size(px(13.)).p(px(10.))),
            );
        let writing = self.agents.get(&ep.id).is_some_and(|l| l.session.busy);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(rise(page, SharedString::from(format!("script-{}", ep.id)), 6.))
            .child(
                footer(status, tip)
                    .when(ep.stage == Stage::Script && !dirty, |d| {
                        d.child(
                            button("write-script", fill("doc.write", &[("agent", self.settings.agent.name)]), Some("spark"), Look::Plain)
                                .tip(tr("task.write.tip"))
                                .click_if(self.agent_program.is_some() && !writing, cx.listener(|s, _, window, cx| s.start_task(Task::Write, window, cx))),
                        )
                    })
                    .child(match self.doc {
                        Doc::Voice => button("rebuild", tr("doc.rebuild"), Some("redo"), Look::Plain)
                            .tip(tr("doc.rebuild.tip"))
                            .click_if(idle, cx.listener(|s, _, window, cx| s.run_steps(vec![Step::VoiceText], window, cx))),
                        _ => button("check", tr("doc.check"), Some("list"), Look::Plain)
                            .tip(tr("doc.check.tip"))
                            .click_if(idle, cx.listener(|s, _, window, cx| s.run_steps(vec![Step::CheckScript], window, cx))),
                    })
                    .child(
                        self.copy_button("copy-all", tr("copy"), if dirty { Look::Plain } else { Look::Main })
                            .tip(fill("doc.copy.tip", &[("name", self.doc.file())]))
                            .click_if(
                                !empty,
                                cx.listener(|s, _, _, cx| {
                                    let text = s.editor.read(cx).value().to_string();
                                    s.copy("copy-all", text, cx);
                                }),
                            ),
                    )
                    .when(dirty, |d| {
                        d.child(button("save", tr("save"), Some("check"), Look::Main).tip(tr("save.tip")).click_if(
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

//! Putting an episode out of sight and back, and moving one to the Trash.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::{count, fill, tr};

impl Studio {
    /// Somebody still works on it; its files must stay where they are.
    fn at_work(&self, id: &str) -> bool {
        self.job.as_ref().is_some_and(|j| j.ep == id) || self.agents.get(id).is_some_and(|l| l.session.busy)
    }

    /// Leave the episode for the one below it in the list, else the one above. False when unsaved edits keep it open.
    fn leave(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.selected.as_deref() != Some(id) {
            return true;
        }
        let ids: Vec<String> = self.visible(cx).iter().map(|e| e.id.clone()).collect();
        let at = ids.iter().position(|i| i == id);
        let near = at.and_then(|i| ids.get(i + 1).or(i.checked_sub(1).and_then(|i| ids.get(i))));
        let next = near.or(self.episodes.iter().find(|e| e.id != id && !e.archived).map(|e| &e.id)).cloned();
        match next {
            Some(next) => self.select(next, window, cx),
            None => self.save(window, cx),
        }
    }

    pub(super) fn toggle_archived(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ep) = self.episodes.iter().find(|e| e.id == id).cloned() else { return };
        if self.at_work(id) {
            return self.tell(tr("episode.busy").into(), true, window, cx);
        }
        let to = !ep.archived;
        if !self.leave(id, window, cx) {
            return;
        }
        if let Err(e) = episode::set_archived(&ep.dir, to) {
            return self.fail(fill("save.failed", &[("name", "metadata.json"), ("why", &assets::reason(&e))]), "", cx);
        }
        if let Some(e) = self.episodes.iter_mut().find(|e| e.id == id) {
            e.archived = to;
        }
        // an empty archive is nothing to look at
        self.archive &= self.episodes.iter().any(|e| e.archived);
        self.tell(fill(if to { "archive.on" } else { "archive.off" }, &[("title", &ep.title)]), false, window, cx);
        cx.notify();
    }

    pub(super) fn ask_delete(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.at_work(&id) {
            return self.tell(tr("episode.busy").into(), true, window, cx);
        }
        self.close_dialogs();
        self.deleting = Some(id);
        self.focus.focus(window);
        cx.notify();
    }

    /// The folder and the session go to the Trash, where both can be put back.
    fn delete_episode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.deleting.take() else { return };
        let Some(ep) = self.episodes.iter().find(|e| e.id == id).cloned() else { return };
        if self.at_work(&id) || !self.leave(&id, window, cx) {
            return;
        }
        // Windows keeps a file that is open
        self.player = None;
        if ep.dir.is_dir()
            && let Err(e) = (self.trash)(&ep.dir)
        {
            return self.fail(fill("trash.failed", &[("name", &id), ("why", &e.to_string())]), "", cx);
        }
        if let Some(live) = self.agents.remove(&id) {
            let log = live.log.file().to_path_buf();
            // closes its program first
            drop(live);
            if log.is_file()
                && let Err(e) = (self.trash)(&log)
            {
                log::warn!("the session of {id} stays: {e}");
            }
        }
        self.episodes.retain(|e| e.id != id);
        self.archive &= self.episodes.iter().any(|e| e.archived);
        if self.selected.as_ref() == Some(&id) {
            self.selected = None;
        }
        self.look_at_git(cx);
        self.tell(fill("trash.done", &[("name", &ep.title)]), false, window, cx);
        cx.notify();
    }

    pub(super) fn delete_dialog(&self, id: &str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let ep = self.episodes.iter().find(|e| e.id == id)?;
        let media = ep.screens.len() + ep.audio.len();
        let text = match ep.is_draft() {
            true => tr("delete.draft").to_string(),
            false => fill("delete.about", &[("id", id), ("files", &count("delete.files", media))]),
        };
        let card = div()
            .id("delete-card")
            .w(px(420.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(LINE))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("delete.title")))
            .child(div().text_size(px(12.5)).child(ep.title.clone()))
            .child(note(text))
            .when(ep.published, |d| d.child(note(tr("delete.published")).text_color(rgb(ORANGE))))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("cancel-delete", tr("cancel"), None, Look::Quiet)
                            .click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx))),
                    )
                    .child(
                        button("do-delete", tr("trash"), Some("trash"), Look::Main)
                            .click(cx.listener(|s, _, window, cx| s.delete_episode(window, cx))),
                    ),
            );
        Some(assets_page::overlay("delete", cx).child(rise(card, "delete-card-in", 10.)))
    }

    /// In the list, while the pointer is on the row: archive it or bring it back. One without a folder can only go.
    pub(super) fn row_button(&self, ep: &Episode, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = ep.id.clone();
        if ep.is_draft() {
            return icon_button(SharedString::from(format!("delete-{id}")), "trash", tr("episode.delete")).click(cx.listener(
                move |s, _, window, cx| {
                    cx.stop_propagation();
                    s.ask_delete(id.clone(), window, cx);
                },
            ));
        }
        let (glyph, tip) = if ep.archived { ("upload", "archive.back") } else { ("archive", "archive.do") };
        icon_button(SharedString::from(format!("archive-{id}")), glyph, tr(tip)).click(cx.listener(move |s, _, window, cx| {
            cx.stop_propagation();
            s.toggle_archived(&id, window, cx);
        }))
    }
}

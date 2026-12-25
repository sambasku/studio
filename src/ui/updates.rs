//! The button that brings a newer release: in the sidebar when there is one, and always in Settings.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::text::{fill, tr};
use studio::update::{self, Release};

/// Not in the way of the start, then every so often while the app stays open.
const FIRST: Duration = Duration::from_secs(4);
const AGAIN: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub enum Update {
    #[default]
    Unknown,
    Checking,
    /// this is the newest
    None,
    New(Release),
    Loading(Release, Instant),
    /// in place, and opens after a restart
    Installed(String),
}

impl Studio {
    pub(super) fn watch_updates(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut pause = FIRST;
            loop {
                cx.background_executor().timer(pause).await;
                pause = AGAIN;
                if this.update(cx, |s, cx| s.check_update(false, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Ask GitHub. What goes wrong is only said when a person asked.
    fn check_update(&mut self, asked: bool, cx: &mut Context<Self>) {
        if matches!(self.update, Update::Checking | Update::Loading(..) | Update::Installed(_)) {
            return;
        }
        let before = std::mem::replace(&mut self.update, Update::Checking);
        let app = self.app.clone();
        let work = cx.background_executor().spawn(async move {
            if let Some(app) = app {
                update::tidy_up(&app);
            }
            update::look()
        });
        cx.spawn(async move |this, cx| {
            let found = work.await;
            let _ = this.update(cx, |s, cx| {
                s.update = match found {
                    Ok(Some(r)) => {
                        log::info!("version {} is out", r.version);
                        Update::New(r)
                    }
                    Ok(None) => Update::None,
                    Err(why) => {
                        log::warn!("no answer about a new version: {why}");
                        if asked {
                            s.notice(Notice { text: fill("update.no_answer", &[("why", &why)]).into(), bad: true, report: false }, cx);
                        }
                        before
                    }
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Download and put it in place, or open the page of the release when this app cannot replace itself.
    fn start_update(&mut self, cx: &mut Context<Self>) {
        let Update::New(release) = &self.update else { return };
        let release = release.clone();
        let Some(app) = self.app.clone().filter(|a| update::blocked(Some(a)).is_none()) else {
            return cx.open_url(update::PAGE);
        };
        self.update = Update::Loading(release.clone(), Instant::now());
        self.keep_drawing(cx);
        let asked = release.clone();
        let work = cx.background_executor().spawn(async move { update::update(&app, &asked) });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |s, cx| {
                match done {
                    Ok(()) => {
                        log::info!("version {} is in place", release.version);
                        s.update = Update::Installed(release.version);
                    }
                    Err(why) => {
                        s.update = Update::New(release);
                        s.fail(tr("update.failed").into(), &why, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.job.is_some() || self.agent_busy() || self.syncing.is_some() {
            return self.tell(tr("settings.busy").into(), true, window, cx);
        }
        if !self.save(window, cx) {
            return;
        }
        if let Some(app) = &self.app {
            // gpui puts the path into a shell script as it is
            let quoted = PathBuf::from(format!("'{}'", app.to_string_lossy().replace('\'', r"'\''")));
            cx.set_restart_path(if cfg!(target_os = "linux") { quoted } else { app.clone() });
        }
        cx.restart();
    }

    /// Nothing to press when this is the newest, or nobody looked yet.
    fn update_button(&self, id: &'static str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        Some(match &self.update {
            Update::New(r) => {
                let why = update::blocked(self.app.as_deref());
                let label = tr(if why.is_some() { "update.page" } else { "update.get" });
                let size = format!("{:.0}", r.size as f64 / 1e6);
                let tip = why.map_or_else(|| fill("update.get.tip", &[("version", &r.version), ("size", &size)]), String::from);
                let glyph = if why.is_some() { "web" } else { "download" };
                button(id, label, Some(glyph), Look::Main).tip(tip).click(cx.listener(|s, _, _, cx| s.start_update(cx)))
            }
            Update::Installed(v) => button(id, tr("update.restart"), Some("redo"), Look::Main)
                .tip(fill("update.restart.tip", &[("version", v)]))
                .click(cx.listener(|s, _, window, cx| s.restart(window, cx))),
            _ => return None,
        })
    }

    /// What is going on, in a few words.
    fn update_text(&self) -> String {
        match &self.update {
            Update::Unknown => String::new(),
            Update::Checking => tr("update.checking").into(),
            Update::None => tr("update.newest").into(),
            Update::New(r) => fill("update.new", &[("version", &r.version)]),
            Update::Installed(v) => fill("update.installed", &[("version", v)]),
            Update::Loading(r, _) => {
                let file = self.app.as_ref().map(|a| update::archive(a, r));
                let have = file.and_then(|f| std::fs::metadata(f).ok()).map_or(0, |m| m.len());
                match have {
                    n if n >= r.size => tr("update.installing").into(),
                    n => fill("update.loading", &[("percent", &(n * 100 / r.size).to_string())]),
                }
            }
        }
    }

    /// Above the repository in the sidebar, only when there is something to do.
    pub(super) fn update_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let loading = match self.update {
            Update::Loading(_, since) => Some(since),
            Update::New(_) | Update::Installed(_) => None,
            _ => return None,
        };
        let row = div()
            .h(px(36.))
            .pl(px(13.))
            .pr(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .border_t_1()
            .border_color(rgb(LINE))
            .children(loading.map(|since| spinner(12., since)))
            .child(note(self.update_text()).text_color(rgb(TEXT)).flex_1().min_w_0().one_line())
            .children(self.update_button("update", cx));
        Some(rise(row, "update-in", 6.))
    }

    pub(super) fn update_field(&self, cx: &mut Context<Self>) -> Div {
        let green = matches!(self.update, Update::None);
        let idle = matches!(self.update, Update::Unknown | Update::None);
        let line = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(28.))
            .child(note(report::VERSION))
            .child(note(self.update_text()).when(green, |d| d.text_color(rgb(GREEN))).flex_1().min_w_0())
            .when(!idle, |d| {
                d.child(button("release-page", tr("update.notes"), Some("web"), Look::Quiet).click(|_, _, cx| cx.open_url(update::PAGE)))
            })
            .when(idle, |d| {
                d.child(
                    button("check-update", tr("update.check"), Some("redo"), Look::Plain)
                        .click(cx.listener(|s, _, _, cx| s.check_update(true, cx))),
                )
            })
            .children(self.update_button("update-here", cx));
        div().flex().flex_col().gap(px(5.)).child(heading("download", tr("update.title"), tr("update.title.tip"))).child(line)
    }
}

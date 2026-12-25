//! When something goes wrong: what the app was doing, the report that is mailed to us, and the sounds of finished work.
use super::widgets::*;
use super::*;
use studio::text::{fill, tr};

/// A person notices this.
const STALL: Duration = Duration::from_millis(150);

impl Studio {
    /// After the window opened: say so when the last run did not end by itself.
    pub(super) fn first_look(&mut self, cx: &mut Context<Self>) {
        if report::before_this().is_some() {
            self.notice(Notice { text: tr("report.before").into(), bad: true, report: true }, cx);
        }
    }

    /// Note where the person is, so a report can tell what was going on. The log gets a line when it changes.
    pub(super) fn note_moment(&mut self) {
        let page = match self.tab {
            _ if self.root.is_none() => "first page",
            _ if self.prefs.is_some() => "settings",
            _ if self.send.is_some() => "push",
            _ if self.create.is_some() => "new episode",
            _ if self.viewer.is_some() => "viewer",
            _ if self.in_library() => "library",
            Tab::Overview => "overview",
            Tab::Assets => "assets",
            Tab::Script => "script",
            Tab::Production => "production",
            Tab::Agent => "agent",
        };
        let step = self.job.as_ref().map(|j| format!("{} of {}", j.step.title(), j.ep)).unwrap_or_default();
        let agents: Vec<&str> = self.agents.iter().filter(|(_, l)| l.session.busy).map(|(id, _)| id.as_str()).collect();
        let now = [
            ("episode", self.selected.clone().unwrap_or_default()),
            ("page", page.to_string()),
            ("step", step),
            ("agent at work on", agents.join(", ")),
            ("playing", self.playing_now()),
        ];
        if now != self.moment {
            for (key, value) in &now {
                report::now(key, value.clone());
            }
            let said: Vec<String> = now.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}: {v}")).collect();
            log::info!("{}", said.join(", "));
            self.moment = now;
        }
    }

    /// Note every moment the window stood still, because a click or a drag then waits too.
    pub(super) fn watch_stalls(&self, cx: &mut Context<Self>) {
        const LOOK: Duration = Duration::from_millis(100);
        cx.spawn(async move |this, cx| {
            loop {
                let asked = Instant::now();
                cx.background_executor().timer(LOOK).await;
                if this.update(cx, |_, _| ()).is_err() {
                    break;
                }
                let still = asked.elapsed().saturating_sub(LOOK);
                // much longer was a computer that slept
                if (STALL..Duration::from_secs(60)).contains(&still) {
                    log::warn!("the window stood still for {:.2} s", still.as_secs_f64());
                }
            }
        })
        .detach();
    }

    fn playing_now(&self) -> String {
        let file = self.player.as_ref().map(|p| p.path.as_path());
        let file = file.or(self.viewer.as_deref().filter(|_| self.video.is_some()));
        file.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The report: the error, its trace, what was going on, this computer and the log.
    fn report_text(&self, window: &Window) -> String {
        let size = window.viewport_size();
        let gpu = window.gpu_specs().map(|g| {
            let soft = if g.is_software_emulated { ", in software" } else { "" };
            format!("{} ({} {}){soft}", g.device_name, g.driver_name, g.driver_info)
        });
        let mut facts = vec![
            ("window", format!("{:.0} x {:.0}, scale {}", size.width / px(1.), size.height / px(1.), window.scale_factor())),
            ("graphics", gpu.unwrap_or_else(|| "not known".into())),
            ("content", self.root.as_ref().map_or("none".into(), |r| format!("{}, {} episodes", r.display(), self.episodes.len()))),
            ("agent", {
                let a = self.agent_here();
                format!("{}, {}", a.id, self.settings.mode_of(a).id())
            }),
        ];
        let tools = self.tools.iter().map(|t| format!("{} {}{}", t.name, if t.ok { "" } else { "(!) " }, t.detail));
        facts.push(("tools", tools.collect::<Vec<_>>().join("; ")));
        report::full(&facts)
    }

    /// Open a mail to us with the problem in it. The whole report is too long for that, so it waits on the clipboard
    /// and in a file. The person reads it and presses send.
    pub(super) fn send_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.report_text(window);
        let file = match report::save(&text) {
            Ok(f) => f.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Err(e) => {
                log::warn!("the report was not saved: {e}");
                "studio.log".into()
            }
        };
        log::info!("a mail with the report is opened");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let holes = [("file", file.as_str()), ("mail", report::MAIL)];
        cx.open_url(&report::mail(&fill("report.mail", &holes)));
        self.tell(fill("report.opened", &holes), false, window, cx);
    }

    /// How finished work sounds, and where problems go.
    pub(super) fn help_fields(&self, cx: &mut Context<Self>) -> [Div; 2] {
        let field = |glyph, title, tip| div().flex().flex_col().gap(px(5.)).child(heading(glyph, title, tip));
        let line = || div().flex().items_center().gap(px(8.)).min_h(px(28.));
        let choice = |id, label, on: bool| {
            pill(id, "", tr(label), self.settings.sounds == on).click(cx.listener(move |s, _, _, cx| {
                s.settings.sounds = on;
                s.save_settings(cx);
                cx.notify();
            }))
        };
        let on = [choice("sounds-on", "sounds.on", true), choice("sounds-off", "sounds.off", false)];
        let tries = [("sounds.render", Chime::Render), ("sounds.narration", Chime::Narration), ("sounds.revision", Chime::Revision)];
        let tries = tries.map(|(name, sound)| {
            // heard even when they are off: this is how to choose
            button(name, tr(name), Some("play"), Look::Quiet).tip(tr("sounds.try")).click(move |_, _, _| sound.play())
        });
        let sounds = field("speaker", tr("sounds.title"), tr("sounds.tip")).child(line().children(on).child(div().flex_1()).children(tries));

        let about = fill("report.about", &[("version", report::VERSION), ("system", system::describe())]);
        let copy = self.copy_button("copy-report", tr("report.copy"), Look::Quiet);
        let report = field("mail", tr("report.title"), tr("report.title.tip"))
            .child(note(about).one_line())
            .child(
                line()
                    .child(
                        button("send-report", tr("report.send"), Some("mail"), Look::Plain)
                            .tip(tr("report.send.tip"))
                            .click(cx.listener(|s, _, window, cx| s.send_report(window, cx))),
                    )
                    .child(copy.click(cx.listener(|s, _, window, cx| {
                        let text = s.report_text(window);
                        s.copy("copy-report", text, cx)
                    })))
                    .children(report::folder().map(|dir| {
                        button("open-logs", tr("report.folder"), Some("folder"), Look::Quiet)
                            .click(move |_, _, cx| cx.open_with_system(dir))
                    })),
            );
        [sounds, report]
    }
}

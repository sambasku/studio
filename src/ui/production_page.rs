//! Production: the steps from narration to captioned video, their results, and the log of the running command.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::pipeline::{FILM, State, VOICE};
use studio::text::{fill, tr};

impl Studio {
    pub(super) fn production_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        let voice: Vec<_> = VOICE.iter().map(|s| (*s, s.state(ep))).collect();
        let film: Vec<_> = FILM.iter().map(|s| (*s, s.state(ep))).collect();
        let voice_done = voice.iter().all(|(_, s)| *s == State::Done);
        let scenes = ep.dir.join("work/targets.json").is_file();
        let film_open = !matches!(film[0].1, State::Blocked(_));
        let film_done = film.iter().skip(2).all(|(_, s)| *s == State::Done);
        let voice_open = !matches!(voice[0].1, State::Blocked(_));
        let idle = self.job.is_none();
        let steps = |list: &[(Step, State)]| list.iter().map(|(s, _)| *s).collect::<Vec<_>>();
        let (voice_steps, film_steps) = (steps(&voice), steps(&film));

        // the footer always offers the one thing to do next
        let (status, tip, next) = if let Some(j) = &self.job {
            let stop = button("stop-job", tr("job.stop"), Some("stop"), Look::Plain)
                .click(cx.listener(|s, _, window, cx| s.stop_job(window, cx)));
            // the log has the same button
            (fill("job.running", &[("step", j.step.title())]), j.ep.clone(), (!self.log_open).then_some(stop))
        } else if ep.published && ep.video.is_none() {
            // made again only when someone asks for it, with the buttons in the list
            (tr("stage.published").into(), String::new(), None)
        } else if let State::Blocked(why) = voice[0].1 {
            (why.to_string(), tr("next.audio.tip").into(), self.voice_button(ep, cx))
        } else if !voice_done {
            let go = button("go-voice", tr("next.voice.go"), Some("play"), Look::Main)
                .click(cx.listener(move |s, _, window, cx| s.run_steps(voice_steps.clone(), window, cx)));
            (tr("next.voice").into(), tr("next.voice.tip").into(), Some(go))
        } else if !scenes {
            let go = button("go-scenes", fill("next.scenes.go", &[("agent", self.settings.agent.name)]), Some("spark"), Look::Main)
                .tip(tr("scenes.tip"))
                .click_if(self.agent_program.is_some(), cx.listener(|s, _, window, cx| s.start_task(Task::Produce, window, cx)));
            (tr("next.scenes").into(), tr("scenes.tip").into(), Some(go))
        } else if film_open && !film_done {
            let go = button("go-film", tr("next.video.go"), Some("play"), Look::Main)
                .click(cx.listener(move |s, _, window, cx| s.run_steps(film_steps.clone(), window, cx)));
            (tr("next.video").into(), tr("next.video.tip").into(), Some(go))
        } else if let Some(v) = ep.video.clone() {
            let name = v.name.clone();
            let watch = button("watch", tr("play"), Some("play"), Look::Main)
                .click(cx.listener(move |s, _, window, cx| s.view_file(v.path.clone(), window, cx)));
            (tr("next.ready").into(), name, Some(watch))
        } else {
            (String::new(), String::new(), None)
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(rise(
                div()
                    .id("production")
                    .flex_1()
                    .min_h_0()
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
                            .gap(px(14.))
                            .child(self.group("wave", "voice", tr("group.voice"), &voice, voice_open && idle, cx))
                            .child(self.scene_group(ep, scenes, cx))
                            .child(self.group("clapper", "video", tr("group.video"), &film, film_open && idle, cx)),
                    )
                    .child(self.result_section(ep, cx))
                    .scrolls(),
                SharedString::from(format!("production-{}", ep.id)),
                6.,
            ))
            .child(footer(status, tip).children(next))
            .into_any_element()
    }

    /// The one part an agent does: here, or somewhere else with the copied prompt.
    fn scene_group(&self, ep: &Episode, scenes: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let prompt = studio::agent::produce_prompt(ep);
        let (state, text) =
            if scenes { (State::Done, tr("scenes.written")) } else { (State::Ready, tr("scenes.unwritten")) };
        div()
            .flex()
            .flex_col()
            .child(
                div().h(px(24.)).flex().items_center().justify_between().child(heading("spark", tr("group.scenes"), tr("scenes.tip"))).child(
                    self.copy_button("copy-prompt", tr("scenes.copy"), Look::Quiet)
                        .mr(px(-8.))
                        .tip(tr("scenes.copy.tip"))
                        .click(cx.listener(move |s, _, _, cx| s.copy("copy-prompt", prompt.clone(), cx))),
                ),
            )
            .child(row().child(mark(state, false)).child(icon("pencil", 13., TEXT)).child(
                div().id("scenes").text_size(px(12.5)).tip("work/scripts/render_video.py").child(text),
            ))
    }

    fn group(
        &self,
        glyph: &'static str,
        id: &'static str,
        title: &'static str,
        steps: &[(Step, State)],
        open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all: Vec<Step> = steps.iter().map(|(s, _)| *s).collect();
        let rows: Vec<_> = steps
            .iter()
            .enumerate()
            .map(|(i, (s, state))| {
                // one reason for the whole group is enough
                let repeated = i > 0 && matches!(state, State::Blocked(_)) && steps[i - 1].1 == *state;
                self.step_row(*s, state, repeated, cx)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .child(
                div().h(px(24.)).flex().items_center().justify_between().child(heading(glyph, title, "")).child(
                    button(SharedString::from(format!("all-{id}")), tr("group.all"), Some("play"), Look::Quiet)
                        .mr(px(-8.))
                        .tip(tr("group.all.tip"))
                        .click_if(open, cx.listener(move |s, _, window, cx| s.run_steps(all.clone(), window, cx))),
                ),
            )
            .children(rows)
    }

    fn step_row(&self, step: Step, state: &State, repeated: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = self.selected.clone().unwrap_or_default();
        let started = self.job.as_ref().filter(|j| j.ep == id && j.step == step).map(|j| j.started);
        let running = started.is_some();
        let last = self.results.get(&(id, step)).copied();
        // the checks leave no file behind, so their result in this session is what counts
        let check = matches!(step, Step::Hook | Step::Marks);
        let done = *state == State::Done || (check && last == Some(true) && *state == State::Ready);
        let (text, color) = match (state, last) {
            _ if running => (tr("job.now").to_string(), YELLOW),
            (State::Blocked(_), _) if repeated => (String::new(), DIM),
            (State::Blocked(why), _) => (why.to_string(), DIM),
            (_, Some(false)) => (tr("job.see_log").into(), RED),
            (State::Stale(why), _) => (why.to_string(), ORANGE),
            _ => (String::new(), DIM),
        };
        let blocked = matches!(state, State::Blocked(_));
        let shown = if done { State::Done } else { state.clone() };
        row()
            .id(step.title())
            .tip(step.about())
            .hover(|s| s.bg(rgb(RAISED)))
            .child(if let Some(s) = started { spinner(12., s).into_any_element() } else { mark(shown, last == Some(false)) })
            .child(icon(step_icon(step), 13., if blocked { DIM } else { TEXT }))
            .child(
                div()
                    .w(px(100.))
                    .flex_none()
                    .text_size(px(12.5))
                    .text_color(rgb(if blocked { DIM } else { TEXT }))
                    .child(step.title()),
            )
            .child(note(text).text_color(rgb(color)).flex_1().min_w_0())
            .child(if running {
                icon_button("stop", "stop", tr("job.stop")).click(cx.listener(|s, _, window, cx| s.stop_job(window, cx)))
            } else {
                let (glyph, tip) = if done { ("redo", tr("job.again")) } else { ("play", tr("job.run")) };
                icon_button("run", glyph, tip).click_if(
                    !blocked && self.job.is_none(),
                    cx.listener(move |s, _, window, cx| s.run_one(step, window, cx)),
                )
            })
    }

    fn result_section(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let cover = ep.cover.as_ref().and_then(|c| self.thumbs.get(&stamp(c)).cloned());
        let video = ep.video.clone();
        let file = ep.video.as_ref().or(ep.cover.as_ref()).cloned();
        div()
            .w(px(160.))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.))
            .child(div().h(px(24.)).flex().items_center().child(heading("film", tr("group.result"), "")))
            .child(
                div()
                    .id("result")
                    .debug_selector(|| "result".into())
                    .relative()
                    .w_full()
                    .h(px(160. * 16. / 9.))
                    .rounded(px(8.))
                    .bg(rgb(SIDE))
                    .border_1()
                    .border_color(rgb(LINE))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| match cover {
                        Some(c) => {
                            d.child(fade(img(c).size_full().rounded(px(7.)).object_fit(ObjectFit::Contain), "cover"))
                        }
                        None => d.flex_col().gap(px(6.)).child(icon("film", 18., LINE)).child(note(tr("result.none"))),
                    })
                    .when(video.is_some(), |d| d.child(assets_page::play_mark(40.)))
                    .when_some(file.clone(), |d, f| {
                        d.hover(|s| s.border_color(rgb(DIM)))
                            .click(cx.listener(move |s, _, window, cx| s.view_file(f.path.clone(), window, cx)))
                    }),
            )
            .children(file.as_ref().map(|f| {
                div().id("result-name").tip(f.name.clone()).child(div().one_line().text_size(px(12.)).child(f.name.clone()))
            }))
            .when(file.is_some() && video.is_none(), |d| {
                d.child(note(if ep.published { tr("result.cleaned") } else { tr("result.cover_only") }))
            })
            .children(file.map(|f| {
                let playable = video.is_some();
                let show = f.path.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        button("open-result", if playable { tr("play") } else { tr("result.see_cover") }, None, Look::Plain)
                            .click(cx.listener(move |s, _, window, cx| s.view_file(f.path.clone(), window, cx))),
                    )
                    .child(
                        icon_button("show-result", "folder", tr("show_in_finder"))
                            .click(move |_, _, cx| cx.reveal_path(&show)),
                    )
            }))
    }

    /// The output of the running or last command, under every page.
    pub(super) fn log_panel(&self, cx: &mut Context<Self>) -> AnimationElement<Div> {
        let head = match &self.job {
            Some(j) => fill("job.head", &[
                ("step", j.step.title()),
                ("episode", &j.ep),
                ("time", &studio::media::clock(j.started.elapsed().as_secs_f64())),
            ]),
            None => self.log_title.clone(),
        };
        let panel = div()
            .overflow_hidden()
            .flex()
            .flex_none()
            .flex_col()
            .bg(rgb(SIDE))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .h(px(32.))
                    .px(px(20.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().one_line().text_size(px(12.)).child(head))
                    .child(self.copy_button("copy-log", tr("copy"), Look::Quiet).click(cx.listener(|s, _, _, cx| {
                        let text = s.log.iter().map(|l| l.as_ref()).collect::<Vec<_>>().join("\n");
                        s.copy("copy-log", text, cx);
                    })))
                    .child(if self.job.is_some() {
                        button("stop-log", tr("job.stop"), Some("stop"), Look::Plain)
                            .click(cx.listener(|s, _, window, cx| s.stop_job(window, cx)))
                            .into_any_element()
                    } else {
                        icon_button("close-log", "close", tr("job.close_log"))
                            .click(cx.listener(|s, _, _, cx| {
                                s.log_open = false;
                                cx.notify();
                            }))
                            .into_any_element()
                    }),
            )
            .child(
                div().relative().flex().flex_col().flex_1().min_h_0().child(
                list(
                    self.log_list.clone(),
                    cx.processor(|s, i: usize, _, _| {
                        let line = s.log.get(i).cloned().unwrap_or_default();
                        let color = if has_word(&line, "FAIL") || line.contains("Error") {
                            RED
                        } else if has_word(&line, "WARN") {
                            YELLOW
                        } else {
                            DIM
                        };
                        div()
                            .px(px(20.))
                            .font_family("Menlo")
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(rgb(color))
                            .child(line)
                            .into_any_element()
                    }),
                )
                .flex_1()
                .min_h_0()
                .pb(px(10.)))
                .child(scroll_mark(&self.log_list)),
            );
        unfold(panel, "log-in", LOG)
    }
}

pub(super) fn has_word(line: &str, word: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric()).any(|w| w == word)
}

fn step_icon(step: Step) -> &'static str {
    match step {
        Step::Tighten => "scissors",
        Step::Transcribe => "words",
        Step::Pauses => "pause",
        Step::Hook => "bolt",
        Step::Marks => "target",
        Step::Render => "film",
        Step::Assemble => "layers",
        Step::Captions => "captions",
        Step::Voice => "wave",
        Step::CheckScript | Step::VoiceText => "script",
    }
}

fn row() -> Div {
    div().mx(px(-8.)).min_h(px(28.)).px(px(8.)).py(px(3.)).flex().items_center().gap(px(8.)).rounded(px(8.))
}

/// How a step stands: done, failed, or a dot that is orange when its result is out of date.
fn mark(state: State, failed: bool) -> AnyElement {
    let dot = |color| div().size(px(12.)).flex().flex_none().items_center().justify_center().child(div().size(px(5.)).rounded_full().bg(rgb(color)));
    match state {
        _ if failed => pop("alert", 12., RED).into_any_element(),
        State::Done => pop("check", 12., GREEN).into_any_element(),
        State::Stale(_) => dot(ORANGE).into_any_element(),
        State::Blocked(_) => dot(LINE).into_any_element(),
        State::Ready => dot(DIM).into_any_element(),
    }
}

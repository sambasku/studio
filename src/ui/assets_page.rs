//! Assets: audio, screens and the checklist, with the file that answers each item. Files can be dropped anywhere.
use super::theme::*;
use super::widgets::*;
use super::*;
use studio::episode::{Audio, Media, Place, VIDEO, has_ext};
use studio::maestro::{self, Capture};
use studio::media::{clock, size};
use studio::needs::{Link, Need};
use studio::pipeline::State;
use studio::text::{count, fill, tr};

const TILE: f32 = 96.;
/// Rows of separate clips shown before the rest is asked for.
const FEW: usize = 5;

/// A screen on its way to the checklist item it answers.
struct Carried(String);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .bg(rgb(YELLOW))
            .text_color(rgb(INK))
            .text_size(px(11.5))
            .child(icon("link", 12., INK))
            .child(self.0.clone())
    }
}

impl Studio {
    pub(super) fn assets_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        let missing = ep.needs.iter().filter(|n| n.required && !n.done).count();
        let status = if ep.published {
            tr("stage.published").into()
        } else if ep.audio.is_empty() {
            tr("blocked.no_audio").into()
        } else if missing > 0 {
            count("assets.missing", missing)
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
                    .child(self.needs_section(ep, cx))
                    .scrolls(),
                SharedString::from(format!("assets-{}", ep.id)),
                6.,
            ))
            .child(
                footer(status, "")
                    .child(
                        button("paste", tr("assets.paste"), Some("paste"), Look::Plain)
                            .tip(tr("assets.paste.tip"))
                            .click(cx.listener(|s, _, window, cx| s.paste_button(None, window, cx))),
                    )
                    .child(
                        button("pick", tr("assets.add"), Some("plus"), Look::Main)
                            .tip(tr("assets.add.tip"))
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
                    .child(heading("wave", tr("assets.audio"), tr("assets.audio.tip")))
                    .when(none_in_use, |d| {
                        let (text, tip) = if clips > 1 {
                            (tr("audio.clips_only"), tr("audio.clips_only.tip"))
                        } else {
                            (tr("audio.unused"), tr("audio.unused.tip"))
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
                    .children(self.voice_button(ep, cx))
                    .when(hidden > 0 || (self.all_audio && clips > FEW), |d| {
                        let label = if self.all_audio { tr("audio.fewer") } else { tr("audio.all_clips") };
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
                        .child(note(tr("audio.drop"))),
                )
            })
            .when(!rows.is_empty(), |d| d.child(div().mx(px(-8.)).flex().flex_col().children(rows)))
    }

    /// Makes the narration here, for an episode whose script is there and whose recording is not.
    pub(super) fn voice_button(&self, ep: &Episode, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let state = Step::Voice.state(ep);
        let here = cfg!(test) || self.tools.iter().any(|t| t.name == "VoiceStudio" && t.ok);
        if ep.published || !here || !matches!(state, State::Ready | State::Stale(_)) {
            return None;
        }
        let (label, tip) = match state {
            State::Stale(why) => (tr("voice.again"), format!("{why} {}", tr("step.voice.tip"))),
            _ => (tr("voice.make"), tr("step.voice.tip").to_string()),
        };
        if self.opening_voice {
            return Some(button("make-voice", tr("voice.opening"), Some("wave"), Look::Quiet));
        }
        Some(button("make-voice", label, Some("wave"), Look::Main).tip(tip).click_if(self.job.is_none(), cx.listener(|s, _, window, cx| s.make_voice(window, cx))))
    }

    /// VoiceStudio is opened when it is not, and then does the work. The text it reads is made and checked first.
    fn make_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        self.opening_voice = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answers = || cx.background_executor().spawn(async { cfg!(test) || studio::tools::voicestudio_answers() });
            let mut ready = answers().await;
            if !ready && cx.background_executor().spawn(async { studio::tools::open_voicestudio() }).await {
                for _ in 0..90 {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    ready = answers().await;
                    if ready {
                        break;
                    }
                }
            }
            let _ = this.update_in(cx, |s, window, cx| {
                s.opening_voice = false;
                cx.notify();
                if !ready {
                    return s.tell(tr("voice.not_open").into(), true, window, cx);
                }
                s.run_steps_of(id, vec![Step::VoiceText, Step::CheckScript, Step::Voice], window, cx);
            });
        })
        .detach();
    }

    fn audio_row(&self, a: &Audio, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = SharedString::from(a.file.path.to_string_lossy().into_owned());
        let playing = self.player.as_ref().filter(|p| p.path == a.file.path);
        let length = self.lengths.get(&stamp(&a.file)).copied();
        let time = length.map(clock).unwrap_or_default();
        let place = match a.place {
            Place::Input => "input",
            Place::Original => "input/asli",
            Place::VoiceStudio => "input/voicestudio",
        };
        let (play, take, show, bin) = (a.file.path.clone(), a.clone(), a.file.path.clone(), a.file.path.clone());
        let running = playing.is_some_and(|p| !p.paused);
        let row = div()
            .id("row")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(28.))
            .child(
                div()
                    .id("play")
                    .debug_selector(|| format!("play-{}", a.file.name))
                    .size(px(22.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(playing.is_some(), |d| d.bg(rgb(YELLOW)))
                    .when(playing.is_none(), |d| d.hover(|s| s.bg(rgb(LINE))))
                    .tip(tr(if running { "audio.pause" } else { "audio.play" }))
                    .child(pop(if running { "pause" } else { "play" }, 12., if playing.is_some() { INK } else { TEXT }))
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
                        icon_button("reveal", "folder", tr("show_in_finder"))
                            .click(move |_, _, cx| cx.reveal_path(&show)),
                    )
                    .child(
                        icon_button("bin", "trash", tr("trash"))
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
                    .child(tr("audio.in_use"))
                    .into_any_element()
            } else {
                button("use", tr("audio.use"), None, Look::Quiet)
                    .tip(tr("audio.use.tip"))
                    .mr(px(-8.))
                    .click_if(self.job.is_none(), cx.listener(move |s, _, window, cx| s.use_audio(&take, window, cx)))
                    .into_any_element()
            }));
        div()
            .id(key.clone())
            .group("audio")
            .pl(px(4.))
            .pr(px(8.))
            .rounded(px(8.))
            .hover(|s| s.bg(rgb(RAISED)))
            .when(playing.is_some(), |d| d.bg(rgb(SIDE)))
            .child(row)
            .children(playing.map(|p| self.progress(p, cx)))
    }

    /// How far the sound is; click or drag to go somewhere else.
    pub(super) fn progress(&self, p: &Player, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        fade(self.track(p.time().0, p.time().1, cx).pl(px(30.)).pb(px(7.)), "progress-in")
    }

    /// The time, a bar to click or drag, and the length.
    fn track(&self, now: f64, length: f64, cx: &mut Context<Self>) -> Div {
        let part = if length > 0. { (now / length) as f32 } else { 0. };
        let track = self.track.clone();
        let time = |t: f64| div().w(px(30.)).flex_none().text_size(px(11.)).text_color(rgb(DIM)).child(clock(t));
        let line = div().w_full().h(px(4.)).rounded_full().bg(rgb(LINE));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(time(now).text_color(rgb(TEXT)))
            .child(
                div()
                    .id("track")
                    .debug_selector(|| "track".into())
                    .relative()
                    .flex_1()
                    .h(px(12.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(canvas(move |bounds, _, _| track.set(bounds), |_, _, _, _| {}).absolute().inset_0())
                    .child(line.child(div().h_full().w(relative(part)).rounded_full().bg(rgb(YELLOW))))
                    .child(
                        div().absolute().left(relative(part)).ml(px(-5.)).top(px(1.)).size(px(10.)).rounded_full().bg(rgb(YELLOW)),
                    )
                    // the end of a click on it must not close the viewer around it
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Left, cx.listener(|s, e: &MouseDownEvent, _, cx| s.seek_to(e.position.x, cx)))
                    .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            s.seek_to(e.position.x, cx)
                        }
                    })),
            )
            .child(time(length))
    }

    fn screen_section(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let answers = |f: &Media| ep.needs.iter().find(|n| n.links.iter().any(|l| l.file.as_ref().is_some_and(|l| l.path == f.path))).map(|n| n.label().to_string());
        let tiles: Vec<_> = ep.screens.iter().map(|f| self.tile(f, answers(f), cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().h(px(24.)).flex().items_center().child(heading("image", tr("assets.screens"), tr("assets.screens.tip"))))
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
                            .child(note(tr("add")))
                            .tip(tr("screens.add.tip"))
                            .click(cx.listener(|s, _, window, cx| s.pick_files(None, window, cx))),
                    )
                    .children(tiles),
            )
    }

    /// `answers` is the checklist item this screen is for.
    fn tile(&self, f: &Media, answers: Option<String>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                    .debug_selector(|| format!("tile-{}", f.name))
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
                    .when(movie, |d| d.child(play_mark(30.)))
                    .children(answers.map(|need| {
                        div()
                            .id("answers")
                            .absolute()
                            .left(px(6.))
                            .bottom(px(6.))
                            .p(px(3.))
                            .rounded(px(5.))
                            .bg(rgb(GREEN))
                            .tip(fill("screens.linked", &[("need", &need)]))
                            .child(icon("link", 11., INK))
                    }))
                    .on_drag(Carried(f.name.clone()), |c, _, _, cx| {
                        let name = c.0.clone();
                        cx.new(|_| Carried(name))
                    })
                    .click(cx.listener(move |s, _, window, cx| s.view_file(open.clone(), window, cx)))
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
                            .child(icon_button("name", "pencil", tr("rename")).click(cx.listener(move |s, _, window, cx| {
                                cx.stop_propagation();
                                s.start_rename(name.clone(), false, window, cx);
                            })))
                            .child(icon_button("bin", "trash", tr("trash")).click(cx.listener(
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

    fn capture(&mut self, what: Capture, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ep) = self.current() else { return };
        if ep.is_draft() || self.agents.get(&ep.id).is_some_and(|l| l.session.busy) {
            return self.tell(tr("capture.busy").into(), false, window, cx);
        }
        #[cfg(not(test))]
        if let Some(tool) = maestro::missing_tool() {
            return self.fail(fill("capture.missing", &[("tool", tool)]), "", cx);
        }
        let exe = match std::env::current_exe() {
            Ok(path) => path,
            Err(e) => return self.fail(tr("capture.path").into(), &e.to_string(), cx),
        };
        let Some(prompt) = maestro::prompt(ep, what, index, &exe) else { return };
        let shown = match what {
            Capture::Screenshot => tr("capture.shot"),
            Capture::Recording => tr("capture.record"),
            Capture::Missing => tr("capture.all"),
        };
        let label = index.map_or_else(|| shown.to_string(), |i| format!("{shown} · {}", ep.needs[i].label()));
        self.ask_agent(&label, prompt, window, cx);
    }

    /// A session that has begun keeps its agent. Before that, Maestro can still pick one.
    fn capture_agent_locked(&self) -> bool {
        self.selected.as_ref().and_then(|id| self.agents.get(id)).is_some_and(|live| live.session.has_agent())
    }

    fn capture_agents(&self) -> Vec<&'static studio::agent::Agent> {
        let now = self.agent_here();
        studio::agent::AGENTS.iter().filter(|a| a.id == now.id || self.installed.contains(a.id)).collect()
    }

    fn capture_agent_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let agent = self.agent_here();
        let locked = self.capture_agent_locked();
        let others = self.capture_agents().len() > 1;
        let tip = if locked {
            fill("capture.agent.locked", &[("agent", agent.name)])
        } else {
            fill("capture.agent.tip", &[("agent", agent.name)])
        };
        div()
            .id("capture-agent")
            .debug_selector(|| "capture-agent".into())
            .h(px(20.))
            .max_w(px(120.))
            .px(px(7.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(5.))
            .bg(rgb(ACTIVE))
            .text_size(px(11.))
            .text_color(rgb(DIM))
            .when(!locked, |d| d.hover(|s| s.text_color(rgb(TEXT))))
            .child(div().min_w_0().child(div().one_line().child(agent.name)))
            .when(others && !locked, |d| d.child(icon("down", 10., DIM)))
            .tip(tip)
            .when(others && !locked, |d| {
                d.click(cx.listener(|s, _, _, cx| {
                    s.picking_agent = true;
                    cx.notify();
                }))
            })
    }

    pub(super) fn capture_agent_dialog(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let now = self.agent_here();
        let rows: Vec<_> = self
            .capture_agents()
            .into_iter()
            .enumerate()
            .map(|(i, agent)| {
                let on = agent.id == now.id;
                div()
                    .id(("capture-agent-row", i))
                    .debug_selector(|| format!("capture-agent-{}", agent.id))
                    .h(px(27.))
                    .w_full()
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.bg(rgb(RAISED))) })
                    .child(icon(if on { "check" } else { "spark" }, 12., if on { YELLOW } else { DIM }))
                    .child(agent.name)
                    .click(cx.listener(move |s, _, window, cx| {
                        s.choose_agent(agent, window, cx);
                        s.picking_agent = false;
                        cx.notify();
                    }))
            })
            .collect();
        let card = div()
            .id("capture-agent-card")
            .w(px(280.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(rgb(SIDE))
            .border_1()
            .border_color(rgb(LINE))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr("capture.agent.title")))
                    .child(icon_button("close-capture-agent", "close", tr("close")).click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx)))),
            )
            .child(div().flex().flex_col().gap(px(1.)).children(rows));
        overlay("capture-agent-dialog", cx).child(rise(card, "capture-agent-in", 10.))
    }

    fn needs_section(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let missing = ep.needs.iter().filter(|n| maestro::missing(n)).count();
        let done = ep.needs.iter().filter(|n| n.done).count();
        let rows: Vec<_> = ep.needs.iter().enumerate().map(|(i, n)| self.need_row(i, n, cx)).collect();
        let lines: Vec<String> = ep.needs.iter().map(|n| n.line.clone()).collect();
        let all_open = lines.iter().all(|l| self.open_needs.contains(l));
        div()
            .w(px(290.))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(heading("list", tr("assets.needs"), tr("assets.needs.tip")))
                    .when(!ep.needs.is_empty(), |d| {
                        d.child(chip(format!("{done}/{}", ep.needs.len()))).child(div().flex_1()).child(
                            button("open-needs", if all_open { tr("needs.collapse") } else { tr("needs.expand") }, None, Look::Quiet)
                                .mr(px(-8.))
                                .click(cx.listener(move |s, _, _, cx| {
                                    s.open_needs = if all_open { HashSet::new() } else { lines.iter().cloned().collect() };
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(ep.needs.is_empty(), |d| d.child(note(tr("needs.none"))))
            .when(ep.needs.iter().any(|n| n.screen), |d| {
                d.child(
                    div().flex().items_center().gap(px(6.)).py(px(3.))
                        .child(icon("phone", 13., YELLOW))
                        .child(note(tr("capture.title")).text_color(rgb(TEXT)))
                        .child(self.capture_agent_button(cx))
                        .child(div().flex_1())
                        .child(button("capture-all", tr("capture.all"), Some("spark"), Look::Plain)
                            .tip(tr("capture.all.tip"))
                            .click_if(missing > 0, cx.listener(|s, _, window, cx| s.capture(Capture::Missing, None, window, cx)))),
                )
            })
            // until it has been done once
            .when(!ep.needs.is_empty() && ep.needs.iter().all(|n| n.links.is_empty()), |d| {
                d.child(div().flex().items_center().gap(px(6.)).child(icon("link", 11., DIM)).child(note(tr("needs.hint"))))
            })
            .child(div().mx(px(-8.)).flex().flex_col().children(rows))
    }

    fn need_row(&self, i: usize, n: &Need, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (tick, dropped, carried, pasted) = (n.clone(), n.clone(), n.clone(), n.clone());
        let open = self.open_needs.contains(&n.line);
        let line = n.line.clone();
        let files: Vec<_> = n.links.iter().map(|l| self.linked_file(i, n, l, cx).into_any_element()).collect();
        let lost = n.links.iter().any(|l| l.file.is_none());
        let (state, color) = match (lost, n.links.is_empty(), n.done) {
            (true, ..) => (tr("needs.lost"), RED),
            (_, false, _) => (tr("needs.linked"), GREEN),
            (_, _, true) => (tr("needs.done"), DIM),
            _ if n.required => (tr("needs.required"), YELLOW),
            _ => (tr("needs.optional"), DIM),
        };
        div()
            .id(("need", i))
            .group("need")
            .debug_selector(|| format!("need-{i}"))
            .flex()
            .relative()
            .gap(px(8.))
            .px(px(7.))
            .py(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(CLEAR))
            .hover(|s| s.bg(rgb(RAISED)))
            .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(rgb(YELLOW)).bg(rgb(RAISED)))
            .drag_over::<Carried>(|s, _, _, _| s.border_color(rgb(YELLOW)).bg(rgb(RAISED)))
            .on_drop(cx.listener(move |s, files: &ExternalPaths, window, cx| {
                s.import(files.paths().to_vec(), Some(dropped.clone()), window, cx)
            }))
            .on_drop(cx.listener(move |s, c: &Carried, window, cx| s.link(&carried, c.0.clone(), window, cx)))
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
                            .id("text")
                            .debug_selector(|| format!("need-text-{i}"))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(17.))
                                    .text_color(rgb(if n.done { DIM } else { TEXT }))
                                    .child(n.label().to_string()),
                            )
                            .child(div().flex().items_center().gap(px(5.)).child(note(state).text_color(rgb(color))).when(!n.detail.is_empty(), |d| d.child(arrow(open))))
                            .when(!n.detail.is_empty(), |d| {
                                let text = note(n.detail.clone());
                                d.child(if open {
                                    rise(text.pt(px(3.)), ("need-in", i), -4.).into_any_element()
                                } else {
                                    text.one_line().into_any_element()
                                })
                            })
                            .click(cx.listener(move |s, _, _, cx| {
                                if !s.open_needs.remove(&line) {
                                    s.open_needs.insert(line.clone());
                                }
                                cx.notify();
                            })),
                    )
                    .when(n.screen && (maestro::missing(n) || open), |d| {
                        d.child(div().flex().items_center().gap(px(3.)).mt(px(3.)).children([
                            button(("capture-shot", i), tr("capture.shot"), Some("image"), Look::Quiet)
                                .tip(tr("capture.shot.tip"))
                                .click(cx.listener(move |s, _, window, cx| s.capture(Capture::Screenshot, Some(i), window, cx))),
                            button(("capture-record", i), tr("capture.record"), Some("film"), Look::Quiet)
                                .tip(tr("capture.record.tip"))
                                .click(cx.listener(move |s, _, window, cx| s.capture(Capture::Recording, Some(i), window, cx))),
                        ]))
                    })
                    .children(files),
            )
            .child(
                div()
                    .absolute()
                    .right(px(4.))
                    .top(px(4.))
                    .flex()
                    .rounded(px(6.))
                    .bg(rgb(ACTIVE))
                    .invisible()
                    .group_hover("need", |s| s.visible())
                    .child(icon_button("paste-here", "paste", tr("needs.paste")).click(cx.listener({
                        let pasted = pasted.clone();
                        move |s, _, window, cx| s.paste_button(Some(pasted.clone()), window, cx)
                    })))
                    .child(icon_button("add-here", "plus", tr("needs.add")).click(cx.listener(
                        move |s, _, window, cx| s.pick_files(Some(pasted.clone()), window, cx),
                    ))),
            )
    }

    /// The file that answers an item: a small picture that opens it, its name, and a way to take it off.
    fn linked_file(&self, i: usize, n: &Need, l: &Link, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let thumb = l.file.as_ref().and_then(|f| self.thumbs.get(&stamp(f)).cloned());
        let sound = l.file.as_ref().is_some_and(|f| has_ext(&f.path, &episode::AUDIO));
        let movie = l.file.as_ref().is_some_and(|f| has_ext(&f.path, &VIDEO));
        let path = l.file.as_ref().map(|f| f.path.clone());
        let (need, name) = (n.clone(), l.name.clone());
        let glyph = if l.file.is_none() { "alert" } else if sound { "wave" } else { "image" };
        div()
            .id(SharedString::from(format!("linked-{i}-{}", l.name)))
            .debug_selector(|| format!("linked-{i}"))
            .mt(px(5.))
            .p(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .bg(rgb(ACTIVE))
            .tip(if l.file.is_some() { format!("input/{}", l.name) } else { tr("needs.lost.tip").to_string() })
            .child(
                div().relative().w(px(22.)).h(px(32.)).flex_none().flex().items_center().justify_center().rounded(px(4.)).bg(rgb(BACK)).overflow_hidden().map(
                    |d| match thumb {
                        Some(t) => d.child(img(t).size_full().object_fit(ObjectFit::Cover)).when(movie, |d| d.child(play_mark(14.))),
                        None => d.child(icon(glyph, 12., if l.file.is_some() { DIM } else { RED })),
                    },
                ),
            )
            .child(
                div().flex_1().min_w_0().child(
                    note(l.name.clone()).one_line().text_size(px(11.)).text_color(rgb(if l.file.is_some() { TEXT } else { RED })),
                ),
            )
            .when(l.ours, |d| {
                d.child(icon_button("unlink", "close", tr("needs.unlink")).click(cx.listener(move |s, _, window, cx| {
                    cx.stop_propagation();
                    s.unlink(&need, &name, window, cx);
                })))
            })
            .when_some(path, |d, path| {
                d.click(cx.listener(move |s, _, window, cx| {
                    if sound { s.toggle_play(&path, cx) } else { s.view_file(path.clone(), window, cx) }
                }))
            })
    }

    /// One screen or video at full size, over everything.
    pub(super) fn viewer(&self, ep: &Episode, path: &Path, full: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        // a finished video is not one of the screens, so there is nothing before or after it
        let others = ep.screens.len() > 1 && ep.screens.iter().any(|f| f.path == path);
        let movie = has_ext(path, &VIDEO);
        let video = self.video.clone();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let shown = path.to_path_buf();
        let step = |id: &'static str, glyph, tip, by| {
            icon_button(id, glyph, tip).click_if(others, cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.step_viewer(by, cx)
            }))
        };
        let (before, after) = (step("previous", "left", tr("viewer.previous"), -1), step("next", "right", tr("viewer.next"), 1));
        let picture = if movie {
            div()
                .id("video-place")
                .debug_selector(|| "video-place".into())
                .flex_1()
                .min_w_0()
                .h_full()
                .children(self.video.as_ref().map(|v| v.picture()))
                .click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_video(cx)
                }))
                .into_any_element()
        } else {
            let key = SharedString::from(name.clone());
            fade(img(path.to_path_buf()).flex_1().min_w_0().h_full().object_fit(ObjectFit::Contain), key).into_any_element()
        };
        let controls = video.map(|v| {
            let ((now, length), playing) = (v.time(), v.playing());
            let (glyph, tip) = if playing { ("pause", tr("audio.pause")) } else { ("play", tr("audio.play")) };
            let button = lit_button("play-video", glyph, tip, TEXT);
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .w(px(420.))
                .child(button.click(cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.toggle_video(cx)
                })))
                .child(self.track(now, length, cx).flex_1())
        });
        let row = div().flex_1().min_h_0().w_full().flex().items_center().gap(px(16.));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .children(controls)
            .child(div().text_size(px(12.5)).child(name))
            .child(
                icon_button("viewer-full", if full { "window" } else { "full" }, if full { tr("viewer.window") } else { tr("viewer.full") })
                    .click(cx.listener(|s, _, window, cx| {
                        cx.stop_propagation();
                        s.toggle_full(window, cx)
                    })),
            )
            .child(icon_button("viewer-reveal", "folder", tr("show_in_finder")).click(move |_, _, cx| {
                cx.stop_propagation();
                cx.reveal_path(&shown)
            }))
            .child(
                icon_button("viewer-close", "close", tr("close")).click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx))),
            );
        overlay("viewer", cx)
            .flex_col()
            .map(|d| if full { d.bg(rgb(0x000000)).gap(px(8.)).pb(px(8.)) } else { d.gap(px(12.)).px(px(24.)).pt(px(34.)).pb(px(14.)) })
            .child(row.child(before).child(picture).child(after))
            .child(bar)
    }
}

/// The mark on a picture that is a video.
pub(super) fn play_mark(size: f32) -> Div {
    div().absolute().inset_0().flex().items_center().justify_center().child(
        div().size(px(size)).flex().items_center().justify_center().rounded_full().bg(rgba(0x000000a0)).child(icon("play", size * 0.45, TEXT)),
    )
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

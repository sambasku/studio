//! Choosing the model of an agent and how hard it thinks. The list comes from the agent's own program, which is asked
//! the first time the dialog opens; some of them offer more than a thousand.
use super::theme::*;
use super::widgets::*;
use super::*;
use futures::future::{Either, select};
use studio::agent::{Agent, Start};
use studio::models::{Menu, Pick};
use studio::text::{fill, tr};

/// Some agents need half a minute to open.
const PATIENCE: Duration = Duration::from_secs(90);

pub struct Choosing {
    agent: &'static Agent,
    pub(super) find: Entity<InputState>,
    /// why there is no list
    trouble: Option<String>,
    /// since when the agent is being asked
    asking: Option<Instant>,
    scroll: UniformListScrollHandle,
    _sub: Subscription,
}

impl Choosing {
    pub fn waits(&self) -> bool {
        self.asking.is_some()
    }
}

impl Studio {
    /// What the button says: the model that was chosen, else the one the session uses, and the effort.
    pub(super) fn model_button(&self, id: &'static str, agent: &'static Agent, used: Option<&str>, cx: &mut Context<Self>) -> Stateful<Div> {
        let pick = self.settings.pick_of(agent);
        let menu = self.menus.get(agent.id);
        let named = |v: &str| menu.and_then(|m| m.find(v)).map_or(v, |m| m.name.as_str()).to_string();
        let model = pick.model.as_deref().or(used).filter(|m| !m.is_empty()).map_or_else(|| tr("model.default").into(), named);
        let text = match &pick.effort {
            Some(e) => format!("{model}, {e}"),
            None => model,
        };
        div()
            .id(id)
            .debug_selector(|| id.into())
            .h(px(20.))
            .max_w(px(210.))
            .px(px(7.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(5.))
            .bg(rgb(ACTIVE))
            .text_size(px(11.))
            .text_color(rgb(DIM))
            .hover(|s| s.text_color(rgb(TEXT)))
            .child(div().min_w_0().child(div().one_line().child(text.clone())))
            .child(icon("down", 10., DIM))
            .tip(fill("model.tip", &[("now", &text)]))
            .click(cx.listener(move |s, _, window, cx| s.choose_model(agent, window, cx)))
    }

    fn choose_model(&mut self, agent: &'static Agent, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(tr("model.find")));
        find.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe(&find, |s, _, e: &InputEvent, cx| {
            if let (InputEvent::Change, Some(c)) = (e, &s.choosing) {
                c.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        });
        self.choosing = Some(Choosing { agent, find, trouble: None, asking: None, scroll: UniformListScrollHandle::new(), _sub: sub });
        if !self.menus.contains_key(agent.id) {
            self.learn_menu(agent, cx);
        }
        cx.notify();
    }

    /// Open the agent only to hear what it offers.
    fn learn_menu(&mut self, agent: &'static Agent, cx: &mut Context<Self>) {
        let (Some(program), Some(root)) = (self.program_of(agent), self.root.clone()) else {
            if let Some(c) = &mut self.choosing {
                c.trouble = Some(fill("agent.missing", &[("agent", agent.name)]));
            }
            return;
        };
        let (mode, pick) = (self.settings.mode_of(agent), Pick::default());
        let start = Start { root: &root, main: None, mobile: None, ep: library::ID, mode, pick: &pick, resume: None };
        let opened = job::talk(&agent.command(program, &start));
        let bridge = agent.bridge(&start);
        if let Some(c) = &mut self.choosing {
            c.asking = Some(Instant::now());
        }
        self.keep_drawing(cx);
        cx.spawn(async move |this, cx| {
            let found = match opened {
                Err(e) => Err(e.to_string()),
                Ok((run, events)) => {
                    let asked = std::pin::pin!(ask(run, events, bridge));
                    match select(asked, cx.background_executor().timer(PATIENCE)).await {
                        Either::Left((found, _)) => found,
                        Either::Right(_) => Err(tr("model.slow").into()),
                    }
                }
            };
            let _ = this.update(cx, |s, cx| {
                if let Some(c) = s.choosing.as_mut().filter(|c| c.agent.id == agent.id) {
                    c.asking = None;
                    c.trouble = found.as_ref().err().map(|why| {
                        log::warn!("no models from {}: {why}", agent.name);
                        fill("model.none", &[("agent", agent.name), ("why", why)])
                    });
                }
                if let Ok(menu) = found {
                    s.menus.insert(agent.id, menu);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// For this agent from now on, also in sessions that are open.
    fn set_pick(&mut self, agent: &'static Agent, mut pick: Pick, cx: &mut Context<Self>) {
        // an effort the new model does not have
        if let (Some(menu), Some(effort)) = (self.menus.get(agent.id), &pick.effort)
            && !menu.efforts(&pick).contains(effort)
            // agents that say it per session tell only about the model they use now
            && agent.checks()
        {
            pick.effort = None;
        }
        self.settings.set_pick_of(agent, pick.clone());
        for live in self.agents.values_mut().filter(|l| l.run.is_some() && l.session.agent().id == agent.id) {
            live.set_pick(&pick);
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn model_dialog(&self, c: &Choosing, cx: &mut Context<Self>) -> Stateful<Div> {
        let agent = c.agent;
        let pick = self.settings.pick_of(agent);
        let menu = self.menus.get(agent.id);
        let efforts: Vec<String> = menu.map(|m| m.efforts(&pick).to_vec()).unwrap_or_default();
        let level = |i: usize, value: Option<String>| {
            let on = pick.effort == value;
            let text = value.clone().unwrap_or_else(|| tr("model.effort.default").into());
            let next = Pick { effort: value, ..pick.clone() };
            div()
                .id(("effort", i))
                .debug_selector(|| format!("effort-{i}"))
                .h(px(22.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(rgb(if on { TEXT } else { DIM }))
                .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.text_color(rgb(TEXT))) })
                .child(text)
                .click(cx.listener(move |s, _, _, cx| s.set_pick(agent, next.clone(), cx)))
        };
        let levels: Vec<_> = std::iter::once(None).chain(efforts.iter().cloned().map(Some)).enumerate().map(|(i, v)| level(i, v)).collect();
        let shown = self.models_found(c, cx).len() + 1;
        let rows = uniform_list("models", shown, cx.processor(|s, sight: std::ops::Range<usize>, _, cx| s.model_rows(sight, cx)));
        let body = match (menu, &c.trouble) {
            (Some(_), _) => div()
                .relative()
                .h(px((shown as f32 * ROW).min(300.)))
                .child(rows.size_full().track_scroll(c.scroll.clone()))
                .child(scroll_mark(&c.scroll)),
            (None, Some(why)) => div().child(note(why.clone()).text_color(rgb(ORANGE))),
            (None, None) => div().flex().items_center().gap(px(8.)).children(c.asking.map(|t| spinner(12., t))).child(note(fill("model.asking", &[("agent", agent.name)]))),
        };
        let card = div()
            .id("model-card")
            .w(px(440.))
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
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(fill("model.title", &[("agent", agent.name)])))
                    .child(icon_button("close-model", "close", tr("close")).click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx)))),
            )
            .when(!efforts.is_empty(), |d| {
                d.child(heading("bolt", tr("model.effort"), tr("model.effort.tip"))).child(div().flex().flex_wrap().gap(px(1.)).children(levels))
            })
            .child(heading("spark", tr("model.heading"), tr("model.heading.tip")))
            .when(menu.is_some_and(|m| m.models.len() > 8), |d| {
                d.child(Input::new(&c.find).prefix(icon("search", 12., DIM)).h(px(28.)).text_size(px(12.)))
            })
            .child(body);
        assets_page::overlay("model", cx).child(rise(card, "model-in", 10.))
    }

    fn models_found(&self, c: &Choosing, cx: &App) -> Vec<&studio::models::Model> {
        let find = c.find.read(cx).value().trim().to_lowercase();
        let words: Vec<&str> = find.split_whitespace().collect();
        let all = self.menus.get(c.agent.id).map(|m| m.models.as_slice()).unwrap_or_default();
        let hit = |m: &&studio::models::Model| {
            let text = format!("{} {}", m.name, m.value).to_lowercase();
            // Claude has a row of its own for what the first row here says
            m.value != "default" && words.iter().all(|w| text.contains(w))
        };
        all.iter().filter(hit).collect()
    }

    fn model_rows(&self, sight: std::ops::Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(c) = &self.choosing else { return vec![] };
        let (agent, pick) = (c.agent, self.settings.pick_of(c.agent));
        let found = self.models_found(c, cx);
        let one = |i: usize| {
            let (value, name, about) = match i.checked_sub(1).and_then(|i| found.get(i)) {
                Some(m) => (Some(m.value.clone()), m.name.clone(), m.about.clone()),
                None => (None, tr("model.default").to_string(), tr("model.default.about").to_string()),
            };
            let on = pick.model == value;
            let next = Pick { model: value.clone(), ..pick.clone() };
            div()
                .id(("model", i))
                .debug_selector(|| format!("model-{i}"))
                .h(px(ROW))
                .w_full()
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(6.))
                .text_size(px(12.))
                .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.bg(rgb(RAISED))) })
                .child(icon(if on { "check" } else { "spark" }, 12., if on { YELLOW } else { DIM }))
                .child(div().flex_1().min_w_0().child(div().one_line().child(name)))
                .child(div().max_w(px(190.)).child(note(about).one_line()))
                .when_some(value, |d, v| d.tip(v))
                .click(cx.listener(move |s, _, _, cx| s.set_pick(agent, next.clone(), cx)))
                .into_any_element()
        };
        sight.map(one).collect()
    }
}

const ROW: f32 = 27.;

/// Talk until the agent has said what it offers. It ends with this.
async fn ask(
    mut run: job::Running,
    mut events: futures::channel::mpsc::UnboundedReceiver<job::Event>,
    mut bridge: Option<studio::acp::Acp>,
) -> Result<Menu, String> {
    use futures::StreamExt as _;
    let mut say = |lines: Vec<String>| lines.iter().try_for_each(|l| run.say(l)).map_err(|e| e.to_string());
    say(bridge.as_mut().map_or_else(|| vec![studio::agent::hello()], |b| b.begin().agent))?;
    let mut session = studio::agent::Session::default();
    while let Some(event) = events.next().await {
        let job::Event::Line(line) = event else { break };
        let Some(b) = &mut bridge else {
            match serde_json::from_str(&line).ok().and_then(|o| Menu::of_claude(&o)) {
                Some(menu) => return Ok(menu),
                None => continue,
            }
        };
        let out = b.read(&line);
        say(out.agent)?;
        for l in &out.session {
            session.read(l);
        }
        if let Some(menu) = b.menu.take() {
            return if menu.models.is_empty() { Err(tr("model.no_choice").into()) } else { Ok(menu) };
        }
        if let Some(studio::agent::Item::Ended { ok: false, why, .. }) = session.items.last() {
            return Err(why.clone());
        }
    }
    Err(tr("model.no_choice").into())
}

//! Agent: the agent at work on this episode, step by step, with its questions and a place to answer.
use super::theme::*;
use super::widgets::*;
use super::*;
use gpui_component::text::TextView;
use studio::acp::{Acp, Out};
use studio::agent::{Agent, Ask, Item, Mark, Mode, Session, Sort, Start, Tool, Work};
use studio::chime::Shape;
use studio::library;
use studio::media::clock;
use studio::models::{Menu, Pick};
use studio::sessions::Log;
use studio::text::{fill, tr};

/// One episode's session. The program stays open between turns, because commands it left running report to it.
pub struct Live {
    pub session: Session,
    pub run: Option<job::Running>,
    /// for an agent that speaks another language than the session
    bridge: Option<Acp>,
    pub log: Log,
    list: ListState,
    /// opened tools
    open: HashSet<usize>,
    form: Answers,
    since: Instant,
    /// which program it is, whatever the episode is called by now
    turn: usize,
    /// the episode when it was asked, and when it was done with that
    before: Shape,
    pub ended: Option<Instant>,
    /// what it is doing, until that is written down
    work: Option<Unwritten>,
}

/// Work of an agent that has not changed the episode yet, as far as is known.
#[derive(Clone)]
pub struct Unwritten {
    stint: studio::crew::Stint,
    pub since: SystemTime,
    ended: Option<Instant>,
}

impl Unwritten {
    /// Returns whether it is written down now. A folder that cannot be written to is no reason to try all the time.
    pub fn write_down(&self, dir: &Path) -> bool {
        if !studio::crew::touched(dir, self.since) {
            return false;
        }
        if let Err(e) = studio::crew::add(dir, &self.stint) {
            log::warn!("{}: who worked on it could not be written: {e}", dir.display());
        }
        true
    }
}

/// What the person has picked and typed for the question that waits.
#[derive(Default)]
struct Answers {
    /// which question it is for
    request: String,
    picked: Vec<Vec<String>>,
    own: Vec<Entity<InputState>>,
    _subs: Vec<Subscription>,
}

impl Answers {
    /// The answers to question `q`: what is typed takes the place of an option, or comes on top where several are allowed.
    fn of(&self, q: usize, many: bool, cx: &App) -> Vec<String> {
        let own = self.own.get(q).map(|i| i.read(cx).value().trim().to_string()).filter(|t| !t.is_empty());
        let picked = self.picked.get(q).filter(|_| many || own.is_none()).cloned().unwrap_or_default();
        picked.into_iter().chain(own).collect()
    }
}

impl Live {
    fn new(session: Session, log: Log) -> Self {
        let list = ListState::new(session.items.len(), ListAlignment::Bottom, px(400.));
        Self { session, run: None, bridge: None, log, list, open: HashSet::new(), form: Answers::default(), since: Instant::now(), turn: 0, before: Shape::default(), ended: None, work: None }
    }

    /// What the episode was made from: the first thing that was said.
    pub fn clue(&self) -> &str {
        match self.session.items.first() {
            Some(Item::Asked(text)) => text,
            _ => "",
        }
    }

    /// Since when it has been busy.
    pub fn working(&self) -> Option<Instant> {
        self.session.busy.then_some(self.since)
    }

    /// Tell the list about new items.
    fn count(&self) {
        let (old, new) = (self.list.item_count(), self.session.items.len());
        if new > old {
            self.list.splice(old..old, new - old);
        }
    }

    /// A line of the session, for the agent.
    fn send(&mut self, line: String) {
        let out = match &mut self.bridge {
            Some(b) => b.tell(&line),
            None => Out { agent: vec![line], session: vec![] },
        };
        self.pass(out);
    }

    /// Another model or effort for a program that is open.
    pub(super) fn set_pick(&mut self, pick: &Pick) {
        match &mut self.bridge {
            Some(b) => {
                let out = b.set_pick(pick);
                self.pass(out);
            }
            None => studio::agent::set_pick(pick).into_iter().for_each(|l| self.send(l)),
        }
    }

    /// What it said it offers, once.
    fn menu(&mut self, line: &str) -> Option<Menu> {
        match &mut self.bridge {
            // there can be a thousand models in it
            Some(b) => std::mem::take(&mut b.news).then(|| b.menu.clone()).flatten(),
            None if line.contains("\"control_response\"") => Menu::of_claude(&serde_json::from_str(line).ok()?),
            None => None,
        }
    }

    /// A line from the agent. Returns false when nothing that is shown has changed.
    fn hear(&mut self, line: String) -> bool {
        let out = match &mut self.bridge {
            Some(b) => b.read(&line),
            None => Out { agent: studio::agent::no_answer(&line).into_iter().collect(), session: vec![line] },
        };
        self.pass(out)
    }

    fn pass(&mut self, out: Out) -> bool {
        let mut changed = false;
        for line in out.session {
            self.log.add(&line);
            changed |= self.session.read(&line);
        }
        if let Some(run) = &mut self.run {
            for line in out.agent {
                // a closed program reports its own end
                let _ = run.say(&line);
            }
        }
        self.count();
        changed
    }
}

/// What the agent can be asked to do with one click.
#[derive(Clone, Copy, PartialEq)]
pub enum Task {
    Write,
    Produce,
    Improve,
}

/// The number of an episode that has no folder yet.
fn number_of_draft(id: &str) -> Option<u32> {
    id.ends_with('_').then(|| episode::number(id)).flatten()
}

impl Studio {
    /// The agent of the open session, or the chosen one as long as nothing was asked.
    pub(super) fn agent_here(&self) -> &'static Agent {
        let live = self.selected.as_ref().and_then(|id| self.agents.get(id));
        live.filter(|l| !l.session.items.is_empty()).map_or(self.settings.agent, |l| l.session.agent())
    }

    /// A test has one agent that is not real, whichever it picks. The real ones cost money and read the whole disk.
    #[cfg(test)]
    fn find_program(&self, _: &Agent) -> Option<PathBuf> {
        self.agent_program.clone()
    }

    #[cfg(not(test))]
    fn find_program(&self, agent: &Agent) -> Option<PathBuf> {
        agent.find()
    }

    pub(super) fn program_of(&self, agent: &Agent) -> Option<PathBuf> {
        if agent.id == self.settings.agent.id { self.agent_program.clone() } else { self.find_program(agent) }
    }

    /// The agent for every new session; a session that has begun keeps its own.
    pub(super) fn choose_agent(&mut self, agent: &'static Agent, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.agent = agent;
        self.agent_program = self.find_program(agent);
        self.check_tools(cx);
        self.hint(window, cx);
        self.save_settings(cx);
        cx.notify();
    }

    /// What the empty message field says.
    pub(super) fn hint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = if self.in_library() { tr("library.message").into() } else { fill("agent.message", &[("agent", self.agent_here().name)]) };
        self.composer.update(cx, |i, cx| i.set_placeholder(hint, window, cx));
    }

    /// The agents on this computer, to choose one for a new session. Nothing when there is no choice.
    pub(super) fn agent_pills(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let now = self.settings.agent.id;
        let all: Vec<&'static Agent> = studio::agent::AGENTS.iter().filter(|a| a.id == now || self.installed.contains(a.id)).collect();
        if all.len() < 2 {
            return vec![];
        }
        let one = |a: &'static Agent| pill(a.id, "", a.name, a.id == now).click(cx.listener(move |s, _, window, cx| s.choose_agent(a, window, cx)));
        all.into_iter().map(one).collect()
    }

    /// Let the agent's own program open its sign-in page in the browser, and wait for it.
    fn sign_in(&mut self, agent: &'static Agent, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(program), Some(root)) = (self.program_of(agent), self.root.clone()) else { return };
        let Some(cmd) = agent.sign_in(program, &root) else { return };
        let (run, mut events) = match job::start(&cmd) {
            Ok(r) => r,
            Err(e) => return self.fail(fill("agent.failed", &[("agent", agent.name), ("why", &e.to_string())]), "", cx),
        };
        self.turns += 1;
        let turn = self.turns;
        self.signing = Some((turn, run));
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            // what it prints is a link that signs in, so it goes into no log
            let mut ok = false;
            while let Some(event) = events.next().await {
                if let job::Event::End(good) = event {
                    ok = good;
                }
            }
            let _ = this.update_in(cx, |s, window, cx| {
                // stopped by the person
                if s.signing.take_if(|(t, _)| *t == turn).is_none() {
                    return;
                }
                if ok {
                    // a program that is still open may remember that it was not signed in
                    for l in s.agents.values_mut().filter(|l| !l.session.busy && l.session.agent().id == agent.id) {
                        (l.run, l.bridge) = (None, None);
                    }
                }
                s.tell(fill(if ok { "agent.sign_in.done" } else { "agent.sign_in.failed" }, &[("agent", agent.name)]), !ok, window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Under a turn that ended because nobody is signed in.
    fn sign_in_bar(&self, agent: &'static Agent, cx: &mut Context<Self>) -> Div {
        let bar = div().flex().items_center().gap(px(8.));
        if self.signing.is_some() {
            return bar.child(note(tr("agent.sign_in.wait"))).child(button("sign-in-stop", tr("agent.stop"), Some("stop"), Look::Quiet).click(
                cx.listener(|s, _, _, cx| {
                    s.signing = None;
                    cx.notify();
                }),
            ));
        }
        bar.child(
            button("sign-in", tr("agent.sign_in.go"), Some("user"), Look::Main)
                .tip(tr("agent.sign_in.go.tip"))
                .click(cx.listener(move |s, _, window, cx| s.sign_in(agent, window, cx))),
        )
    }

    pub(super) fn agent_busy(&self) -> bool {
        self.agents.values().any(|l| l.session.busy)
    }

    /// Start with an empty session for this episode; the files it made stay.
    pub(super) fn new_live(&mut self, id: &str) {
        let Some(root) = &self.root else { return };
        let log = Log::new(self.settings.home(), root, id);
        self.keep_crew(id, &log);
        log.clear();
        self.agents.insert(id.into(), Live::new(Session::default(), log));
    }

    /// A session from before agents were written down goes; that it changed the episode stays.
    fn keep_crew(&self, id: &str, log: &Log) {
        let Some(live) = self.agents.get(id).filter(|l| l.session.has_agent() && studio::crew::has_edited(&l.session)) else { return };
        let Some(ep) = self.episodes.iter().find(|e| e.id == id && !e.is_draft()) else { return };
        let agent = live.session.agent().id;
        if ep.stints.iter().any(|s| s.agent == agent) {
            return;
        }
        let Ok(at) = log.file().metadata().and_then(|m| m.modified()) else { return };
        let task = live.session.asked.last().map_or("message", |(shown, _)| studio::crew::task_of(shown, false));
        if let Err(e) = studio::crew::add(&ep.dir, &studio::crew::Stint::new(at, agent, &live.session.model, task)) {
            log::warn!("{id}: who worked on it could not be written: {e}");
        }
    }

    /// The sessions of the last time.
    pub(super) fn load_agents(&mut self) {
        let Some(root) = &self.root else { return };
        for id in Log::all(self.settings.home(), root) {
            let log = Log::new(self.settings.home(), root, &id);
            let session = log.load();
            if !session.items.is_empty() {
                self.agents.insert(id, Live::new(session, log));
            }
        }
    }

    pub(super) fn start_task(&mut self, task: Task, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ep) = self.current() else { return };
        let (shown, prompt) = match task {
            Task::Write => (tr("task.write"), studio::agent::write_prompt(ep)),
            Task::Produce => (tr("task.produce"), studio::agent::produce_prompt(ep)),
            Task::Improve => (tr("task.improve"), studio::agent::improve_prompt(ep)),
        };
        self.ask_agent(shown, prompt, window, cx);
    }

    /// Send a message to the agent of the selected episode, starting or continuing its session. The feed says `shown`.
    pub(super) fn ask_agent(&mut self, shown: &str, text: String, window: &mut Window, cx: &mut Context<Self>) {
        // it reads the files, not the editor
        if text.trim().is_empty() || !self.save(window, cx) {
            return;
        }
        let (Some(id), Some(root)) = (self.selected.clone(), self.root.clone()) else { return };
        if id != library::ID {
            self.tab = Tab::Agent;
        }
        if !self.agents.contains_key(&id) {
            self.new_live(&id);
        }
        if !self.agents[&id].session.has_agent() {
            // from here on it stays with this agent
            let line = studio::agent::made_by(self.settings.agent);
            self.agents.get_mut(&id).expect("added above").hear(line);
        }
        let agent = self.agents[&id].session.agent();
        let main = self.main_of();
        let mobile = studio::settings::mobile(self.settings.mobile.as_deref(), main.as_deref().unwrap_or(&root));
        let (program, mode) = (self.program_of(agent), self.settings.mode_of(agent));
        let live = self.agents.get_mut(&id).expect("added above");
        if live.run.is_none() {
            let Some(program) = program else {
                return self.tell(fill("agent.missing", &[("agent", agent.name)]), true, window, cx);
            };
            let (pick, resume) = (self.settings.pick_of(agent), live.session.id.clone());
            let start = Start { root: &root, main: main.as_deref(), mobile: mobile.as_deref(), ep: &id, mode, pick: &pick, resume: resume.as_deref() };
            let cmd = agent.command(program, &start);
            let (run, mut events) = match job::talk(&cmd) {
                Ok(r) => r,
                Err(e) => return self.fail(fill("agent.failed", &[("agent", agent.name), ("why", &e.to_string())]), "", cx),
            };
            log::info!("{} opened for {id}", agent.name);
            live.run = Some(run);
            live.bridge = agent.bridge(&start);
            self.turns += 1;
            live.turn = self.turns;
            let turn = live.turn;
            if agent.checks() && !self.menus.contains_key(agent.id) {
                live.send(studio::agent::hello());
            }
            cx.spawn_in(window, async move |this, cx| {
                use futures::StreamExt as _;
                while let Some(event) = events.next().await {
                    let more = this.update_in(cx, |s, window, cx| {
                        let Some((ep, live)) = s.agents.iter_mut().find(|(_, l)| l.turn == turn) else { return false };
                        let ep = ep.clone();
                        let worked = live.session.busy;
                        let changed = match event {
                            job::Event::Line(line) => {
                                let menu = live.menu(&line);
                                let changed = live.hear(line);
                                Self::fresh_answers(live, window, cx);
                                if let Some(menu) = menu {
                                    s.menus.insert(live.session.agent().id, menu);
                                }
                                changed
                            }
                            job::Event::End(_) => {
                                live.session.closed();
                                (live.run, live.bridge) = (None, None);
                                true
                            }
                        };
                        live.count();
                        let (busy, on) = (live.session.busy, live.run.is_some());
                        let done = worked && matches!(live.session.items.last(), Some(Item::Ended { ok: true, .. }));
                        if worked && !busy {
                            let long = live.since.elapsed() > LONG;
                            live.ended = done.then(Instant::now);
                            if let Some(w) = &mut live.work {
                                w.ended = Some(Instant::now());
                            }
                            log::info!("{ep}: the agent is done, {}", if done { "good" } else { "not good" });
                            if let Some(Item::Ended { ok: false, stopped: false, why, .. }) = live.session.items.last() {
                                report::problem(&format!("{ep}: the agent ended with an error"), why);
                                if long {
                                    s.chime(Chime::Failed);
                                }
                            }
                        }
                        let shared = ep == library::ID;
                        if done && (s.selected.as_ref() != Some(&ep) || (s.tab != Tab::Agent && !shared)) {
                            let text = fill("agent.ready", &[("episode", if shared { tr("library.title") } else { &ep })]);
                            s.tell(text, false, window, cx);
                        }
                        if busy {
                            s.keep_drawing(cx);
                        }
                        if changed {
                            cx.notify();
                        }
                        on
                    });
                    if !more.unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
        }
        let before = self.current().map(Shape::of).unwrap_or_default();
        let live = self.agents.get_mut(&id).expect("added above");
        if !live.session.busy {
            (live.before, live.ended) = (before, None);
            // the script was saved just now, and that was the person
            let since = SystemTime::now();
            let task = studio::crew::task_of(shown, id.ends_with('_'));
            let stint = studio::crew::Stint::new(since, agent.id, "", task);
            live.work = (id != library::ID).then_some(Unwritten { stint, since, ended: None });
        }
        live.since = Instant::now();
        let handover = live.session.handover(&root);
        live.session.say(shown, text.trim());
        let line = studio::agent::told_after(handover.as_deref(), text.trim());
        // later the feed is read back from the log, so that says the same
        live.log.add(&studio::agent::told(shown));
        if text.trim() != shown {
            live.log.add(&studio::agent::heard(text.trim()));
        }
        live.send(line);
        live.list.scroll_to_reveal_item(live.session.items.len());
        self.keep_drawing(cx);
        cx.notify();
    }

    /// The work on episodes that have a folder. A new one gets it while the agent is at it.
    pub(super) fn unwritten(&self) -> Vec<(String, Unwritten)> {
        let with_model = |(id, live): (&String, &Live)| {
            let mut work = live.work.clone().filter(|_| !id.ends_with('_'))?;
            work.stint.model = live.session.model.clone();
            Some((id.clone(), work))
        };
        self.agents.iter().filter_map(with_model).collect()
    }

    /// Forget the work that is written down, and what ended before `looked` without changing anything.
    pub(super) fn is_written(&mut self, written: &[(String, SystemTime)], looked: Instant) {
        for (id, live) in &mut self.agents {
            let over = live.work.as_ref().is_some_and(|w| w.ended.is_some_and(|t| t < looked)) && !live.session.busy;
            let done = |w: &Unwritten| written.iter().any(|(of, since)| of == id && *since == w.since);
            if live.work.as_ref().is_some_and(done) || over && !id.ends_with('_') {
                live.work = None;
            }
        }
    }

    /// A sound for what the agents finished, once the disk was read again after `looked`.
    pub(super) fn hear_agents(&mut self, looked: Instant) {
        let ready = self.agents.iter_mut().filter(|(_, l)| l.ended.is_some_and(|t| t < looked));
        let mut sounds = vec![];
        for (id, live) in ready {
            live.ended = None;
            if id == library::ID {
                sounds.push(Chime::Revision);
            }
            if let Some(ep) = self.episodes.iter().find(|e| e.id == *id) {
                sounds.extend(live.before.until(&Shape::of(ep)));
            }
        }
        sounds.into_iter().for_each(|s| self.chime(s));
    }

    /// Let another agent go on in this session. It hears what went before together with the next message.
    pub(super) fn hand_over(&mut self, to: &'static Agent, cx: &mut Context<Self>) {
        self.switching = false;
        cx.notify();
        let Some(id) = self.selected.clone() else { return };
        let Some(live) = self.agents.get(&id).filter(|l| !l.session.busy && l.session.agent().id != to.id) else { return };
        self.keep_crew(&id, &live.log);
        let live = self.agents.get_mut(&id).expect("found above");
        // the old program is closed, and what it may still say is about nothing
        (live.run, live.bridge, live.turn) = (None, None, 0);
        live.hear(studio::agent::made_by(to));
        log::info!("{id}: {} goes on", to.name);
    }

    /// Ask the same again, or ask it of another agent, which goes on with what there is.
    pub(super) fn retry(&mut self, with: Option<&'static Agent>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected.clone() else { return };
        let Some(live) = self.agents.get(&id).filter(|l| !l.session.busy) else { return };
        let asked = &live.session.asked;
        // an episode without a folder is still only its clue
        let first = with.is_some() && id.ends_with('_');
        let Some((shown, mut text)) = if first { asked.first() } else { asked.last() }.cloned() else { return };
        // Studio 0.0.1 kept the clue without the task around it, and an agent that gets only the clue talks about it
        if let Some(number) = number_of_draft(&id).filter(|_| text == shown && shown == live.clue()) {
            text = studio::agent::new_prompt(number, &shown);
        }
        if let Some(agent) = with {
            self.hand_over(agent, cx);
        }
        self.ask_agent(&shown, text, window, cx);
        self.hint(window, cx);
    }

    /// Say the whole task again to an agent that answered the clue and made nothing.
    fn make_episode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, clue)) = self.selected.as_ref().and_then(|id| Some((id, self.agents.get(id)?.clue().to_string()))) else { return };
        if let Some(number) = number_of_draft(id).filter(|_| !clue.is_empty()) {
            self.ask_agent(&clue, studio::agent::new_prompt(number, &clue), window, cx);
        }
    }

    /// Under a turn that did not end well: the ways to go on.
    fn retry_bar(&self, agent: &'static Agent, sign_in: bool, cx: &mut Context<Self>) -> Div {
        let look = if sign_in { Look::Plain } else { Look::Main };
        let others: Vec<_> = studio::agent::AGENTS
            .iter()
            .filter(|a| a.id != agent.id && self.installed.contains(a.id))
            .map(|a| {
                button(SharedString::from(format!("retry-{}", a.id)), a.name, None, Look::Quiet)
                    .tip(fill("agent.retry.with.tip", &[("agent", a.name)]))
                    .click(cx.listener(move |s, _, window, cx| s.retry(Some(a), window, cx)))
            })
            .collect();
        div()
            .pt(px(6.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .when(sign_in, |d| d.child(self.sign_in_bar(agent, cx)))
            .child(
                button("retry", tr("agent.retry"), Some("redo"), look)
                    .tip(tr("agent.retry.tip"))
                    .click(cx.listener(|s, _, window, cx| s.retry(None, window, cx))),
            )
            .when(!others.is_empty(), |d| d.child(note(tr("agent.retry.with"))).children(others))
    }

    fn send_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().to_string();
        // the agent reads the files, not the editor; when they cannot be saved, the message stays where it is
        if text.trim().is_empty() || !self.save(window, cx) {
            return;
        }
        self.composer.update(cx, |i, cx| i.set_value("", window, cx));
        if self.in_library() {
            return self.send_from_library(text.trim(), window, cx);
        }
        self.ask_agent(&text.clone(), text, window, cx);
    }

    pub(super) fn listen_composer(&mut self, cx: &mut Context<Self>) {
        let input = self.composer.clone();
        self._subs.push(cx.subscribe(&input, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        }));
    }

    /// Fresh fields for the first question that waits, unless they are there already.
    fn fresh_answers(live: &mut Live, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = live.session.asks.first() else {
            live.form = Answers::default();
            return;
        };
        if live.form.request == ask.request {
            return;
        }
        let mut form = Answers { request: ask.request.clone(), ..Default::default() };
        for q in ask.questions() {
            let hint = tr(if q.number { "ask.own.number" } else { "ask.own" });
            let own = cx.new(|cx| InputState::new(window, cx).auto_grow(1, LINES).placeholder(hint));
            form._subs.push(cx.subscribe(&own, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }));
            form.picked.push(vec![]);
            form.own.push(own);
        }
        live.form = form;
    }

    fn pick(&mut self, q: usize, label: &str, many: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.selected.as_ref().and_then(|id| self.agents.get_mut(id)) else { return };
        let (Some(picked), Some(own)) = (live.form.picked.get_mut(q), live.form.own.get(q)) else { return };
        let typed = !own.read(cx).value().trim().is_empty();
        if !many && typed {
            own.update(cx, |i, cx| i.set_value("", window, cx));
        }
        match picked.iter().position(|p| p == label) {
            Some(_) if !many && typed => {}
            Some(i) => drop(picked.remove(i)),
            None => {
                if !many {
                    picked.clear();
                }
                picked.push(label.into());
            }
        }
        cx.notify();
    }

    /// Answer the waiting question with what `line` makes of the session.
    fn answer(&mut self, line: impl FnOnce(&mut Session) -> Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.selected.as_ref().and_then(|id| self.agents.get_mut(id)) else { return };
        let line = line(&mut live.session);
        line.into_iter().for_each(|l| live.send(l));
        Self::fresh_answers(live, window, cx);
        cx.notify();
    }

    fn stop_agent(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.selected.as_ref().and_then(|id| self.agents.get_mut(id)) else { return };
        let line = live.session.stop();
        // so that it still reads as stopped, not as an error
        live.log.add(&line);
        live.send(line);
        cx.notify();
    }

    /// Never ask again: everything that waits goes through, and from now on it works on its own.
    fn allow_always(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agent = self.agent_here();
        self.set_mode_of(agent, Mode::Auto, cx);
        for live in self.agents.values_mut().filter(|l| l.session.agent().id == agent.id) {
            live.session.allow_all().into_iter().for_each(|l| live.send(l));
            Self::fresh_answers(live, window, cx);
        }
    }

    pub(super) fn set_mode_of(&mut self, agent: &'static Agent, mode: Mode, cx: &mut Context<Self>) {
        self.settings.set_mode_of(agent, mode);
        for live in self.agents.values_mut().filter(|l| l.run.is_some() && l.session.agent().id == agent.id) {
            live.send(Session::set_mode(mode));
        }
        self.save_settings(cx);
        cx.notify();
    }

    /// Close the program and forget the conversation; the files it made stay.
    fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected.clone() {
            self.new_live(&id);
        }
        self.hint(window, cx);
        cx.notify();
    }

    // ---------------------------------------------------------------- page

    pub(super) fn agent_page(&mut self, ep: &Episode, cx: &mut Context<Self>) -> AnyElement {
        let start = self.agent_start(ep, cx).into_any_element();
        self.agent_view(&ep.id, ep.is_draft(), false, start, cx)
    }

    /// The session `id`: what the agent does, its questions, and where to write. `start` is shown as long as nothing was
    /// asked, or with `over` in place of the feed.
    pub(super) fn agent_view(&mut self, id: &str, draft: bool, over: bool, start: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let live = self.agents.get(id).filter(|l| !l.session.items.is_empty());
        let feed = match live.filter(|_| !over) {
            None => start,
            Some(live) => list(
                live.list.clone(),
                cx.processor(|s, i: usize, window, cx| s.agent_item(i, window, cx)),
            )
            .size_full()
            .pt(px(4.))
            .pb(px(12.))
            .into_any_element(),
        };
        let mark = live.filter(|_| !over).map(|l| scroll_mark(&l.list));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.agent_head(live, draft, cx))
            .child(rise(div().relative().flex_1().min_h_0().child(feed).children(mark), SharedString::from(format!("agent-{id}")), 6.))
            .children(live.and_then(|l| l.session.asks.first().map(|a| self.ask_panel(a, l, cx))))
            .children(self.given_bar(cx).filter(|_| id == library::ID))
            .child(self.composer_bar(live, cx))
            .into_any_element()
    }

    fn agent_head(&self, live: Option<&Live>, draft: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = live.is_some_and(|l| l.session.busy);
        let status = match live {
            Some(l) if !l.session.asks.is_empty() => (tr("agent.waiting").to_string(), ORANGE),
            Some(l) if busy => {
                let text = if l.bridge.as_ref().is_some_and(Acp::opening) { "agent.starting" } else { "agent.working" };
                (fill(text, &[("time", &clock(l.since.elapsed().as_secs_f64()))]), TEXT)
            }
            // nothing is open at its side: a question of its own has a panel, and stands above
            Some(l) => match l.session.items.last() {
                Some(Item::Ended { ok: true, .. }) => (tr("agent.idle").to_string(), DIM),
                Some(Item::Ended { .. }) => (tr("agent.idle.not_good").to_string(), DIM),
                _ => (String::new(), DIM),
            },
            None => (String::new(), DIM),
        };
        let agent = live.map_or(self.settings.agent, |l| l.session.agent());
        let mut pills = if live.is_none() { self.agent_pills(cx) } else { vec![] };
        let others = live.is_some() && !busy && studio::agent::AGENTS.iter().any(|a| a.id != agent.id && self.installed.contains(a.id));
        if others && self.switching {
            let all = studio::agent::AGENTS.iter().filter(|a| a.id == agent.id || self.installed.contains(a.id));
            let one = |a: &'static Agent| {
                pill(a.id, "", a.name, a.id == agent.id)
                    .tip(fill("agent.hand.tip", &[("agent", a.name)]))
                    .click(cx.listener(move |s, _, window, cx| {
                        s.hand_over(a, cx);
                        s.hint(window, cx);
                    }))
            };
            pills = all.map(one).collect();
        }
        let modes = Mode::ALL.map(|m| {
            pill(m.id(), "", m.label(), m == self.settings.mode_of(agent))
                .tip(m.about(agent))
                .click(cx.listener(move |s, _, _, cx| s.set_mode_of(agent, m, cx)))
        });
        div()
            .px(px(20.))
            .min_h(px(28.))
            .flex()
            .flex_none()
            // beside the library's own list there is not room for all of it on one line
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            // a group of its own: beside a margin that takes all the room, the gaps were lost
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(match live {
                        Some(l) if busy => spinner(12., l.since).into_any_element(),
                        _ => icon("spark", 13., YELLOW).into_any_element(),
                    })
                    .map(|d| match pills.is_empty() {
                        true => d.child(
                            div()
                                .id("switch-agent")
                                .debug_selector(|| "switch-agent".into())
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(agent.name)
                                .when(others, |d| {
                                    d.child(icon("down", 10., DIM)).tip(tr("agent.switch")).click(cx.listener(|s, _, _, cx| {
                                        s.switching = true;
                                        cx.notify();
                                    }))
                                }),
                        ),
                        false => d.child(div().flex().gap(px(1.)).children(pills)),
                    })
                    .child(note(status.0).text_color(rgb(status.1)))
                    .child(self.model_button("choose-model", agent, live.map(|l| l.session.model.as_str()), cx)),
            )
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("target", 12., DIM))
                    .child(div().flex().gap(px(1.)).children(modes))
                    .when(live.is_some() && !draft, |d| {
                        d.child(
                            icon_button("new-session", "plus", tr("agent.new_session"))
                                .click_if(!busy, cx.listener(|s, _, window, cx| s.new_session(window, cx))),
                        )
                    }),
            )
    }

    /// Nothing asked yet: the three things it usually does.
    fn agent_start(&self, ep: &Episode, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let found = self.agent_program.is_some();
        let next = match ep.stage {
            Stage::Script => Task::Write,
            Stage::Video | Stage::Published => Task::Improve,
            _ => Task::Produce,
        };
        let card = |task: Task, id: &'static str, glyph, title: &'static str, about: &'static str| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                .w(px(186.))
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(if task == next { YELLOW } else { LINE }))
                .bg(rgb(SIDE))
                .hover(|s| s.bg(rgb(RAISED)))
                .child(icon(glyph, 16., if task == next { YELLOW } else { TEXT }))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(title))
                .child(note(about))
                .click_if(found, cx.listener(move |s, _, window, cx| s.start_task(task, window, cx)))
        };
        let agent = self.settings.agent.name;
        let text = if found { fill("agent.start", &[("agent", agent)]) } else { fill("agent.missing", &[("agent", agent)]) };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(note(text))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(card(Task::Write, "task-write", "pencil", tr("task.write"), tr("task.write.tip")))
                    .child(card(Task::Produce, "task-produce", "clapper", tr("task.produce"), tr("task.produce.tip")))
                    .child(card(Task::Improve, "task-improve", "spark", tr("task.improve"), tr("task.improve.tip"))),
            )
    }

    fn agent_item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(live) = self.selected.as_ref().and_then(|id| self.agents.get(id)) else { return div().into_any_element() };
        // a list gives its rows no width of their own, and text without one never wraps
        let row = || div().w_full().px(px(20.)).py(px(5.)).flex().items_start().gap(px(9.));
        let lead = |glyph, color| div().pt(px(2.)).child(icon(glyph, 13., color));
        let body = |size: f32, color| div().flex_1().min_w_0().text_size(px(size)).line_height(px(size + 6.5)).text_color(rgb(color));
        let Some(item) = live.session.items.get(i) else { return div().into_any_element() };
        match item {
            Item::Asked(text) => {
                let id = SharedString::from(format!("asked-{}-{i}", live.turn));
                row()
                    .child(lead("user", DIM))
                    .child(
                        body(12.5, TEXT)
                            .debug_selector(|| format!("asked-{i}"))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(rgb(RAISED))
                            .child(TextView::html(id, asked_html(text), window, cx).selectable(true)),
                    )
                    .into_any_element()
            }
            Item::Thought { text, tokens, started, seconds } => {
                let title = match seconds {
                    Some(0) => tr("agent.thought.short").into(),
                    Some(s) => fill("agent.thought", &[("time", &clock(*s as f64))]),
                    None => fill("agent.thinking", &[("time", &clock(started.elapsed().as_secs_f64()))]),
                };
                row()
                    .child(lead("thought", if seconds.is_none() { YELLOW } else { DIM }))
                    .child(
                        body(12., DIM)
                            .child(
                                div().flex().items_center().gap(px(6.)).child(title).when(*tokens > 0, |d| {
                                    d.child(chip(fill("agent.tokens", &[("n", &tokens.to_string())])))
                                }),
                            )
                            .when(!text.trim().is_empty(), |d| d.child(div().italic().child(text.trim().to_string()))),
                    )
                    .into_any_element()
            }
            Item::Said(text) if text.trim().is_empty() => div().into_any_element(),
            Item::Said(text) => {
                let id = SharedString::from(format!("said-{}-{i}", live.turn));
                row()
                    .child(lead("spark", YELLOW))
                    .child(body(12.5, TEXT).child(TextView::markdown(id, text.clone(), window, cx).style(reading(0.5)).selectable(true)))
                    .into_any_element()
            }
            Item::Used(tool) => self.tool_row(i, tool, live.open.contains(&i), cx).into_any_element(),
            Item::Handed(name) => row()
                .child(lead("redo", YELLOW))
                .child(body(12., YELLOW).child(fill("agent.handed", &[("agent", name)])))
                .into_any_element(),
            Item::Ended { ok, stopped, seconds, why } => {
                let time = clock(*seconds as f64);
                let agent = live.session.agent();
                let last = i + 1 == live.session.items.len();
                let draft = self.current().is_some_and(Episode::is_draft);
                let sign_in = last && !ok && agent.login().is_some() && *why == agent.not_signed_in();
                let (glyph, color, text) = match (ok, stopped) {
                    (true, _) => ("check", GREEN, fill("agent.done", &[("time", &time)])),
                    (_, true) => ("stop", DIM, tr("agent.stopped").to_string()),
                    _ => ("alert", RED, tr("agent.broke").to_string()),
                };
                row()
                    .child(lead(glyph, color))
                    .child(body(12., color).child(text).when(!why.trim().is_empty(), |d| {
                        d.child(div().text_color(rgb(DIM)).child(why.trim().to_string()))
                    }).when(last && !ok, |d| d.child(self.retry_bar(agent, sign_in, cx))).when(last && *ok && draft, |d| {
                        d.child(
                            div()
                                .pt(px(6.))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    button("make-episode", tr("agent.no_episode.go"), Some("spark"), Look::Main)
                                        .click(cx.listener(|s, _, window, cx| s.make_episode(window, cx))),
                                )
                                .child(note(tr("agent.no_episode"))),
                        )
                    }))
                    .into_any_element()
            }
        }
    }

    fn tool_row(&self, i: usize, tool: &Tool, open: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = self.root.clone().unwrap_or_default();
        let (name, detail) = tool.line(&root);
        let (added, removed) = if tool.sort() == Sort::Edit { tool.changed() } else { (0, 0) };
        let state = match tool.work {
            Work::Going => icon("spin", 11., YELLOW).into_any_element(),
            Work::Done => icon("check", 11., GREEN).into_any_element(),
            Work::Failed => icon("alert", 11., RED).into_any_element(),
        };
        div()
            .w_full()
            .pl(px(if tool.inner { 42. } else { 20. }))
            .pr(px(20.))
            .py(px(1.))
            .child(
                div()
                    .id(("tool", i))
                    .debug_selector(|| format!("tool-{i}"))
                    .mx(px(-7.))
                    .px(px(7.))
                    .h(px(25.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .rounded(px(6.))
                    .hover(|s| s.bg(rgb(RAISED)))
                    .child(icon(tool_icon(tool.sort()), 13., DIM))
                    .child(div().flex_none().text_size(px(12.)).child(name))
                    .child(div().flex_1().min_w_0().child(note(detail).one_line()))
                    .when(added > 0, |d| d.child(note(format!("+{added}")).text_color(rgb(GREEN))))
                    .when(removed > 0, |d| d.child(note(format!("-{removed}")).text_color(rgb(RED))))
                    .child(state)
                    .child(arrow(open))
                    .click(cx.listener(move |s, _, _, cx| {
                        if let Some(l) = s.selected.as_ref().and_then(|id| s.agents.get_mut(id))
                            && !l.open.remove(&i)
                        {
                            l.open.insert(i);
                        }
                        cx.notify();
                    })),
            )
            .when(open, |d| d.child(div().pl(px(22.)).py(px(4.)).child(tool_body(("tool-body", i), tool))))
    }

    /// What the agent wants to know before it goes on.
    fn ask_panel(&self, ask: &Ask, live: &Live, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = self.root.clone().unwrap_or_default();
        let questions = ask.questions();
        let waiting = live.session.asks.len();
        let panel = div()
            .mx(px(20.))
            .mb(px(10.))
            .p(px(12.))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(9.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(ORANGE))
            .bg(rgb(SIDE));
        let head = |text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(pop("alert", 14., ORANGE))
                .child(div().flex_1().min_w_0().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(text))
        };
        if questions.is_empty() {
            let (name, detail) = ask.tool.line(&root);
            let title = fill("ask.permission", &[("agent", live.session.agent().name), ("what", &name)]);
            return panel
                .child(head(title).when(waiting > 1, |d| d.child(chip(waiting.to_string()))))
                .child(note(detail))
                .child(tool_body("ask-body", &ask.tool).max_h(px(150.)))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            button("allow", tr("ask.allow"), Some("check"), Look::Main)
                                .click(cx.listener(|s, _, window, cx| s.answer(|a| a.allow(0), window, cx))),
                        )
                        .child(
                            button("allow-always", tr("ask.always"), None, Look::Plain)
                                .tip({
                                    let a = live.session.agent();
                                    fill(if a.checks() { "ask.always.tip" } else { "ask.always.free" }, &[("agent", a.name)])
                                })
                                .click(cx.listener(|s, _, window, cx| s.allow_always(window, cx))),
                        )
                        .child(
                            button("deny", tr("ask.deny"), Some("close"), Look::Quiet)
                                .click(cx.listener(|s, _, window, cx| s.answer(|a| a.deny(0), window, cx))),
                        ),
                );
        }
        let chosen: Vec<Vec<String>> = questions.iter().enumerate().map(|(q, one)| live.form.of(q, one.many, cx)).collect();
        // where nothing is required, no answer at all is what Skip is for
        let ready = questions.iter().zip(&chosen).all(|(q, c)| q.takes(c)) && chosen.iter().any(|c| !c.is_empty());
        let rows = questions.into_iter().enumerate().map(|(q, question)| {
            let many = question.many;
            let options = question.options.into_iter().enumerate().map(|(o, (label, about))| {
                let on = chosen[q].contains(&label);
                let pick = label.clone();
                div()
                    .id(("option", q * 100 + o))
                    .debug_selector(|| format!("option-{q}-{o}"))
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(if on { YELLOW } else { LINE }))
                    .text_size(px(12.))
                    .hover(|s| s.bg(rgb(RAISED)))
                    .when(!about.is_empty(), |d| d.tip(about))
                    .when(many && on, |d| d.child(icon("check", 11., YELLOW)))
                    .child(div().min_w_0().child(label))
                    .click(cx.listener(move |s, _, window, cx| s.pick(q, &pick, many, window, cx)))
            });
            let own = live.form.own.get(q).filter(|_| question.own).cloned();
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(head(question.text).when(many, |d| d.child(chip(tr("ask.many")))))
                .child(div().flex().flex_wrap().gap(px(6.)).children(options))
                .children(own.map(|i| div().debug_selector(|| format!("own-{q}")).child(Input::new(&i).text_size(px(12.)))))
        });
        // many questions scroll, and the buttons stay in sight
        let rows = div().id("ask-rows").max_h(px(300.)).flex().flex_col().gap(px(12.)).overflow_y_scroll().children(rows);
        panel.child(rows).child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    button("reply", tr("ask.reply"), Some("sent"), Look::Main)
                        .click_if(ready, cx.listener(move |s, _, window, cx| s.answer(|a| a.reply(0, &chosen), window, cx))),
                )
                .child(
                    button("skip", tr("ask.skip"), None, Look::Quiet)
                        .click(cx.listener(|s, _, window, cx| s.answer(|a| a.deny(0), window, cx))),
                ),
        )
    }

    fn composer_bar(&self, live: Option<&Live>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = live.is_some_and(|l| l.session.busy);
        let empty = self.composer.read(cx).value().trim().is_empty();
        div()
            .debug_selector(|| "composer".into())
            .min_h(px(FOOTER))
            .py(px(6.))
            .px(px(20.))
            .flex()
            .flex_none()
            // the buttons stay with the last line
            .items_end()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(div().flex_1().min_w_0().child(writing(&self.composer, done(cx, Self::send_composer))))
            .when(busy, |d| {
                d.child(button("stop-agent", tr("agent.stop"), Some("stop"), Look::Plain).mb(px(7.)).click(cx.listener(|s, _, _, cx| {
                    s.stop_agent(cx)
                })))
            })
            .child(
                button("send-agent", tr("agent.send"), Some("sent"), Look::Main)
                    .mb(px(7.))
                    .click_if(!empty && self.program_of(self.agent_here()).is_some(), cx.listener(|s, _, window, cx| s.send_composer(window, cx))),
            )
    }
}

fn tool_icon(sort: Sort) -> &'static str {
    match sort {
        Sort::Read => "book",
        Sort::Search => "search",
        Sort::Web => "web",
        Sort::Edit => "pencil",
        Sort::Run => "terminal",
        Sort::Plan => "list",
        Sort::Helper => "people",
        Sort::Other => "bolt",
    }
}

fn tool_body(id: impl Into<ElementId>, tool: &Tool) -> Div {
    const MOST: usize = 300;
    let all = tool.body();
    let hidden = all.len().saturating_sub(MOST);
    let lines = all.into_iter().take(MOST).map(|(mark, text)| {
        let (sign, color) = match mark {
            Mark::Plain => ("", DIM),
            Mark::Command => ("", TEXT),
            Mark::Added => ("+ ", GREEN),
            Mark::Removed => ("- ", RED),
        };
        div().min_h(px(16.)).text_color(rgb(color)).child(format!("{sign}{text}"))
    });
    let mut lines: Vec<_> = lines.collect();
    if lines.is_empty() {
        lines.push(div().child(tr("agent.no_output")));
    }
    code_block(id).children(lines).when(hidden > 0, |d| d.child(fill("agent.more_lines", &[("n", &hidden.to_string())]))).scrolls()
}

/// The message as it was sent: HTML, so Markdown does not rewrite it, and `pre`, which alone keeps lines and spaces.
fn asked_html(text: &str) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // the text view reads what is in a `pre` twice
    format!("<pre>{}</pre>", escape(&escape(text)))
}

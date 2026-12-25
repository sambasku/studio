//! Pull and push of the content repository: the bar under the episode list and the dialog that shows what is sent.
use super::theme::*;
use super::widgets::*;
use super::*;
use futures::future::{Either, select};
use studio::agent::{Item, Mode, Session, Start};
use studio::git::{self, Change};
use studio::models::Pick;
use studio::text::{count, fill, tr};

/// How often the folder is compared with git, and with GitHub.
pub const LOOK: Duration = Duration::from_secs(5);
pub const FETCH: Duration = Duration::from_secs(300);

/// The lines the message shows when it is empty, and at most before it scrolls.
const MESSAGE: (usize, usize) = (3, 10);
/// How long to wait for a message from the agent.
const PATIENCE: Duration = Duration::from_secs(90);

/// Ask an agent one thing and take its answer. It is refused everything else.
async fn answer(
    mut run: job::Running,
    mut events: futures::channel::mpsc::UnboundedReceiver<job::Event>,
    mut bridge: Option<studio::acp::Acp>,
    prompt: &str,
) -> Result<String, String> {
    use futures::StreamExt as _;
    let mut session = Session::default();
    let line = session.say("", prompt);
    let mut say = |lines: Vec<String>| lines.iter().try_for_each(|l| run.say(l)).map_err(|e| e.to_string());
    say(bridge.as_mut().map_or_else(|| vec![line.clone()], |b| b.tell(&line).agent))?;
    while let Some(event) = events.next().await {
        let job::Event::Line(line) = event else { break };
        let (to_agent, heard) = match &mut bridge {
            Some(b) => {
                let out = b.read(&line);
                (out.agent, out.session)
            }
            None => (studio::agent::no_answer(&line).into_iter().collect(), vec![line]),
        };
        say(to_agent)?;
        for l in &heard {
            session.read(l);
        }
        if !session.asks.is_empty() {
            return Err(tr("sync.asked").into());
        }
        if let Some(Item::Ended { ok, why, .. }) = session.items.last() {
            let said = session.items.iter().rev().find_map(|i| if let Item::Said(t) = i { studio::agent::commit_message(t) } else { None });
            return said.filter(|_| *ok).ok_or_else(|| if why.is_empty() { tr("model.slow").into() } else { why.clone() });
        }
    }
    Err(tr("model.slow").into())
}

pub struct Send {
    pub(super) message: Entity<InputState>,
    generated: Option<String>,
    /// episodes and folders that go along
    pub chosen: HashSet<String>,
    /// an agent writes the message, since then; dropping it closes the agent
    pub(super) writing: Option<(Instant, gpui::Task<()>)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Pull,
    Commit,
    Sync,
    Push,
}

/// Changed files by episode or folder, in the order of the list.
fn groups(changes: &[Change]) -> Vec<(String, Vec<&Change>)> {
    let mut all: Vec<(String, Vec<&Change>)> = vec![];
    for c in changes {
        match all.iter_mut().find(|(name, _)| name == c.group()) {
            Some((_, list)) => list.push(c),
            None => all.push((c.group().into(), vec![c])),
        }
    }
    all
}

fn new_episode(files: &[&Change]) -> bool {
    files.iter().any(|c| c.new && c.path.ends_with("/narasi.md"))
}

fn commit_title(new: bool, names: &str) -> String {
    fill(if new { "sync.add" } else { "sync.update" }, &[("names", names)])
}

impl Studio {
    /// Compare the folder with git in the background.
    pub(super) fn look_at_git(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone().filter(|r| git::is_repo(r)) else {
            (self.git, self.remote) = (None, String::new());
            return;
        };
        let asked = root.clone();
        let work = cx.background_executor().spawn(async move { (git::status(&root).ok(), git::remote(&root).unwrap_or_default()) });
        cx.spawn(async move |this, cx| {
            let (status, remote) = work.await;
            let _ = this.update(cx, |s, cx| {
                if s.root.as_ref() == Some(&asked) && (s.git != status || s.remote != remote) {
                    (s.git, s.remote) = (status, remote);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Learn what is new on GitHub without changing any file. Being offline is no reason to say something.
    pub(super) fn look_at_github(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone().filter(|r| git::is_repo(r)) else { return };
        if self.syncing.is_some() {
            return;
        }
        let work = cx.background_executor().spawn(async move { git::fetch(&root) });
        cx.spawn(async move |this, cx| {
            match work.await {
                Ok(_) => drop(this.update(cx, |s, cx| s.look_at_git(cx))),
                Err(why) => log::info!("nothing from GitHub: {why}"),
            }
        })
        .detach();
    }

    fn sync(
        &mut self,
        way: Way,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(PathBuf) -> Result<String, String> + std::marker::Send + 'static,
    ) {
        let Some(root) = self.root.clone() else { return };
        if self.syncing.is_some() || !self.save(window, cx) {
            return;
        }
        self.syncing = Some((way, Instant::now()));
        self.keep_drawing(cx);
        let work = cx.background_executor().spawn(async move { work(root) });
        cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            this.update_in(cx, |s, window, cx| {
                s.syncing = None;
                s.look_at_git(cx);
                s.load_history(cx);
                match done {
                    Ok(text) => s.tell(text, false, window, cx),
                    Err(why) => s.fail(why, "", cx),
                }
            })
        })
        .detach();
        cx.notify();
    }

    pub(super) fn pull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // a render or an agent reads the files a pull would change; a commit and a push leave them alone
        let at_work = self.job.is_some() || self.agent_busy();
        self.sync(Way::Pull, window, cx, move |root| {
            git::pull(&root, at_work).map(|n| if n == 0 { tr("sync.up_to_date").into() } else { count("sync.pulled", n) })
        });
    }

    /// Show what would be sent. The selected episode is chosen; other changes may be someone else's work.
    pub(super) fn open_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.root.is_none() || self.send.is_some() || !self.save(window, cx) {
            return;
        }
        let Some(status) = &self.git else { return self.tell(tr("sync.no_repo").into(), true, window, cx) };
        let mine = |c: &&Change| Some(c.group()) == self.selected.as_deref();
        let chosen: HashSet<String> = status.changes.iter().find(mine).map(|c| c.group().to_string()).into_iter().collect();
        self.close_dialogs();
        let message = cx.new(|cx| InputState::new(window, cx).auto_grow(MESSAGE.0, MESSAGE.1).placeholder(tr("sync.message")));
        message.update(cx, |i, cx| i.focus(window, cx));
        self.send = Some(Send { message, generated: None, chosen, writing: None });
        cx.notify();
    }

    /// "Update 27_acara", "Add 36_baru": what the commit is called when nothing is typed.
    fn usual_message(&self, chosen: &HashSet<String>) -> String {
        let all = self.git.as_ref().map(|g| groups(&g.changes)).unwrap_or_default();
        let picked: Vec<_> = all.iter().filter(|(name, _)| chosen.contains(name)).collect();
        let names = picked.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
        let new = picked.iter().all(|(_, list)| new_episode(list));
        commit_title(new, &names)
    }

    /// What changed in the ticked files: "Update 27_acara (narasi.md, caption.txt, input: 4 files)".
    fn summary(changes: &[Change], chosen: &HashSet<String>) -> String {
        let all = groups(changes);
        let one = |(name, list): &(String, Vec<&Change>)| {
            // files by the folder they are in, inside the episode or top folder
            let mut parts: Vec<(&str, Vec<&str>)> = vec![];
            for c in list {
                let path = c.path.strip_prefix("videos/").unwrap_or(&c.path);
                let path = path.strip_prefix(name.as_str()).unwrap_or(path).trim_start_matches('/');
                let (dir, file) = path.split_once('/').unwrap_or(("", path));
                match parts.iter_mut().find(|(d, _)| *d == dir) {
                    Some((_, files)) => files.push(file),
                    None => parts.push((dir, vec![file])),
                }
            }
            let part = |(dir, files): &(&str, Vec<&str>)| match files.len() {
                n if n > 3 && dir.is_empty() => count("sync.files", n),
                n if n > 3 => format!("{dir}: {}", count("sync.files", n)),
                _ if dir.is_empty() => files.join(", "),
                _ => files.iter().map(|f| format!("{dir}/{f}")).collect::<Vec<_>>().join(", "),
            };
            let what = parts.iter().map(part).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
            let title = commit_title(new_episode(list), name);
            if what.is_empty() { title } else { format!("{title} ({what})") }
        };
        all.iter().filter(|(name, _)| chosen.contains(name)).map(one).collect::<Vec<_>>().join("; ")
    }

    /// Let the agent write the message from what the ticked files change. It gets the text of the changes in an empty
    /// folder, so it has nothing to look for and nothing to break.
    fn write_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agent = self.settings.agent;
        let folder = self.settings.home().join("commit");
        let ready = std::fs::create_dir_all(&folder).is_ok();
        let (Some(program), Some(root), true) = (self.program_of(agent), self.root.clone(), ready) else {
            return self.write_summary(window, cx);
        };
        let (Some(send), Some(status)) = (&self.send, &self.git) else { return };
        let paths: Vec<String> = status.changes.iter().filter(|c| send.chosen.contains(c.group())).map(|c| c.path.clone()).collect();
        let before = send.message.read(cx).value();
        // a small job for a small model, where the agent has one that is always there
        let pick = if agent.checks() { Pick { model: Some("haiku".into()), effort: None } } else { self.settings.pick_of(agent) };
        let task = cx.spawn_in(window, async move |this, cx| {
            let prompt = cx.background_executor().spawn(async move { studio::agent::commit_prompt(&git::changes_text(&root, &paths)) }).await;
            let start = Start { root: &folder, main: None, mobile: None, ep: studio::agent::COMMIT, mode: Mode::Ask, pick: &pick, resume: None };
            let written = match job::talk(&agent.command(program, &start)) {
                Err(e) => Err(e.to_string()),
                Ok((run, events)) => {
                    let answer = std::pin::pin!(answer(run, events, agent.bridge(&start), &prompt));
                    match select(answer, cx.background_executor().timer(PATIENCE)).await {
                        Either::Left((written, _)) => written,
                        Either::Right(_) => Err(tr("model.slow").into()),
                    }
                }
            };
            let _ = this.update_in(cx, |s, window, cx| {
                let Some(send) = &mut s.send else { return };
                send.writing = None;
                cx.notify();
                // what the person wrote in the meantime stays
                if send.message.read(cx).value() != before {
                    return;
                }
                match written {
                    Ok(text) => {
                        send.generated = Some(text.clone());
                        send.message.update(cx, |i, cx| i.set_value(text, window, cx));
                    }
                    Err(why) => {
                        log::warn!("no commit message from {}: {why}", agent.name);
                        s.write_summary(window, cx);
                        s.tell(fill("sync.no_message", &[("agent", agent.name), ("why", &why)]), true, window, cx);
                    }
                }
            });
        });
        if let Some(send) = &mut self.send {
            send.writing = Some((Instant::now(), task));
        }
        self.keep_drawing(cx);
        cx.notify();
    }

    /// The same without an agent: the names of the files.
    fn write_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(send), Some(status)) = (&mut self.send, &self.git) else { return };
        let text = Self::summary(&status.changes, &send.chosen);
        send.generated = Some(text.clone());
        send.message.update(cx, |i, cx| i.set_value(text, window, cx));
        cx.notify();
    }

    fn selection_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(send) = &mut self.send {
            // it would be about other files
            send.writing = None;
            if send.generated.take().is_some_and(|text| send.message.read(cx).value().as_str() == text) {
                send.message.update(cx, |i, cx| i.set_value("", window, cx));
            }
        }
        cx.notify();
    }

    /// Tick everything, or nothing when everything is ticked.
    fn tick_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all: HashSet<String> = self.git.iter().flat_map(|g| &g.changes).map(|c| c.group().to_string()).collect();
        if let Some(send) = &mut self.send {
            send.chosen = if all.is_subset(&send.chosen) { HashSet::new() } else { all };
        }
        self.selection_changed(window, cx);
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(send), Some(status)) = (&self.send, &self.git) else { return };
        let paths: Vec<String> =
            status.changes.iter().filter(|c| send.chosen.contains(c.group())).map(|c| c.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        let typed = send.message.read(cx).value().trim().to_string();
        let message = if typed.is_empty() { self.usual_message(&send.chosen) } else { typed };
        self.sync(Way::Commit, window, cx, move |root| git::commit(&root, &message, &paths).map(|()| tr("sync.committed").into()));
        self.finish_send(window);
    }

    fn publish(&mut self, pull_first: bool, window: &mut Window, cx: &mut Context<Self>) {
        if pull_first {
            let at_work = self.job.is_some() || self.agent_busy();
            self.sync(Way::Sync, window, cx, move |root| git::sync(&root, at_work).map(|()| tr("sync.synced").into()));
        } else {
            self.sync(Way::Push, window, cx, |root| git::push(&root).map(|()| tr("sync.sent").into()));
        }
        self.finish_send(window);
    }

    /// An agent or a render is busy with this episode.
    fn is_worked_on(&self, group: &str) -> bool {
        let same = |id: &str| id == group || id.ends_with('_') && group.starts_with(id);
        self.job.as_ref().is_some_and(|j| same(&j.ep)) || self.agents.iter().any(|(id, l)| l.session.busy && same(id))
    }

    fn finish_send(&mut self, window: &mut Window) {
        if self.syncing.is_some() {
            self.send = None;
            self.focus.focus(window);
        }
    }

    pub(super) fn repo_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let g = self.git.clone().unwrap_or_default();
        let known = self.git.is_some();
        let name = git::short_name(&self.remote);
        let name = name.rsplit('/').next().unwrap_or_default().to_string();
        let label = match self.syncing {
            Some((Way::Pull, _)) => tr("sync.pulling").to_string(),
            Some((Way::Commit, _)) => tr("sync.committing").to_string(),
            Some((Way::Sync, _)) => tr("sync.syncing").to_string(),
            Some((Way::Push, _)) => tr("sync.pushing").to_string(),
            None if !known && self.root.as_deref().is_some_and(git::is_repo) => "...".into(),
            None if !known => tr("sync.no_repo").to_string(),
            None if name.is_empty() => g.branch.clone(),
            None => name,
        };
        let short = studio::tools::ready(&self.tools);
        let short = short.0 < short.1;
        let idle = known && self.syncing.is_none();
        let arrow = |id: &'static str, glyph: &'static str, n: usize, tip: String| {
            let color = if n > 0 { YELLOW } else { DIM };
            div()
                .id(id)
                .debug_selector(|| id.into())
                .h(px(22.))
                .px(px(5.))
                .flex()
                .items_center()
                .gap(px(3.))
                .rounded(px(6.))
                .text_size(px(11.))
                .text_color(rgb(if n > 0 { TEXT } else { DIM }))
                .hover(|s| s.bg(rgb(RAISED)))
                .child(pop(glyph, 13., color))
                .when(n > 0, |d| d.child(n.to_string()))
                .tip(tip)
        };
        let pull_tip = if g.behind > 0 { count("sync.pull.tip", g.behind) } else { tr("sync.pull.none").into() };
        let push_tip = match (g.changes.len(), g.ahead) {
            (0, 0) => tr("sync.nothing").into(),
            (0, n) => count("sync.push.commits", n),
            (n, 0) => count("sync.push.files", n),
            (files, n) => format!("{} {}", count("sync.push.files", files), count("sync.push.commits", n)),
        };
        div()
            .h(px(32.))
            .pl(px(13.))
            .pr(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(match self.syncing {
                Some((_, since)) => spinner(12., since).into_any_element(),
                None => icon("branch", 12., DIM).into_any_element(),
            })
            .child(
                div().id("repo-name").pl(px(6.)).flex_1().min_w_0().tip(format!("{} ({})", self.remote, g.branch)).child(note(label).one_line()),
            )
            .child(arrow("pull", "download", g.behind, pull_tip).click_if(idle, cx.listener(|s, _, window, cx| s.pull(window, cx))))
            .child(
                arrow("push", "upload", g.changes.len() + g.ahead, push_tip)
                    .click_if(idle, cx.listener(|s, _, window, cx| s.open_send(window, cx))),
            )
            .child(
                icon_button("settings", "cog", tr(if short { "settings.open.missing" } else { "settings.open" }))
                    .relative()
                    .when(short, |d| d.child(div().absolute().top(px(2.)).right(px(1.)).size(px(6.)).rounded_full().bg(rgb(ORANGE))))
                    .click(cx.listener(|s, _, window, cx| s.open_settings(window, cx))),
            )
    }

    pub(super) fn send_dialog(&self, send: &Send, cx: &mut Context<Self>) -> Stateful<Div> {
        let studio = cx.weak_entity();
        let status = self.git.clone().unwrap_or_default();
        let picked = status.changes.iter().filter(|c| send.chosen.contains(c.group())).count();
        let rows = groups(&status.changes).into_iter().enumerate().map(|(i, (name, list))| {
            let on = send.chosen.contains(&name);
            let title = self.episodes.iter().find(|e| e.id == name).map(|e| e.title.clone());
            let files = list.iter().map(|c| {
                let path = c.path.strip_prefix(&format!("videos/{name}/")).unwrap_or(&c.path).to_string();
                div()
                    .flex()
                    .gap(px(6.))
                    .child(div().w(px(10.)).flex_none().text_color(rgb(if c.new { GREEN } else { ORANGE })).child(if c.new { "+" } else { "~" }))
                    .child(div().flex_1().min_w_0().child(div().one_line().child(path)))
            });
            let files: Vec<_> = files.collect();
            let n = files.len();
            div()
                .child(
                    div()
                        .id(("group", i))
                        .debug_selector(|| format!("group-{name}"))
                        .mx(px(-7.))
                        .px(px(7.))
                        .h(px(27.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(6.))
                        .hover(|s| s.bg(rgb(RAISED)))
                        .child(checkbox(on))
                        .child(div().flex_none().text_size(px(12.5)).child(name.clone()))
                        .child(div().flex_1().min_w_0().child(note(title.unwrap_or_default()).one_line()))
                        .child(note(count("sync.files", n)))
                        .click(cx.listener(move |s, _, window, cx| {
                            if let Some(send) = &mut s.send
                                && !send.chosen.remove(&name)
                            {
                                send.chosen.insert(name.clone());
                            }
                            s.selection_changed(window, cx);
                        })),
                )
                // exactly what becomes public
                .when(on, |d| {
                    d.child(div().pl(px(23.)).pb(px(5.)).font_family(code()).text_size(px(10.5)).line_height(px(15.)).text_color(rgb(DIM)).children(files))
                })
        });
        let rows: Vec<_> = rows.collect();
        let every = picked == status.changes.len();
        let to = git::short_name(&self.remote);
        let title = if to.is_empty() { tr("sync.git").to_string() } else { fill("sync.title", &[("repo", &to)]) };
        let card = div()
            .id("send-card")
            .w(px(500.))
            .max_h(relative(0.86))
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
                    .gap(px(8.))
                    .child(icon("branch", 15., YELLOW))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title)),
            )
            .when(!rows.is_empty(), |d| {
                d.child(
                    div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(note(tr("sync.choose")))).child(
                        button("tick-all", tr(if every { "sync.none" } else { "sync.all" }), Some("check"), Look::Quiet)
                            .click(cx.listener(|s, _, window, cx| s.tick_all(window, cx))),
                    ),
                )
                .child(
                    div().id("send-files").flex_1().min_h_0().max_h(px(300.)).px(px(7.)).flex().flex_col().children(rows).scrolls(),
                )
            })
            // a commit takes the files as they are now
            .when(send.chosen.iter().any(|g| self.is_worked_on(g)), |d| d.child(note(tr("sync.at_work")).text_color(rgb(ORANGE))))
            .when(status.ahead > 0, |d| d.child(note(count("sync.push.commits", status.ahead))))
            .when(picked > 0, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(icon("commit", 13., DIM))
                                .child(div().flex_1().min_w_0().child(note(tr("sync.message.keys")).one_line()))
                                .children(send.writing.as_ref().map(|(since, _)| spinner(12., *since)))
                                .child(match &send.writing {
                                    Some(_) => button("stop-summary", tr("sync.summary.stop"), None, Look::Quiet).click(cx.listener(|s, _, _, cx| {
                                        if let Some(send) = &mut s.send {
                                            send.writing = None;
                                        }
                                        cx.notify();
                                    })),
                                    None => button("summary", tr("sync.summary"), Some("spark"), Look::Plain)
                                        .tip(fill("sync.summary.tip", &[("agent", self.settings.agent.name)]))
                                        .click(cx.listener(|s, _, window, cx| s.write_message(window, cx))),
                                }),
                        )
                        .child(
                            writing(&send.message, move |window, cx| studio.update(cx, |s, cx| s.commit(window, cx)).unwrap_or_default())
                                .debug_selector(|| "commit-message".into()),
                        )
                        .when(send.message.read(cx).value().trim().is_empty(), |d| {
                            d.child(note(fill("sync.usual", &[("message", &self.usual_message(&send.chosen))])))
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("cancel-send", tr("cancel"), None, Look::Quiet)
                            .click(cx.listener(|s, _, window, cx| s.close_overlay(window, cx))),
                    )
                    .child(
                        button("do-sync", tr("sync.sync"), Some("redo"), Look::Plain)
                            .tip(tr("sync.sync.tip"))
                            .click_if(status.upstream.is_some(), cx.listener(|s, _, window, cx| s.publish(true, window, cx))),
                    )
                    .child(
                        button("do-commit", tr("sync.commit"), Some("commit"), if picked > 0 { Look::Main } else { Look::Plain })
                            .tip(tr("sync.commit.tip"))
                            .click_if(picked > 0, cx.listener(|s, _, window, cx| s.commit(window, cx))),
                    )
                    .child(
                        button("do-send", tr("sync.push"), Some("upload"), if picked == 0 { Look::Main } else { Look::Plain })
                            .tip(tr("sync.push.tip"))
                            .click_if(status.ahead > 0, cx.listener(|s, _, window, cx| s.publish(false, window, cx))),
                    ),
            );
        assets_page::overlay("send", cx).child(rise(card, "send-card-in", 10.))
    }
}

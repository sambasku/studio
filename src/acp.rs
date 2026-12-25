//! Agents that speak the Agent Client Protocol (agentclientprotocol.com), JSON-RPC over one line each: OpenCode, Cursor,
//! Hermes, and Codex through `codex`. This translates both directions to the lines of `claude -p`, so the session, its log and the page know
//! only one language. It is also where permissions are decided: these agents are always made to ask, and the mode
//! says which questions reach the person.
use crate::agent::{Agent, Mode, Start, scope};
use crate::codex::Codex;
use crate::form::Form;
use crate::models::{Menu, Pick};
use crate::text::{fill, tr};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

/// Lines for both sides.
#[derive(Default)]
pub struct Out {
    pub agent: Vec<String>,
    pub session: Vec<String>,
}

impl Out {
    fn show(&mut self, line: Value) {
        self.session.push(line.to_string());
    }
}

/// What one of our requests was about.
enum Call {
    Hello,
    Login,
    New,
    Resume,
    /// the model or the effort, with the value that was asked for
    Pick(String),
    Prompt,
    Other,
}

#[derive(PartialEq)]
enum Phase {
    /// nothing was sent yet
    Fresh,
    /// waits for the session
    Opening,
    /// connected, but the session could not be opened
    Closed,
    Ready,
}

struct Known {
    kind: String,
    name: String,
    input: Value,
    going: bool,
}

/// What an answer has to look like.
enum Wants {
    /// one of these options
    Permission(Value),
    Form(Form),
    /// the questions of Cursor
    Questions(Form),
    /// a yes to the plan of Cursor
    Plan,
}

enum Said<'a> {
    /// with what was picked for each question
    Yes(&'a Value),
    No,
    /// the turn was stopped
    Stopped,
}

struct Waiting {
    key: String,
    id: Value,
    wants: Wants,
}

impl Waiting {
    fn new(id: &Value, wants: Wants) -> Self {
        Self { key: id.to_string(), id: id.clone(), wants }
    }

    fn answer(&self, said: Said) -> String {
        const SKIPPED: &str = "The user skipped this.";
        let result = match (&self.wants, said) {
            (Wants::Permission(_), Said::Stopped) | (Wants::Questions(_) | Wants::Plan, Said::Stopped) => {
                json!({"outcome": {"outcome": "cancelled"}})
            }
            (Wants::Permission(options), said) => json!({"outcome": choice(options, matches!(said, Said::Yes(_)))}),
            (Wants::Form(form), Said::Yes(picked)) => json!({"action": "accept", "content": form.content(picked)}),
            // to some a no ends the whole turn; where nothing is required, no answer is one too
            (Wants::Form(form), Said::No) if form.can_be_empty() => json!({"action": "accept", "content": {}}),
            (Wants::Form(_), Said::No) => json!({"action": "decline"}),
            (Wants::Form(_), Said::Stopped) => json!({"action": "cancel"}),
            (Wants::Questions(form), Said::Yes(picked)) => json!({"outcome": {"outcome": "answered", "answers": form.chosen(picked)}}),
            (Wants::Questions(_), Said::No) => json!({"outcome": {"outcome": "skipped", "reason": SKIPPED}}),
            (Wants::Plan, Said::Yes(_)) => json!({"outcome": {"outcome": "accepted"}}),
            (Wants::Plan, Said::No) => json!({"outcome": {"outcome": "rejected", "reason": "The user declined this plan. Ask what to change."}}),
        };
        json!({"jsonrpc": "2.0", "id": self.id, "result": result}).to_string()
    }
}

pub struct Acp {
    agent: &'static Agent,
    /// stands between this and an agent with yet another protocol
    codex: Option<Codex>,
    root: PathBuf,
    /// the code of the mobile app, only to look at
    mobile: Option<PathBuf>,
    /// the content folder a workspace borrows from
    main: Option<PathBuf>,
    /// everything it may look at without asking and not change
    kept: Vec<PathBuf>,
    ep: String,
    mode: Mode,
    phase: Phase,
    /// the session of the last time
    resume: Option<String>,
    session: String,
    /// what it offers and uses, as it said last
    pub menu: Option<Menu>,
    /// the menu is another one than a moment ago
    pub news: bool,
    pick: Pick,
    /// what it did not take
    refused: Vec<String>,
    can: Value,
    /// messages that wait for the session, or for the end of the turn
    queue: VecDeque<String>,
    /// a turn is running
    prompting: bool,
    /// a new session has to be told what it is about
    introduce: bool,
    calls: HashMap<u64, Call>,
    number: u64,
    asks: Vec<Waiting>,
    tools: HashMap<String, Known>,
    /// what is being written: a kind of block and its text so far
    block: Option<(&'static str, String)>,
    message: u64,
    begun: Instant,
    /// tells the plan of this turn from every other one, also in the log
    turn: i64,
}

/// Unchanged lines shown around an edit.
const AROUND: usize = 3;

impl Acp {
    pub fn new(agent: &'static Agent, start: &Start) -> Self {
        let Start { root, main, mobile, ep, mode, pick, resume } = *start;
        Self {
            agent,
            codex: agent.is_codex().then(Codex::default),
            root: root.into(),
            mobile: mobile.map(PathBuf::from),
            main: main.map(PathBuf::from),
            kept: start.kept(),
            ep: ep.into(),
            mode,
            phase: Phase::Fresh,
            resume: resume.map(String::from),
            session: String::new(),
            menu: None,
            news: false,
            pick: pick.clone(),
            refused: vec![],
            can: Value::Null,
            queue: VecDeque::new(),
            prompting: false,
            introduce: false,
            calls: HashMap::new(),
            number: 0,
            asks: vec![],
            tools: HashMap::new(),
            block: None,
            message: 0,
            begun: Instant::now(),
            turn: 0,
        }
    }

    // ------------------------------------------------------------ from the app

    /// One line the session has for the agent.
    pub fn tell(&mut self, line: &str) -> Out {
        let out = self.told(line);
        self.through(out)
    }

    /// Open a session without saying anything yet.
    pub fn begin(&mut self) -> Out {
        let out = self.hello();
        self.through(out)
    }

    /// Another model or effort, from the next message on.
    pub fn set_pick(&mut self, pick: &Pick) -> Out {
        let out = self.picked(pick);
        self.through(out)
    }

    /// One line of its output.
    pub fn read(&mut self, line: &str) -> Out {
        let Some(codex) = &mut self.codex else { return self.heard(line) };
        let both = codex.read(line);
        let mut out = Out { agent: both.agent, session: vec![] };
        self.back(both.app, &mut out);
        out
    }

    /// What is meant for the agent, in its own language.
    fn through(&mut self, mut out: Out) -> Out {
        if self.codex.is_some() {
            let lines = std::mem::take(&mut out.agent);
            self.on(lines, &mut out);
        }
        out
    }

    fn on(&mut self, lines: Vec<String>, out: &mut Out) {
        for line in lines {
            let Some(codex) = &mut self.codex else { return };
            let both = codex.tell(&line);
            out.agent.extend(both.agent);
            self.back(both.app, out);
        }
    }

    fn back(&mut self, lines: Vec<String>, out: &mut Out) {
        for line in lines {
            let next = self.heard(&line);
            out.session.extend(next.session);
            self.on(next.agent, out);
        }
    }

    fn told(&mut self, line: &str) -> Out {
        let mut out = Out::default();
        let o: Value = serde_json::from_str(line).unwrap_or_default();
        match o["type"].as_str().unwrap_or_default() {
            "user" => {
                self.queue.push_back(o["message"]["content"].as_str().unwrap_or_default().into());
                match self.phase {
                    Phase::Fresh => out = self.hello(),
                    Phase::Closed => self.open(&mut out),
                    Phase::Ready => self.next_prompt(&mut out),
                    Phase::Opening => {}
                }
            }
            "control_response" => {
                let r = &o["response"];
                let yes = r["response"]["behavior"] == "allow";
                if let Some(i) = self.asks.iter().position(|a| r["request_id"] == a.key.as_str()) {
                    let ask = self.asks.remove(i);
                    let picked = &r["response"]["updatedInput"]["picked"];
                    out.agent.push(ask.answer(if yes { Said::Yes(picked) } else { Said::No }));
                }
            }
            "control_request" if o["request"]["subtype"] == "interrupt" => {
                self.queue.clear();
                for a in self.asks.drain(..) {
                    out.agent.push(a.answer(Said::Stopped));
                }
                if self.prompting {
                    let params = json!({"sessionId": self.session});
                    out.agent.push(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": params}).to_string());
                } else {
                    self.over(Some(String::new()), &mut out);
                }
            }
            "control_request" => self.mode = Mode::from_id(o["request"]["mode"].as_str().unwrap_or_default()),
            _ => {}
        }
        out
    }

    fn hello(&mut self) -> Out {
        let mut out = Out::default();
        self.phase = Phase::Opening;
        let can = json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false, "elicitation": {"form": {}}});
        let me = json!({"name": "sambasku-studio", "version": env!("CARGO_PKG_VERSION")});
        self.call(Call::Hello, "initialize", json!({"protocolVersion": 1, "clientCapabilities": can, "clientInfo": me}), &mut out);
        out
    }

    fn picked(&mut self, pick: &Pick) -> Out {
        let mut out = Out::default();
        self.pick = pick.clone();
        self.refused.clear();
        if self.phase == Phase::Ready && !self.prompting {
            self.settle(&mut out);
        }
        out
    }

    /// Ask for what was chosen, one after the other because the efforts depend on the model; then go on.
    fn settle(&mut self, out: &mut Out) {
        let menu = self.menu.clone().unwrap_or_default();
        let model = self.pick.model.as_ref().filter(|m| **m != menu.model && menu.find(m).is_some());
        let effort = self.pick.effort.as_ref().filter(|e| **e != menu.effort && menu.efforts(&Pick::default()).contains(e));
        let new = |v: &&String| !self.refused.contains(v);
        let (id, value) = match (model.filter(new), effort.filter(new)) {
            (Some(m), _) => (menu.ids.0, m.clone()),
            (None, Some(e)) => (menu.ids.1, e.clone()),
            (None, None) => {
                self.phase = Phase::Ready;
                return self.next_prompt(out);
            }
        };
        self.phase = Phase::Opening;
        let (method, params) = match id {
            Some(id) => ("session/set_config_option", json!({"sessionId": self.session, "configId": id, "value": value})),
            None => ("session/set_model", json!({"sessionId": self.session, "modelId": value})),
        };
        self.call(Call::Pick(value), method, params, out);
    }

    /// The agent is still opening its session, which takes some of them half a minute.
    pub fn opening(&self) -> bool {
        self.phase == Phase::Opening
    }

    fn call(&mut self, what: Call, method: &str, params: Value, out: &mut Out) {
        self.number += 1;
        self.calls.insert(self.number, what);
        out.agent.push(json!({"jsonrpc": "2.0", "id": self.number, "method": method, "params": params}).to_string());
    }

    /// The session of the last time when the agent can go on with it, else a new one.
    fn open(&mut self, out: &mut Out) {
        self.phase = Phase::Opening;
        let mut params = json!({"cwd": self.root, "mcpServers": []});
        let method = match &self.resume {
            Some(_) if self.can["sessionCapabilities"]["resume"].is_object() => "session/resume",
            // this one tells the whole conversation again, which we have ourselves
            Some(_) if self.can["loadSession"] == true => "session/load",
            _ => return self.call(Call::New, "session/new", params, out),
        };
        params["sessionId"] = self.resume.as_deref().into();
        self.call(Call::Resume, method, params, out);
    }

    fn next_prompt(&mut self, out: &mut Out) {
        if self.prompting {
            return;
        }
        let Some(mut text) = self.queue.pop_front() else { return };
        if std::mem::take(&mut self.introduce) {
            text = format!("{}\n\n{text}", scope(&self.ep, self.mobile.as_deref(), self.main.as_deref()));
        }
        self.prompting = true;
        self.begun = Instant::now();
        self.turn = chrono::Local::now().timestamp_millis();
        // it also marks the session as busy again when this message had to wait
        out.show(json!({"type": "system", "subtype": "init", "session_id": self.session, "model": self.menu.as_ref().map(|m| m.model.as_str())}));
        let params = json!({"sessionId": self.session, "prompt": [{"type": "text", "text": text}]});
        self.call(Call::Prompt, "session/prompt", params, out);
    }

    // ------------------------------------------------------------ from the agent

    fn heard(&mut self, line: &str) -> Out {
        let mut out = Out::default();
        let o: Value = serde_json::from_str(line).unwrap_or_default();
        if o["jsonrpc"] != "2.0" {
            // what it complains about, for when it ends
            out.session.push(line.into());
            return out;
        }
        match (o["method"].as_str(), o.get("id").filter(|id| !id.is_null())) {
            (Some("session/request_permission"), Some(id)) => self.asked(id, &o["params"], &mut out),
            (Some("elicitation/create"), Some(id)) => self.form(id, &o["params"], &mut out),
            // some put a line before the names that are their own
            (Some(method), Some(id)) if method.trim_start_matches('_').starts_with("cursor/") => {
                self.cursor(method.trim_start_matches('_'), id, &o["params"], &mut out);
            }
            (Some(method), Some(id)) => {
                // it hears no at once, so it never waits for an answer nobody is asked for
                log::warn!("{} asked for {method}, which is not supported", self.agent.name);
                let error = json!({"code": -32601, "message": format!("{method} is not supported")});
                out.agent.push(json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string());
            }
            (Some("session/update"), None) if self.phase == Phase::Ready => self.update(&o["params"]["update"], &mut out),
            // answered elsewhere, or no longer needed
            (Some("$/cancel_request"), None) => {
                let key = o["params"]["requestId"].to_string();
                self.asks.retain(|a| a.key != key);
                out.show(json!({"type": "control_cancel_request", "request_id": key}));
            }
            (Some(_), None) => {}
            (None, id) => {
                let call = id.and_then(Value::as_u64).and_then(|id| self.calls.remove(&id));
                self.answered(call.unwrap_or(Call::Other), &o, &mut out);
            }
        }
        out
    }

    fn answered(&mut self, call: Call, o: &Value, out: &mut Out) {
        let (result, error) = (&o["result"], o.get("error"));
        match (call, error) {
            (Call::Other, _) => {}
            (Call::Pick(value), None) => {
                if result["configOptions"].is_array() {
                    (self.menu, self.news) = (Some(Menu::of_session(result)), true);
                } else if let Some(menu) = &mut self.menu {
                    // an answer without the new state: it is what was asked for
                    let now = if self.pick.model.as_ref() == Some(&value) { &mut menu.model } else { &mut menu.effort };
                    *now = value.clone();
                }
                // never ask twice for the same, also when it chose something else
                self.refused.push(value);
                self.settle(out);
            }
            (Call::Pick(value), Some(e)) => {
                log::warn!("{} did not take {value}: {e}", self.agent.name);
                self.refused.push(value);
                self.settle(out);
            }
            (Call::Prompt, None) => {
                let why = match result["stopReason"].as_str().unwrap_or("end_turn") {
                    "end_turn" => None,
                    "cancelled" => Some(String::new()),
                    other => Some(fill("agent.cut_short", &[("why", &other.replace('_', " "))])),
                };
                self.over(why, out);
            }
            (Call::Prompt, Some(e)) => self.over(Some(self.reason(e)), out),
            (Call::Hello, None) => {
                self.can = result["agentCapabilities"].clone();
                match self.agent.login() {
                    Some(method) => self.call(Call::Login, "authenticate", json!({"methodId": method}), out),
                    None => self.open(out),
                }
            }
            (Call::Login, None) => self.open(out),
            (Call::Resume, Some(e)) if e["code"] != -32000 => {
                self.resume = None;
                self.phase = Phase::Closed;
                self.queue.clear();
                out.session.push("No conversation found".into());
                out.show(json!({"type": "result", "is_error": true, "duration_ms": 0}));
            }
            (call, Some(e)) => {
                self.phase = if matches!(call, Call::Hello | Call::Login) { Phase::Fresh } else { Phase::Closed };
                self.queue.clear();
                let why = if matches!(call, Call::Login) { self.agent.not_signed_in() } else { self.reason(e) };
                self.over(Some(why), out);
            }
            (call, None) => {
                self.introduce = matches!(call, Call::New);
                self.session = match call {
                    Call::New => result["sessionId"].as_str().unwrap_or_default().into(),
                    _ => self.resume.clone().unwrap_or_default(),
                };
                self.resume = Some(self.session.clone());
                let options = result["configOptions"].as_array().cloned().unwrap_or_default();
                let option = |id: &str| options.iter().find(|c| c["id"] == id);
                (self.menu, self.news) = (Some(Menu::of_session(result)), true);
                // whatever its own settings say, it has to ask; the mode decides here
                let asks = result["modes"]["availableModes"].as_array().into_iter().flatten().any(|m| m["id"] == "default");
                if asks && result["modes"]["currentModeId"] != "default" {
                    self.call(Call::Other, "session/set_mode", json!({"sessionId": self.session, "modeId": "default"}), out);
                }
                if option("edit_approval_policy").is_some_and(|c| c["currentValue"] != "ask") {
                    let set = json!({"sessionId": self.session, "configId": "edit_approval_policy", "value": "ask"});
                    self.call(Call::Other, "session/set_config_option", set, out);
                }
                self.settle(out);
            }
        }
    }

    /// The end of a turn; `why` when it did not end well, empty when it was stopped.
    fn over(&mut self, why: Option<String>, out: &mut Out) {
        self.close_block(out);
        self.prompting = false;
        self.asks.clear();
        self.tools.clear();
        let time = self.begun.elapsed().as_millis() as u64;
        out.show(json!({"type": "result", "is_error": why.is_some(), "result": why.unwrap_or_default(), "duration_ms": time}));
        if self.phase == Phase::Ready {
            self.settle(out);
        }
    }

    fn reason(&self, e: &Value) -> String {
        let said = e["message"].as_str().unwrap_or_default();
        if e["code"] == -32000 {
            return self.agent.not_signed_in();
        }
        let more = ["details", "message"].iter().find_map(|k| e["data"][k].as_str()).filter(|m| !said.contains(m));
        match more {
            Some(more) => format!("{said}: {more}"),
            None => said.strip_prefix("Internal error: ").unwrap_or(said).into(),
        }
    }

    fn update(&mut self, u: &Value, out: &mut Out) {
        let text = || u["content"]["text"].as_str().unwrap_or_default();
        match u["sessionUpdate"].as_str().unwrap_or_default() {
            "agent_message_chunk" => self.write("text", text(), out),
            "agent_thought_chunk" => self.write("thinking", text(), out),
            "tool_call" => self.tool(u, true, out),
            "tool_call_update" => self.tool(u, false, out),
            "plan" => {
                let one = |e: &Value| {
                    let mark = match e["status"].as_str() {
                        Some("completed") => "[x]",
                        Some("in_progress") => "[>]",
                        _ => "[ ]",
                    };
                    format!("{mark} {}", e["content"].as_str().unwrap_or_default())
                };
                let list = u["entries"].as_array().into_iter().flatten().map(one).collect::<Vec<_>>().join("\n");
                let id = format!("plan-{}", self.turn);
                self.close_block(out);
                self.show_tool(&id, "TodoWrite", &json!({}), out);
                show_result(&id, &list, false, out);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ text, letter by letter

    fn write(&mut self, kind: &'static str, text: &str, out: &mut Out) {
        if text.is_empty() {
            return;
        }
        if self.block.as_ref().is_none_or(|(k, _)| *k != kind) {
            self.close_block(out);
            self.message += 1;
            let id = format!("message-{}", self.message);
            out.show(json!({"type": "stream_event", "event": {"type": "message_start", "message": {"id": id}}}));
            let mut empty = json!({"type": kind});
            empty[kind] = "".into();
            out.show(json!({"type": "stream_event", "event": {"type": "content_block_start", "index": 0, "content_block": empty}}));
            self.block = Some((kind, String::new()));
        }
        let mut delta = Map::new();
        delta.insert(kind.into(), text.into());
        out.show(json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": delta}}));
        if let Some((_, all)) = &mut self.block {
            all.push_str(text);
        }
    }

    /// The whole text once more, which is what the log keeps.
    fn close_block(&mut self, out: &mut Out) {
        let Some((kind, text)) = self.block.take() else { return };
        out.show(json!({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}}));
        let mut block = json!({"type": kind});
        block[kind] = text.into();
        out.show(json!({"type": "assistant", "message": {"id": format!("message-{}", self.message), "content": [block]}}));
    }

    // ------------------------------------------------------------ tools

    fn show_tool(&self, id: &str, name: &str, input: &Value, out: &mut Out) {
        let block = json!({"type": "tool_use", "id": id, "name": name, "input": input});
        out.show(json!({"type": "assistant", "message": {"id": format!("tool-{id}"), "content": [block]}}));
    }

    fn tool(&mut self, u: &Value, new: bool, out: &mut Out) {
        let id = u["toolCallId"].as_str().unwrap_or_default().to_string();
        if !new && !self.tools.contains_key(&id) {
            return;
        }
        self.close_block(out);
        let known = self.tools.get(&id);
        let kind = u["kind"].as_str().or(known.map(|k| k.kind.as_str())).unwrap_or("other").to_string();
        let name = known.map_or_else(|| name(&kind, u), |k| k.name.clone());
        let mut input = known.map_or_else(|| json!({}), |k| k.input.clone());
        merge(&mut input, &kind, u);
        if known.is_none_or(|k| k.input != input) {
            self.show_tool(&id, &name, &input, out);
        }
        let done = matches!(u["status"].as_str(), Some("completed" | "failed"));
        if done {
            show_result(&id, &output(u), u["status"] == "failed", out);
        }
        self.tools.insert(id, Known { kind, name, input, going: !done });
    }

    fn asked(&mut self, id: &Value, p: &Value, out: &mut Out) {
        let call = &p["toolCall"];
        let own = call["toolCallId"].as_str().unwrap_or_default();
        let known = self.tools.get(own);
        // OpenCode calls every question about a folder outside the content "other", also when it is about a read
        let said = call["kind"].as_str().filter(|k| *k != "other");
        let kind = said.or(known.map(|k| k.kind.as_str())).unwrap_or("other").to_string();
        let name = known.map_or_else(|| name(&kind, call), |k| k.name.clone());
        let mut input = known.map_or_else(|| json!({}), |k| k.input.clone());
        merge(&mut input, &kind, call);
        // Hermes asks under another id than the edit it is about; there the diff is worth seeing afterwards too
        if known.is_none()
            && kind == "edit"
            && let Some((step, k)) = self.tools.iter_mut().find(|(_, k)| k.going && k.kind == "edit")
        {
            k.input = input.clone();
            let (step, name) = (step.clone(), k.name.clone());
            self.show_tool(&step, &name, &input, out);
        }
        let files = self.files(call, &input);
        let kept = |f: &PathBuf| self.kept.iter().any(|k| under(k, f).is_some());
        let looks = matches!(kind.as_str(), "read" | "search");
        let decided = if matches!(kind.as_str(), "edit" | "delete" | "move") && files.iter().any(kept) {
            Some(false)
        } else if looks && !files.is_empty() && files.iter().all(kept) {
            Some(true)
        } else {
            match self.mode {
                Mode::Auto => Some(true),
                Mode::Edits if kind == "edit" && self.inside(&files) => Some(true),
                _ => None,
            }
        };
        let ask = Waiting::new(id, Wants::Permission(p["options"].clone()));
        match decided {
            Some(yes) => out.agent.push(ask.answer(if yes { Said::Yes(&Value::Null) } else { Said::No })),
            None => self.ask(ask, &name, own, input, out),
        }
    }

    /// Put it to the person.
    fn ask(&mut self, ask: Waiting, tool: &str, about: &str, input: Value, out: &mut Out) {
        let request = json!({"subtype": "can_use_tool", "tool_name": tool, "tool_use_id": about, "input": input});
        out.show(json!({"type": "control_request", "request_id": ask.key, "request": request}));
        self.asks.push(ask);
    }

    /// Like a permission: in the mode that never asks it goes through.
    fn confirm(&mut self, ask: Waiting, tool: &str, input: Value, out: &mut Out) {
        match self.mode {
            Mode::Auto => out.agent.push(ask.answer(Said::Yes(&Value::Null))),
            _ => self.ask(ask, tool, "", input, out),
        }
    }

    fn form(&mut self, id: &Value, p: &Value, out: &mut Out) {
        let message = p["message"].as_str().unwrap_or_default();
        // the other way to ask is a web page, which it was not told we can open
        let form = if p["mode"] == "url" { None } else { Form::of_schema(message, &p["requestedSchema"]) };
        let Some(form) = form else {
            log::warn!("{} asked for something that cannot be shown: {}", self.agent.name, p["mode"]);
            return out.agent.push(json!({"jsonrpc": "2.0", "id": id, "result": {"action": "decline"}}).to_string());
        };
        if form.is_confirm() {
            let input = json!({"description": form.message()});
            return self.confirm(Waiting::new(id, Wants::Form(form)), tr("tool.confirm"), input, out);
        }
        let input = form.input();
        self.ask(Waiting::new(id, Wants::Form(form)), "AskUserQuestion", "", input, out);
    }

    fn cursor(&mut self, method: &str, id: &Value, p: &Value, out: &mut Out) {
        match method {
            "cursor/ask_question" => {
                let form = Form::of_cursor(p);
                let input = form.input();
                self.ask(Waiting::new(id, Wants::Questions(form)), "AskUserQuestion", "", input, out);
            }
            // without an answer it takes its own plan for accepted
            "cursor/create_plan" => {
                let name = p["name"].as_str().or(p["overview"].as_str()).unwrap_or_default();
                self.confirm(Waiting::new(id, Wants::Plan), "ExitPlanMode", json!({"subject": name, "plan": p["plan"]}), out);
            }
            // only tells what it does
            _ => out.agent.push(json!({"jsonrpc": "2.0", "id": id, "result": {}}).to_string()),
        }
    }

    /// Every file it names, as a whole path.
    fn files(&self, call: &Value, input: &Value) -> Vec<PathBuf> {
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let named = list(&call["locations"]).into_iter().chain(list(&call["content"])).map(|v| v["path"].clone());
        let all = named.chain([input["file_path"].clone(), input["path"].clone()]);
        all.filter_map(|p| p.as_str().map(|p| plain(&self.root.join(p)))).collect()
    }

    /// All of them are in the content folder, and none is a hidden one: those hold settings and Git's own files.
    fn inside(&self, files: &[PathBuf]) -> bool {
        let shown = |c: Component| !c.as_os_str().to_string_lossy().starts_with('.');
        !files.is_empty() && files.iter().all(|f| under(&self.root, f).is_some_and(|rest| rest.components().all(shown)))
    }
}

/// Without the ".." in it.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The rest of the path when it is in this folder, which some name by where a link leads.
fn under(folder: &Path, file: &Path) -> Option<PathBuf> {
    let real = folder.canonicalize().unwrap_or_else(|_| folder.into());
    file.strip_prefix(folder).or_else(|_| file.strip_prefix(&real)).ok().map(PathBuf::from)
}

fn show_result(id: &str, text: &str, failed: bool, out: &mut Out) {
    let block = json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed});
    out.show(json!({"type": "user", "message": {"content": [block]}}));
}

/// Yes or no, for this once where the agent offers that.
fn choice(options: &Value, yes: bool) -> Value {
    let kinds = if yes { ["allow_once", "allow_always"] } else { ["reject_once", "reject_always"] };
    let all = options.as_array().map_or(&[][..], |v| v);
    let option = kinds.iter().find_map(|k| all.iter().find(|o| o["kind"] == *k));
    match option {
        Some(o) => json!({"outcome": "selected", "optionId": o["optionId"]}),
        None => json!({"outcome": "cancelled"}),
    }
}

/// The name Claude has for a tool of this kind, which says how it is shown.
fn name(kind: &str, u: &Value) -> String {
    let title = u["title"].as_str().unwrap_or_default();
    match kind {
        "read" => "Read",
        "edit" if title.to_lowercase().starts_with("write") => "Write",
        "edit" => "Edit",
        "search" => "Grep",
        "execute" => "Bash",
        "fetch" => "WebFetch",
        _ if title.is_empty() => tr("tool.other"),
        _ => title,
    }
    .into()
}

/// Put what the agent says about a tool into the fields Claude has for it.
fn merge(input: &mut Value, kind: &str, u: &Value) {
    // Hermes has its fields one level deeper
    let raw = if u["rawInput"]["arguments"].is_object() { &u["rawInput"]["arguments"] } else { &u["rawInput"] };
    let any = |names: &[&str]| names.iter().find_map(|n| raw[n].as_str()).map(String::from);
    let mut set = |key: &str, value: Option<String>| {
        if let Some(v) = value {
            input[key] = v.into();
        }
    };
    let place = u["locations"][0]["path"].as_str().map(String::from);
    match kind {
        "execute" => {
            // some only say it in the title
            let title = || u["title"].as_str().and_then(|t| t.strip_prefix("terminal: ")).map(String::from);
            set("command", any(&["command", "cmd"]).or_else(title));
            set("description", any(&["description"]));
        }
        "read" | "edit" | "delete" | "move" => {
            set("file_path", any(&["file_path", "filePath", "path", "absolute_path"]).or(place));
            set("old_string", any(&["old_string", "oldString"]));
            set("new_string", any(&["new_string", "newString"]));
            set("content", any(&["content"]));
        }
        "search" => {
            set("pattern", any(&["pattern", "query"]));
            set("path", any(&["path"]).or(place));
        }
        "fetch" => {
            set("url", any(&["url"]));
            set("query", any(&["query"]));
        }
        _ => {
            if let Some(fields) = raw.as_object() {
                *input = Value::Object(fields.clone());
            }
        }
    }
    let diffs: Vec<&Value> = u["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "diff").collect();
    if let Some(first) = diffs.first() {
        let edits: Vec<Value> = diffs.iter().map(|d| around(d)).collect();
        *input = json!({"file_path": first["path"], "edits": edits});
    }
}

/// A diff holds the whole file, before and after. Keep the lines that differ and a few around them.
fn around(d: &Value) -> Value {
    let lines = |key: &str| d[key].as_str().unwrap_or_default().lines().collect::<Vec<_>>();
    let (old, new) = (lines("oldText"), lines("newText"));
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
    let part = |all: &[&str]| all[head.saturating_sub(AROUND)..(all.len() - tail.saturating_sub(AROUND))].join("\n");
    json!({"old_string": part(&old), "new_string": part(&new)})
}

/// What a tool gave back.
fn output(u: &Value) -> String {
    let content = u["content"].as_array().into_iter().flatten();
    let texts: Vec<&str> = content.filter_map(|c| c["content"]["text"].as_str()).collect();
    match &u["rawOutput"] {
        _ if !texts.is_empty() => texts.join("\n"),
        Value::String(s) => s.clone(),
        o if o["output"].is_string() => o["output"].as_str().unwrap_or_default().into(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

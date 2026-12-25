//! Agents with the Agent Client Protocol, read from recorded sessions of Hermes (tests/acp.jsonl) and OpenCode
//! (tests/acp-opencode.jsonl).
use serde_json::{Value, json};
use std::path::Path;
use studio::acp::{Acp, Out};
use studio::agent::{Item, Mode, Session, Sort, Start, Work, by_id, keep, told};
use studio::models::Pick;
use studio::text::tr;

/// Codex in its own protocol, asked to read a file, change it and run a command.
const CODEX: &str = include_str!("codex.jsonl");
const STREAM: &str = include_str!("acp.jsonl");

/// A session with its translator, and everything that went to the agent and to the log.
struct Talk {
    acp: Acp,
    session: Session,
    sent: Vec<Value>,
    log: Vec<String>,
}

impl Talk {
    fn new(agent: &str, mode: Mode, resume: Option<&str>) -> Self {
        let pick = Pick::default();
        let (root, mobile) = (Path::new("/content"), Some(Path::new("/mobile")));
        let acp = Acp::new(by_id(agent), &Start { root, main: None, mobile, ep: "27_acara", mode, pick: &pick, resume });
        Self { acp, session: Session::default(), sent: vec![], log: vec![] }
    }

    fn pass(&mut self, out: Out) {
        for l in out.session {
            self.log.extend(keep(&l));
            self.session.read(&l);
        }
        self.sent.extend(out.agent.iter().map(|l| serde_json::from_str::<Value>(l).unwrap()));
    }

    fn say(&mut self, text: &str) {
        self.log.push(told(text));
        let line = self.session.say(text, text);
        let out = self.acp.tell(&line);
        self.pass(out);
    }

    fn hear(&mut self, line: impl ToString) {
        let out = self.acp.read(&line.to_string());
        self.pass(out);
    }

    fn update(&mut self, update: Value) {
        self.hear(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s", "update": update}}));
    }

    fn ok(&mut self, id: u64, result: Value) {
        self.hear(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn methods(&self) -> Vec<&str> {
        self.sent.iter().map(|m| m["method"].as_str().unwrap_or("answer")).collect()
    }

    /// Connected and at work on a first message.
    fn ready(agent: &str, mode: Mode) -> Self {
        let mut t = Self::new(agent, mode, None);
        t.say("Halo");
        t.ok(1, json!({"agentCapabilities": {}}));
        t.ok(2, json!({"sessionId": "s"}));
        t
    }

    fn ask(&mut self, kind: &str, path: &str) {
        let options = json!([{"optionId": "always", "kind": "allow_always"}, {"optionId": "once", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]);
        let call = json!({"toolCallId": "t", "kind": kind, "title": "x", "locations": [{"path": path}], "rawInput": {"command": "ls"}});
        self.hear(json!({"jsonrpc": "2.0", "id": "q", "method": "session/request_permission", "params": {"toolCall": call, "options": options}}));
    }

    fn ended(&self) -> (bool, bool, &str) {
        let Some(Item::Ended { ok, stopped, why, .. }) = self.session.items.last() else { panic!("not ended") };
        (*ok, *stopped, why)
    }
}

fn shown(s: &Session) -> Vec<String> {
    let one = |i: &Item| match i {
        Item::Handed(who) => format!("handed {who}"),
        Item::Asked(t) => format!("asked {t}"),
        Item::Thought { text, .. } => format!("thought {text}"),
        Item::Said(t) => format!("said {t}"),
        Item::Used(t) => format!("{:?} {:?} {:?} {:?}", t.sort(), t.line(Path::new("/content")).1, t.changed(), t.work),
        Item::Ended { ok, stopped, why, .. } => format!("ended {ok} {stopped} {why}"),
    };
    s.items.iter().map(one).collect()
}

#[test]
fn a_recorded_session_reads_like_any_other() {
    let mut t = Talk::new("hermes", Mode::Ask, None);
    t.say("Ganti dua");
    for line in STREAM.lines() {
        t.hear(line);
        if line.contains("request_permission") {
            assert_eq!(t.session.asks.len(), 1);
            let ask = &t.session.asks[0].tool;
            assert_eq!((ask.sort(), ask.changed(), ask.line(Path::new("/content")).1), (Sort::Edit, (1, 1), "notes.md".into()));
            let yes = t.session.allow(0).unwrap();
            let out = t.acp.tell(&yes);
            t.pass(out);
        }
    }
    assert_eq!(t.methods(), ["initialize", "session/new", "session/prompt", "answer"]);
    assert_eq!(t.sent[3]["result"]["outcome"], json!({"outcome": "selected", "optionId": "allow_once"}));
    let first = t.sent[2]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(first.contains("videos/27_*") && first.ends_with("Ganti dua"), "a new session hears which episode it is about: {first}");
    assert_eq!((t.session.id.as_deref(), t.session.model.as_str()), (Some("session-h"), "test-model"));

    let seen = shown(&t.session);
    let tools: Vec<&String> = seen.iter().filter(|l| l.starts_with("Edit") || l.starts_with("Run")).collect();
    assert_eq!(tools, ["Edit \"notes.md\" (1, 1) Done", "Run \"wc -l notes.md\" (0, 0) Done"]);
    assert!(seen[1].starts_with("thought Simple task: edit notes.md") && seen[seen.len() - 2].starts_with("said "));
    assert_eq!(seen.last().unwrap(), "ended true false ");
    assert_eq!(shown(&Session::replay(&t.log.join("\n"))), seen, "and the same from the log");
}

#[test]
fn the_mode_decides_which_questions_are_asked() {
    // mode, kind, file, and whether the person is asked
    for (mode, kind, path, asks) in [
        (Mode::Ask, "edit", "/content/a.md", true),
        (Mode::Edits, "edit", "/content/a.md", false),
        (Mode::Edits, "edit", "videos/a.md", false),
        (Mode::Edits, "edit", "/content/../luar.md", true),
        (Mode::Edits, "edit", "/luar/a.md", true),
        (Mode::Edits, "edit", "/content/.git/hooks/pre-commit", true),
        (Mode::Edits, "execute", "/content", true),
        (Mode::Auto, "execute", "/content", false),
    ] {
        let mut t = Talk::ready("hermes", mode);
        t.ask(kind, path);
        assert_eq!(t.session.asks.len() == 1, asks, "{mode:?} {kind} {path}");
        if !asks {
            assert_eq!(t.sent.last().unwrap()["result"]["outcome"]["optionId"], "once", "never for good");
        }
    }
    let mut t = Talk::ready("hermes", Mode::Ask);
    t.ask("execute", "/content");
    let no = t.session.deny(0).unwrap();
    let out = t.acp.tell(&no);
    t.pass(out);
    assert_eq!(t.sent.last().unwrap()["result"]["outcome"]["optionId"], "no");
    // changed while it runs
    let out = t.acp.tell(&Session::set_mode(Mode::Auto));
    t.pass(out);
    t.ask("execute", "/content");
    assert!(t.session.asks.is_empty());
}

#[test]
fn the_mobile_app_is_only_looked_at() {
    for (mode, kind, path, answer) in [
        (Mode::Ask, "read", "/mobile/lib/a.dart", "once"),
        (Mode::Ask, "read", "../mobile/lib/a.dart", "once"),
        (Mode::Auto, "edit", "/mobile/lib/a.dart", "no"),
        (Mode::Auto, "delete", "../mobile/lib/a.dart", "no"),
    ] {
        let mut t = Talk::ready("hermes", mode);
        assert!(t.sent[2]["params"]["prompt"][0]["text"].as_str().unwrap().contains("is in /mobile,"));
        t.ask(kind, path);
        assert_eq!(t.sent.last().unwrap()["result"]["outcome"]["optionId"], answer, "{mode:?} {kind} {path}");
    }
    let mut t = Talk::ready("hermes", Mode::Ask);
    t.ask("read", "/mobile-lain/a.dart");
    assert_eq!(t.session.asks.len(), 1);
}

#[test]
fn it_is_made_to_ask_whatever_its_own_settings_say() {
    let mut t = Talk::new("hermes", Mode::Ask, None);
    t.say("Halo");
    t.ok(1, json!({}));
    let modes = json!({"currentModeId": "yolo", "availableModes": [{"id": "default"}, {"id": "yolo"}]});
    let options = json!([{"id": "edit_approval_policy", "currentValue": "session"}]);
    t.ok(2, json!({"sessionId": "s", "modes": modes, "configOptions": options}));
    assert_eq!(t.methods()[2..], ["session/set_mode", "session/set_config_option", "session/prompt"]);
    let cmd = by_id("opencode").command("opencode".into(), &Start { root: Path::new("/content"), main: None, mobile: None, ep: "x", mode: Mode::Auto, pick: &Pick::default(), resume: None });
    assert!(cmd.args == ["acp"] && cmd.env[0].1.contains(r#""bash":"ask""#));
}

#[test]
fn a_stop_ends_the_turn_and_the_next_message_goes_on() {
    let mut t = Talk::ready("opencode", Mode::Ask);
    t.update(json!({"sessionUpdate": "tool_call", "toolCallId": "t", "kind": "execute", "title": "ls", "status": "pending", "rawInput": {}}));
    t.ask("execute", "/content");
    // written while it works: sent when the turn is over
    t.say("Lagi");
    assert_eq!(t.methods().last(), Some(&"session/prompt"));
    let line = t.session.stop();
    let out = t.acp.tell(&line);
    t.pass(out);
    assert_eq!(t.methods()[3..], ["answer", "session/cancel"]);
    t.ok(3, json!({"stopReason": "cancelled"}));
    assert_eq!(t.ended(), (false, true, ""));
    assert!(t.session.items.iter().all(|i| !matches!(i, Item::Used(u) if u.work == Work::Going)));
    t.say("Terus");
    assert_eq!(t.sent.last().unwrap()["params"]["prompt"][0]["text"], "Terus");
    t.say("Dan ini");
    t.ok(4, json!({"stopReason": "end_turn"}));
    assert!(t.session.busy, "the message that waited is next");
    assert_eq!(t.sent.last().unwrap()["params"]["prompt"][0]["text"], "Dan ini");
}

#[test]
fn an_old_session_goes_on_or_starts_again() {
    let mut t = Talk::new("hermes", Mode::Ask, Some("old"));
    t.say("Halo");
    t.ok(1, json!({"agentCapabilities": {"loadSession": true}}));
    assert!(t.acp.opening());
    // it tells the conversation again, which is already on screen
    t.update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "dulu"}}));
    t.ok(2, json!({}));
    assert!(!t.acp.opening());
    assert_eq!(t.methods(), ["initialize", "session/load", "session/prompt"]);
    assert_eq!((shown(&t.session), t.session.id.as_deref()), (vec!["asked Halo".to_string()], Some("old")));
    assert_eq!(t.sent[2]["params"]["prompt"][0]["text"], "Halo");

    let mut t = Talk::new("hermes", Mode::Ask, Some("old"));
    t.say("Halo");
    t.ok(1, json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}));
    t.hear(json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32602, "message": "unknown session"}}));
    assert_eq!((t.ended(), &t.session.id), ((false, false, tr("agent.forgotten")), &None));
    t.say("Halo");
    assert_eq!(t.methods(), ["initialize", "session/resume", "session/new"]);
}

#[test]
fn what_went_wrong_is_said_plainly() {
    let mut t = Talk::new("cursor", Mode::Ask, None);
    t.say("Halo");
    t.ok(1, json!({}));
    assert_eq!(t.methods(), ["initialize", "authenticate"]);
    t.hear(json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32602, "message": "Invalid params", "data": {"message": "Please visit: https://x"}}}));
    assert_eq!(t.ended().2, studio::agent::by_id("cursor").not_signed_in(), "without the link that signs in");
    // after signing in, the same program tries again
    t.say("Halo");
    assert_eq!(t.methods()[2..], ["initialize"]);

    let mut t = Talk::ready("hermes", Mode::Ask);
    t.hear(json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32603, "message": "Internal error", "data": {"details": "Connection error."}}}));
    assert_eq!(t.ended(), (false, false, "Internal error: Connection error."));
    assert!(!t.session.busy);
}

#[test]
fn a_plan_stays_one_step() {
    let mut t = Talk::ready("opencode", Mode::Ask);
    for status in ["in_progress", "completed"] {
        t.update(json!({"sessionUpdate": "plan", "entries": [{"content": "Naskah", "status": status}]}));
    }
    let plans: Vec<&str> = t.session.items.iter().filter_map(|i| if let Item::Used(u) = i { Some(u.output.as_str()) } else { None }).collect();
    assert_eq!(plans, ["[x] Naskah"]);
}

#[test]
fn opencode_reads_the_mobile_app_without_a_question() {
    let mut t = Talk::new("opencode", Mode::Ask, None);
    t.say("Ganti dua");
    let mut asked = vec![];
    for line in include_str!("acp-opencode.jsonl").lines() {
        t.hear(line);
        if let Some(ask) = t.session.asks.first() {
            asked.push((ask.tool.sort(), ask.tool.line(Path::new("/content")).1, ask.tool.changed()));
            let yes = t.session.allow(0).unwrap();
            let out = t.acp.tell(&yes);
            t.pass(out);
        }
    }
    assert_eq!(asked, [(Sort::Edit, "notes.md".into(), (1, 1)), (Sort::Run, "wc -l notes.md".into(), (0, 0))]);
    let once = t.sent.iter().filter(|m| m["result"]["outcome"]["optionId"] == "once").count();
    assert_eq!((once, t.sent.iter().filter(|m| m["error"].is_object()).count()), (3, 1), "it writes the file itself");
    let seen = shown(&t.session);
    let tools: Vec<&String> = seen.iter().filter(|l| ["Read", "Edit", "Run"].iter().any(|k| l.starts_with(k))).collect();
    assert_eq!(tools, [
        "Read \"notes.md\" (0, 0) Done",
        "Read \"/mobile/lib/a.dart\" (0, 0) Done",
        "Edit \"notes.md\" (1, 1) Done",
        "Run \"wc -l notes.md\" (0, 0) Done"
    ]);
    assert_eq!(t.ended(), (true, false, ""));
    assert_eq!(shown(&Session::replay(&t.log.join("\n"))), seen);
}

#[test]
fn a_chosen_model_and_effort_are_set_before_the_next_message() {
    let options = |model: &str, effort: &str, efforts: &[&str]| {
        let values = |all: &[&str]| all.iter().map(|v| json!({"value": v, "name": v})).collect::<Vec<_>>();
        json!({"sessionId": "s", "configOptions": [
            {"id": "model", "category": "model", "currentValue": model, "options": values(&["small", "big"])},
            {"id": "reasoning", "category": "thought_level", "currentValue": effort, "options": values(efforts)},
        ]})
    };
    let mut t = Talk::new("hermes", Mode::Ask, None);
    let pick = Pick { model: Some("big".into()), effort: Some("max".into()) };
    let out = t.acp.set_pick(&pick);
    t.pass(out);
    t.say("Halo");
    t.ok(1, json!({"agentCapabilities": {}}));
    // the small one cannot think that hard, the big one can
    t.ok(2, options("small", "low", &["low"]));
    assert_eq!(t.sent[2]["params"], json!({"sessionId": "s", "configId": "model", "value": "big"}));
    t.ok(3, options("big", "low", &["low", "max"]));
    assert_eq!(t.sent[3]["params"], json!({"sessionId": "s", "configId": "reasoning", "value": "max"}));
    t.ok(4, options("big", "max", &["low", "max"]));
    assert_eq!(t.methods()[4..], ["session/prompt"]);
    assert_eq!(t.session.model, "big");

    // chosen while it works: after this turn, and what it refuses stops nothing
    let out = t.acp.set_pick(&Pick { model: Some("small".into()), effort: None });
    t.pass(out);
    t.say("Lagi");
    assert_eq!(t.sent.len(), 5);
    t.ok(5, json!({"stopReason": "end_turn"}));
    assert_eq!(t.sent[5]["params"]["value"], "small");
    t.hear(json!({"jsonrpc": "2.0", "id": 6, "error": {"code": -32603, "message": "no"}}));
    assert_eq!(t.methods()[6..], ["session/prompt"]);
    assert_eq!(t.session.model, "big");
}

#[test]
fn codex_reads_like_any_other() {
    let mut t = Talk::new("codex", Mode::Edits, None);
    t.say("Ganti dua");
    let mut lines = CODEX.lines();
    for line in lines.by_ref() {
        t.hear(line);
        if line.contains("commandExecution/requestApproval") {
            break;
        }
    }
    let sent: Vec<&str> = t.sent.iter().map(|m| m["method"].as_str().unwrap_or("answer")).collect();
    // changing a file of the episode is what this mode allows; running something is not
    assert_eq!(sent, ["initialize", "initialized", "account/read", "model/list", "thread/start", "turn/start", "answer"]);
    assert_eq!(t.sent[6], json!({"id": 0, "result": {"decision": "accept"}}));
    let start = &t.sent[4]["params"];
    assert_eq!((&start["sandbox"], &start["approvalPolicy"], &start["cwd"]), (&json!("read-only"), &json!("on-request"), &json!("/content")));
    assert_eq!(t.session.asks.len(), 1);
    assert_eq!(t.session.asks[0].tool.input["command"], "touch baru.txt && wc -l notes.md");
    let no = t.session.deny(0).unwrap();
    let out = t.acp.tell(&no);
    t.pass(out);
    assert_eq!(t.sent[7], json!({"id": 1, "result": {"decision": "decline"}}));
    lines.for_each(|l| t.hear(l));
    let seen = shown(&t.session);
    assert_eq!(seen[1], "said I’ll read `notes.md`, edit the line, then run your command.");
    assert_eq!(seen[3], "Edit \"notes.md\" (1, 1) Done");
    assert_eq!(seen[5..], ["said done", "ended true false "]);
    assert_eq!((t.session.id.as_deref(), t.session.model.as_str()), (Some("thread-c"), "gpt-6.3-astra"));
    assert_eq!(shown(&Session::replay(&t.log.join("\n"))), seen);

    // going on, with another effort, and stopped before the turn has begun
    let menu = t.acp.menu.clone().unwrap();
    assert_eq!((menu.models.len(), menu.efforts(&Pick::default()).to_vec()), (1, vec!["low".to_string(), "high".into()]));
    let out = t.acp.set_pick(&Pick { model: None, effort: Some("high".into()) });
    t.pass(out);
    t.say("Lagi");
    assert_eq!(t.sent[8]["params"]["effort"], "high");
    let stop = t.session.stop();
    let out = t.acp.tell(&stop);
    t.pass(out);
    assert_eq!(t.sent.len(), 9);
    t.hear(json!({"id": 6, "result": {"turn": {"id": "two"}}}));
    assert_eq!((&t.sent[9]["method"], &t.sent[9]["params"]["turnId"]), (&json!("turn/interrupt"), &json!("two")));
    t.hear(json!({"method": "turn/completed", "params": {"threadId": "thread-c", "turn": {"id": "two", "status": "interrupted"}}}));
    assert!(t.ended().1);
}

#[test]
fn codex_without_a_login_says_so_and_never_gets_more_rights() {
    let mut t = Talk::new("codex", Mode::Auto, Some("lama"));
    t.say("Halo");
    t.hear(json!({"id": 1, "result": {}}));
    t.hear(json!({"id": 2, "result": {"account": null, "requiresOpenaiAuth": true}}));
    assert_eq!(t.ended(), (false, false, by_id("codex").not_signed_in().as_str()));

    t.say("Halo");
    t.hear(json!({"id": 3, "result": {}}));
    t.hear(json!({"id": 4, "result": {"account": {}, "requiresOpenaiAuth": true}}));
    t.hear(json!({"id": 5, "error": {"code": 1, "message": "x"}}));
    let last = t.sent.last().unwrap();
    assert_eq!((&last["method"], &last["params"]["threadId"]), (&json!("thread/resume"), &json!("lama")));
    t.hear(json!({"id": 6, "result": {"thread": {"id": "lama"}, "model": "m"}}));
    let ask = |method: &str, more: Value| json!({"id": 9, "method": format!("item/{method}/requestApproval"), "params": more});
    t.hear(ask("permissions", json!({"itemId": "a", "permissions": {"network": {"enabled": true}}})));
    assert_eq!(t.sent.last().unwrap()["result"]["permissions"], json!({}));
    t.hear(ask("fileChange", json!({"itemId": "b", "grantRoot": "/"})));
    assert_eq!(t.sent.last().unwrap()["result"]["decision"], "decline");
    // the mobile app is only for looking, in every mode
    let item = json!({"type": "fileChange", "id": "c", "status": "inProgress", "changes": [{"path": "/mobile/a.dart", "kind": {"type": "add"}, "diff": "x"}]});
    t.hear(json!({"method": "item/started", "params": {"threadId": "lama", "item": item}}));
    t.hear(ask("fileChange", json!({"itemId": "c"})));
    assert_eq!(t.sent.last().unwrap()["result"]["decision"], "decline");
    t.hear(ask("commandExecution", json!({"itemId": "d", "command": "ls"})));
    assert_eq!(t.sent.last().unwrap()["result"]["decision"], "accept");
}

/// The question of an agent, as OpenCode 2.6 asks it.
fn form() -> Value {
    let option = |v: &str| json!({"const": v.to_lowercase(), "title": v, "description": format!("Choose {v}")});
    let fields = json!({
        "q0": {"type": "string", "title": "Colour", "description": "Which colour?", "oneOf": [option("Red"), option("Blue")]},
        "q0_custom": {"type": "string", "title": "Colour (other)", "description": "Type your own answer"},
        "q1": {"type": "array", "title": "Fruits", "description": "Which fruits?", "items": {"anyOf": [option("Apple"), option("Pear")]}},
        "q1_custom": {"type": "string", "title": "Fruits (other)"},
        "count": {"type": "integer", "title": "How many?"},
        "sure": {"type": "boolean", "title": "Sure?"},
    });
    json!({"mode": "form", "sessionId": "s", "message": "Questions", "requestedSchema": {"type": "object", "properties": fields, "required": []}})
}

impl Talk {
    fn wants(&mut self, method: &str, params: Value) {
        self.hear(json!({"jsonrpc": "2.0", "id": 0, "method": method, "params": params}));
    }

    fn give(&mut self, line: Option<String>) -> Value {
        let out = self.acp.tell(&line.unwrap());
        self.pass(out);
        self.sent.last().unwrap()["result"].clone()
    }

    fn reply(&mut self, picked: &[&[&str]]) -> Value {
        let picked: Vec<Vec<String>> = picked.iter().map(|p| p.iter().map(|s| s.to_string()).collect()).collect();
        let line = self.session.reply(0, &picked);
        self.give(line)
    }

    fn no(&mut self) -> Value {
        let line = self.session.deny(0);
        self.give(line)
    }
}

#[test]
fn the_form_of_an_agent_reaches_the_person_in_every_mode() {
    let mut t = Talk::ready("opencode", Mode::Auto);
    assert!(t.sent[0]["params"]["clientCapabilities"]["elicitation"]["form"].is_object(), "else it answers its own questions");
    t.wants("elicitation/create", form());
    let q = t.session.asks[0].questions();
    let kinds: Vec<_> = q.iter().map(|q| (q.text.as_str(), q.options.len(), q.many, q.own, q.number)).collect();
    let expected = [("Which colour?", 2, false, true, false), ("Which fruits?", 2, true, true, false), ("How many?", 0, false, true, true), ("Sure?", 2, false, false, false)];
    assert_eq!(kinds, expected);
    assert!(q[2].takes(&["3".into()]) && !q[2].takes(&["three".into()]) && q[2].takes(&[]));
    let content = json!({"q0": "red", "q1": ["apple", "pear"], "q1_custom": "durian", "count": 3, "sure": false});
    assert_eq!(t.reply(&[&["Red"], &["Apple", "Pear", "durian"], &["3"], &["No"]]), json!({"action": "accept", "content": content}));
    assert!(t.session.asks.is_empty());

    t.wants("elicitation/create", form());
    assert_eq!(t.reply(&[&["green"], &[], &[], &[]])["content"], json!({"q0_custom": "green"}));
    // a refusal would end its whole turn
    t.wants("elicitation/create", form());
    assert_eq!(t.no(), json!({"action": "accept", "content": {}}));
    // it no longer wants to know
    t.wants("elicitation/create", form());
    t.hear(json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": 0}}));
    assert!(t.session.asks.is_empty());
    t.wants("elicitation/create", form());
    let line = t.session.stop();
    let out = t.acp.tell(&line);
    t.pass(out);
    assert_eq!(t.sent[t.sent.len() - 2]["result"], json!({"action": "cancel"}));
}

#[test]
fn a_form_that_cannot_be_shown_is_declined_and_never_left_open() {
    let mut t = Talk::ready("hermes", Mode::Ask);
    t.wants("elicitation/create", json!({"mode": "url", "message": "x", "url": "https://example.com"}));
    assert_eq!(t.sent.last().unwrap()["result"], json!({"action": "decline"}));
    let odd = json!({"type": "object", "properties": {"a": {"type": "object"}}, "required": ["a"]});
    t.wants("elicitation/create", json!({"message": "x", "requestedSchema": odd}));
    assert_eq!(t.sent.last().unwrap()["result"], json!({"action": "decline"}));
    t.wants("something/else", json!({}));
    assert_eq!(t.sent.last().unwrap()["error"]["code"], -32601);

    // the question of Hermes stands in the message
    let answer = json!({"type": "object", "properties": {"answer": {"type": "string", "enum": ["Baim", "Napi"]}}, "required": ["answer"]});
    t.wants("elicitation/create", json!({"message": "Siapa lawan bicaranya?", "requestedSchema": answer}));
    assert_eq!(t.session.asks[0].questions()[0].text, "Siapa lawan bicaranya?");
    assert_eq!(t.reply(&[&["Napi"]]), json!({"action": "accept", "content": {"answer": "Napi"}}));
    t.wants("elicitation/create", json!({"message": "Siapa?", "requestedSchema": answer}));
    assert_eq!(t.no(), json!({"action": "decline"}));

    // only a yes: that is a permission
    let yes = json!({"message": "Buka folder?", "requestedSchema": {"type": "object", "properties": {}}});
    t.wants("elicitation/create", yes);
    assert!(t.session.asks[0].questions().is_empty());
    assert_eq!(t.no(), json!({"action": "decline"}));
}

#[test]
fn cursor_asks_and_waits_for_a_yes_to_its_plan() {
    let mut t = Talk::ready("cursor", Mode::Ask);
    // it signs in between
    t.ok(3, json!({"sessionId": "s"}));
    let options = json!([{"id": "a", "label": "Baim"}, {"id": "b", "label": "Napi"}]);
    let ask = json!({"title": "Tokoh", "questions": [{"id": "q", "prompt": "Siapa?", "options": options, "allowMultiple": true}]});
    t.wants("cursor/ask_question", ask.clone());
    assert!(!t.session.asks[0].questions()[0].own, "it knows only its options");
    assert_eq!(t.reply(&[&["Baim", "Napi"]])["outcome"]["answers"], json!([{"questionId": "q", "selectedOptionIds": ["a", "b"]}]));
    t.wants("_cursor/ask_question", ask);
    assert_eq!(t.no()["outcome"]["outcome"], "skipped");
    t.wants("cursor/create_plan", json!({"name": "Episode", "plan": "1. Tulis\n2. Cek"}));
    assert!(t.session.asks[0].tool.body().iter().any(|(_, l)| l == "2. Cek"));
    assert_eq!(t.no()["outcome"]["outcome"], "rejected");
    t.wants("cursor/update_todos", json!({}));
    assert_eq!(t.sent.last().unwrap()["result"], json!({}));
}

#[test]
fn codex_gets_its_answers_in_its_own_shape() {
    let mut t = Talk::new("codex", Mode::Ask, None);
    t.say("Halo");
    CODEX.lines().take_while(|l| !l.contains("requestApproval")).for_each(|l| t.hear(l));
    let ask = |method: &str, p: Value| json!({"id": 40, "method": method, "params": p});
    let question = |secret: bool| {
        let options = json!([{"label": "Baim", "description": ""}, {"label": "Napi", "description": ""}]);
        json!({"questions": [
            {"id": "who", "header": "Tokoh", "question": "Siapa?", "options": options, "isOther": true, "isSecret": secret},
            {"id": "why", "header": "Alasan", "question": "Kenapa?", "options": null},
        ]})
    };
    t.hear(ask("item/tool/requestUserInput", question(false)));
    assert_eq!(t.reply(&[&["Rino"], &["lucu"]]), json!({"answers": {"who": {"answers": ["Rino"]}, "why": {"answers": ["lucu"]}}}));
    t.hear(ask("item/tool/requestUserInput", question(false)));
    assert_eq!(t.no(), json!({"answers": {}}));
    t.hear(ask("item/tool/requestUserInput", question(true)));
    assert!(t.session.asks.is_empty() && t.sent.last().unwrap()["result"] == json!({"answers": {}}), "a secret is not typed here");
    let server = json!({"mode": "form", "message": "Pakai alat ini?", "requestedSchema": {"type": "object", "properties": {}}});
    t.hear(ask("mcpServer/elicitation/request", server));
    let line = t.session.allow(0);
    assert_eq!(t.give(line), json!({"action": "accept", "content": {}}));
}

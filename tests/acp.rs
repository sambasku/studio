//! Agents with the Agent Client Protocol, read from recorded sessions of Hermes (tests/acp.jsonl) and OpenCode
//! (tests/acp-opencode.jsonl).
use serde_json::{Value, json};
use std::path::Path;
use studio::acp::{Acp, Out};
use studio::agent::{Item, Mode, Session, Sort, Start, Work, by_id, keep, told};
use studio::models::Pick;
use studio::text::tr;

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
        let acp = Acp::new(by_id(agent), &Start { root, mobile, ep: "27_acara", mode, pick: &pick, resume });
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
    let cmd = by_id("opencode").command("opencode".into(), &Start { root: Path::new("/content"), mobile: None, ep: "x", mode: Mode::Auto, pick: &Pick::default(), resume: None });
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

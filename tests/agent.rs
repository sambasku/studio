//! What the agent reports, read from a recorded session (tests/stream.jsonl).
use serde_json::Value;
use std::path::Path;
use studio::agent::{Item, Mark, Mode, Session, Sort, Work};

const STREAM: &str = include_str!("stream.jsonl");

fn json(line: Option<String>) -> Value {
    serde_json::from_str(&line.expect("an answer")).unwrap()
}

/// The recording up to and including the first line that holds `mark`, and the rest.
fn split_after(mark: &str) -> (&'static str, &'static str) {
    let at = STREAM.find(mark).unwrap();
    STREAM.split_at(at + STREAM[at..].find('\n').unwrap() + 1)
}

fn feed(s: &mut Session, lines: &str) {
    for line in lines.lines() {
        s.read(line);
    }
}

#[test]
fn every_step_is_shown_once_and_in_order() {
    let mut s = Session::default();
    s.say("Cari talok", "Cari talok");
    let (before, after) = split_after("\"ask-1\"");
    feed(&mut s, before);
    assert!(s.busy);
    assert_eq!((s.id.as_deref(), s.model.as_str()), (Some("session-1"), "claude-haiku-5-5"));
    assert_eq!(s.asks.len(), 1);
    assert_eq!(s.asks[0].tool.line(Path::new("/content")), ("Write".to_string(), "hasil.txt".to_string()));

    let yes = json(s.allow(0));
    assert_eq!((&yes["response"]["request_id"], &yes["response"]["response"]["behavior"]), (&"ask-1".into(), &"allow".into()));
    assert_eq!(yes["response"]["response"]["updatedInput"]["file_path"], "/content/hasil.txt");
    assert!(yes["response"]["response"]["updatedPermissions"].is_null());
    assert!(s.asks.is_empty());

    feed(&mut s, after);
    let shown: Vec<String> = s
        .items
        .iter()
        .map(|i| match i {
            Item::Handed(who) => format!("handed {who}"),
            Item::Asked(t) => format!("asked {t}"),
            Item::Thought { tokens, seconds, .. } => format!("thought {tokens} {}", seconds.is_some()),
            Item::Said(t) => format!("said {}", STREAM.contains(&format!("\"result\": {}}}", serde_json::to_string(t).unwrap()))),
            Item::Used(t) => format!("{:?} {:?}", t.sort(), t.work),
            Item::Ended { ok, seconds, .. } => format!("ended {ok} {seconds}"),
        })
        .collect();
    assert_eq!(shown, ["asked Cari talok", "Read Done", "Run Done", "thought 289 true", "Edit Done", "said true", "ended true 8"]);
    assert!(!s.busy);

    let Item::Used(write) = &s.items[4] else { panic!() };
    assert_eq!((write.sort(), write.changed()), (Sort::Edit, (1, 0)));
    let Item::Used(grep) = &s.items[2] else { panic!() };
    assert_eq!(grep.body()[0].0, Mark::Command);
    assert!(grep.body().iter().any(|(_, l)| l.contains("Gufron suka talok")));
}

#[test]
fn an_answer_goes_out_once() {
    let (before, _) = split_after("\"ask-1\"");
    let mut s = Session::default();
    feed(&mut s, before);
    let no = json(s.deny(0));
    assert_eq!(no["response"]["response"]["behavior"], "deny");
    assert!(s.deny(0).is_none(), "one answer is enough");
}

const QUESTION: &str = r#"{"type":"control_request","request_id":"q","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","tool_use_id":"t","input":{"questions":[{"question":"Siapa lawan bicaranya?","header":"Tokoh","options":[{"label":"Baim","description":"Bingung"},{"label":"Napi","description":""}]}]}}}"#;

#[test]
fn always_allow_leaves_a_question_open() {
    let (before, _) = split_after("\"ask-1\"");
    let mut s = Session::default();
    s.read(QUESTION);
    feed(&mut s, before);
    let lines = s.allow_all();
    assert_eq!(lines.len(), 1);
    assert_eq!(json(Some(lines[0].clone()))["response"]["request_id"], "ask-1");
    assert_eq!((s.asks.len(), s.asks[0].questions().len()), (1, 1));
}

#[test]
fn a_kept_session_reads_the_same_later() {
    let shown = |s: &Session| -> Vec<String> {
        let one = |i: &Item| match i {
            Item::Handed(who) => format!("handed {who}"),
            Item::Asked(t) => format!("asked {t}"),
            Item::Said(t) => format!("said {t}"),
            Item::Thought { text, .. } => format!("thought {text}"),
            Item::Used(t) => format!("used {} {} {:?}", t.name, t.output, t.work),
            Item::Ended { ok, stopped, seconds, why } => format!("ended {ok} {stopped} {seconds} {why}"),
        };
        s.items.iter().map(one).collect()
    };
    let mut live = Session::default();
    let mut lines = vec![studio::agent::told("Cari talok")];
    live.say("Cari talok", "a long prompt");
    feed(&mut live, STREAM);
    lines.extend(STREAM.lines().map(String::from));
    let kept: Vec<String> = lines.iter().filter_map(|l| studio::agent::keep(l)).collect();
    assert!(kept.len() < lines.len() && !kept.iter().any(|l| l.contains("signature") || l.contains("stream_event")));
    let again = Session::replay(&kept.join("\n"));
    assert_eq!(shown(&again), shown(&live));
    assert_eq!((again.id.is_some(), again.id, again.busy), (true, live.id, false));

    // closed in the middle of its work
    let half = kept.iter().position(|l| l.contains("tool_result")).unwrap();
    let cut = Session::replay(&kept[..half].join("\n"));
    let Some(Item::Ended { ok: false, stopped: true, why, .. }) = cut.items.last() else { panic!() };
    assert_eq!(why, studio::text::tr("agent.cut"));
    assert!(!cut.busy && cut.id.is_some(), "so the next message goes on with it");
}

#[test]
fn a_question_is_answered_with_the_chosen_options() {
    let mut s = Session::default();
    s.read(QUESTION);
    let q = s.asks[0].questions();
    assert_eq!((q[0].text.as_str(), q[0].options.len()), ("Siapa lawan bicaranya?", 2));
    let reply = json(s.reply(0, &[vec!["Napi".into()]]));
    assert_eq!(reply["response"]["response"]["updatedInput"]["answers"]["Siapa lawan bicaranya?"], "Napi");
}

#[test]
fn a_stop_and_a_crash_end_the_turn() {
    let (before, _) = split_after("\"ask-1\"");
    let mut s = Session::default();
    s.say("x", "x");
    feed(&mut s, before);
    assert!(s.stop().contains("interrupt"));
    s.read(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"duration_ms":2100}"#);
    assert!(matches!(s.items.last(), Some(Item::Ended { ok: false, stopped: true, seconds: 2, .. })));
    let Item::Used(t) = &s.items[s.items.len() - 2] else { panic!() };
    assert_eq!(t.work, Work::Failed, "a step that never finished does not stay busy");

    let mut s = Session::default();
    s.say("x", "x");
    s.read("Invalid API key · Please run /login");
    s.closed();
    let Some(Item::Ended { ok: false, stopped: false, why, .. }) = s.items.last() else { panic!() };
    assert!(why.contains("/login"));
    s.closed();
    assert_eq!(s.items.len(), 2, "a program that ends while idle is not an error");
}

#[test]
fn a_session_claude_forgot_starts_again() {
    let end = r#"{"type":"result","subtype":"error_during_execution","duration_ms":0,"is_error":true}"#;
    for lines in [["No conversation found with session ID: x", end], [end, "No conversation found with session ID: x"]] {
        let mut s = Session::default();
        s.id = Some("x".into());
        s.say("x", "x");
        lines.iter().for_each(|l| {
            s.read(l);
        });
        let Some(Item::Ended { ok: false, why, .. }) = s.items.last() else { panic!() };
        assert_eq!((why.as_str(), &s.id, s.items.len()), (studio::text::tr("agent.forgotten"), &None, 2));
    }
}

#[test]
fn claude_may_read_the_mobile_app_but_not_change_it() {
    let rules = |folder: &str| {
        let cmd = studio::agent::by_id("claude").command("claude".into(), &studio::agent::Start { root: Path::new("/c"), main: None, mobile: Some(Path::new(folder)), ep: "x", mode: Mode::Edits, pick: &Default::default(), resume: None });
        let at = cmd.args.iter().position(|a| a == "--settings").unwrap();
        let all: Value = serde_json::from_str(&cmd.args[at + 1]).unwrap();
        ["allow", "deny"].map(|k| all["permissions"][k][0].as_str().unwrap().to_string())
    };
    assert_eq!(rules("/a b/mobile"), ["Read(//a b/mobile/**)", "Edit(//a b/mobile/**)"]);
    assert_eq!(rules(r"C:\kerja\mobile"), ["Read(//c/kerja/mobile/**)", "Edit(//c/kerja/mobile/**)"]);
}

#[test]
fn a_request_nothing_can_show_gets_an_answer() {
    use studio::agent::no_answer;
    assert!(no_answer(QUESTION).is_none());
    let ask = |what: &str| format!(r#"{{"type":"control_request","request_id":"e","request":{{"subtype":"{what}"}}}}"#);
    assert_eq!(json(no_answer(&ask("elicitation")))["response"]["response"]["action"], "decline");
    assert_eq!(json(no_answer(&ask("other")))["response"]["subtype"], "error");
    // a file that only mentions it
    assert!(no_answer(r#"{"type":"user","request":{"subtype":"x"},"text":"control_request"}"#).is_none());
}

//! Codex has a protocol of its own, `codex app-server`. This turns it into the Agent Client Protocol and back, so
//! everything in `acp` holds for it too: who decides about permissions, the model, stopping and going on.
//!
//! Codex works in its own sandbox where it can read but not write, and asks for everything else. The answers to those
//! questions are what the mode in the app is about, so the sandbox is the same in every mode.
use serde_json::{Value, json};
use std::collections::HashMap;

/// Lines for Codex, and lines for `Acp` as another agent would have said them.
#[derive(Default)]
pub struct Both {
    pub agent: Vec<String>,
    pub app: Vec<String>,
}

impl Both {
    fn say(&mut self, method: &str, params: Value) {
        self.app.push(json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string());
    }

    fn request(&mut self, id: &Value, method: &str, params: Value) {
        self.app.push(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string());
    }

    fn answer(&mut self, id: &Value, result: Value) {
        self.app.push(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string());
    }

    fn refuse(&mut self, id: &Value, code: i64, message: &str) {
        self.app.push(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string());
    }

    fn update(&mut self, update: Value) {
        self.say("session/update", json!({"update": update}));
    }
}

/// What we asked Codex, with the number `Acp` gave the question it is about.
enum Call {
    Hello(Value),
    Account(Value),
    Models(Value),
    Thread(Value),
    Turn,
    Other,
}

#[derive(Default)]
pub struct Codex {
    calls: HashMap<u64, Call>,
    number: u64,
    models: Vec<Value>,
    thread: String,
    model: String,
    effort: Option<String>,
    /// the question that ends with the turn
    prompt: Option<Value>,
    turn: Option<String>,
    /// stopped before the turn had a name
    stop: bool,
    /// what it is working on, for the question about it
    items: HashMap<String, Value>,
    /// the forms that wait: questions of its own, or a form of another server that goes through as it is
    forms: HashMap<String, bool>,
    /// the last thing was a message, and the next one starts a new paragraph
    said: bool,
}

/// How `Acp` sees that nobody is signed in.
const SIGNED_OUT: i64 = -32000;
const FAILED: i64 = -32603;

/// Its questions as a form, with a field of its own for an answer that is none of the options.
fn questions(all: &Value) -> Value {
    let (mut fields, mut needed) = (serde_json::Map::new(), vec![]);
    for q in all.as_array().into_iter().flatten() {
        let key = q["id"].as_str().unwrap_or_default();
        let options = q["options"].as_array().map_or(&[][..], |o| o);
        let mut field = json!({"type": "string", "title": q["header"], "description": q["question"]});
        if !options.is_empty() {
            field["oneOf"] = options.iter().map(|o| json!({"const": o["label"], "title": o["label"], "description": o["description"]})).collect();
        }
        fields.insert(key.into(), field);
        needed.push(key);
        if !options.is_empty() && q["isOther"] == true {
            fields.insert(format!("{key}_custom"), json!({"type": "string"}));
        }
    }
    json!({"type": "object", "properties": fields, "required": needed})
}

fn answers(content: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for (key, value) in content.as_object().into_iter().flatten() {
        out.insert(key.strip_suffix("_custom").unwrap_or(key).into(), json!({"answers": [value]}));
    }
    out.into()
}

impl Codex {
    fn call(&mut self, what: Call, method: &str, params: Value, out: &mut Both) {
        self.number += 1;
        self.calls.insert(self.number, what);
        out.agent.push(json!({"id": self.number, "method": method, "params": params}).to_string());
    }

    // ------------------------------------------------------------ from the app

    /// One line `Acp` has for an agent.
    pub fn tell(&mut self, line: &str) -> Both {
        let mut out = Both::default();
        let o: Value = serde_json::from_str(line).unwrap_or_default();
        let (id, p) = (o["id"].clone(), &o["params"]);
        match o["method"].as_str() {
            Some("initialize") => self.call(Call::Hello(id), "initialize", json!({"clientInfo": p["clientInfo"]}), &mut out),
            // `initialize` has looked already
            Some("authenticate") => out.answer(&id, json!({})),
            Some(method @ ("session/new" | "session/resume")) => {
                // it asks before it leaves the sandbox, whatever its own settings say, and it asks the person
                let mut params = json!({"cwd": p["cwd"], "sandbox": "read-only", "approvalPolicy": "on-request", "approvalsReviewer": "user"});
                if method == "session/new" {
                    return self.with(Call::Thread(id), "thread/start", params, out);
                }
                params["threadId"] = p["sessionId"].clone();
                self.call(Call::Thread(id), "thread/resume", params, &mut out);
            }
            Some("session/set_config_option") => {
                let value = p["value"].as_str().unwrap_or_default().to_string();
                match p["configId"].as_str() {
                    Some("model") => {
                        self.model = value;
                        if self.effort.as_ref().is_some_and(|e| !self.efforts().contains(e)) {
                            self.effort = None;
                        }
                    }
                    _ => self.effort = Some(value),
                }
                out.answer(&id, json!({"configOptions": self.options()}));
            }
            Some("session/prompt") => {
                let mut params = json!({"threadId": self.thread, "input": p["prompt"], "model": self.model, "summary": "auto"});
                if let Some(effort) = &self.effort {
                    params["effort"] = effort.as_str().into();
                }
                (self.prompt, self.turn, self.stop, self.said) = (Some(id), None, false, false);
                self.call(Call::Turn, "turn/start", params, &mut out);
            }
            Some("session/cancel") => {
                self.stop = true;
                self.interrupt(&mut out);
            }
            Some(_) => {}
            None if self.forms.contains_key(&id.to_string()) => {
                let own = self.forms.remove(&id.to_string()) == Some(true);
                let result = if own { json!({"answers": answers(&o["result"]["content"])}) } else { o["result"].clone() };
                out.agent.push(json!({"id": id, "result": result}).to_string());
            }
            None => {
                let decision = o["result"]["outcome"]["optionId"].as_str().unwrap_or("cancel");
                out.agent.push(json!({"id": id, "result": {"decision": decision}}).to_string());
            }
        }
        out
    }

    fn with(&mut self, what: Call, method: &str, params: Value, mut out: Both) -> Both {
        self.call(what, method, params, &mut out);
        out
    }

    fn interrupt(&mut self, out: &mut Both) {
        if let (true, Some(turn)) = (self.stop, self.turn.clone()) {
            self.stop = false;
            self.call(Call::Other, "turn/interrupt", json!({"threadId": self.thread, "turnId": turn}), out);
        }
    }

    // ------------------------------------------------------------ from Codex

    /// One line of its output.
    pub fn read(&mut self, line: &str) -> Both {
        let mut out = Both::default();
        let o: Value = serde_json::from_str(line).unwrap_or_default();
        match (o["method"].as_str(), o.get("id")) {
            (Some(method), Some(id)) => self.asked(method, id, &o["params"], &mut out),
            (Some(method), None) => self.heard(method, &o["params"], &mut out),
            (None, Some(id)) => {
                let call = id.as_u64().and_then(|id| self.calls.remove(&id));
                self.answered(call.unwrap_or(Call::Other), &o, &mut out);
            }
            // what it complains about
            (None, None) => out.app.push(line.into()),
        }
        out
    }

    fn answered(&mut self, call: Call, o: &Value, out: &mut Both) {
        let (result, error) = (&o["result"], o.get("error"));
        let why = error.and_then(|e| e["message"].as_str()).unwrap_or_default();
        match (call, error.is_some()) {
            (Call::Hello(id), false) => {
                out.agent.push(json!({"method": "initialized"}).to_string());
                self.call(Call::Account(id), "account/read", json!({}), out);
            }
            (Call::Account(id), false) if result["account"].is_null() && result["requiresOpenaiAuth"] == true => {
                out.refuse(&id, SIGNED_OUT, "not signed in");
            }
            (Call::Account(id), false) => self.call(Call::Models(id), "model/list", json!({}), out),
            (Call::Models(id), failed) => {
                if failed {
                    log::warn!("Codex did not say its models: {why}");
                }
                let seen = |m: &&Value| m["hidden"] != true;
                self.models = result["data"].as_array().into_iter().flatten().filter(seen).cloned().collect();
                out.answer(&id, json!({"agentCapabilities": {"sessionCapabilities": {"resume": {}}}}));
            }
            (Call::Thread(id), false) => {
                self.thread = result["thread"]["id"].as_str().unwrap_or_default().into();
                self.model = result["model"].as_str().unwrap_or_default().into();
                self.effort = result["reasoningEffort"].as_str().map(String::from);
                out.answer(&id, json!({"sessionId": self.thread, "configOptions": self.options()}));
            }
            (Call::Hello(id) | Call::Account(id) | Call::Thread(id), true) => out.refuse(&id, FAILED, why),
            (Call::Turn, false) => self.begun(&result["turn"]["id"], out),
            (Call::Turn, true) => {
                if let Some(id) = self.prompt.take() {
                    out.refuse(&id, FAILED, why);
                }
            }
            (Call::Other, _) => {}
        }
    }

    fn begun(&mut self, turn: &Value, out: &mut Both) {
        if let (Some(id), Some(_)) = (turn.as_str(), &self.prompt) {
            self.turn = Some(id.into());
            self.interrupt(out);
        }
    }

    fn heard(&mut self, method: &str, p: &Value, out: &mut Both) {
        // helpers of its own work in threads of their own
        let ours = p["threadId"] == self.thread.as_str();
        let text = |kind: &str, text: &str| json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}});
        match method {
            "item/started" | "item/completed" => {
                let item = &p["item"];
                let new = method == "item/started";
                if new && ours && item["type"] == "agentMessage" && std::mem::replace(&mut self.said, true) {
                    out.update(text("agent_message_chunk", "\n\n"));
                }
                let Some(mut call) = tool(item) else { return };
                self.said = false;
                let id = item["id"].as_str().unwrap_or_default().to_string();
                call["sessionUpdate"] = if new { "tool_call" } else { "tool_call_update" }.into();
                match new {
                    true => drop(self.items.insert(id, call.clone())),
                    false => drop(self.items.remove(&id)),
                }
                if ours {
                    out.update(call);
                }
            }
            _ if !ours => {}
            "serverRequest/resolved" => {
                self.forms.remove(&p["requestId"].to_string());
                out.say("$/cancel_request", json!({"requestId": p["requestId"]}));
            }
            "turn/started" => self.begun(&p["turn"]["id"], out),
            "item/agentMessage/delta" => out.update(text("agent_message_chunk", p["delta"].as_str().unwrap_or_default())),
            "item/reasoning/summaryTextDelta" => {
                self.said = false;
                out.update(text("agent_thought_chunk", p["delta"].as_str().unwrap_or_default()));
            }
            "item/reasoning/summaryPartAdded" if p["summaryIndex"].as_u64() > Some(0) => {
                out.update(text("agent_thought_chunk", "\n\n"));
            }
            "turn/plan/updated" => {
                let one = |s: &Value| {
                    let status = if s["status"] == "inProgress" { "in_progress".into() } else { s["status"].clone() };
                    json!({"content": s["step"], "status": status})
                };
                let entries: Vec<Value> = p["plan"].as_array().into_iter().flatten().map(one).collect();
                out.update(json!({"sessionUpdate": "plan", "entries": entries}));
            }
            "turn/completed" => {
                self.items.clear();
                self.turn = None;
                let Some(id) = self.prompt.take() else { return };
                let error = &p["turn"]["error"];
                match p["turn"]["status"].as_str() {
                    Some("failed") if error["codexErrorInfo"] == "unauthorized" => out.refuse(&id, SIGNED_OUT, "not signed in"),
                    Some("failed") => out.refuse(&id, FAILED, error["message"].as_str().unwrap_or_default()),
                    Some("interrupted") => out.answer(&id, json!({"stopReason": "cancelled"})),
                    _ => out.answer(&id, json!({"stopReason": "end_turn"})),
                }
            }
            _ => {}
        }
    }

    fn asked(&mut self, method: &str, id: &Value, p: &Value, out: &mut Both) {
        let item = p["itemId"].as_str().unwrap_or_default();
        let mut call = self.items.get(item).cloned().unwrap_or_else(|| json!({"toolCallId": item, "kind": "other"}));
        match method {
            "item/commandExecution/requestApproval" => {
                call["kind"] = "execute".into();
                let host = p["networkApprovalContext"]["host"].as_str();
                let said = p["command"].as_str().map(bare).or(host.map(|h| format!("network: {h}")));
                if let Some(command) = said {
                    call["rawInput"]["command"] = command.into();
                }
                call["rawInput"]["description"] = p["reason"].clone();
            }
            // a file it has shown, and not a whole folder for the rest of the session
            "item/fileChange/requestApproval" if p["grantRoot"].is_null() && self.items.contains_key(item) => {}
            "item/fileChange/requestApproval" => {
                return out.agent.push(json!({"id": id, "result": {"decision": "decline"}}).to_string());
            }
            // more rights for a whole turn would skip the questions; without them it asks about each command
            "item/permissions/requestApproval" => {
                return out.agent.push(json!({"id": id, "result": {"permissions": {}, "scope": "turn"}}).to_string());
            }
            // a secret belongs in no window of ours
            "item/tool/requestUserInput" if p["questions"].as_array().into_iter().flatten().any(|q| q["isSecret"] == true) => {
                log::warn!("Codex asked for a secret, which is not given here");
                return out.agent.push(json!({"id": id, "result": {"answers": {}}}).to_string());
            }
            "item/tool/requestUserInput" => {
                self.forms.insert(id.to_string(), true);
                return out.request(id, "elicitation/create", json!({"mode": "form", "requestedSchema": questions(&p["questions"])}));
            }
            "mcpServer/elicitation/request" => {
                self.forms.insert(id.to_string(), false);
                return out.request(id, "elicitation/create", p.clone());
            }
            _ => {
                log::warn!("Codex asked for {method}, which is not supported");
                let error = json!({"code": -32601, "message": format!("{method} is not supported")});
                return out.agent.push(json!({"id": id, "error": error}).to_string());
            }
        }
        let options = json!([{"optionId": "accept", "kind": "allow_once"}, {"optionId": "decline", "kind": "reject_once"}]);
        let question = json!({"toolCall": call, "options": options});
        out.request(id, "session/request_permission", question);
    }

    // ------------------------------------------------------------ the model

    fn efforts(&self) -> Vec<String> {
        let model = self.models.iter().find(|m| m["model"] == self.model.as_str());
        let all = model.and_then(|m| m["supportedReasoningEfforts"].as_array());
        all.into_iter().flatten().filter_map(|e| e["reasoningEffort"].as_str().map(String::from)).collect()
    }

    fn options(&self) -> Value {
        let models: Vec<Value> =
            self.models.iter().map(|m| json!({"value": m["model"], "name": m["displayName"], "description": m["description"]})).collect();
        let efforts: Vec<Value> = self.efforts().into_iter().map(|e| json!({"value": e, "name": e})).collect();
        json!([
            {"id": "model", "category": "model", "currentValue": self.model, "options": models},
            {"id": "effort", "category": "thought_level", "currentValue": self.effort, "options": efforts},
        ])
    }
}

/// One of its steps the way the other agents tell it, or None for what is no step.
fn tool(item: &Value) -> Option<Value> {
    let status = match item["status"].as_str() {
        Some("inProgress") => "in_progress",
        Some("failed" | "declined") => "failed",
        _ => "completed",
    };
    let mut call = json!({"toolCallId": item["id"], "status": status});
    match item["type"].as_str()? {
        "commandExecution" => {
            call["kind"] = "execute".into();
            call["rawInput"] = json!({"command": bare(item["command"].as_str().unwrap_or_default())});
            call["rawOutput"] = json!({"output": item["aggregatedOutput"].as_str().unwrap_or_default()});
        }
        "fileChange" => {
            let changes = item["changes"].as_array().map_or(&[][..], |v| v);
            let gone = changes.iter().any(|c| c["kind"]["type"] == "delete");
            let first = changes.first().and_then(|c| c["path"].as_str()).unwrap_or_default();
            call["kind"] = if gone { "delete" } else { "edit" }.into();
            call["title"] = format!("{} {first}", if gone { "Delete" } else { "Edit" }).into();
            let places = changes.iter().flat_map(|c| [&c["path"], &c["kind"]["move_path"]]).filter(|p| p.is_string());
            call["locations"] = places.map(|p| json!({"path": p})).collect();
            call["content"] = changes.iter().flat_map(|c| diffs(c, changes.len() > 1)).collect();
        }
        "webSearch" => {
            call["kind"] = "fetch".into();
            call["rawInput"] = json!({"query": item["query"]});
        }
        "imageView" => {
            call["kind"] = "read".into();
            call["rawInput"] = json!({"path": item["path"]});
        }
        "mcpToolCall" => {
            let name = |k: &str| item[k].as_str().unwrap_or_default();
            call["title"] = format!("{} {}", name("server"), name("tool")).into();
            call["rawInput"] = item["arguments"].clone();
            call["rawOutput"] = if item["error"].is_null() { item["result"].clone() } else { item["error"].clone() };
        }
        _ => return None,
    }
    Some(call)
}

/// The command without the shell around it. One with quotes in it is left as it is, so nothing is shown that will
/// not run.
fn bare(command: &str) -> String {
    let inner = command.split_once(" -lc '").filter(|(shell, _)| !shell.contains(' ')).and_then(|(_, c)| c.strip_suffix('\''));
    inner.filter(|c| !c.contains('\'')).unwrap_or(command).into()
}

/// Every changed place of one file. `named` says which file it is, for a change of several.
fn diffs(change: &Value, named: bool) -> Vec<Value> {
    let (path, diff) = (change["path"].as_str().unwrap_or_default(), change["diff"].as_str().unwrap_or_default());
    let mut parts: Vec<(Vec<&str>, Vec<&str>)> = vec![];
    match change["kind"]["type"].as_str() {
        Some("add") => parts.push((vec![], diff.lines().collect())),
        Some("delete") => parts.push((diff.lines().collect(), vec![])),
        _ => {
            for line in diff.lines() {
                if line.starts_with("@@") {
                    parts.push((vec![], vec![]));
                    continue;
                }
                let Some((old, new)) = parts.last_mut() else { continue };
                match line.split_at_checked(1) {
                    Some(("-", rest)) => old.push(rest),
                    Some(("+", rest)) => new.push(rest),
                    Some((" ", rest)) => {
                        old.push(rest);
                        new.push(rest);
                    }
                    _ => {}
                }
            }
        }
    }
    let to = change["kind"]["move_path"].as_str();
    if parts.is_empty() {
        // only another name
        parts.push((vec![path], vec![to.unwrap_or(path)]));
    }
    let one = |(mut old, mut new): (Vec<&str>, Vec<&str>)| {
        if named {
            // `Acp` keeps three equal lines before a change, and this is one of them
            let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count().saturating_sub(2);
            old.drain(..same);
            new.drain(..same);
            old.insert(0, path);
            new.insert(0, path);
        }
        json!({"type": "diff", "path": path, "oldText": old.join("\n"), "newText": new.join("\n")})
    };
    parts.into_iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_shown_as_it_will_run() {
        assert_eq!(bare("/bin/zsh -lc 'cat notes.md'"), "cat notes.md");
        let quoted = r#"/bin/zsh -lc 'echo '"'"'a'"'"''"#;
        assert_eq!(bare(quoted), quoted);
        assert_eq!(bare("python -c 'x' -lc 'y'"), "python -c 'x' -lc 'y'");
    }

    #[test]
    fn every_file_of_a_change_is_named() {
        let update = |path: &str| json!({"path": path, "kind": {"type": "update", "move_path": "/c/baru.md"}, "diff": "@@ -1,2 +1,2 @@\n satu\n-dua\n+DUA\n@@ -9 +9 @@\n-x\n+y\n"});
        let item = json!({"type": "fileChange", "id": "i", "status": "inProgress", "changes": [update("/c/a.md"), {"path": "/c/b.md", "kind": {"type": "add"}, "diff": "isi\n"}]});
        let call = tool(&item).unwrap();
        let places: Vec<&str> = call["locations"].as_array().unwrap().iter().filter_map(|l| l["path"].as_str()).collect();
        assert_eq!(places, ["/c/a.md", "/c/baru.md", "/c/b.md"]);
        let texts: Vec<(&str, &str)> =
            call["content"].as_array().unwrap().iter().map(|d| (d["oldText"].as_str().unwrap(), d["newText"].as_str().unwrap())).collect();
        assert_eq!(texts, [("/c/a.md\nsatu\ndua", "/c/a.md\nsatu\nDUA"), ("/c/a.md\nx", "/c/a.md\ny"), ("/c/b.md", "/c/b.md\nisi")]);
    }
}

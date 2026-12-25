//! What an agent wants to know from the person. Every protocol asks in its own way: a form (OpenCode, Hermes, Codex) or
//! a list of questions (Cursor). Here they become the questions of Claude's AskUserQuestion, which is what the page
//! shows, and the answers go back in the shape they were asked for.
use crate::text::tr;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Number,
    Whole,
    One,
    Many,
}

struct Field {
    key: String,
    kind: Kind,
    /// where an answer goes that is none of the options
    other: Option<String>,
    header: String,
    text: String,
    /// what is shown, what it means to the agent, and more about it
    options: Vec<(String, Value, String)>,
    optional: bool,
}

pub struct Form {
    message: String,
    fields: Vec<Field>,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

impl Field {
    /// One property of a form; nothing when it is of a kind that has no place on the page.
    fn new(key: &str, p: &Value, optional: bool) -> Option<Self> {
        let many = p["type"] == "array";
        let from = if many { &p["items"] } else { p };
        let titled = from["oneOf"].as_array().or(from["anyOf"].as_array()).into_iter().flatten();
        let mut options: Vec<_> = titled
            .map(|o| (o["title"].as_str().or(o["const"].as_str()).unwrap_or_default().to_string(), o["const"].clone(), text(&o["description"])))
            .collect();
        for (i, v) in from["enum"].as_array().into_iter().flatten().enumerate() {
            let name = from["enumNames"][i].as_str().or(v.as_str()).unwrap_or_default();
            options.push((name.into(), v.clone(), String::new()));
        }
        let kind = match p["type"].as_str()? {
            "array" if !options.is_empty() => Kind::Many,
            "string" if !options.is_empty() => Kind::One,
            "string" => Kind::Text,
            "number" => Kind::Number,
            "integer" => Kind::Whole,
            "boolean" => {
                options = [("ask.yes", true), ("ask.no", false)].map(|(t, v)| (tr(t).into(), v.into(), String::new())).into();
                Kind::One
            }
            _ => return None,
        };
        let (header, about) = (text(&p["title"]), text(&p["description"]));
        let said = if about.is_empty() { header.clone() } else { about };
        Some(Self { key: key.into(), kind, other: None, header, text: said, options, optional })
    }
}

impl Form {
    /// A form of `elicitation/create`. Nothing when it needs something the page cannot ask for.
    pub fn of_schema(message: &str, schema: &Value) -> Option<Self> {
        let empty = Map::new();
        let all = schema["properties"].as_object().unwrap_or(&empty);
        let needed = |key: &str| schema["required"].as_array().is_some_and(|r| r.iter().any(|k| k == key));
        let mut fields: Vec<Field> = vec![];
        for (key, p) in all {
            // OpenCode puts the own answer to a question in a field after it
            let last = fields.last_mut().filter(|f| !f.options.is_empty() && *key == format!("{}_custom", f.key));
            if let Some(f) = last {
                f.other = Some(key.clone());
                continue;
            }
            match Field::new(key, p, !needed(key)) {
                Some(f) => fields.push(f),
                None if needed(key) => return None,
                None => {}
            }
        }
        if let [only] = &mut fields[..]
            && only.text.is_empty()
        {
            only.text = message.into();
        }
        fields.iter_mut().filter(|f| f.text.is_empty()).for_each(|f| f.text = f.key.clone());
        Some(Self { message: message.into(), fields })
    }

    /// The questions of `cursor/ask_question`.
    pub fn of_cursor(p: &Value) -> Self {
        let one = |q: &Value| Field {
            key: text(&q["id"]),
            kind: if q["allowMultiple"] == true { Kind::Many } else { Kind::One },
            other: None,
            header: String::new(),
            text: text(&q["prompt"]),
            options: q["options"].as_array().into_iter().flatten().map(|o| (text(&o["label"]), o["id"].clone(), String::new())).collect(),
            optional: false,
        };
        Self { message: text(&p["title"]), fields: p["questions"].as_array().into_iter().flatten().map(one).collect() }
    }

    /// Nothing to choose: it only wants a yes.
    pub fn is_confirm(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// It takes a form without any answer in it.
    pub fn can_be_empty(&self) -> bool {
        !self.fields.is_empty() && self.fields.iter().all(|f| f.optional)
    }

    /// The input of the AskUserQuestion that asks all of it.
    pub fn input(&self) -> Value {
        let one = |f: &Field| {
            let options: Vec<Value> = f.options.iter().map(|(label, _, about)| json!({"label": label, "description": about})).collect();
            json!({
                "question": f.text,
                "header": f.header,
                "options": options,
                "multiSelect": f.kind == Kind::Many,
                "own": f.options.is_empty() || f.other.is_some(),
                "number": matches!(f.kind, Kind::Number | Kind::Whole),
                "optional": f.optional,
            })
        };
        // `picked` asks for the answers as lists, in the order of the questions
        json!({"questions": self.fields.iter().map(one).collect::<Vec<_>>(), "picked": []})
    }

    /// What was picked for every field that has an answer: what it means to the agent, and what was typed instead.
    fn picks<'a>(&'a self, picked: &'a Value) -> impl Iterator<Item = (&'a Field, Vec<Value>, Option<String>)> {
        self.fields.iter().enumerate().filter_map(|(i, f)| {
            let (mut known, mut own) = (vec![], None);
            for p in picked[i].as_array().into_iter().flatten().filter_map(Value::as_str) {
                match f.options.iter().find(|(label, ..)| label == p) {
                    Some((_, value, _)) => known.push(value.clone()),
                    None => own = Some(p.to_string()),
                }
            }
            (!known.is_empty() || own.is_some()).then_some((f, known, own))
        })
    }

    /// The answers by the name of their field.
    pub fn content(&self, picked: &Value) -> Value {
        let mut out = Map::new();
        for (f, known, own) in self.picks(picked) {
            match f.kind {
                Kind::Many if !known.is_empty() => drop(out.insert(f.key.clone(), known.into())),
                Kind::One => known.into_iter().take(1).for_each(|v| drop(out.insert(f.key.clone(), v))),
                _ => {}
            }
            let Some(own) = own else { continue };
            let value = match f.kind {
                Kind::Whole => own.trim().parse::<f64>().map_or(Value::Null, |n| Value::from(n.round() as i64)),
                Kind::Number => own.trim().parse::<f64>().map_or(Value::Null, Value::from),
                _ => own.into(),
            };
            out.insert(f.other.clone().unwrap_or_else(|| f.key.clone()), value);
        }
        Value::Object(out)
    }

    /// The answers for Cursor, which knows only its options.
    pub fn chosen(&self, picked: &Value) -> Value {
        self.picks(picked).map(|(f, known, _)| json!({"questionId": f.key, "selectedOptionIds": known})).collect()
    }
}

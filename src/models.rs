//! Which model an agent uses and how hard it thinks. What there is to choose comes from the agent's own program.
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub value: String,
    pub name: String,
    pub about: String,
    /// how hard this one can think, when that differs between models
    efforts: Option<Vec<String>>,
}

/// What the person chose; nothing means what the agent's own settings say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Pick {
    pub fn read(o: &Value) -> Self {
        let text = |key: &str| o[key].as_str().map(String::from);
        Self { model: text("model"), effort: text("effort") }
    }

    pub fn write(&self) -> Value {
        json!({"model": self.model, "effort": self.effort})
    }
}

/// What an agent offers, and what it uses now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    pub models: Vec<Model>,
    efforts: Vec<String>,
    pub model: String,
    pub effort: String,
    /// what the agent calls these two settings, for one that has names for them
    pub(crate) ids: (Option<String>, Option<String>),
}

fn list(o: &Value) -> &[Value] {
    o.as_array().map_or(&[], Vec::as_slice)
}

fn text(o: &Value) -> String {
    o.as_str().unwrap_or_default().into()
}

impl Menu {
    /// Claude's answer to `agent::hello`.
    pub fn of_claude(o: &Value) -> Option<Self> {
        let models = &o["response"]["response"]["models"];
        let one = |m: &Value| Model {
            value: text(&m["value"]),
            name: text(&m["displayName"]),
            about: text(&m["description"]),
            efforts: Some(list(&m["supportedEffortLevels"]).iter().map(text).collect()),
        };
        let models: Vec<Model> = models.as_array()?.iter().map(one).collect();
        Some(Self { models, model: "default".into(), ..Self::default() })
    }

    /// What an agent with the Agent Client Protocol says about a session.
    pub fn of_session(result: &Value) -> Self {
        let options = list(&result["configOptions"]);
        let find = |id: &str, kind: &str| options.iter().find(|c| c["id"] == id).or_else(|| options.iter().find(|c| c["category"] == kind));
        // options can come in groups
        let flat = |c: &Value| -> Vec<Value> {
            list(&c["options"]).iter().flat_map(|o| if o["options"].is_array() { list(&o["options"]).to_vec() } else { vec![o.clone()] }).collect()
        };
        let (model, effort) = (find("model", "model"), find("effort", "thought_level"));
        let id = |c: Option<&Value>| c.and_then(|c| c["id"].as_str()).map(String::from);
        let models = match model {
            Some(c) => flat(c).iter().map(|o| named(&o["value"], o)).collect(),
            None => list(&result["models"]["availableModels"]).iter().map(|o| named(&o["modelId"], o)).collect(),
        };
        Self {
            models,
            efforts: effort.map(|c| flat(c).iter().map(|o| text(&o["value"])).collect()).unwrap_or_default(),
            model: text(model.map_or(&result["models"]["currentModelId"], |c| &c["currentValue"])),
            effort: effort.map(|c| text(&c["currentValue"])).unwrap_or_default(),
            ids: (id(model), id(effort)),
        }
    }

    pub fn find(&self, value: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.value == value)
    }

    /// How hard the chosen model can think; empty when that cannot be set.
    pub fn efforts(&self, pick: &Pick) -> &[String] {
        let model = self.find(pick.model.as_deref().unwrap_or(&self.model));
        model.and_then(|m| m.efforts.as_deref()).unwrap_or(&self.efforts)
    }
}

fn named(value: &Value, o: &Value) -> Model {
    let value = text(value);
    let name = o["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&value).to_string();
    Model { name, about: text(&o["description"]), efforts: None, value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_says_which_models_can_think_how_hard() {
        let models = json!([
            {"value": "default", "displayName": "Default", "description": "x", "supportedEffortLevels": ["low", "high"]},
            {"value": "small", "displayName": "Small", "description": "y"},
        ]);
        let menu = Menu::of_claude(&json!({"response": {"request_id": "hello", "response": {"models": models}}})).unwrap();
        assert_eq!(menu.efforts(&Pick::default()), ["low", "high"]);
        assert!(menu.efforts(&Pick { model: Some("small".into()), effort: None }).is_empty());
        assert_eq!(Menu::of_claude(&json!({"response": {}})), None);
    }

    #[test]
    fn the_others_say_it_with_a_session() {
        let options = json!([
            {"id": "model", "currentValue": "a/b", "options": [{"name": "A", "options": [{"value": "a/b", "name": "B"}]}, {"value": "c", "name": ""}]},
            {"id": "reasoning_effort", "category": "thought_level", "currentValue": "high", "options": [{"value": "low"}, {"value": "high"}]},
        ]);
        let menu = Menu::of_session(&json!({"configOptions": options}));
        let names: Vec<&str> = menu.models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!((names, menu.model.as_str(), menu.effort.as_str()), (vec!["B", "c"], "a/b", "high"));
        assert_eq!(menu.efforts(&Pick::default()), ["low", "high"]);
        let old = Menu::of_session(&json!({"models": {"currentModelId": "m", "availableModels": [{"modelId": "m", "name": "M"}]}}));
        assert_eq!((old.models[0].name.as_str(), old.model.as_str(), &old.ids), ("M", "m", &(None, None)));
    }
}

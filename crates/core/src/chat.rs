//! Chatting with an OpenAI-compatible endpoint, and the chats kept on this PC.
//!
//! Endpoints come from a `models.yml` of the kind omp reads: providers with a
//! base URL, a key, and models. Only the shape Smooth needs is read; keys stay
//! in that file, and Smooth remembers only which provider and model are the
//! default. Chats are plain JSON, like the to-dos and the stash.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One model of one provider.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub id: String,
    pub name: String,
    #[serde(rename = "contextWindow", default)]
    pub context_window: u32,
    #[serde(rename = "maxTokens", default)]
    pub max_tokens: u32,
}
impl Model {
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.id.clone()
        } else {
            self.name.clone()
        }
    }
}

/// One provider in `models.yml`. `api_key` is read from the file, never saved
/// in Smooth's own settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Provider {
    pub name: String,
    #[serde(rename = "baseUrl", default)]
    pub base_url: String,
    #[serde(rename = "apiKey", default)]
    pub api_key: String,
    #[serde(default)]
    pub auth: String,
    #[serde(default)]
    pub models: Vec<Model>,
}
impl Provider {
    /// The header value for this provider, if it takes one.
    pub fn bearer(&self) -> Option<&str> {
        (!self.api_key.is_empty() && self.auth != "none").then_some(self.api_key.as_str())
    }
    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }
    /// The chat endpoint, from the base URL as written.
    pub fn chat_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        if base.ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{base}/chat/completions")
        }
    }
}

/// Read the providers out of a `models.yml` text. Only the indented shape omp
/// writes is understood: `providers:`, then a provider per two-space key, its
/// `baseUrl`/`apiKey`/`auth`, and `- id:` model entries. Anything else —
/// unknown keys, other `api:` kinds — is skipped, never fatal.
pub fn parse_models(text: &str) -> Vec<Provider> {
    fn scalar(v: &str) -> String {
        let v = v.trim();
        v.trim_matches(|c| c == '"' || c == '\'').to_string()
    }
    let mut out: Vec<Provider> = Vec::new();
    let mut model: Option<Model> = None;
    let finish_model = |out: &mut Vec<Provider>, model: &mut Option<Model>| {
        if let Some(m) = model.take() {
            if let Some(p) = out.last_mut() {
                if !m.id.is_empty() {
                    p.models.push(m);
                }
            }
        }
    };
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let s = line.trim();
        if indent == 2 && s.ends_with(':') && !s.starts_with("- ") {
            // A provider name, written as `name:`.
            finish_model(&mut out, &mut model);
            out.push(Provider { name: scalar(&s[..s.len() - 1]), ..Default::default() });
            continue;
        }
        let item = s.starts_with("- ");
        let body = s.strip_prefix("- ").unwrap_or(s);
        let Some((k, v)) = body.split_once(':') else { continue };
        let (k, v) = (k.trim(), scalar(v));
        if item {
            if k == "id" {
                model = Some(Model { id: v, ..Default::default() });
            }
            continue;
        }
        match k {
            "baseUrl" => {
                if let Some(p) = out.last_mut() {
                    p.base_url = v;
                }
            }
            "apiKey" => {
                if let Some(p) = out.last_mut() {
                    p.api_key = v;
                }
            }
            "auth" => {
                if let Some(p) = out.last_mut() {
                    p.auth = v;
                }
            }
            "api" => {
                // Only completions are spoken; mark other kinds by dropping the provider.
                if v != "openai-completions" {
                    if let Some(p) = out.last_mut() {
                        p.base_url.clear();
                    }
                }
            }
            "name" => {
                if let Some(m) = &mut model {
                    m.name = v;
                }
            }
            "contextWindow" => {
                if let Some(m) = &mut model {
                    m.context_window = v.parse().unwrap_or(0);
                }
            }
            "maxTokens" => {
                if let Some(m) = &mut model {
                    m.max_tokens = v.parse().unwrap_or(0);
                }
            }
            _ => {}
        }
    }
    finish_model(&mut out, &mut model);
    out.retain(|p| !p.base_url.is_empty() && !p.models.is_empty());
    out
}

/// The provider and model the settings name, if the file still has them.
pub fn chosen<'a>(providers: &'a [Provider], provider: &str, model: &str) -> Option<&'a Provider> {
    providers.iter().find(|p| p.name == provider && p.model(model).is_some())
}

/// One message in a chat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Message {
    /// `user` or `assistant`.
    pub role: String,
    pub text: String,
    /// Unix seconds, when it was written.
    pub at: i64,
}

/// One conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub id: u64,
    pub title: String,
    pub provider: String,
    pub model: String,
    pub updated: i64,
    pub messages: Vec<Message>,
}
impl Chat {
    pub fn new(id: u64, provider: &str, model: &str, now: i64) -> Self {
        Self { id, title: Self::tr_title(), provider: provider.into(), model: model.into(), updated: now, messages: vec![] }
    }
    /// The first words, until the first message names it properly.
    fn tr_title() -> String {
        "New chat".into()
    }
    /// The title follows the first user message.
    pub fn title_from_first(&mut self) {
        if self.title == "New chat" {
            if let Some(first) = self.messages.iter().find(|m| m.role == "user") {
                let t: String = first.text.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
                self.title = t;
            }
        }
    }
}

/// All kept chats, newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chats {
    pub list: Vec<Chat>,
}
impl Chats {
    pub fn get(&self, id: u64) -> Option<&Chat> {
        self.list.iter().find(|c| c.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Chat> {
        self.list.iter_mut().find(|c| c.id == id)
    }
    #[allow(clippy::new_ret_no_self)]
    /// A new chat at the head of the list; ids never repeat in one list.
    pub fn new(&mut self, provider: &str, model: &str, now: i64) -> u64 {
        let id = self.list.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.list.insert(0, Chat::new(id, provider, model, now));
        id
    }
    /// Keep the list honest: newest first, at most a hundred, a chat at most
    /// two hundred messages.
    pub fn tidy(&mut self) {
        self.list.sort_by_key(|c| std::cmp::Reverse(c.updated));
        self.list.truncate(100);
        for c in &mut self.list {
            let skip = c.messages.len().saturating_sub(200);
            if skip > 0 {
                c.messages.drain(..skip);
            }
        }
    }
}

/// The body of one `chat/completions` request. The history is sent as the
/// model saw it, system prompt first when there is one.
pub fn request_body(model: &str, system: &str, history: &[Message], max_tokens: u32) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    if !system.trim().is_empty() {
        messages.push(json!({ "role": "system", "content": system.trim() }));
    }
    for m in history {
        if m.role == "user" || m.role == "assistant" {
            messages.push(json!({ "role": m.role, "content": m.text }));
        }
    }
    let mut body = json!({ "model": model, "messages": messages });
    if max_tokens > 0 {
        body["max_tokens"] = json!(max_tokens);
    }
    body
}
/// The reply text of one `chat/completions` response, or what went wrong in
/// words, so the panel can show it instead of an empty bubble. Servers vary:
/// `content` may be a string or a list of parts, thinking models may keep
/// the answer in `reasoning_content`, and some still answer `text`.
pub fn reply(json_text: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(json_text).map_err(|_| "The answer was not proper JSON".to_string())?;
    if let Some(m) = v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()).filter(|m| !m.trim().is_empty()) {
        return Err(m.to_string());
    }
    if let Some(m) = v.get("error").and_then(|e| e.as_str()).filter(|m| !m.trim().is_empty()) {
        return Err(m.to_string());
    }
    let choice = v.get("choices").and_then(|c| c.get(0));
    let message = choice.and_then(|c| c.get("message")).or_else(|| choice.and_then(|c| c.get("delta")));
    for key in ["content", "reasoning_content", "reasoning"] {
        if let Some(t) = message.and_then(|m| m.get(key)).and_then(text_of) {
            if !t.trim().is_empty() {
                return Ok(t);
            }
        }
    }
    if let Some(t) = choice.and_then(|c| c.get("text")).and_then(|t| t.as_str()).filter(|t| !t.trim().is_empty()) {
        return Ok(t.to_string());
    }
    Err(format!("The answer had nothing in it — got: {}", snippet(json_text)))
}

/// A string, or a list of `{"text": …}` parts, as one text.
fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let joined: String = parts.iter().filter_map(|p| p.get("text").and_then(|t| t.as_str())).collect();
            (!joined.is_empty()).then_some(joined)
        }
        _ => None,
    }
}

/// The first part of a response, on one line, for an error message.
fn snippet(s: &str) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(160).collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
providers:
  obey-lb:
    baseUrl: http://192.168.10.31:8090/v1
    api: openai-completions
    auth: apiKey
    apiKey: vk_secret
    models:
      - id: strata
        name: obey/strata-lb
        contextWindow: 130192
        maxTokens: 132048
        input:
          - text
          - image
  lm-studio:
    baseUrl: http://192.168.10.196:1234/v1
    api: openai-completions
    auth: none
    models:
      - id: Qwen3.8-27b
        name: Qwen 3.8 - 27B
        contextWindow: 110192
        maxTokens: 102048
"#;

    #[test]
    fn parses_providers_and_models() {
        let ps = parse_models(SAMPLE);
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].name, "obey-lb");
        assert_eq!(ps[0].bearer(), Some("vk_secret"));
        assert_eq!(ps[0].chat_url(), "http://192.168.10.31:8090/v1/chat/completions");
        assert_eq!(ps[0].models[0].label(), "obey/strata-lb");
        assert_eq!(ps[0].models[0].context_window, 130192);
        assert_eq!(ps[1].bearer(), None);
        assert!(chosen(&ps, "obey-lb", "strata").is_some());
        assert!(chosen(&ps, "obey-lb", "nope").is_none());
    }

    #[test]
    fn request_and_reply_round_trip() {
        let history = vec![Message { role: "user".into(), text: "hi".into(), at: 1 }, Message { role: "assistant".into(), text: "hello".into(), at: 2 }];
        let body = request_body("strata", "Be brief.", &history, 512);
        assert_eq!(body["model"], "strata");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][2]["content"], "hello");
        assert_eq!(body["max_tokens"], 512);
        assert_eq!(reply(r#"{"choices":[{"message":{"role":"assistant","content":"sure"}}]}"#).unwrap(), "sure");
        assert!(reply(r#"{"error":{"message":"no such model"}}"#).is_err());
        assert!(reply("not json").is_err());
    }
    #[test]
    fn reply_reads_the_shapes_servers_send() {
        // Parts instead of one string.
        assert_eq!(reply(r#"{"choices":[{"message":{"content":[{"type":"text","text":"par"},{"type":"text","text":"tial"}]}}]}"#).unwrap(), "partial");
        // A thinking model that spent its tokens on reasoning.
        assert_eq!(reply(r#"{"choices":[{"message":{"content":"","reasoning_content":"I am Strata."}}]}"#).unwrap(), "I am Strata.");
        // Legacy completions shape, and a streamed delta.
        assert_eq!(reply(r#"{"choices":[{"text":"plain"}]}"#).unwrap(), "plain");
        assert_eq!(reply(r#"{"choices":[{"delta":{"content":"delta text"}}]}"#).unwrap(), "delta text");
        // A server error in a 200, and nothing at all to show.
        assert_eq!(reply(r#"{"error":{"message":"No available providers for model"}}"#).unwrap_err(), "No available providers for model");
        assert!(reply(r#"{"choices":[{"message":{"content":""}}]}"#).unwrap_err().contains("nothing in it"));
    }

    #[test]
    fn chats_keep_newest_first_and_titles() {
        let mut chats = Chats::default();
        let a = chats.new("p", "m", 10);
        let b = chats.new("p", "m", 20);
        assert_eq!(chats.list[0].id, b);
        let c = chats.get_mut(a).unwrap();
        c.messages.push(Message { role: "user".into(), text: "What is the weather today".into(), at: 11 });
        c.title_from_first();
        assert_eq!(c.title, "What is the weather today");
        chats.tidy();
        assert_eq!(chats.list[0].id, b);
    }
}

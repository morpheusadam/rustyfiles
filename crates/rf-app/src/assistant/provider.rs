//! Talking to the model: the request each service wants, the answer read back into one shape, and the HTTP call itself. The
//! request building and the answer reading are plain functions of JSON, so they are tested without a network.

use serde_json::{Value, json};

use super::config::{Config, Provider};
use super::tools::Decl;

/// One function the model asked for. `id` is the service's own (OpenAI) or made here (Gemini has none).
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// What the model said in one answer.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    /// Gemini's own `parts` of the answer, sent back as they came: its newer models want their "thought signature" returned
    /// together with the function call, and rebuilding the parts from `text` and `calls` would drop it.
    pub raw_parts: Option<Vec<Value>>,
}

/// The conversation as both services take it.
#[derive(Clone, Debug)]
pub enum Turn {
    User(String),
    Model(Reply),
    /// The answers to the calls of the turn before: (call, result text).
    Tool(Vec<(Call, String)>),
}

pub const SYSTEM: &str = "You are the Windows assistant inside Rufy, a file manager with a dock and a top bar. You change PC and Rufy settings only by calling the given functions; you cannot run anything else. Every change is shown to the user for approval first, so call the function straight away instead of asking again. Use read-only functions to look before you change. Answer in the user's language, in one or two short sentences.";

// ------------------------------------------------------------------ requests

pub fn gemini_url(base: &str, model: &str) -> String {
    format!("{}/v1beta/models/{}:generateContent", base.trim_end_matches('/'), model.trim())
}

pub fn openai_url(base: &str) -> String {
    format!("{}/chat/completions", base.trim_end_matches('/'))
}

pub fn gemini_request(turns: &[Turn], tools: &[Decl]) -> Value {
    let mut contents = Vec::new();
    for t in turns {
        match t {
            Turn::User(text) => contents.push(json!({"role": "user", "parts": [{"text": text}]})),
            Turn::Model(r) => {
                let parts = match &r.raw_parts {
                    Some(p) => p.clone(),
                    None => {
                        let mut p = Vec::new();
                        if !r.text.is_empty() {
                            p.push(json!({"text": r.text}));
                        }
                        for c in &r.calls {
                            p.push(json!({"functionCall": {"name": c.name, "args": c.args}}));
                        }
                        p
                    }
                };
                contents.push(json!({"role": "model", "parts": parts}));
            }
            Turn::Tool(results) => {
                let parts: Vec<Value> = results.iter().map(|(c, r)| json!({"functionResponse": {"name": c.name, "response": {"result": r}}})).collect();
                contents.push(json!({"role": "user", "parts": parts}));
            }
        }
    }
    let decls: Vec<Value> = tools.iter().map(|d| json!({"name": d.name, "description": d.description, "parameters": d.parameters()})).collect();
    json!({
        "systemInstruction": {"parts": [{"text": SYSTEM}]},
        "contents": contents,
        "tools": [{"functionDeclarations": decls}],
    })
}

pub fn openai_request(model: &str, turns: &[Turn], tools: &[Decl]) -> Value {
    let mut messages = vec![json!({"role": "system", "content": SYSTEM})];
    for t in turns {
        match t {
            Turn::User(text) => messages.push(json!({"role": "user", "content": text})),
            Turn::Model(r) => {
                let mut m = json!({"role": "assistant", "content": if r.text.is_empty() { Value::Null } else { json!(r.text) }});
                if !r.calls.is_empty() {
                    let calls: Vec<Value> = r.calls.iter().map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args.to_string()}})).collect();
                    m["tool_calls"] = json!(calls);
                }
                messages.push(m);
            }
            Turn::Tool(results) => {
                for (c, r) in results {
                    messages.push(json!({"role": "tool", "tool_call_id": c.id, "content": r}));
                }
            }
        }
    }
    let decls: Vec<Value> = tools.iter().map(|d| json!({"type": "function", "function": {"name": d.name, "description": d.description, "parameters": d.parameters()}})).collect();
    json!({"model": model.trim(), "messages": messages, "tools": decls})
}

// ------------------------------------------------------------------ answers

/// The service's own error text out of a failed answer, short.
fn error_text(v: &Value) -> Option<String> {
    let e = v.get("error")?;
    let msg = e.get("message").and_then(Value::as_str).or_else(|| e.as_str())?;
    Some(msg.chars().take(300).collect())
}

pub fn parse_gemini(v: &Value) -> Result<Reply, String> {
    if let Some(e) = error_text(v) {
        return Err(e);
    }
    let Some(parts) = v.pointer("/candidates/0/content/parts").and_then(Value::as_array) else {
        let why = v.pointer("/promptFeedback/blockReason").and_then(Value::as_str).or_else(|| v.pointer("/candidates/0/finishReason").and_then(Value::as_str));
        return Err(format!("no answer ({})", why.unwrap_or("empty")));
    };
    let mut r = Reply { raw_parts: Some(parts.clone()), ..Reply::default() };
    for p in parts {
        // (a "thought" part is the model thinking aloud, not an answer)
        if p.get("thought").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some(t) = p.get("text").and_then(Value::as_str) {
            r.text.push_str(t);
        }
        if let Some(f) = p.get("functionCall")
            && let Some(name) = f.get("name").and_then(Value::as_str)
        {
            r.calls.push(Call { id: format!("call_{}", r.calls.len()), name: name.to_string(), args: f.get("args").cloned().unwrap_or_else(|| json!({})) });
        }
    }
    Ok(r)
}

pub fn parse_openai(v: &Value) -> Result<Reply, String> {
    if let Some(e) = error_text(v) {
        return Err(e);
    }
    let Some(m) = v.pointer("/choices/0/message") else { return Err("no answer (empty)".into()) };
    let mut r = Reply { text: m.get("content").and_then(Value::as_str).unwrap_or("").to_string(), ..Reply::default() };
    if let Some(calls) = m.get("tool_calls").and_then(Value::as_array) {
        for (i, c) in calls.iter().enumerate() {
            let Some(name) = c.pointer("/function/name").and_then(Value::as_str) else { continue };
            // (the arguments come as a string holding JSON; a model that sends none, or rubbish, gets an empty object)
            let args = c.pointer("/function/arguments").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
            let id = c.get("id").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("call_{i}"));
            r.calls.push(Call { id, name: name.to_string(), args });
        }
    }
    Ok(r)
}

// ------------------------------------------------------------------ the call

/// Sends the conversation and reads the answer. Blocks: call it from a background executor, never from the UI thread.
pub fn ask(cfg: &Config, key: &str, turns: &[Turn], tools: &[Decl]) -> Result<Reply, String> {
    if !super::config::base_is_safe(cfg.base()) {
        return Err("the address must be https (or this PC)".into());
    }
    let (url, body) = match cfg.provider {
        Provider::Gemini => (gemini_url(cfg.base(), cfg.model()), gemini_request(turns, tools)),
        Provider::OpenAi => (openai_url(cfg.base()), openai_request(cfg.model(), turns, tools)),
    };
    // the app's own agent: its proxy handling (ALL_PROXY / HTTPS_PROXY, else Windows' proxy) and its certificate store
    let agent = crate::addons::agent_with(std::time::Duration::from_secs(90));
    let req = agent.post(&url).content_type("application/json");
    let req = match cfg.provider {
        Provider::Gemini => req.header("x-goog-api-key", key),
        Provider::OpenAi => req.header("Authorization", format!("Bearer {key}")),
    };
    let mut resp = req.send(body.to_string().as_bytes()).map_err(|e| format!("network: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| format!("network: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|_| format!("HTTP {status}: not JSON"))?;
    if status >= 400 {
        return Err(error_text(&v).map(|m| format!("HTTP {status}: {m}")).unwrap_or_else(|| format!("HTTP {status}")));
    }
    match cfg.provider {
        Provider::Gemini => parse_gemini(&v),
        Provider::OpenAi => parse_openai(&v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str) -> Call {
        Call { id: "c1".into(), name: name.into(), args: json!({"percent": 30}) }
    }

    #[test]
    fn urls() {
        assert_eq!(gemini_url("https://generativelanguage.googleapis.com/", " gemini-2.5-flash "), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent");
        assert_eq!(openai_url("https://api.deepseek.com/v1/"), "https://api.deepseek.com/v1/chat/completions");
    }

    #[test]
    fn gemini_request_shape() {
        let turns = vec![
            Turn::User("volume 30".into()),
            Turn::Model(Reply { calls: vec![call("set_volume")], ..Reply::default() }),
            Turn::Tool(vec![(call("set_volume"), "ok".into())]),
        ];
        let r = gemini_request(&turns, &super::super::tools::declarations());
        assert_eq!(r["contents"][0]["role"], "user");
        assert_eq!(r["contents"][1]["role"], "model");
        assert_eq!(r["contents"][1]["parts"][0]["functionCall"]["name"], "set_volume");
        assert_eq!(r["contents"][2]["parts"][0]["functionResponse"]["response"]["result"], "ok");
        assert!(r["tools"][0]["functionDeclarations"].as_array().unwrap().len() > 5);
        assert!(r["systemInstruction"]["parts"][0]["text"].is_string());
    }

    #[test]
    fn gemini_keeps_its_own_parts_for_the_next_turn() {
        let raw = vec![json!({"functionCall": {"name": "set_dnd", "args": {"on": true}}, "thoughtSignature": "sig"})];
        let turns = vec![Turn::Model(Reply { raw_parts: Some(raw.clone()), ..Reply::default() })];
        assert_eq!(gemini_request(&turns, &[])["contents"][0]["parts"], json!(raw));
    }

    #[test]
    fn openai_request_shape() {
        let turns = vec![
            Turn::User("hi".into()),
            Turn::Model(Reply { calls: vec![call("set_volume")], ..Reply::default() }),
            Turn::Tool(vec![(call("set_volume"), "ok".into())]),
        ];
        let r = openai_request("m", &turns, &super::super::tools::declarations());
        let m = r["messages"].as_array().unwrap();
        assert_eq!(m[0]["role"], "system");
        assert_eq!(m[2]["tool_calls"][0]["function"]["name"], "set_volume");
        // the arguments travel as a string, as OpenAI wants them
        assert!(m[2]["tool_calls"][0]["function"]["arguments"].is_string());
        assert_eq!(m[3]["role"], "tool");
        assert_eq!(m[3]["tool_call_id"], "c1");
        assert_eq!(r["tools"][0]["type"], "function");
    }

    #[test]
    fn parses_gemini_text_and_calls() {
        let v = json!({"candidates": [{"content": {"parts": [
            {"text": "thinking", "thought": true},
            {"text": "Done."},
            {"functionCall": {"name": "set_volume", "args": {"percent": 40}}}
        ]}}]});
        let r = parse_gemini(&v).unwrap();
        assert_eq!(r.text, "Done.");
        assert_eq!(r.calls.len(), 1);
        assert_eq!(r.calls[0].name, "set_volume");
        assert_eq!(r.calls[0].args["percent"], 40);
        assert_eq!(r.raw_parts.unwrap().len(), 3);
    }

    #[test]
    fn parses_gemini_errors_and_blocks() {
        assert_eq!(parse_gemini(&json!({"error": {"message": "API key not valid"}})).unwrap_err(), "API key not valid");
        assert!(parse_gemini(&json!({"promptFeedback": {"blockReason": "SAFETY"}})).unwrap_err().contains("SAFETY"));
    }

    #[test]
    fn parses_openai_calls_with_string_arguments() {
        let v = json!({"choices": [{"message": {"content": null, "tool_calls": [
            {"id": "abc", "type": "function", "function": {"name": "set_dnd", "arguments": "{\"on\": true}"}},
            {"id": "def", "type": "function", "function": {"name": "open_settings_page", "arguments": "not json"}}
        ]}}]});
        let r = parse_openai(&v).unwrap();
        assert_eq!(r.text, "");
        assert_eq!(r.calls[0], Call { id: "abc".into(), name: "set_dnd".into(), args: json!({"on": true}) });
        assert_eq!(r.calls[1].args, json!({}));
        assert!(parse_openai(&json!({"error": {"message": "bad"}})).is_err());
        assert!(parse_openai(&json!({})).is_err());
    }
}

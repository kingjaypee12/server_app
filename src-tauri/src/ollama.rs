//! Talks to the local Ollama server over its HTTP API (list, pull and delete models).
//!
//! This goes through Rust rather than the webview because Ollama rejects browser requests from
//! unknown origins, and because the pull stream is easier to forward as Tauri channel events.

use crate::{config_gen::OLLAMA_PORT, services::port_accepts};
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::ipc::Channel;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum OllamaError {
    #[error("Ollama is not running. Start it from the Services page first")]
    NotRunning,
    #[error("invalid model name: use letters, numbers and . _ : / - (max 128)")]
    InvalidName,
    #[error("Ollama said: {0}")]
    Api(String),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
}

impl Serialize for OllamaError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct ModelInfo {
    pub name: String,
    pub size: u64,
    /// RFC 3339 timestamp from Ollama, shown as-is.
    pub modified: String,
    pub parameters: String,
    pub quantization: String,
}

/// Progress of a pull: Ollama reports a status text and, while downloading a layer, bytes done/total.
#[derive(Debug, Clone, Serialize)]
pub struct PullProgress {
    pub status: String,
    pub completed: Option<u64>,
    pub total: Option<u64>,
}

fn base() -> String {
    format!("http://127.0.0.1:{OLLAMA_PORT}")
}

/// A client that never goes through a system proxy (this is always localhost).
fn client() -> Result<reqwest::Client, OllamaError> {
    Ok(reqwest::Client::builder().no_proxy().build()?)
}

fn ensure_running() -> Result<(), OllamaError> {
    if port_accepts(OLLAMA_PORT) { Ok(()) } else { Err(OllamaError::NotRunning) }
}

/// `llama3.2:3b`, `library/phi4`, `hf.co/user/model:Q4_K_M` ... no spaces, quotes or control characters.
pub fn is_valid_model(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'))
}

pub async fn list() -> Result<Vec<ModelInfo>, OllamaError> {
    ensure_running()?;
    let body = client()?.get(format!("{}/api/tags", base())).send().await?.error_for_status()?.text().await?;
    let v: Value = serde_json::from_str(&body).map_err(|e| OllamaError::Api(e.to_string()))?;
    let text = |m: &Value, path: &[&str]| {
        path.iter().try_fold(m, |acc, k| acc.get(*k)).and_then(Value::as_str).unwrap_or("").to_string()
    };
    let mut models: Vec<ModelInfo> = v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| ModelInfo {
                    name: text(m, &["name"]),
                    size: m["size"].as_u64().unwrap_or(0),
                    modified: text(m, &["modified_at"]),
                    parameters: text(m, &["details", "parameter_size"]),
                    quantization: text(m, &["details", "quantization_level"]),
                })
                .collect()
        })
        .unwrap_or_default();
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}

/// Download a model, forwarding Ollama's progress lines. Returns when the pull has finished.
pub async fn pull(name: &str, on_event: &Channel<PullProgress>) -> Result<(), OllamaError> {
    if !is_valid_model(name) {
        return Err(OllamaError::InvalidName);
    }
    ensure_running()?;
    let response = client()?
        .post(format!("{}/api/pull", base()))
        .header("content-type", "application/json")
        .body(json!({ "model": name, "stream": true }).to_string())
        .send()
        .await?;
    if !response.status().is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(OllamaError::Api(error_text(&text)));
    }

    // The reply is one JSON object per line; chunks may split a line, so buffer until a newline.
    let mut stream = response.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        buf.push_str(&String::from_utf8_lossy(&chunk?));
        while let Some(i) = buf.find('\n') {
            let line: String = buf.drain(..=i).collect();
            handle_line(line.trim(), on_event)?;
        }
    }
    handle_line(buf.trim(), on_event)
}

fn handle_line(line: &str, on_event: &Channel<PullProgress>) -> Result<(), OllamaError> {
    if line.is_empty() {
        return Ok(());
    }
    let Ok(v) = serde_json::from_str::<Value>(line) else { return Ok(()) };
    if let Some(err) = v["error"].as_str() {
        return Err(OllamaError::Api(err.to_string()));
    }
    let _ = on_event.send(PullProgress {
        status: v["status"].as_str().unwrap_or("").to_string(),
        completed: v["completed"].as_u64(),
        total: v["total"].as_u64(),
    });
    Ok(())
}

/// Pull `{"error":"..."}` out of an error body, or fall back to the raw text.
fn error_text(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from))
        .unwrap_or_else(|| body.trim().to_string())
}

pub async fn delete(name: &str) -> Result<(), OllamaError> {
    if !is_valid_model(name) {
        return Err(OllamaError::InvalidName);
    }
    ensure_running()?;
    let response = client()?
        .delete(format!("{}/api/delete", base()))
        .header("content-type", "application/json")
        .body(json!({ "model": name }).to_string())
        .send()
        .await?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(OllamaError::Api(error_text(&response.text().await.unwrap_or_default())))
    }
}

/// A tool the model asked to call.
#[derive(Debug, Clone, Serialize)]
pub struct ToolCall {
    pub name: String,
    pub arguments: Value,
}

/// A model reply: text, and/or tool calls it wants answered before it continues.
#[derive(Debug)]
pub struct Reply {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
}

/// POST /api/chat and return the reply. `messages` are raw JSON so tool calls and tool results can be
/// passed back as Ollama expects. Local models can be slow, so allow a few minutes.
pub async fn chat_raw(model: &str, messages: &[Value], tools: Option<&Value>) -> Result<Reply, OllamaError> {
    if !is_valid_model(model) {
        return Err(OllamaError::InvalidName);
    }
    ensure_running()?;
    let http = reqwest::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(300)).build()?;
    let mut body = json!({ "model": model, "messages": messages, "stream": false, "options": { "temperature": 0.2 } });
    if let Some(t) = tools {
        body["tools"] = t.clone();
    }
    let response = http
        .post(format!("{}/api/chat", base()))
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await?;
    let ok = response.status().is_success();
    let text = response.text().await?;
    if !ok {
        return Err(OllamaError::Api(error_text(&text)));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| OllamaError::Api(e.to_string()))?;
    if let Some(err) = v["error"].as_str() {
        return Err(OllamaError::Api(err.to_string()));
    }
    let tool_calls = v["message"]["tool_calls"]
        .as_array()
        .map(|calls| {
            calls
                .iter()
                .filter_map(|c| {
                    Some(ToolCall { name: c["function"]["name"].as_str()?.to_string(), arguments: c["function"]["arguments"].clone() })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Reply { content: v["message"]["content"].as_str().unwrap_or("").to_string(), tool_calls })
}

/// One message of a chat. `role` is "system", "user" or "assistant".
#[derive(Debug, serde::Deserialize, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    /// Reject roles Ollama does not know, so the UI cannot smuggle in tool messages.
    pub fn to_json(&self) -> Result<Value, OllamaError> {
        if !matches!(self.role.as_str(), "system" | "user" | "assistant") {
            return Err(OllamaError::Api("invalid chat message role".into()));
        }
        Ok(json!({ "role": self.role, "content": self.content }))
    }
}

/// Ask a model for one complete reply (no tools).
pub async fn chat(model: &str, messages: &[ChatMessage]) -> Result<String, OllamaError> {
    let raw: Vec<Value> = messages.iter().map(ChatMessage::to_json).collect::<Result<_, _>>()?;
    Ok(chat_raw(model, &raw, None).await?.content)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_names_are_checked() {
        assert!(is_valid_model("llama3.2:3b"));
        assert!(is_valid_model("hf.co/user/model:Q4_K_M"));
        assert!(!is_valid_model(""));
        assert!(!is_valid_model("a b"));
        assert!(!is_valid_model("x\"}; rm"));
        assert!(!is_valid_model(&"a".repeat(129)));
    }

    #[test]
    fn api_errors_are_unwrapped() {
        assert_eq!(error_text(r#"{"error":"model not found"}"#), "model not found");
        assert_eq!(error_text("plain failure\n"), "plain failure");
    }
}

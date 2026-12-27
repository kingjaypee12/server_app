//! Backend for the Agents page: model calls to Ollama or OpenRouter, and the tools agents may use.
//!
//! The agent loop itself lives in the webview (so every file write and shell command can be approved by
//! the user), but anything with side effects is enforced here: file paths cannot leave the project
//! folder, and the security probe can only reach localhost and the user's own sites.

use crate::{config_gen::OLLAMA_PORT, paths::AppPaths, sites};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

/// Most tokens a model may write in one reply: enough for a whole source file.
const MAX_OUTPUT_TOKENS: u64 = 8192;
const MAX_READ: usize = 60_000;
const MAX_WRITE: usize = 500_000;
const MAX_CMD_OUTPUT: usize = 8_000;
const CMD_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Error)]
pub enum TeamError {
    #[error("{0}")]
    Invalid(String),
    #[error("Ollama is not running. Start it from the Services page first")]
    OllamaDown,
    #[error("OpenRouter key is not set. Add it on the Agents page")]
    NoKey,
    #[error("{0}")]
    Api(String),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

impl Serialize for TeamError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

fn invalid<T>(msg: &str) -> Result<T, TeamError> {
    Err(TeamError::Invalid(msg.to_string()))
}

// ---------------------------------------------------------------- models

fn key_file(paths: &AppPaths) -> PathBuf {
    paths.root.join("openrouter.key")
}

pub fn key_is_set(paths: &AppPaths) -> bool {
    std::fs::read_to_string(key_file(paths)).map(|k| !k.trim().is_empty()).unwrap_or(false)
}

/// Save (or, with an empty string, remove) the OpenRouter key. It is never sent back to the webview.
pub fn set_key(paths: &AppPaths, key: &str) -> Result<(), TeamError> {
    let key = key.trim();
    if key.is_empty() {
        let _ = std::fs::remove_file(key_file(paths));
        return Ok(());
    }
    if key.len() > 300 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return invalid("That does not look like an API key");
    }
    std::fs::create_dir_all(&paths.root)?;
    std::fs::write(key_file(paths), key)?;
    Ok(())
}

fn valid_model(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && name.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c))
}

/// One chat completion. `messages` are `{role, content}` objects with role system/user/assistant.
pub async fn chat(paths: &AppPaths, provider: &str, model: &str, messages: &[Value]) -> Result<String, TeamError> {
    if !valid_model(model) {
        return invalid("invalid model name");
    }
    for m in messages {
        if !matches!(m["role"].as_str(), Some("system" | "user" | "assistant")) || !m["content"].is_string() {
            return invalid("invalid chat message");
        }
    }
    let (http, url, key) = match provider {
        "ollama" => {
            if !crate::services::port_accepts(OLLAMA_PORT) {
                return Err(TeamError::OllamaDown);
            }
            let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(300)).build()?;
            (http, format!("http://127.0.0.1:{OLLAMA_PORT}/v1/chat/completions"), None)
        }
        "openrouter" => {
            let key = std::fs::read_to_string(key_file(paths)).map(|k| k.trim().to_string()).unwrap_or_default();
            if key.is_empty() {
                return Err(TeamError::NoKey);
            }
            let http = reqwest::Client::builder().timeout(Duration::from_secs(180)).build()?;
            (http, "https://openrouter.ai/api/v1/chat/completions".to_string(), Some(key))
        }
        _ => return invalid("unknown provider"),
    };
    // Without a cap OpenRouter reserves the model's whole output limit against the credit balance and can
    // refuse the request ("can only afford N tokens"). Cap it, and if it still says that, retry with what fits.
    let mut max_tokens: u64 = MAX_OUTPUT_TOKENS;
    for attempt in 0..2 {
        let body = json!({ "model": model, "messages": messages, "temperature": 0.2, "stream": false, "max_tokens": max_tokens }).to_string();
        let mut req = http.post(&url).header("content-type", "application/json").body(body);
        if let Some(k) = &key {
            req = req.header("authorization", format!("Bearer {k}")).header("x-title", "ServerApp");
        }
        let response = req.send().await?;
        let ok = response.status().is_success();
        let text = response.text().await?;
        let v: Value = serde_json::from_str(&text).map_err(|_| TeamError::Api(text.chars().take(200).collect()))?;
        if ok && !v["error"].is_object() && !v["error"].is_string() {
            return Ok(v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string());
        }
        let msg = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or("request failed");
        if attempt == 0 {
            if let Some(afford) = affordable_tokens(msg) {
                if afford >= 512 && afford < max_tokens {
                    max_tokens = afford - afford / 10; // leave a margin
                    continue;
                }
            }
        }
        return Err(TeamError::Api(format!("{provider}: {msg}")));
    }
    unreachable!()
}

/// "...but can only afford 14070" -> 14070
fn affordable_tokens(msg: &str) -> Option<u64> {
    let rest = &msg[msg.find("can only afford ")? + "can only afford ".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

// ---------------------------------------------------------------- tools

/// Resolve `rel` inside `root`, refusing absolute paths, `..` and symlinks that lead outside.
fn resolve(root: &str, rel: &str) -> Result<(PathBuf, PathBuf), TeamError> {
    let root = Path::new(root).canonicalize().map_err(|_| TeamError::Invalid("project folder not found".into()))?;
    let rel_path = Path::new(rel);
    if rel_path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return invalid("path must be relative and stay inside the project folder");
    }
    let full = root.join(rel_path);
    // The file may not exist yet, so check the nearest ancestor that does.
    let mut probe = full.as_path();
    while !probe.exists() {
        probe = probe.parent().ok_or_else(|| TeamError::Invalid("bad path".into()))?;
    }
    if !probe.canonicalize()?.starts_with(&root) {
        return invalid("path leads outside the project folder");
    }
    Ok((root, full))
}

const SKIP_DIRS: [&str; 6] = ["node_modules", ".git", "vendor", "dist", "target", "__pycache__"];

pub fn list_dir(root: &str, rel: &str) -> Result<String, TeamError> {
    let (_, dir) = resolve(root, rel)?;
    let mut rows: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| !SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
        .map(|e| format!("{} {}", if e.path().is_dir() { "d" } else { "f" }, e.file_name().to_string_lossy()))
        .collect();
    rows.sort();
    Ok(if rows.is_empty() { "(empty)".into() } else { rows.join("\n") })
}

/// Names only, never contents, so the Lead can help find a project. An empty path lists where to start:
/// the drives and the folders of the user's sites.
pub fn list_folder(paths: &AppPaths, path: &str) -> Result<String, TeamError> {
    const MAX_ROWS: usize = 200;
    if path.trim().is_empty() {
        let mut rows: Vec<String> = sites::load(paths)
            .unwrap_or_default()
            .iter()
            .filter(|s| !s.path.is_empty())
            .map(|s| format!("site {}: {}", s.domain, s.path))
            .collect();
        rows.extend(('C'..='Z').map(|d| format!("{d}:\\")).filter(|d| Path::new(d).is_dir()).map(|d| format!("drive {d}")));
        return Ok(rows.join("\n"));
    }
    let dir = Path::new(path.trim());
    if !dir.is_absolute() {
        return invalid("give a full path, such as D:\\projects");
    }
    let mut rows: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| !SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
        .map(|e| format!("{} {}", if e.path().is_dir() { "d" } else { "f" }, e.file_name().to_string_lossy()))
        .collect();
    rows.sort(); // folders ("d") come before files ("f")
    let extra = rows.len().saturating_sub(MAX_ROWS);
    rows.truncate(MAX_ROWS);
    if extra > 0 {
        rows.push(format!("…and {extra} more"));
    }
    Ok(if rows.is_empty() { "(empty)".into() } else { rows.join("\n") })
}

pub fn read_file(root: &str, rel: &str) -> Result<String, TeamError> {
    let (_, file) = resolve(root, rel)?;
    let text = String::from_utf8_lossy(&std::fs::read(file)?).to_string();
    Ok(if text.len() > MAX_READ { format!("{}\n…(truncated)", text.chars().take(MAX_READ).collect::<String>()) } else { text })
}

pub fn write_file(root: &str, rel: &str, content: &str) -> Result<String, TeamError> {
    if content.len() > MAX_WRITE {
        return invalid("file too large");
    }
    let (_, file) = resolve(root, rel)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&file, content)?;
    Ok(format!("wrote {} bytes to {rel}", content.len()))
}

/// Run a shell command in the project folder. The UI asks the user before calling this.
pub async fn run_cmd(root: &str, command: &str) -> Result<String, TeamError> {
    let (root, _) = resolve(root, ".")?;
    let mut cmd = tokio::process::Command::new("cmd");
    cmd.args(["/C", command]).current_dir(root).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = tokio::time::timeout(CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| TeamError::Invalid("command timed out after 2 minutes".into()))??;
    let mut text = format!(
        "exit {}\n{}\n{}",
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if text.len() > MAX_CMD_OUTPUT {
        text = format!("{}\n…(truncated)", text.chars().take(MAX_CMD_OUTPUT).collect::<String>());
    }
    Ok(text)
}

/// GET/HEAD/OPTIONS against localhost or one of the user's own sites. Redirects are not followed, so a
/// response cannot send the probe somewhere else.
pub async fn http_probe(paths: &AppPaths, url: &str, method: &str) -> Result<String, TeamError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| TeamError::Invalid("invalid URL".into()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return invalid("only http and https URLs");
    }
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let own_site = sites::load(paths).map(|l| l.iter().any(|s| s.domain.eq_ignore_ascii_case(&host))).unwrap_or(false);
    if !(matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1") || own_site) {
        return Err(TeamError::Invalid(format!("{host} is not localhost or one of your sites; probing is blocked")));
    }
    let method = match method.to_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "HEAD" => reqwest::Method::HEAD,
        "OPTIONS" => reqwest::Method::OPTIONS,
        _ => return invalid("only GET, HEAD and OPTIONS are allowed"),
    };
    // Local sites use a self-signed certificate, which is fine for a localhost-only probe.
    let http = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(15))
        .build()?;
    let r = http.request(method, parsed).send().await?;
    let status = r.status();
    let headers: Vec<String> = r.headers().iter().map(|(k, v)| format!("{k}: {}", v.to_str().unwrap_or("?"))).collect();
    let body = r.text().await.unwrap_or_default();
    Ok(format!("{status}\n{}\n\n{}", headers.join("\n"), body.chars().take(2000).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_escape() {
        let dir = std::env::temp_dir();
        let root = dir.to_string_lossy().to_string();
        assert!(resolve(&root, "../x").is_err());
        assert!(resolve(&root, "C:\\Windows").is_err());
        assert!(resolve(&root, "/etc/passwd").is_err());
        assert!(resolve(&root, "sub/new.txt").is_ok());
    }

    #[test]
    fn affordable_tokens_are_parsed() {
        let m = "You requested up to 29099 tokens, but can only afford 14070. To increase, visit";
        assert_eq!(affordable_tokens(m), Some(14070));
        assert_eq!(affordable_tokens("nothing here"), None);
    }

    #[test]
    fn model_names() {
        assert!(valid_model("qwen/qwen-2.5-coder-32b-instruct"));
        assert!(!valid_model("a b"));
    }
}

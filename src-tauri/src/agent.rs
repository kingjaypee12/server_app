//! Lets a local Ollama model answer questions by calling read-only tools. The loop is generic over a
//! [`Toolset`]: `DatabaseTools` (here) answers questions about a database, and `diagnostics::DiagnosticTools`
//! looks into services, sites and logs. The loop runs in Rust (not in the webview) so the limits cannot be
//! bypassed: only read-only tools, small results, a fixed number of rounds.

use crate::{
    ollama::{self, ChatMessage, OllamaError, ToolCall},
    paths::AppPaths,
    query::{self, Engine},
};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// Tool rounds per question unless the toolset asks for more. After this the model must answer with what it has.
const DEFAULT_MAX_ROUNDS: usize = 5;
/// Cells longer than this are cut, so one huge text column cannot flood a small model's context.
const MAX_CELL_CHARS: usize = 200;

/// One tool call the model made, shown under its answer so the user can see what was run.
#[derive(Debug, Serialize)]
pub struct Step {
    pub tool: String,
    /// The SQL for `run_select`, the table name for `describe_table`.
    pub input: String,
    /// "3 rows" or the error text.
    pub summary: String,
    pub error: bool,
}

#[derive(Debug, Serialize)]
pub struct AgentReply {
    pub content: String,
    pub steps: Vec<Step>,
    /// Fixes the model proposed. Nothing has been done: the user confirms each one in the UI.
    pub actions: Vec<Value>,
}

/// A set of read-only tools the model may call. `execute` blocks (files, sockets, database clients), so
/// the loop runs it on a blocking thread.
pub trait Toolset: Send + Sync + 'static {
    /// Tool definitions in Ollama's function format.
    fn tools(&self) -> Value;
    /// Run one call. Returns (text for the model, step for the UI). Errors are returned as text, not
    /// raised, so the model can read them and correct itself.
    fn execute(&self, call: &ToolCall) -> (String, Step);
    /// Tool rounds the model gets per question.
    fn max_rounds(&self) -> usize {
        DEFAULT_MAX_ROUNDS
    }
    /// Fixes proposed during the run, handed to the UI to be confirmed. Called once, after the last round.
    fn take_actions(&self) -> Vec<Value> {
        Vec::new()
    }
}

/// The result of a failed tool call: the model reads `ERROR: ...`, the UI shows the message.
pub fn failed(tool: &str, input: String, msg: String) -> (String, Step) {
    (format!("ERROR: {msg}"), Step { tool: tool.to_string(), input, summary: msg, error: true })
}

/// Answers questions about one database with `run_select` and `describe_table`.
pub struct DatabaseTools {
    paths: AppPaths,
    engine: Engine,
    database: String,
}

impl DatabaseTools {
    pub fn new(paths: AppPaths, engine: Engine, database: String) -> Self {
        Self { paths, engine, database }
    }
}

fn database_tools() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "run_select",
                "description": "Run ONE read-only SQL query (SELECT, SHOW, DESCRIBE or EXPLAIN) on the connected database and get up to 50 rows back. Use COUNT(*), SUM(), GROUP BY and LIMIT instead of fetching many rows.",
                "parameters": {
                    "type": "object",
                    "properties": { "sql": { "type": "string", "description": "The SQL query" } },
                    "required": ["sql"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "describe_table",
                "description": "List the columns and types of one table.",
                "parameters": {
                    "type": "object",
                    "properties": { "table": { "type": "string", "description": "Table name" } },
                    "required": ["table"]
                }
            }
        }
    ])
}

/// Models send arguments as an object, but some send a JSON string. Accept both.
fn args_of(call: &ToolCall) -> Option<Value> {
    match &call.arguments {
        Value::String(s) => serde_json::from_str::<Value>(s).ok(),
        v => Some(v.clone()),
    }
}

/// A text argument, trimmed; `None` when missing or blank.
pub fn arg(call: &ToolCall, key: &str) -> Option<String> {
    args_of(call)?.get(key).and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// A whole-number argument. Models send 20, 20.0 or "20" interchangeably.
pub fn arg_number(call: &ToolCall, key: &str) -> Option<u64> {
    let args = args_of(call)?;
    let v = args.get(key)?;
    v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)).or_else(|| v.as_str()?.trim().parse().ok())
}

fn clip(cell: &str) -> String {
    if cell.chars().count() > MAX_CELL_CHARS {
        format!("{}…", cell.chars().take(MAX_CELL_CHARS).collect::<String>())
    } else {
        cell.to_string()
    }
}

/// Compact JSON the model reads: columns, rows, and whether there were more rows than shown.
fn format_result(r: &query::QueryResult) -> String {
    let rows: Vec<Vec<Option<String>>> = r.rows.iter().map(|row| row.iter().map(|c| c.as_deref().map(clip)).collect()).collect();
    json!({ "columns": r.columns, "rows": rows, "total_rows": r.total_rows, "truncated": r.truncated }).to_string()
}

impl Toolset for DatabaseTools {
    fn tools(&self) -> Value {
        database_tools()
    }

    fn execute(&self, call: &ToolCall) -> (String, Step) {
        let (paths, engine, database) = (&self.paths, self.engine, self.database.as_str());
        match call.name.as_str() {
            "run_select" => {
                let Some(sql) = arg(call, "sql") else {
                    return failed("run_select", String::new(), "missing the sql argument".into());
                };
                match query::run_agent(paths, engine, database, &sql) {
                    Ok(r) => {
                        let summary = if r.truncated { format!("{} rows (showing {})", r.total_rows, r.rows.len()) } else if r.total_rows == 1 { "1 row".into() } else { format!("{} rows", r.total_rows) };
                        (format_result(&r), Step { tool: "run_select".into(), input: sql, summary, error: false })
                    }
                    Err(e) => failed("run_select", sql, e.to_string()),
                }
            }
            "describe_table" => {
                let Some(table) = arg(call, "table") else {
                    return failed("describe_table", String::new(), "missing the table argument".into());
                };
                match query::schema(paths, engine, database) {
                    Ok(tables) => match tables.iter().find(|t| t.name.eq_ignore_ascii_case(&table)) {
                        Some(t) => {
                            let cols: Vec<String> = t.columns.iter().map(|c| format!("{} {}", c.name, c.data_type)).collect();
                            (cols.join(", "), Step { tool: "describe_table".into(), input: table, summary: format!("{} columns", t.columns.len()), error: false })
                        }
                        None => failed("describe_table", table.clone(), format!("no table named {table}")),
                    },
                    Err(e) => failed("describe_table", table, e.to_string()),
                }
            }
            other => failed(other, String::new(), format!("unknown tool {other}")),
        }
    }
}

/// Every top-level `{...}` in `text`, found by matching braces (strings and escapes respected).
fn json_objects(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        let (mut depth, mut in_str, mut esc, mut end) = (0usize, false, false, None);
        for (j, &b) in bytes.iter().enumerate().skip(i) {
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                }
            } else if b == b'"' {
                in_str = true;
            } else if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    end = Some(j);
                    break;
                }
            }
        }
        match end {
            Some(j) => {
                out.push(&text[i..=j]);
                i = j + 1;
            }
            None => break,
        }
    }
    out
}

/// Small models often write the call as text, `{"name": "site_log", "parameters": {...}}`, instead of using
/// the tool-call channel, so Ollama hands it back as an ordinary answer and nothing runs. Find those and
/// return them as real calls, plus the text with the JSON taken out. Only names in `known` count.
fn inline_calls(content: &str, known: &[String]) -> (Vec<ToolCall>, String) {
    let mut calls = Vec::new();
    let mut rest = content.to_string();
    for obj in json_objects(content) {
        let Ok(v) = serde_json::from_str::<Value>(obj) else { continue };
        // Either {"name", "parameters"|"arguments"} or {"function": {"name", "arguments"}}.
        let f = v.get("function").unwrap_or(&v);
        let Some(name) = f.get("name").and_then(Value::as_str).filter(|n| known.iter().any(|k| k == n)) else { continue };
        let arguments = ["parameters", "arguments", "args"].iter().find_map(|k| f.get(*k)).cloned().unwrap_or_else(|| json!({}));
        calls.push(ToolCall { name: name.to_string(), arguments });
        rest = rest.replacen(obj, "", 1);
    }
    // A stray closing brace is often left behind when the model doubled it.
    let rest = rest.trim().trim_end_matches('}').trim().to_string();
    (calls, rest)
}

/// True when the model says it is about to act instead of acting ("I'm going to check the logs").
fn announces_action(content: &str) -> bool {
    let c = content.to_ascii_lowercase();
    ["i'm going to", "i am going to", "i will check", "i'll check", "let me check", "let me look", "i'm going to investigate", "next, i"].iter().any(|p| c.contains(p))
}

/// Answer the conversation, calling tools as needed. `messages` is the system prompt plus chat so far.
pub async fn run(toolset: Arc<dyn Toolset>, model: String, messages: Vec<ChatMessage>) -> Result<AgentReply, OllamaError> {
    let mut convo: Vec<Value> = messages.iter().map(ChatMessage::to_json).collect::<Result<_, _>>()?;
    let tools = toolset.tools();
    let max_rounds = toolset.max_rounds();
    let known: Vec<String> = tools.as_array().map(|a| a.iter().filter_map(|t| t["function"]["name"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    let mut steps = Vec::new();
    let mut nudged = false;

    for round in 0..=max_rounds {
        // On the last round take the tools away, which forces the model to answer in words.
        let offer = (round < max_rounds).then_some(&tools);
        let mut reply = ollama::chat_raw(&model, &convo, offer).await?;
        if reply.tool_calls.is_empty() && offer.is_some() {
            let (calls, text) = inline_calls(&reply.content, &known);
            if !calls.is_empty() {
                reply.tool_calls = calls;
                reply.content = text;
            } else if !nudged && announces_action(&reply.content) {
                // It described what it would do and stopped. Say once to do it now.
                nudged = true;
                convo.push(json!({ "role": "assistant", "content": reply.content }));
                convo.push(json!({ "role": "user", "content": "Do not describe what you will do. Call the tool now, or if you already know the cause, answer and propose the fix." }));
                continue;
            }
        }
        if reply.tool_calls.is_empty() {
            let content = if reply.content.trim().is_empty() { "(the model gave no answer)".to_string() } else { reply.content };
            return Ok(AgentReply { content, steps, actions: toolset.take_actions() });
        }
        convo.push(json!({
            "role": "assistant",
            "content": reply.content,
            "tool_calls": reply.tool_calls.iter().map(|c| json!({ "function": { "name": c.name, "arguments": c.arguments } })).collect::<Vec<_>>(),
        }));
        for call in reply.tool_calls {
            let (set, c) = (toolset.clone(), call.clone());
            // Tools read files, sockets and databases, which block: keep them off the async runtime.
            let (text, step) = tokio::task::spawn_blocking(move || set.execute(&c))
                .await
                .map_err(|e| OllamaError::Api(e.to_string()))?;
            convo.push(json!({ "role": "tool", "tool_name": call.name, "content": text }));
            steps.push(step);
        }
    }
    unreachable!("the last round offers no tools, so it always returns")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall { name: name.into(), arguments: args }
    }

    #[test]
    fn arguments_may_be_an_object_or_a_json_string() {
        assert_eq!(arg(&call("run_select", json!({ "sql": " select 1 " })), "sql").as_deref(), Some("select 1"));
        assert_eq!(arg(&call("run_select", json!("{\"sql\":\"select 2\"}")), "sql").as_deref(), Some("select 2"));
        assert_eq!(arg(&call("run_select", json!({ "sql": "  " })), "sql"), None);
        assert_eq!(arg(&call("run_select", json!({})), "sql"), None);
    }

    #[test]
    fn a_call_written_as_text_is_still_run() {
        let known = vec!["site_log".to_string(), "check_port".to_string()];
        // Exactly what a small model sent: prose, then the call with a doubled closing brace.
        let said = "I'm going to check the logs.\n{\"name\": \"site_log\", \"parameters\": {\"filter\": \"bun dev php\"}}}";
        let (calls, text) = inline_calls(said, &known);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "site_log");
        assert_eq!(calls[0].arguments["filter"], "bun dev php");
        assert_eq!(text, "I'm going to check the logs.");

        let (calls, _) = inline_calls("{\"function\": {\"name\": \"check_port\", \"arguments\": {\"port\": 80}}}", &known);
        assert_eq!((calls[0].name.as_str(), calls[0].arguments["port"].clone()), ("check_port", json!(80)));
        // Unknown tools, plain JSON in an answer and braces inside strings are not calls.
        assert!(inline_calls("{\"name\": \"rm_rf\", \"parameters\": {}}", &known).0.is_empty());
        assert!(inline_calls("Use {\"a\": 1} in your config", &known).0.is_empty());
        let (calls, _) = inline_calls("{\"name\": \"site_log\", \"parameters\": {\"filter\": \"}{\"}}", &known);
        assert_eq!(calls[0].arguments["filter"], "}{");
        assert!(inline_calls("no json here", &known).0.is_empty());
    }

    #[test]
    fn announcing_without_acting_is_detected() {
        assert!(announces_action("I'm going to check the PHP logs."));
        assert!(announces_action("Let me check the Caddy log"));
        assert!(!announces_action("PHP is stopped. Start it from the Services page."));
    }

    #[test]
    fn numbers_may_arrive_as_numbers_floats_or_text() {
        assert_eq!(arg_number(&call("t", json!({ "n": 20 })), "n"), Some(20));
        assert_eq!(arg_number(&call("t", json!({ "n": 20.0 })), "n"), Some(20));
        assert_eq!(arg_number(&call("t", json!({ "n": " 20 " })), "n"), Some(20));
        assert_eq!(arg_number(&call("t", json!({ "n": -1 })), "n"), None);
        assert_eq!(arg_number(&call("t", json!({})), "n"), None);
    }

    #[test]
    fn results_are_compact_and_cells_are_clipped() {
        let long = "x".repeat(500);
        let r = query::QueryResult {
            columns: vec!["n".into(), "t".into()],
            rows: vec![vec![Some("42".into()), Some(long)], vec![None, Some("a".into())]],
            total_rows: 90,
            truncated: true,
            message: None,
            elapsed_ms: 1,
        };
        let v: Value = serde_json::from_str(&format_result(&r)).unwrap();
        assert_eq!(v["total_rows"], 90);
        assert_eq!(v["truncated"], true);
        assert_eq!(v["rows"][0][0], "42");
        assert_eq!(v["rows"][1][0], Value::Null);
        assert!(v["rows"][0][1].as_str().unwrap().chars().count() <= MAX_CELL_CHARS + 1);
    }

    #[test]
    fn writes_are_refused_before_reaching_a_database() {
        let paths = AppPaths::new(std::env::temp_dir());
        let mariadb = DatabaseTools::new(paths.clone(), Engine::Mariadb, "app".into());
        let (text, step) = mariadb.execute(&call("run_select", json!({ "sql": "DELETE FROM users" })));
        assert!(step.error);
        assert!(text.starts_with("ERROR:") && text.contains("read-only"));
        let postgres = DatabaseTools::new(paths, Engine::Postgresql, "app".into());
        let (_, step) = postgres.execute(&call("run_select", json!({ "sql": "select * into outfile 'x' from t" })));
        assert!(step.error && step.summary.contains("files"));
        let (_, step) = mariadb.execute(&call("drop_everything", json!({})));
        assert!(step.error && step.summary.contains("unknown tool"));
    }
}

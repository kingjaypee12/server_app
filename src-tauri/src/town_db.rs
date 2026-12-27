//! The town's local brain: a SQLite file (`town.db`) holding chats, each agent's working memory,
//! finished reports, the current task and a history of actions.
//!
//! Every row has a text id and an `updated_at` time, and deletes are marks rather than removals,
//! so the same rows can later be synced to an online database.

use crate::paths::AppPaths;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Largest JSON blob (a conversation) that will be stored.
const MAX_BLOB: usize = 4_000_000;
const MAX_TEXT: usize = 100_000;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS messages (
  id TEXT PRIMARY KEY, agent TEXT NOT NULL, sender TEXT NOT NULL, text TEXT NOT NULL,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS agent_state (
  agent TEXT PRIMARY KEY, history TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS memory (
  id TEXT PRIMARY KEY, agent TEXT NOT NULL, task TEXT NOT NULL, summary TEXT NOT NULL,
  updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tasks (
  id TEXT PRIMARY KEY, status TEXT NOT NULL, data TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS events (
  id TEXT PRIMARY KEY, agent TEXT NOT NULL, kind TEXT NOT NULL, detail TEXT NOT NULL,
  updated_at INTEGER NOT NULL);
";

type Result<T> = std::result::Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    format!("town database: {e}")
}

fn open(paths: &AppPaths) -> Result<Connection> {
    std::fs::create_dir_all(&paths.root).map_err(text)?;
    open_at(&paths.root.join("town.db"))
}

fn open_at(file: &std::path::Path) -> Result<Connection> {
    let db = Connection::open(file).map_err(text)?;
    db.busy_timeout(Duration::from_secs(3)).map_err(text)?;
    db.execute_batch(SCHEMA).map_err(text)?;
    Ok(db)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn new_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(text)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn check(value: &str, max: usize) -> Result<()> {
    if value.len() > max { Err("town database: that is too large to store".into()) } else { Ok(()) }
}

fn rows(db: &Connection, sql: &str, map: impl Fn(&rusqlite::Row) -> rusqlite::Result<Value>) -> Result<Vec<Value>> {
    let mut statement = db.prepare(sql).map_err(text)?;
    let found = statement.query_map([], |r| map(r)).map_err(text)?;
    found.collect::<rusqlite::Result<_>>().map_err(text)
}

/// Everything the app needs to carry on where it left off.
pub fn load(paths: &AppPaths) -> Result<Value> {
    read(&open(paths)?)
}

fn read(db: &Connection) -> Result<Value> {
    // the newest 500 chat lines, handed over oldest first
    let mut messages = rows(db, "SELECT agent, sender, text FROM messages WHERE deleted = 0 ORDER BY created_at DESC, rowid DESC LIMIT 500", |r| {
        Ok(json!({ "agent": r.get::<_, String>(0)?, "from": r.get::<_, String>(1)?, "text": r.get::<_, String>(2)? }))
    })?;
    messages.reverse();
    let agents = rows(db, "SELECT agent, history FROM agent_state", |r| {
        let history: Value = serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(Value::Null);
        Ok(json!({ "agent": r.get::<_, String>(0)?, "history": history }))
    })?;
    let mut memory = rows(db, "SELECT agent, task, summary FROM memory ORDER BY updated_at DESC, rowid DESC LIMIT 50", |r| {
        Ok(json!({ "agent": r.get::<_, String>(0)?, "task": r.get::<_, String>(1)?, "summary": r.get::<_, String>(2)? }))
    })?;
    memory.reverse();
    // only the most recent task can be continued
    let latest: Option<(String, String, String)> = db
        .query_row("SELECT id, status, data FROM tasks ORDER BY updated_at DESC, rowid DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()
        .map_err(text)?;
    let task = latest
        .filter(|(_, status, _)| status == "running" || status == "paused")
        .and_then(|(id, status, data)| Some(json!({ "id": id, "status": status, "data": serde_json::from_str::<Value>(&data).ok()? })));
    Ok(json!({ "messages": messages, "agents": agents, "memory": memory, "task": task }))
}

pub fn add_message(paths: &AppPaths, agent: &str, sender: &str, body: &str) -> Result<()> {
    check(body, MAX_TEXT)?;
    let at = now();
    open(paths)?
        .execute("INSERT INTO messages (id, agent, sender, text, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)", params![new_id()?, agent, sender, body, at])
        .map_err(text)?;
    Ok(())
}

pub fn save_agent(paths: &AppPaths, agent: &str, history: &Value) -> Result<()> {
    let data = history.to_string();
    check(&data, MAX_BLOB)?;
    open(paths)?
        .execute(
            "INSERT INTO agent_state (agent, history, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(agent) DO UPDATE SET history = ?2, updated_at = ?3",
            params![agent, data, now()],
        )
        .map_err(text)?;
    Ok(())
}

/// Forget one agent's conversation. Its finished reports stay, as part of the team's memory.
pub fn clear_chat(paths: &AppPaths, agent: &str) -> Result<()> {
    let db = open(paths)?;
    db.execute("UPDATE messages SET deleted = 1, updated_at = ?2 WHERE agent = ?1", params![agent, now()]).map_err(text)?;
    db.execute("UPDATE agent_state SET history = 'null', updated_at = ?2 WHERE agent = ?1", params![agent, now()]).map_err(text)?;
    Ok(())
}

pub fn save_task(paths: &AppPaths, id: &str, status: &str, data: &Value) -> Result<()> {
    if !matches!(status, "running" | "paused" | "done" | "abandoned") {
        return Err("town database: unknown task status".into());
    }
    let data = data.to_string();
    check(&data, MAX_BLOB)?;
    write_task(&open(paths)?, id, status, &data)
}

fn write_task(db: &Connection, id: &str, status: &str, data: &str) -> Result<()> {
    db.execute(
        "INSERT INTO tasks (id, status, data, updated_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET status = ?2, data = ?3, updated_at = ?4",
        params![id, status, data, now()],
    )
    .map_err(text)?;
    Ok(())
}

pub fn add_memory(paths: &AppPaths, agent: &str, task: &str, summary: &str) -> Result<()> {
    check(task, MAX_TEXT)?;
    check(summary, MAX_TEXT)?;
    open(paths)?
        .execute("INSERT INTO memory (id, agent, task, summary, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![new_id()?, agent, task, summary, now()])
        .map_err(text)?;
    Ok(())
}

pub fn add_event(paths: &AppPaths, agent: &str, kind: &str, detail: &str) -> Result<()> {
    check(detail, MAX_TEXT)?;
    open(paths)?
        .execute("INSERT INTO events (id, agent, kind, detail, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![new_id()?, agent, kind, detail, now()])
        .map_err(text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unfinished_latest_task_is_restored() {
        let db = open_at(std::path::Path::new(":memory:")).unwrap();
        write_task(&db, "a", "paused", r#"{"index":1}"#).unwrap();
        assert_eq!(read(&db).unwrap()["task"]["data"]["index"], 1);
        write_task(&db, "a", "done", "{}").unwrap();
        assert!(read(&db).unwrap()["task"].is_null());
    }

    #[test]
    fn cleared_messages_are_not_loaded() {
        let db = open_at(std::path::Path::new(":memory:")).unwrap();
        db.execute("INSERT INTO messages VALUES ('1', 'frontend', 'you', 'hi', 1, 1, 0), ('2', 'frontend', 'agent', 'old', 2, 2, 1)", []).unwrap();
        let loaded = read(&db).unwrap();
        assert_eq!(loaded["messages"].as_array().unwrap().len(), 1);
        assert_eq!(loaded["messages"][0]["text"], "hi");
    }
}

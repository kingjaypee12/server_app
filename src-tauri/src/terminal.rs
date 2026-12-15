//! Built-in terminal: runs PowerShell inside a pseudo-terminal (ConPTY on Windows) and streams its
//! output to the UI, where xterm.js draws it. Each open tab is one `Session`.

use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    },
};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tauri::ipc::Channel;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TerminalError {
    #[error("terminal error: {0}")]
    Pty(String),
    #[error("no such terminal")]
    NotFound,
}

impl Serialize for TerminalError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// What the UI receives for one terminal.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TerminalEvent {
    /// Text the shell printed.
    Data { text: String },
    /// The shell exited (the user typed `exit`, or it was closed).
    Exit,
}

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
}

#[derive(Default)]
pub struct Terminals {
    next: AtomicU32,
    sessions: Mutex<HashMap<u32, Session>>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 }
}

/// Split off the longest valid UTF-8 prefix, keeping an incomplete trailing character for the next read.
fn take_utf8(pending: &mut Vec<u8>) -> String {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            let out = s.to_string();
            pending.clear();
            out
        }
        Err(e) => {
            let valid = e.valid_up_to();
            if e.error_len().is_some() {
                // Genuinely invalid bytes: replace them rather than stall.
                let out = String::from_utf8_lossy(pending).into_owned();
                pending.clear();
                out
            } else {
                let out = String::from_utf8_lossy(&pending[..valid]).into_owned();
                pending.drain(..valid);
                out
            }
        }
    }
}

impl Terminals {
    /// Start PowerShell in `cwd` and stream its output to `on_event`. Returns the terminal id.
    pub fn open(
        &self,
        cwd: &str,
        path_prefix: Vec<String>,
        cols: u16,
        rows: u16,
        on_event: Channel<TerminalEvent>,
    ) -> Result<u32, TerminalError> {
        let pair = native_pty_system().openpty(size(cols, rows)).map_err(|e| TerminalError::Pty(e.to_string()))?;
        let mut cmd = CommandBuilder::new("powershell.exe");
        cmd.arg("-NoLogo");
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        if !path_prefix.is_empty() {
            let current = std::env::var("PATH").unwrap_or_default();
            cmd.env("PATH", format!("{};{}", path_prefix.join(";"), current));
        }
        let child = pair.slave.spawn_command(cmd).map_err(|e| TerminalError::Pty(e.to_string()))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| TerminalError::Pty(e.to_string()))?;
        let writer = pair.master.take_writer().map_err(|e| TerminalError::Pty(e.to_string()))?;

        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        let text = take_utf8(&mut pending);
                        if !text.is_empty() && on_event.send(TerminalEvent::Data { text }).is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = on_event.send(TerminalEvent::Exit);
        });

        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        self.sessions.lock().unwrap().insert(id, Session { master: pair.master, writer, child });
        Ok(id)
    }

    pub fn write(&self, id: u32, data: &str) -> Result<(), TerminalError> {
        let mut sessions = self.sessions.lock().unwrap();
        let s = sessions.get_mut(&id).ok_or(TerminalError::NotFound)?;
        s.writer.write_all(data.as_bytes()).map_err(|e| TerminalError::Pty(e.to_string()))?;
        s.writer.flush().map_err(|e| TerminalError::Pty(e.to_string()))
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) -> Result<(), TerminalError> {
        let sessions = self.sessions.lock().unwrap();
        let s = sessions.get(&id).ok_or(TerminalError::NotFound)?;
        s.master.resize(size(cols, rows)).map_err(|e| TerminalError::Pty(e.to_string()))
    }

    /// Kill the shell (and anything it started in this console) and forget the session.
    pub fn close(&self, id: u32) {
        if let Some(mut s) = self.sessions.lock().unwrap().remove(&id) {
            let _ = s.child.kill();
        }
    }

    pub fn close_all(&self) {
        let ids: Vec<u32> = self.sessions.lock().unwrap().keys().copied().collect();
        for id in ids {
            self.close(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_incomplete_character_for_next_read() {
        let bytes = "é".as_bytes(); // 2 bytes
        let mut pending = vec![b'a', bytes[0]];
        assert_eq!(take_utf8(&mut pending), "a");
        pending.push(bytes[1]);
        assert_eq!(take_utf8(&mut pending), "é");
        assert!(pending.is_empty());
    }

    #[test]
    fn replaces_invalid_bytes() {
        let mut pending = vec![b'a', 0xFF, b'b'];
        assert_eq!(take_utf8(&mut pending), "a\u{FFFD}b");
    }
}

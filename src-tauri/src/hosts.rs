//! Keeps `.test` domains pointing at 127.0.0.1 via the Windows hosts file.
//!
//! We own one marked block in the file and never touch anything outside it.
//! Writing the hosts file needs administrator rights, so the write runs in an
//! elevated PowerShell (Windows shows a UAC prompt the user must approve).

use crate::services::hide_window;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{fs, path::PathBuf, process::Command};
use thiserror::Error;

const BEGIN: &str = "# >>> ServerApp >>>";
const END: &str = "# <<< ServerApp <<<";
/// Keeps the elevated command line under Windows' ~32k character limit.
const MAX_BYTES: usize = 9000;

#[derive(Debug, Error)]
pub enum HostsError {
    #[error("the hosts file has a damaged ServerApp block (a start marker without an end). Fix or remove it by hand")]
    DamagedBlock,
    #[error("the hosts file is too large to update automatically")]
    TooLarge,
    #[error("administrator approval was declined or failed: {0}")]
    Elevation(String),
    #[error("the hosts file did not change (security software may have blocked it)")]
    NotApplied,
    #[error("could not read the hosts file: {0}")]
    Read(String),
}

pub fn hosts_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join(r"System32\drivers\etc\hosts")
}

/// Return `existing` with our block replaced by one listing `domains`
/// (or removed when `domains` is empty). Pure function, so it is easy to test.
pub fn render(existing: &str, domains: &[String]) -> Result<String, HostsError> {
    let lines: Vec<&str> = existing.lines().collect();
    let begin = lines.iter().position(|l| l.trim() == BEGIN);
    let end = lines.iter().position(|l| l.trim() == END);

    let mut kept: Vec<&str> = match (begin, end) {
        (Some(b), Some(e)) if e > b => {
            lines[..b].iter().chain(lines[e + 1..].iter()).copied().collect()
        }
        (None, None) => lines,
        // Marker without its partner: stripping could delete the user's own lines, so stop.
        _ => return Err(HostsError::DamagedBlock),
    };
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }

    let mut out = kept.join("\r\n");
    if !out.is_empty() {
        out.push_str("\r\n");
    }
    if !domains.is_empty() {
        if !out.is_empty() {
            out.push_str("\r\n");
        }
        out.push_str(BEGIN);
        out.push_str("\r\n");
        for d in domains {
            out.push_str(&format!("127.0.0.1 {d}\r\n"));
        }
        out.push_str(END);
        out.push_str("\r\n");
    }
    Ok(out)
}

/// Make the hosts file list exactly `domains` in our block. Does nothing (and
/// shows no UAC prompt) if it is already correct.
pub fn sync(domains: &[String]) -> Result<(), HostsError> {
    let path = hosts_path();
    let existing = fs::read(&path).map_err(|e| HostsError::Read(e.to_string()))?;
    let existing = String::from_utf8_lossy(&existing).into_owned();

    if domains.is_empty() && !existing.contains(BEGIN) {
        return Ok(());
    }
    let updated = render(&existing, domains)?;
    if updated == existing {
        return Ok(());
    }
    write_elevated(&updated)?;

    // Don't trust the exit code alone: read it back.
    let after = fs::read_to_string(&path).map_err(|e| HostsError::Read(e.to_string()))?;
    if after != updated {
        return Err(HostsError::NotApplied);
    }
    Ok(())
}

fn write_elevated(content: &str) -> Result<(), HostsError> {
    if content.len() > MAX_BYTES {
        return Err(HostsError::TooLarge);
    }
    let hosts = hosts_path().to_string_lossy().replace('\'', "''");
    // The new file contents travel inside the command itself (base64), not via a
    // temp file, so nothing on disk can be swapped between our write and the UAC click.
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $t=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{b64}')); \
         [IO.File]::WriteAllText('{hosts}', $t, (New-Object Text.UTF8Encoding $false)); \
         ipconfig /flushdns | Out-Null",
        b64 = STANDARD.encode(content.as_bytes()),
    );
    // PowerShell's -EncodedCommand wants base64 of UTF-16LE text.
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let encoded = STANDARD.encode(utf16);

    let outer = format!(
        "$p = Start-Process -FilePath powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
         -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand','{encoded}'; exit $p.ExitCode"
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &outer]);
    hide_window(&mut cmd);
    let out = cmd.output().map_err(|e| HostsError::Elevation(e.to_string()))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(HostsError::Elevation(if msg.is_empty() { "cancelled".into() } else { msg }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn adds_block_and_keeps_other_lines() {
        let out = render("127.0.0.1 localhost\r\n", &d(&["a.test", "b.test"])).unwrap();
        assert!(out.starts_with("127.0.0.1 localhost\r\n"));
        assert!(out.contains("127.0.0.1 a.test\r\n"));
        assert!(out.contains("127.0.0.1 b.test\r\n"));
        assert!(out.contains(BEGIN) && out.contains(END));
    }

    #[test]
    fn replaces_existing_block_and_is_idempotent() {
        let first = render("# my notes\r\n", &d(&["a.test"])).unwrap();
        let second = render(&first, &d(&["b.test"])).unwrap();
        assert!(second.contains("b.test") && !second.contains("a.test"));
        assert!(second.contains("# my notes"));
        assert_eq!(render(&second, &d(&["b.test"])).unwrap(), second);
    }

    #[test]
    fn removes_block_when_no_domains() {
        let with = render("127.0.0.1 localhost\r\n", &d(&["a.test"])).unwrap();
        let without = render(&with, &[]).unwrap();
        assert_eq!(without, "127.0.0.1 localhost\r\n");
    }

    #[test]
    fn refuses_a_damaged_block_instead_of_eating_user_lines() {
        let broken = format!("1.2.3.4 mine\r\n{BEGIN}\r\n127.0.0.1 a.test\r\n5.6.7.8 also-mine\r\n");
        assert!(matches!(render(&broken, &d(&["a.test"])), Err(HostsError::DamagedBlock)));
    }
}

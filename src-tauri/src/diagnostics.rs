//! Read-only tools that let a local model look into the app's own state: services, sites, logs, ports
//! and config files. Nothing here changes anything. Logs are condensed before the model sees them
//! (duplicates folded, errors first, hard size caps) because small local models choke on raw logs.

use crate::{
    agent::{arg, arg_number, failed, Step, Toolset},
    config_gen, hosts,
    ollama::ToolCall,
    paths::AppPaths,
    services::{self, ServiceInfo},
    sites::{self, Site, SiteKind},
    tls,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::Duration,
};

/// Shown to the model before the conversation. Kept short: small models follow short prompts better.
pub const SYSTEM_PROMPT: &str = "You are the troubleshooting assistant inside ServerApp, a Windows app that runs a local \
development stack (Caddy, Nginx, Apache, PHP, MariaDB, PostgreSQL, Redis, Mailpit, Ollama) and local .test sites. \
Work like an engineer: use the tools yourself to find the cause and never tell the user to run a tool, search a log or look \
something up. Keep investigating until you know the cause. A 502 means the web server is up but the thing behind it (PHP, or \
the dev server of a proxy site) is down. A 500 is an error in the app: read its Laravel log with site_log. A site that \
does not load at all usually has a missing hosts entry or a stopped web server. Search logs with the filter argument. \
Then FIX it: call propose_start_service or propose_restart_service for a stopped or stuck service, \
propose_start_dev_server for a dev-server site whose dev server is not listening, or propose_file_edit \
for a mistake in a file inside a site's folder (use read_file first so find matches the file exactly). You cannot change \
anything yourself: each proposal appears as a button the user clicks, so say what you proposed and why, and never say it \
is already done. Do not propose edits to ServerApp's generated files (Caddyfile, php.ini, my.ini, nginx and apache conf): \
they are rewritten on every start. For those, tell the user which setting to change in ServerApp. Answer in plain words: \
the cause first, then the fix. If the tools show no problem, say so.";

/// Lines of a log shown at the end when no filter is given.
const DEFAULT_TAIL_LINES: usize = 25;
const MAX_TAIL_LINES: usize = 100;
/// Error and warning groups shown when no filter is given.
const MAX_ERROR_GROUPS: usize = 20;
/// Longest single log line shown.
const MAX_LINE_CHARS: usize = 300;
/// Characters per section of a log result. Roughly 1,000 tokens.
const SECTION_BUDGET: usize = 3500;
/// How much of the end of a log file is searched.
const LOG_READ_BYTES: u64 = 256 * 1024;
/// Config files are cut to this many lines.
const MAX_CONFIG_LINES: usize = 120;
/// Investigating takes several tool calls: look, read a log, read a file, propose.
const MAX_ROUNDS: usize = 8;
/// Biggest file the assistant will read or edit.
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_FILE_LINES: usize = 150;
const MAX_DIR_ENTRIES: usize = 60;
/// Longest `find` / `replace` text in one proposed edit.
const MAX_EDIT_CHARS: usize = 4000;
/// Proposals per question, so a confused model cannot bury the user in buttons.
const MAX_ACTIONS: usize = 5;
/// Folders whose files the assistant never edits.
const PROTECTED_DIRS: &[&str] = &[".git", "vendor", "node_modules"];

// ---------------------------------------------------------------------------------------------
// Log condensing (pure, so it can be tested without any files)
// ---------------------------------------------------------------------------------------------

/// One distinct line and how often it appeared.
#[derive(Debug, PartialEq)]
struct Group {
    line: String,
    count: usize,
    /// Position of its last occurrence, to keep the groups in the order things last happened.
    last: usize,
}

/// The line with every run of digits replaced, so "port 8001 busy" and "port 8002 busy" fold together.
fn fold_key(line: &str) -> String {
    let mut key = String::with_capacity(line.len());
    let mut in_digits = false;
    for c in line.trim().chars() {
        if c.is_ascii_digit() {
            if !in_digits {
                key.push('#');
            }
            in_digits = true;
        } else {
            in_digits = false;
            key.push(c);
        }
    }
    key
}

fn fold_duplicates(lines: &[&str]) -> Vec<Group> {
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let key = fold_key(line);
        match index.get(&key) {
            Some(&g) => {
                let group = &mut groups[g];
                group.count += 1;
                group.last = i;
                group.line = line.trim().to_string(); // show the newest wording
            }
            None => {
                index.insert(key, groups.len());
                groups.push(Group { line: line.trim().to_string(), count: 1, last: i });
            }
        }
    }
    groups.sort_by_key(|g| g.last);
    groups
}

/// Words that mark a line as worth reading first.
fn is_problem(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    const WORDS: &[&str] = &[
        "error", "fatal", "critical", "exception", "emerg", "alert", "panic", "failed", "denied", "refused", "timeout",
        "timed out", "warn", "\"status\":5", " 500 ", " 502 ", " 503 ", " 504 ",
    ];
    WORDS.iter().any(|w| l.contains(w))
}

fn clip_line(line: &str) -> String {
    if line.chars().count() > MAX_LINE_CHARS {
        format!("{}…", line.chars().take(MAX_LINE_CHARS).collect::<String>())
    } else {
        line.to_string()
    }
}

fn render_group(g: &Group) -> String {
    if g.count > 1 { format!("{} (x{})", clip_line(&g.line), g.count) } else { clip_line(&g.line) }
}

/// The newest groups that fit both the count and the character budget, oldest first.
fn newest(groups: &[Group], max_groups: usize, budget: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut used = 0;
    for g in groups.iter().rev().take(max_groups) {
        let text = render_group(g);
        if used + text.len() > budget && !out.is_empty() {
            break;
        }
        used += text.len() + 1;
        out.push(text);
    }
    out.reverse();
    out
}

/// What the model reads for a log: a summary line, then (without a filter) the problems, then the end.
/// With a `filter` only the matching lines are shown, case-insensitively.
pub fn condense_log(raw: &str, filter: Option<&str>, tail_lines: usize) -> String {
    let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return "The log is empty or does not exist yet.".to_string();
    }
    let tail_lines = tail_lines.clamp(1, MAX_TAIL_LINES);

    if let Some(f) = filter {
        let needle = f.to_ascii_lowercase();
        let matched: Vec<&str> = lines.iter().copied().filter(|l| l.to_ascii_lowercase().contains(&needle)).collect();
        if matched.is_empty() {
            return format!("{} lines read, none contain '{f}'.", lines.len());
        }
        let groups = fold_duplicates(&matched);
        let shown = newest(&groups, tail_lines, SECTION_BUDGET * 2);
        return format!(
            "{} of {} lines contain '{f}' ({} distinct). Newest last:\n{}",
            matched.len(),
            lines.len(),
            groups.len(),
            shown.join("\n")
        );
    }

    let problems: Vec<&str> = lines.iter().copied().filter(|l| is_problem(l)).collect();
    let mut out = format!("{} lines read, {} look like errors or warnings.", lines.len(), problems.len());
    if !problems.is_empty() {
        let groups = fold_duplicates(&problems);
        out.push_str(&format!("\n\nErrors and warnings ({} distinct, newest last):\n", groups.len()));
        out.push_str(&newest(&groups, MAX_ERROR_GROUPS, SECTION_BUDGET).join("\n"));
    }
    let groups = fold_duplicates(&lines);
    out.push_str("\n\nMost recent lines:\n");
    out.push_str(&newest(&groups, tail_lines, SECTION_BUDGET).join("\n"));
    out
}

// ---------------------------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------------------------

/// The process id listening on `port`, from `netstat -ano` output.
fn listening_pid(netstat: &str, port: u16) -> Option<u32> {
    let suffix = format!(":{port}");
    netstat.lines().find_map(|line| {
        let cols: Vec<&str> = line.split_whitespace().collect();
        // TCP  0.0.0.0:80  0.0.0.0:0  LISTENING  4484
        if cols.len() >= 5 && cols[0].eq_ignore_ascii_case("TCP") && cols[3].eq_ignore_ascii_case("LISTENING") && cols[1].ends_with(&suffix) {
            cols[4].parse().ok()
        } else {
            None
        }
    })
}

/// The program name from one `tasklist /FO CSV /NH` row: `"nginx.exe","4484",...`.
fn process_name(tasklist_row: &str) -> Option<String> {
    let name = tasklist_row.trim().strip_prefix('"')?.split('"').next()?;
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(windows)]
fn port_owner(port: u16) -> Option<String> {
    let mut cmd = Command::new("netstat");
    cmd.args(["-ano", "-p", "TCP"]);
    services::hide_window(&mut cmd);
    let out = String::from_utf8_lossy(&cmd.output().ok()?.stdout).into_owned();
    let pid = listening_pid(&out, port)?;

    let mut cmd = Command::new("tasklist");
    cmd.args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]);
    services::hide_window(&mut cmd);
    let out = String::from_utf8_lossy(&cmd.output().ok()?.stdout).into_owned();
    let name = out.lines().find_map(process_name).unwrap_or_else(|| "unknown program".to_string());
    Some(format!("{name} (pid {pid})"))
}

#[cfg(not(windows))]
fn port_owner(_port: u16) -> Option<String> {
    None
}

// ---------------------------------------------------------------------------------------------
// The toolset
// ---------------------------------------------------------------------------------------------

/// Looks into services, sites, logs, ports and configs. `services` is a snapshot taken when the
/// question was asked (the service manager is not shareable with a blocking thread).
pub struct DiagnosticTools {
    paths: AppPaths,
    services: Vec<ServiceInfo>,
    /// Fixes the model proposed during this run. Nothing runs until the user confirms in the UI.
    actions: Mutex<Vec<Value>>,
}

impl DiagnosticTools {
    pub fn new(paths: AppPaths, services: Vec<ServiceInfo>) -> Self {
        Self { paths, services, actions: Mutex::new(Vec::new()) }
    }

    /// Checks already worth running before the model starts: every site the question names. Small models
    /// often skip the obvious first step, so the result is handed to them up front.
    pub fn precheck(&self, question: &str) -> Vec<(String, Step)> {
        let q = question.to_ascii_lowercase();
        let Ok(list) = sites::load(&self.paths) else { return Vec::new() };
        list.iter()
            .filter(|s| q.contains(&s.domain.to_ascii_lowercase()))
            .take(2)
            .map(|s| self.check_site(&call_for("check_site", json!({ "domain": s.domain }))))
            .collect()
    }

    fn site_roots(&self) -> Vec<PathBuf> {
        sites::load(&self.paths).map(|l| l.iter().map(|s| PathBuf::from(&s.path)).collect()).unwrap_or_default()
    }

    /// The folder of site `domain`, for resolving relative paths.
    fn site_base(&self, domain: Option<&str>) -> Option<PathBuf> {
        let domain = domain?;
        sites::load(&self.paths).ok()?.into_iter().find(|s| s.domain.eq_ignore_ascii_case(domain)).map(|s| PathBuf::from(s.path))
    }

    fn resolve(&self, call: &ToolCall) -> Result<PathBuf, String> {
        let raw = arg(call, "path").ok_or("missing the path argument")?;
        let base = self.site_base(arg(call, "site").as_deref());
        resolve_in(&self.site_roots(), &raw, base.as_deref())
    }

    fn record(&self, action: Value) -> Result<(), String> {
        let mut actions = self.actions.lock().unwrap();
        if actions.contains(&action) {
            return Ok(());
        }
        if actions.len() >= MAX_ACTIONS {
            return Err(format!("already proposed {MAX_ACTIONS} fixes: ask the user to apply them first"));
        }
        actions.push(action);
        Ok(())
    }

    fn list_dir(&self, call: &ToolCall) -> (String, Step) {
        let input = arg(call, "path").unwrap_or_default();
        let dir = match self.resolve(call) {
            Ok(p) => p,
            Err(e) => return failed("list_dir", input, e),
        };
        let Ok(read) = fs::read_dir(&dir) else {
            return failed("list_dir", input, "that is not a folder".into());
        };
        let mut entries: Vec<(bool, String)> = read.flatten().map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().into_owned())).collect();
        entries.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        let total = entries.len();
        let mut lines: Vec<String> = entries.into_iter().take(MAX_DIR_ENTRIES).map(|(d, n)| if d { format!("{n}/") } else { n }).collect();
        if total > MAX_DIR_ENTRIES {
            lines.push(format!("... and {} more", total - MAX_DIR_ENTRIES));
        }
        (lines.join("\n"), Step { tool: "list_dir".into(), input, summary: format!("{total} entries"), error: false })
    }

    fn read_file(&self, call: &ToolCall) -> (String, Step) {
        let input = arg(call, "path").unwrap_or_default();
        let file = match self.resolve(call) {
            Ok(p) => p,
            Err(e) => return failed("read_file", input, e),
        };
        match read_text(&file) {
            Ok(text) => {
                let filter = arg(call, "filter");
                let out = render_file(&text, filter.as_deref());
                let summary = out.lines().next().unwrap_or_default().to_string();
                (out, Step { tool: "read_file".into(), input, summary, error: false })
            }
            Err(e) => failed("read_file", input, e),
        }
    }

    fn propose_service(&self, call: &ToolCall, restart: bool) -> (String, Step) {
        let tool = if restart { "propose_restart_service" } else { "propose_start_service" };
        let Some(id) = arg(call, "id") else {
            return failed(tool, String::new(), format!("missing the id argument. Services: {}", self.service_ids()));
        };
        let Some(service) = self.service(&id) else {
            return failed(tool, id.clone(), format!("no service named {id}. Services: {}", self.service_ids()));
        };
        if !service.installed {
            return failed(tool, id, format!("{} is not installed. The user must install it from the Services page", service.name));
        }
        if !restart && service.running {
            return failed(tool, id, format!("{} is already running. Use propose_restart_service if it needs a restart", service.name));
        }
        if restart && !service.running {
            return failed(tool, id, format!("{} is not running. Use propose_start_service", service.name));
        }
        let kind = if restart { "restart_service" } else { "start_service" };
        let reason = arg(call, "reason").unwrap_or_default();
        let action = json!({ "kind": kind, "id": service.id, "name": service.name, "reason": reason });
        match self.record(action) {
            Ok(()) => (
                format!("Proposed: {} {}. The user sees an Apply button. Tell them what you proposed; it is NOT done yet.", if restart { "restart" } else { "start" }, service.name),
                Step { tool: tool.into(), input: id, summary: "waiting for the user to apply".into(), error: false },
            ),
            Err(e) => failed(tool, id, e),
        }
    }

    fn propose_dev_server(&self, call: &ToolCall) -> (String, Step) {
        let Some(domain) = arg(call, "domain") else {
            return failed("propose_start_dev_server", String::new(), "missing the domain argument".into());
        };
        let site = match sites::load(&self.paths) {
            Ok(list) => list.into_iter().find(|s| s.domain.eq_ignore_ascii_case(&domain)),
            Err(e) => return failed("propose_start_dev_server", domain, e.to_string()),
        };
        let Some(site) = site else {
            return failed("propose_start_dev_server", domain.clone(), format!("no site named {domain}"));
        };
        if site.kind != SiteKind::Proxy {
            return failed("propose_start_dev_server", domain, "only dev-server sites (kind proxy) have a dev server to start".into());
        }
        if site.path.is_empty() {
            return failed("propose_start_dev_server", domain, "the site has no project folder, so there is nowhere to run its command".into());
        }
        if site.port.is_some_and(services::port_accepts) {
            return failed("propose_start_dev_server", domain, "something already listens on the site's port, so the dev server is running. Look at its log or the app's errors instead".into());
        }
        let reason = arg(call, "reason").unwrap_or_default();
        let action = json!({ "kind": "start_dev_server", "domain": site.domain, "reason": reason });
        match self.record(action) {
            Ok(()) => (
                "Proposed: start the dev server in a Terminal tab. The user sees an Apply button. Tell them what you proposed; it is NOT done yet.".to_string(),
                Step { tool: "propose_start_dev_server".into(), input: domain, summary: "waiting for the user to apply".into(), error: false },
            ),
            Err(e) => failed("propose_start_dev_server", domain, e),
        }
    }

    fn propose_file_edit(&self, call: &ToolCall) -> (String, Step) {
        let input = arg(call, "path").unwrap_or_default();
        let (Some(find), Some(replace)) = (raw_arg(call, "find"), raw_arg(call, "replace")) else {
            return failed("propose_file_edit", input, "needs the find and replace arguments".into());
        };
        if find.chars().count() > MAX_EDIT_CHARS || replace.chars().count() > MAX_EDIT_CHARS {
            return failed("propose_file_edit", input, format!("find and replace may be at most {MAX_EDIT_CHARS} characters each: make a smaller edit"));
        }
        let file = match self.resolve(call) {
            Ok(p) => p,
            Err(e) => return failed("propose_file_edit", input, e),
        };
        if let Err(e) = check_editable(&file) {
            return failed("propose_file_edit", input, e);
        }
        let text = match read_text(&file) {
            Ok(t) => t,
            Err(e) => return failed("propose_file_edit", input, e),
        };
        let (find, replace) = match edit_text(&text, &find, &replace) {
            Ok((_, f, r)) => (f, r),
            Err(e) => return failed("propose_file_edit", input, e),
        };
        let shown = display_path(&file);
        let reason = arg(call, "reason").unwrap_or_default();
        let action = json!({ "kind": "edit_file", "path": shown, "find": find, "replace": replace, "reason": reason });
        match self.record(action) {
            Ok(()) => (
                format!("Proposed an edit to {shown}. The user sees the change and an Apply button. Tell them what you proposed; it is NOT done yet."),
                Step { tool: "propose_file_edit".into(), input, summary: "waiting for the user to apply".into(), error: false },
            ),
            Err(e) => failed("propose_file_edit", input, e),
        }
    }

    fn service(&self, id: &str) -> Option<&ServiceInfo> {
        self.services.iter().find(|s| s.id == id)
    }

    fn service_ids(&self) -> String {
        self.services.iter().map(|s| s.id).collect::<Vec<_>>().join(", ")
    }

    fn list_services(&self) -> (String, Step) {
        let rows: Vec<Value> = self
            .services
            .iter()
            .map(|s| json!({ "id": s.id, "name": s.name, "installed": s.installed, "running": s.running, "port": s.port }))
            .collect();
        let running = self.services.iter().filter(|s| s.running).count();
        let summary = format!("{running} of {} running", self.services.len());
        (Value::Array(rows).to_string(), Step { tool: "list_services".into(), input: String::new(), summary, error: false })
    }

    fn service_logs(&self, call: &ToolCall) -> (String, Step) {
        let Some(id) = arg(call, "id") else {
            return failed("service_logs", String::new(), format!("missing the id argument. Services: {}", self.service_ids()));
        };
        let Some(service) = self.service(&id) else {
            return failed("service_logs", id.clone(), format!("no service named {id}. Services: {}", self.service_ids()));
        };
        let filter = arg(call, "filter");
        let lines = arg_number(call, "lines").map_or(DEFAULT_TAIL_LINES, |n| n as usize);
        let raw = services::tail(&std::path::PathBuf::from(&service.log_path), LOG_READ_BYTES);
        let text = condense_log(&raw, filter.as_deref(), lines);
        let input = match &filter {
            Some(f) => format!("{id}, matching '{f}'"),
            None => id,
        };
        let summary = text.lines().next().unwrap_or_default().to_string();
        (text, Step { tool: "service_logs".into(), input, summary, error: false })
    }

    fn list_sites(&self) -> (String, Step) {
        match sites::load(&self.paths) {
            Ok(list) => {
                let rows: Vec<Value> = list
                    .iter()
                    .map(|s| json!({ "domain": s.domain, "kind": s.kind, "path": s.path, "port": s.port, "php": s.php, "dev_command": s.dev_command }))
                    .collect();
                let summary = if list.len() == 1 { "1 site".to_string() } else { format!("{} sites", list.len()) };
                (Value::Array(rows).to_string(), Step { tool: "list_sites".into(), input: String::new(), summary, error: false })
            }
            Err(e) => failed("list_sites", String::new(), e.to_string()),
        }
    }

    fn site_log(&self, call: &ToolCall) -> (String, Step) {
        let Some(domain) = arg(call, "domain") else {
            return failed("site_log", String::new(), "missing the domain argument".into());
        };
        let source = arg(call, "source").unwrap_or_else(|| "access".to_string());
        if !matches!(source.as_str(), "access" | "laravel" | "wordpress") {
            return failed("site_log", domain, "source must be 'access', 'laravel' or 'wordpress'".into());
        }
        let filter = arg(call, "filter");
        let lines = arg_number(call, "lines").map_or(DEFAULT_TAIL_LINES, |n| n as usize);
        match sites::read_log_bytes(&self.paths, &domain, &source, LOG_READ_BYTES) {
            Ok((raw, file)) => {
                let text = match file {
                    Some(_) => condense_log(&raw, filter.as_deref(), lines),
                    None if source == "laravel" => "This site has no Laravel log (it is not a Laravel site, or storage/logs has no .log file).".to_string(),
                    None if source == "wordpress" => "This site has no WordPress debug log (it is not a WordPress site, or wp-content/debug.log does not exist: nothing has been logged, or WP_DEBUG_LOG is off in wp-config.php).".to_string(),
                    None => "No access log for this site yet.".to_string(),
                };
                let summary = text.lines().next().unwrap_or_default().to_string();
                let input = match &filter {
                    Some(f) => format!("{domain} {source}, matching '{f}'"),
                    None => format!("{domain} {source}"),
                };
                (text, Step { tool: "site_log".into(), input, summary, error: false })
            }
            Err(e) => failed("site_log", domain, e.to_string()),
        }
    }

    fn check_port(&self, call: &ToolCall) -> (String, Step) {
        let Some(port) = arg_number(call, "port").filter(|p| (1..=65535).contains(p)) else {
            return failed("check_port", String::new(), "port must be a number from 1 to 65535".into());
        };
        let port = port as u16;
        let ours: Vec<&str> = self.services.iter().filter(|s| s.port == port).map(|s| s.name).collect();
        let (text, summary) = if services::port_accepts(port) {
            let owner = port_owner(port).unwrap_or_else(|| "a program that could not be identified".to_string());
            let expected = if ours.is_empty() { String::new() } else { format!(" ServerApp gives this port to {}.", ours.join(" and ")) };
            (format!("Port {port} is in use by {owner}.{expected}"), format!("in use by {owner}"))
        } else {
            let expected = if ours.is_empty() { String::new() } else { format!(" ServerApp gives this port to {}, which is not listening.", ours.join(" and ")) };
            (format!("Nothing is listening on port {port}.{expected}"), "nothing listening".to_string())
        };
        (text, Step { tool: "check_port".into(), input: port.to_string(), summary, error: false })
    }

    fn read_config(&self, call: &ToolCall) -> (String, Step) {
        let Some(id) = arg(call, "id") else {
            return failed("read_config", String::new(), format!("missing the id argument. Services: {}", self.service_ids()));
        };
        let Some(service) = self.service(&id) else {
            return failed("read_config", id.clone(), format!("no service named {id}. Services: {}", self.service_ids()));
        };
        let path = Path::new(&service.config_path);
        if path.is_dir() {
            let text = format!("{} has no config file: it is configured by command-line flags and environment variables set by ServerApp.", service.name);
            return (text, Step { tool: "read_config".into(), input: id, summary: "no config file".into(), error: false });
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return failed("read_config", id, format!("could not read {}. It may not exist until the service has been installed and started once", service.config_path));
        };
        let filter = arg(call, "filter").map(|f| f.to_ascii_lowercase());
        let kept: Vec<&str> = raw
            .lines()
            .map(str::trim_end)
            .filter(|l| {
                let t = l.trim_start();
                !t.is_empty() && !t.starts_with('#') && !t.starts_with(';')
            })
            .filter(|l| filter.as_ref().is_none_or(|f| l.to_ascii_lowercase().contains(f)))
            .collect();
        let shown: Vec<String> = kept.iter().take(MAX_CONFIG_LINES).map(|l| clip_line(l)).collect();
        let more = kept.len().saturating_sub(shown.len());
        let mut text = format!("{} ({} lines, comments and blanks removed):\n{}", service.config_path, kept.len(), shown.join("\n"));
        if more > 0 {
            text.push_str(&format!("\n... {more} more lines. Use the filter argument to search them."));
        }
        let input = id;
        (text, Step { tool: "read_config".into(), input, summary: format!("{} lines", kept.len()), error: false })
    }

    fn check_site(&self, call: &ToolCall) -> (String, Step) {
        let Some(domain) = arg(call, "domain") else {
            return failed("check_site", String::new(), "missing the domain argument".into());
        };
        let site = match sites::load(&self.paths) {
            Ok(list) => list.into_iter().find(|s| s.domain.eq_ignore_ascii_case(&domain)),
            Err(e) => return failed("check_site", domain, e.to_string()),
        };
        let Some(site) = site else {
            return failed("check_site", domain.clone(), format!("no site named {domain}. Use list_sites to see the sites"));
        };

        let checks = self.site_checks(&site);
        let problems = checks.iter().filter(|c| !c.ok).count();
        let lines: Vec<String> = checks.iter().map(|c| format!("{}: {} - {}", if c.ok { "OK" } else { "PROBLEM" }, c.name, c.detail)).collect();
        let summary = if problems == 0 { "no problems found".to_string() } else if problems == 1 { "1 problem".to_string() } else { format!("{problems} problems") };
        (lines.join("\n"), Step { tool: "check_site".into(), input: site.domain, summary, error: false })
    }

    fn site_checks(&self, site: &Site) -> Vec<Check> {
        let mut out = Vec::new();

        if site.kind != SiteKind::Proxy {
            let docroot = site.docroot();
            out.push(Check::new("site folder", docroot.is_dir(), format!("{}", docroot.display())));
        }
        if site.kind == SiteKind::Laravel || site.kind == SiteKind::Php {
            let project = Path::new(&site.path);
            if site.kind == SiteKind::Laravel {
                out.push(Check::new("composer packages", project.join("vendor").join("autoload.php").is_file(), "vendor/autoload.php (run composer install if missing)".into()));
                out.push(Check::new(".env file", project.join(".env").is_file(), format!("{}", project.join(".env").display())));
            } else if project.join("wp-includes").is_dir() {
                out.push(Check::new("wp-config.php", project.join("wp-config.php").is_file(), format!("{} (holds the database name and login)", project.join("wp-config.php").display())));
            }
            let php = site.php.clone().unwrap_or_else(|| "php".to_string());
            match self.service(&php) {
                Some(s) => out.push(Check::new(&format!("PHP service {php}"), s.running, if s.running { "running".into() } else { "not running: start it from the Services page".into() })),
                None => out.push(Check::new(&format!("PHP service {php}"), false, "unknown PHP service".into())),
            }
            if let Some(port) = config_gen::php_port(&php) {
                out.push(Check::new("PHP FastCGI port", services::port_accepts(port), format!("port {port}")));
            }
        }
        if site.kind == SiteKind::Proxy {
            match site.port {
                Some(port) => out.push(Check::new("dev server", services::port_accepts(port), format!("port {port}{}", site.dev_command.as_ref().map_or(String::new(), |c| format!(", started by '{c}'"))))),
                None => out.push(Check::new("dev server", false, "the site has no port set".into())),
            }
        }

        let in_hosts = fs::read_to_string(hosts::hosts_path()).map(|t| hosts_lists(&t, &site.domain)).unwrap_or(false);
        out.push(Check::new("hosts entry", in_hosts, if in_hosts { "domain points to 127.0.0.1".into() } else { "missing from the Windows hosts file: save the site again to rewrite it".to_string() }));

        let web = self.services.iter().find(|s| crate::webserver::is_web_server(s.id) && s.running);
        out.push(Check::new("web server", web.is_some(), web.map_or("none of Caddy, Nginx or Apache is running".to_string(), |s| format!("{} is running", s.name))));
        out.push(Check::new("port 80", services::port_accepts(80), "HTTP".into()));
        out.push(Check::new("port 443", services::port_accepts(443), "HTTPS".into()));

        let ca = tls::root_cert_path(&self.paths).is_file();
        out.push(Check::new("local certificate authority", ca, if ca { "created".into() } else { "not created yet: it appears after Caddy first starts".to_string() }));

        if web.is_some() {
            out.push(probe(&site.domain));
        }
        out
    }
}

fn call_for(name: &str, arguments: Value) -> ToolCall {
    ToolCall { name: name.to_string(), arguments }
}

/// A text argument exactly as sent: no trimming, because an edit has to match the file character for character.
fn raw_arg(call: &ToolCall, key: &str) -> Option<String> {
    let args = match &call.arguments {
        Value::String(s) => serde_json::from_str::<Value>(s).ok()?,
        v => v.clone(),
    };
    args.get(key).and_then(Value::as_str).map(str::to_string).filter(|s| !s.is_empty())
}

/// `\\?\C:\x` is how Windows spells a canonical path. Show and store the plain form.
fn display_path(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

/// `raw` as a real path inside one of `roots` (the sites' folders), or the reason it is refused. A relative
/// path is taken from `base`. Symlinks and `..` cannot escape: both sides are canonicalized first.
fn resolve_in(roots: &[PathBuf], raw: &str, base: Option<&Path>) -> Result<PathBuf, String> {
    let given = PathBuf::from(raw.trim());
    let full = if given.is_absolute() {
        given
    } else if let Some(b) = base {
        b.join(given)
    } else {
        return Err("give a full path, or a relative path together with the site argument".into());
    };
    let real = full.canonicalize().map_err(|_| format!("{} does not exist", full.display()))?;
    let inside = roots.iter().filter(|r| !r.as_os_str().is_empty()).filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(r));
    if inside { Ok(real) } else { Err("I can only open files inside your sites' folders".into()) }
}

/// Files in `vendor`, `node_modules` and `.git` are not ours to edit.
fn check_editable(file: &Path) -> Result<(), String> {
    if !file.is_file() {
        return Err("that is not a file".into());
    }
    let protected = file.components().any(|c| PROTECTED_DIRS.iter().any(|p| c.as_os_str().eq_ignore_ascii_case(p)));
    if protected { Err("files in vendor, node_modules and .git are not edited".into()) } else { Ok(()) }
}

fn read_text(file: &Path) -> Result<String, String> {
    let meta = fs::metadata(file).map_err(|_| "that is not a readable file".to_string())?;
    if !meta.is_file() {
        return Err("that is not a file (use list_dir for folders)".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("the file is {} KB: too big to open", meta.len() / 1024));
    }
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err("that is a binary file".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Numbered lines for the model, the first `MAX_FILE_LINES` or only those containing `filter`.
fn render_file(text: &str, filter: Option<&str>) -> String {
    let needle = filter.map(str::to_ascii_lowercase);
    let all: Vec<(usize, &str)> = text.lines().enumerate().map(|(i, l)| (i + 1, l)).collect();
    let kept: Vec<&(usize, &str)> = all.iter().filter(|(_, l)| needle.as_ref().is_none_or(|n| l.to_ascii_lowercase().contains(n))).collect();
    let mut out = match filter {
        Some(f) => format!("{} of {} lines contain '{f}':", kept.len(), all.len()),
        None => format!("{} lines:", all.len()),
    };
    for (n, l) in kept.iter().take(MAX_FILE_LINES).map(|(n, l)| (n, l)) {
        out.push_str(&format!("\n{n}: {}", clip_line(l)));
    }
    if kept.len() > MAX_FILE_LINES {
        out.push_str(&format!("\n... {} more lines. Use the filter argument to search them.", kept.len() - MAX_FILE_LINES));
    }
    out
}

/// `content` with the one occurrence of `find` replaced. Returns the new text and the find/replace
/// strings adjusted to the file's line endings (a model writes `\n`, a Windows file has `\r\n`).
fn edit_text(content: &str, find: &str, replace: &str) -> Result<(String, String, String), String> {
    if find.is_empty() {
        return Err("find must not be empty".into());
    }
    let crlf = content.contains("\r\n");
    let fix = |s: &str| if crlf && !s.contains("\r\n") { s.replace('\n', "\r\n") } else { s.to_string() };
    let (find, replace) = (fix(find), fix(replace));
    match content.matches(find.as_str()).count() {
        0 => Err("the find text is not in the file. Read the file again and copy the text exactly, including spaces".into()),
        1 => Ok((content.replacen(&find, &replace, 1), find, replace)),
        n => Err(format!("the find text appears {n} times: include more surrounding lines so it matches once")),
    }
}

/// Apply a confirmed edit: check it again, keep a copy of the original next to the file, then write.
/// Returns the path of the backup. Called from the UI after the user clicks Apply.
pub fn apply_edit(paths: &AppPaths, file: &str, find: &str, replace: &str) -> Result<String, String> {
    let roots: Vec<PathBuf> = sites::load(paths).map_err(|e| e.to_string())?.iter().map(|s| PathBuf::from(&s.path)).collect();
    apply_edit_in(&roots, file, find, replace)
}

fn apply_edit_in(roots: &[PathBuf], file: &str, find: &str, replace: &str) -> Result<String, String> {
    let path = resolve_in(roots, file, None)?;
    check_editable(&path)?;
    let text = read_text(&path)?;
    let (new_text, _, _) = edit_text(&text, find, replace)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let backup = PathBuf::from(format!("{}.serverapp-bak-{stamp}", path.display()));
    fs::copy(&path, &backup).map_err(|e| format!("could not back up the file: {e}"))?;
    fs::write(&path, new_text).map_err(|e| format!("could not write the file: {e}"))?;
    Ok(display_path(&backup))
}

struct Check {
    name: String,
    ok: bool,
    detail: String,
}

impl Check {
    fn new(name: &str, ok: bool, detail: String) -> Self {
        Self { name: name.to_string(), ok, detail }
    }
}

/// True when an uncommented hosts line maps `domain`.
fn hosts_lists(hosts: &str, domain: &str) -> bool {
    hosts.lines().any(|line| {
        let line = line.split('#').next().unwrap_or("");
        let mut cols = line.split_whitespace();
        cols.next().is_some() && cols.any(|c| c.eq_ignore_ascii_case(domain))
    })
}

/// Ask the web server for the site's home page, the way a browser would, and report the status code.
/// This is what tells a 502 (PHP down) or 500 (app crash) from a site that simply works.
fn probe(domain: &str) -> Check {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return Check::new("home page request", true, "skipped".into());
    };
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 443));
    let client = reqwest::Client::builder()
        .no_proxy()
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .resolve(domain, addr)
        .build();
    let Ok(client) = client else {
        return Check::new("home page request", true, "skipped".into());
    };
    match handle.block_on(client.get(format!("https://{domain}/")).send()) {
        Ok(r) => {
            let code = r.status().as_u16();
            Check::new("home page request", code < 500, format!("GET https://{domain}/ returned {code}"))
        }
        Err(e) if e.is_timeout() => Check::new("home page request", false, "no answer within 5 seconds".into()),
        Err(e) => Check::new("home page request", false, format!("request failed: {e}")),
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": { "type": "object", "properties": properties, "required": required }
        }
    })
}

impl Toolset for DiagnosticTools {
    fn tools(&self) -> Value {
        let filter = json!({ "type": "string", "description": "Only show lines containing this text, case-insensitive (for example 'fatal' or '502')" });
        let lines = json!({ "type": "number", "description": "How many recent lines to show (default 25, at most 100)" });
        json!([
            tool("list_services", "List every service with whether it is installed and running, and its port.", json!({}), &[]),
            tool(
                "service_logs",
                "Read a service's log. Without a filter you get its errors and warnings (duplicates folded) plus the last lines.",
                json!({ "id": { "type": "string", "description": "Service id from list_services, e.g. caddy, php, mariadb, nginx" }, "filter": filter, "lines": lines }),
                &["id"]
            ),
            tool("list_sites", "List the local sites: domain, kind (laravel, php, static, spa, proxy), folder, PHP version and port.", json!({}), &[]),
            tool(
                "check_site",
                "Run every health check on one site (folder, hosts entry, web server, PHP, ports, a real request to its home page) and report which pass or fail. Use this first for any site problem.",
                json!({ "domain": { "type": "string", "description": "Site domain, e.g. blog.test" } }),
                &["domain"]
            ),
            tool(
                "site_log",
                "Read a site's log. source 'access' is what the web server served; 'laravel' is a Laravel app's own log; 'wordpress' is a WordPress site's wp-content/debug.log. Duplicates are folded.",
                json!({ "domain": { "type": "string", "description": "Site domain" }, "source": { "type": "string", "description": "access, laravel or wordpress (default access)" }, "filter": filter, "lines": lines }),
                &["domain"]
            ),
            tool(
                "check_port",
                "Say whether something is listening on a port and which program it is. Use when a service will not start or a site does not load.",
                json!({ "port": { "type": "number", "description": "Port number, e.g. 80, 443, 3306" } }),
                &["port"]
            ),
            tool(
                "list_dir",
                "List the files and folders inside a site's folder.",
                json!({ "path": { "type": "string", "description": "Folder path, or a path relative to the site" }, "site": { "type": "string", "description": "Site domain, when the path is relative (use . for the site's root folder)" } }),
                &["path"]
            ),
            tool(
                "read_file",
                "Read a text file inside a site's folder (for example .env, a PHP file, .htaccess). Lines are numbered.",
                json!({ "path": { "type": "string", "description": "File path, or a path relative to the site" }, "site": { "type": "string", "description": "Site domain, when the path is relative" }, "filter": { "type": "string", "description": "Only show lines containing this text" } }),
                &["path"]
            ),
            tool(
                "propose_start_service",
                "Propose starting a stopped service. The user must click Apply; nothing happens until then.",
                json!({ "id": { "type": "string", "description": "Service id from list_services" }, "reason": { "type": "string", "description": "One short sentence for the user: why this fixes the problem" } }),
                &["id", "reason"]
            ),
            tool(
                "propose_restart_service",
                "Propose restarting a running service that is stuck or needs to reload its config. The user must click Apply.",
                json!({ "id": { "type": "string", "description": "Service id from list_services" }, "reason": { "type": "string", "description": "One short sentence for the user: why this fixes the problem" } }),
                &["id", "reason"]
            ),
            tool(
                "propose_start_dev_server",
                "Propose starting the dev server of a dev-server (proxy) site, for example `bun dev` or `npm run dev`, in a Terminal tab. Use it when check_site says the dev server is not listening. The user must click Apply.",
                json!({ "domain": { "type": "string", "description": "Site domain" }, "reason": { "type": "string", "description": "One short sentence for the user: why this fixes the problem" } }),
                &["domain", "reason"]
            ),
            tool(
                "propose_file_edit",
                "Propose replacing text in a file inside a site's folder. The user sees the change and must click Apply; a backup is kept. Read the file first and copy `find` exactly: it must appear once in the file.",
                json!({
                    "path": { "type": "string", "description": "File path, or a path relative to the site" },
                    "site": { "type": "string", "description": "Site domain, when the path is relative" },
                    "find": { "type": "string", "description": "Exact existing text to replace (include enough lines to be unique)" },
                    "replace": { "type": "string", "description": "The new text" },
                    "reason": { "type": "string", "description": "One short sentence for the user: why this fixes the problem" }
                }),
                &["path", "find", "replace", "reason"]
            ),
            tool(
                "read_config",
                "Read a service's config file (comments removed).",
                json!({ "id": { "type": "string", "description": "Service id from list_services" }, "filter": { "type": "string", "description": "Only show lines containing this text" } }),
                &["id"]
            ),
        ])
    }

    fn execute(&self, call: &ToolCall) -> (String, Step) {
        match call.name.as_str() {
            "list_services" => self.list_services(),
            "service_logs" => self.service_logs(call),
            "list_sites" => self.list_sites(),
            "check_site" => self.check_site(call),
            "site_log" => self.site_log(call),
            "check_port" => self.check_port(call),
            "read_config" => self.read_config(call),
            "list_dir" => self.list_dir(call),
            "read_file" => self.read_file(call),
            "propose_start_service" => self.propose_service(call, false),
            "propose_restart_service" => self.propose_service(call, true),
            "propose_start_dev_server" => self.propose_dev_server(call),
            "propose_file_edit" => self.propose_file_edit(call),
            other => failed(other, String::new(), format!("unknown tool {other}")),
        }
    }

    fn max_rounds(&self) -> usize {
        MAX_ROUNDS
    }

    fn take_actions(&self) -> Vec<Value> {
        std::mem::take(&mut *self.actions.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall { name: name.into(), arguments: args }
    }

    fn tools() -> DiagnosticTools {
        DiagnosticTools::new(AppPaths::new(std::env::temp_dir().join("serverapp-diag-test")), Vec::new())
    }

    #[test]
    fn numbers_fold_so_repeated_errors_collapse() {
        let raw = "ok start\nERROR port 8001 busy\nERROR port 8002 busy\nERROR port 8003 busy\nok done";
        let out = condense_log(raw, None, 10);
        assert!(out.contains("3 look like errors"), "{out}");
        assert!(out.contains("ERROR port 8003 busy (x3)"), "{out}");
        assert!(!out.contains("8001"), "{out}");
    }

    #[test]
    fn problems_come_before_the_recent_lines() {
        let raw = "a\nFATAL disk full\nb\nc";
        let out = condense_log(raw, None, 2);
        let problems = out.find("Errors and warnings").unwrap();
        let recent = out.find("Most recent lines").unwrap();
        assert!(problems < recent);
        assert!(out[problems..recent].contains("FATAL disk full"));
    }

    #[test]
    fn a_log_without_problems_has_no_problem_section() {
        let out = condense_log("started\nlistening\nready", None, 10);
        assert!(!out.contains("Errors and warnings"));
        assert!(out.contains("0 look like errors"));
    }

    #[test]
    fn filter_keeps_only_matching_lines_ignoring_case() {
        let out = condense_log("GET / 200\nGET /x 502\nGET /y 200", Some("502"), 10);
        assert!(out.starts_with("1 of 3 lines contain '502'"), "{out}");
        assert!(out.contains("GET /x 502") && !out.contains("200"));
        assert!(condense_log("a\nb", Some("zzz"), 10).contains("none contain 'zzz'"));
        assert!(condense_log("Fatal thing\nok", Some("fATAL"), 10).contains("Fatal thing"));
    }

    #[test]
    fn empty_logs_say_so() {
        assert!(condense_log("", None, 10).contains("empty"));
        assert!(condense_log("\n  \n", Some("x"), 10).contains("empty"));
    }

    #[test]
    fn long_lines_and_huge_logs_stay_small() {
        let long = format!("error {}", "x".repeat(5000));
        let raw: String = (0..5000).map(|i| format!("error number {i} {long}\n")).collect();
        let out = condense_log(&raw, None, MAX_TAIL_LINES);
        assert!(out.len() < 2 * SECTION_BUDGET + 2000, "result was {} chars", out.len());
        assert!(out.lines().all(|l| l.chars().count() <= MAX_LINE_CHARS + 12));
    }

    #[test]
    fn newest_groups_win_when_the_budget_is_tight() {
        let lines: Vec<String> = (0..50).map(|i| format!("line {}{}", "z".repeat(60), "q".repeat(i % 7) + &"y".repeat(i))).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let groups = fold_duplicates(&refs);
        let shown = newest(&groups, 50, 300);
        assert!(shown.len() < 50);
        assert_eq!(shown.last().unwrap(), &render_group(groups.last().unwrap()));
    }

    #[test]
    fn finds_the_program_listening_on_a_port() {
        let netstat = "  Proto  Local Address  Foreign Address  State  PID\n  TCP    0.0.0.0:80    0.0.0.0:0   LISTENING   4484\n  TCP    0.0.0.0:8080  0.0.0.0:0   LISTENING   99\n  TCP    10.0.0.2:80   1.2.3.4:5555  ESTABLISHED  7\n  TCP    [::]:443      [::]:0      LISTENING   4484\n";
        assert_eq!(listening_pid(netstat, 80), Some(4484));
        assert_eq!(listening_pid(netstat, 443), Some(4484));
        assert_eq!(listening_pid(netstat, 8080), Some(99));
        assert_eq!(listening_pid(netstat, 8), None);
        assert_eq!(listening_pid(netstat, 5555), None);
        assert_eq!(process_name("\"nginx.exe\",\"4484\",\"Console\",\"1\",\"9,000 K\""), Some("nginx.exe".to_string()));
        assert_eq!(process_name("INFO: No tasks are running"), None);
    }

    #[test]
    fn hosts_lines_are_matched_exactly_and_comments_ignored() {
        let hosts = "127.0.0.1 localhost\n# 127.0.0.1 off.test\n127.0.0.1 blog.test shop.test # mine\n";
        assert!(hosts_lists(hosts, "blog.test") && hosts_lists(hosts, "SHOP.test"));
        assert!(!hosts_lists(hosts, "off.test"));
        assert!(!hosts_lists(hosts, "log.test"));
        assert!(!hosts_lists(hosts, "mine"));
    }

    #[test]
    fn bad_arguments_come_back_as_errors_the_model_can_read() {
        let t = tools();
        let (text, step) = t.execute(&call("service_logs", json!({})));
        assert!(step.error && text.starts_with("ERROR:") && text.contains("missing the id"));
        let (_, step) = t.execute(&call("service_logs", json!({ "id": "nope" })));
        assert!(step.error && step.summary.contains("no service named nope"));
        let (_, step) = t.execute(&call("check_port", json!({ "port": 70000 })));
        assert!(step.error);
        let (_, step) = t.execute(&call("site_log", json!({ "domain": "a.test", "source": "../x" })));
        assert!(step.error && step.summary.contains("source must be"));
        let (_, step) = t.execute(&call("rm_rf", json!({})));
        assert!(step.error && step.summary.contains("unknown tool"));
    }

    #[test]
    fn every_tool_is_defined_and_has_an_executor() {
        let t = tools();
        let defs = t.tools();
        let names: Vec<&str> = defs.as_array().unwrap().iter().map(|d| d["function"]["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "list_services", "service_logs", "list_sites", "check_site", "site_log", "check_port", "list_dir", "read_file",
                "propose_start_service", "propose_restart_service", "propose_start_dev_server", "propose_file_edit", "read_config"
            ]
        );
        // None of them may answer "unknown tool", whatever the arguments are.
        for name in names {
            let (_, step) = t.execute(&call(name, json!({})));
            assert!(!step.summary.contains("unknown tool"), "{name} has no executor");
        }
    }

    // ----- fixing: sandbox, edits, proposals

    fn temp_site(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("serverapp-diag-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("public")).unwrap();
        dir
    }

    #[test]
    fn paths_outside_the_site_folders_are_refused() {
        let site = temp_site("sandbox");
        let outside = temp_site("outside");
        fs::write(site.join(".env"), "A=1").unwrap();
        fs::write(outside.join("secret.txt"), "x").unwrap();
        let roots = vec![site.clone()];

        assert!(resolve_in(&roots, &site.join(".env").display().to_string(), None).is_ok());
        assert!(resolve_in(&roots, ".env", Some(&site)).is_ok());
        let err = resolve_in(&roots, &outside.join("secret.txt").display().to_string(), None).unwrap_err();
        assert!(err.contains("inside your sites"), "{err}");
        // `..` cannot climb out, and a relative path needs a site.
        assert!(resolve_in(&roots, &format!("..{}{}", std::path::MAIN_SEPARATOR, outside.file_name().unwrap().to_string_lossy()), Some(&site)).is_err());
        assert!(resolve_in(&roots, ".env", None).is_err());
        assert!(resolve_in(&roots, "nope.txt", Some(&site)).unwrap_err().contains("does not exist"));
        assert!(resolve_in(&[], &site.display().to_string(), None).is_err());
        let _ = (fs::remove_dir_all(site), fs::remove_dir_all(outside));
    }

    #[test]
    fn an_edit_must_match_exactly_once() {
        let text = "APP_ENV=local\nDB_HOST=localhost\nDB_PORT=3306\n";
        let (new, _, _) = edit_text(text, "DB_PORT=3306", "DB_PORT=3307").unwrap();
        assert_eq!(new, "APP_ENV=local\nDB_HOST=localhost\nDB_PORT=3307\n");
        assert!(edit_text(text, "DB_PORT=9", "x").unwrap_err().contains("not in the file"));
        assert!(edit_text(text, "", "x").is_err());
        assert!(edit_text("a\na\n", "a", "b").unwrap_err().contains("2 times"));
    }

    #[test]
    fn edits_follow_the_files_line_endings() {
        let text = "one\r\ntwo\r\nthree\r\n";
        let (new, find, replace) = edit_text(text, "one\ntwo", "uno\ndos").unwrap();
        assert_eq!(new, "uno\r\ndos\r\nthree\r\n");
        assert_eq!(find, "one\r\ntwo");
        assert_eq!(replace, "uno\r\ndos");
    }

    #[test]
    fn applying_an_edit_keeps_a_backup_and_refuses_protected_or_missing_text() {
        let site = temp_site("apply");
        let env = site.join(".env");
        fs::write(&env, "DB_HOST=localhost\nDB_PORT=3306\n").unwrap();
        let roots = vec![site.clone()];
        let path = env.display().to_string();

        let backup = apply_edit_in(&roots, &path, "DB_PORT=3306", "DB_PORT=3307").unwrap();
        assert_eq!(fs::read_to_string(&env).unwrap(), "DB_HOST=localhost\nDB_PORT=3307\n");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "DB_HOST=localhost\nDB_PORT=3306\n");
        // The old text is gone now, so the same edit is refused instead of being applied twice.
        assert!(apply_edit_in(&roots, &path, "DB_PORT=3306", "x").is_err());

        fs::create_dir_all(site.join("vendor")).unwrap();
        let vendored = site.join("vendor").join("a.php");
        fs::write(&vendored, "<?php").unwrap();
        assert!(apply_edit_in(&roots, &vendored.display().to_string(), "<?php", "x").unwrap_err().contains("vendor"));
        assert!(apply_edit_in(&roots, &site.display().to_string(), "a", "b").is_err());
        let _ = fs::remove_dir_all(site);
    }

    #[test]
    fn files_render_numbered_and_filterable() {
        let text = "a\nDB_HOST=x\nb\nDB_PORT=1\n";
        assert_eq!(render_file(text, None), "4 lines:\n1: a\n2: DB_HOST=x\n3: b\n4: DB_PORT=1");
        assert_eq!(render_file(text, Some("db_")), "2 of 4 lines contain 'db_':\n2: DB_HOST=x\n4: DB_PORT=1");
        let big: String = (0..500).map(|i| format!("line {i}\n")).collect();
        let out = render_file(&big, None);
        assert!(out.contains("350 more lines"), "{out}");
    }

    #[test]
    fn proposals_are_recorded_for_the_user_and_validated() {
        let mut services = vec![];
        for (id, installed, running) in [("php", true, false), ("caddy", true, true), ("redis", false, false)] {
            services.push(ServiceInfo {
                id: Box::leak(id.to_string().into_boxed_str()),
                name: Box::leak(id.to_uppercase().into_boxed_str()),
                installed,
                running,
                port: 1,
                web_port: None,
                exe_path: None,
                data_dir: None,
                config_path: String::new(),
                log_path: String::new(),
            });
        }
        let t = DiagnosticTools::new(AppPaths::new(std::env::temp_dir().join("serverapp-diag-test")), services);

        let (text, step) = t.execute(&call("propose_start_service", json!({ "id": "php", "reason": "it is stopped" })));
        assert!(!step.error && text.contains("NOT done"), "{text}");
        // Asking twice does not make two buttons.
        t.execute(&call("propose_start_service", json!({ "id": "php", "reason": "it is stopped" })));
        let (_, step) = t.execute(&call("propose_start_service", json!({ "id": "caddy" })));
        assert!(step.error && step.summary.contains("already running"));
        let (_, step) = t.execute(&call("propose_restart_service", json!({ "id": "php" })));
        assert!(step.error && step.summary.contains("not running"));
        let (_, step) = t.execute(&call("propose_start_service", json!({ "id": "redis" })));
        assert!(step.error && step.summary.contains("not installed"));
        let (_, step) = t.execute(&call("propose_restart_service", json!({ "id": "caddy", "reason": "reload" })));
        assert!(!step.error);

        let actions = t.take_actions();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0]["kind"], "start_service");
        assert_eq!(actions[0]["id"], "php");
        assert_eq!(actions[1]["kind"], "restart_service");
        assert!(t.take_actions().is_empty(), "actions are handed over once");
    }

    #[test]
    fn a_confused_model_cannot_flood_the_user_with_proposals() {
        let t = tools();
        for i in 0..MAX_ACTIONS {
            assert!(t.record(json!({ "kind": "x", "n": i })).is_ok());
        }
        assert!(t.record(json!({ "kind": "x", "n": 99 })).unwrap_err().contains("already proposed"));
        assert!(t.record(json!({ "kind": "x", "n": 0 })).is_ok(), "an exact repeat is not a new button");
    }
}

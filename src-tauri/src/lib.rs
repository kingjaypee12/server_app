mod agent;
mod config_gen;
mod databases;
mod diagnostics;
mod hosts;
mod job;
mod ollama;
mod packages;
mod paths;
mod query;
mod scaffold;
mod services;
mod storage;
mod sites;
mod team;
mod town_db;
mod terminal;
mod tls;
mod webserver;

use ollama::{ModelInfo, OllamaError, PullProgress};
use packages::{InstallEvent, PackageError, PackageStatus};
use paths::AppPaths;
use scaffold::{ScaffoldError, ScaffoldEvent, ScaffoldKind};
use services::{ServiceError, ServiceInfo, ServiceManager};
use sites::{Site, SiteError};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{
    ipc::Channel,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, WindowEvent,
};

/// Shared app state. Tauri stores it once and hands it to every command.
struct AppState {
    paths: AppPaths,
    services: ServiceManager,
    terminals: terminal::Terminals,
    /// When true, closing the window hides it to the tray and services keep running.
    close_to_tray: AtomicBool,
    /// True while a storage folder is being moved: services must not start meanwhile.
    moving: AtomicBool,
}

// ---- Agents page: model calls and sandboxed tools (the loop and approvals live in the webview) ----

#[tauri::command]
async fn team_chat(provider: String, model: String, messages: Vec<serde_json::Value>, state: tauri::State<'_, AppState>) -> Result<String, team::TeamError> {
    let paths = state.paths.clone();
    team::chat(&paths, &provider, &model, &messages).await
}

#[tauri::command]
fn team_key_is_set(state: tauri::State<AppState>) -> bool {
    team::key_is_set(&state.paths)
}

#[tauri::command]
fn team_set_key(key: String, state: tauri::State<AppState>) -> Result<(), team::TeamError> {
    team::set_key(&state.paths, &key)
}

#[tauri::command]
fn team_list_folder(path: String, state: tauri::State<AppState>) -> Result<String, team::TeamError> {
    team::list_folder(&state.paths, &path)
}

#[tauri::command]
fn team_list_dir(root: String, path: String) -> Result<String, team::TeamError> {
    team::list_dir(&root, &path)
}

#[tauri::command]
fn team_read_file(root: String, path: String) -> Result<String, team::TeamError> {
    team::read_file(&root, &path)
}

#[tauri::command]
fn team_write_file(root: String, path: String, content: String) -> Result<String, team::TeamError> {
    team::write_file(&root, &path, &content)
}

#[tauri::command]
async fn team_run_cmd(root: String, command: String) -> Result<String, team::TeamError> {
    team::run_cmd(&root, &command).await
}

#[tauri::command]
async fn team_http_probe(url: String, method: String, state: tauri::State<'_, AppState>) -> Result<String, team::TeamError> {
    let paths = state.paths.clone();
    team::http_probe(&paths, &url, &method).await
}

/// Command: the UI tells us whether closing the window should hide it instead of quitting.
#[tauri::command]
fn town_load(town: String, state: tauri::State<AppState>) -> Result<serde_json::Value, String> {
    town_db::load(&state.paths, &town)
}

#[tauri::command]
fn town_add_message(agent: String, sender: String, text: String, state: tauri::State<AppState>) -> Result<(), String> {
    town_db::add_message(&state.paths, &agent, &sender, &text)
}

#[tauri::command]
fn town_save_agent(agent: String, history: serde_json::Value, state: tauri::State<AppState>) -> Result<(), String> {
    town_db::save_agent(&state.paths, &agent, &history)
}

#[tauri::command]
fn town_clear_chat(agent: String, state: tauri::State<AppState>) -> Result<(), String> {
    town_db::clear_chat(&state.paths, &agent)
}

#[tauri::command]
fn town_save_task(id: String, status: String, data: serde_json::Value, state: tauri::State<AppState>) -> Result<(), String> {
    town_db::save_task(&state.paths, &id, &status, &data)
}

#[tauri::command]
fn town_add_memory(agent: String, task: String, summary: String, state: tauri::State<AppState>) -> Result<(), String> {
    town_db::add_memory(&state.paths, &agent, &task, &summary)
}

#[tauri::command]
fn town_add_event(agent: String, kind: String, detail: String, state: tauri::State<AppState>) -> Result<(), String> {
    town_db::add_event(&state.paths, &agent, &kind, &detail)
}

#[tauri::command]
fn set_close_to_tray(enabled: bool, state: tauri::State<AppState>) {
    state.close_to_tray.store(enabled, Ordering::Relaxed);
}

fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Watch service state and tell the UI the moment something changes (start, stop, crash).
/// The UI refetches on this event, so it never has to poll quickly.
fn spawn_status_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last: Vec<(&'static str, bool, bool)> = Vec::new();
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            let Some(state) = app.try_state::<AppState>() else { continue };
            let now: Vec<_> = state
                .services
                .list(&state.paths)
                .iter()
                .map(|s| (s.id, s.installed, s.running))
                .collect();
            if now != last {
                last = now;
                let _ = app.emit("service-status-changed", ());
            }
        }
    });
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show ServerApp", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit (stops all services)", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("ServerApp")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            // Exiting triggers RunEvent::Exit below, which stops every child process.
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Command: return the on-disk layout to the UI.
/// `State<AppState>` is injected by Tauri because we registered it with `manage`.
#[tauri::command]
fn get_paths(state: tauri::State<AppState>) -> AppPaths {
    state.paths.clone()
}

/// Command: every catalog package and whether it is installed.
#[tauri::command]
fn list_packages(state: tauri::State<AppState>) -> Vec<PackageStatus> {
    packages::list(&state.paths)
}

/// Command: download and install a package, streaming progress through `on_event`.
/// Async commands that borrow `State` must return `Result`, hence `PackageError`.
#[tauri::command]
async fn install_package(
    id: String,
    on_event: Channel<InstallEvent>,
    state: tauri::State<'_, AppState>,
) -> Result<(), PackageError> {
    // Nginx and Apache need mkcert for their HTTPS certificates. Fetch it first (it is tiny) so the
    // web server's own install is the last step the UI sees.
    if matches!(id.as_str(), "nginx" | "apache") {
        let mkcert = packages::find("mkcert")?;
        if !packages::is_installed(&state.paths, &mkcert) {
            packages::install(&state.paths, &mkcert, &on_event).await?;
        }
    }
    let def = packages::find(&id)?;
    packages::install(&state.paths, &def, &on_event).await
}

#[tauri::command]
async fn uninstall_package(
    id: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), PackageError> {
    // Don't delete files out from under a running program. (Packages with no
    // matching service just return an error we ignore.)
    let _ = state.services.stop(&state.paths, &id).await;
    let def = packages::find(&id)?;
    packages::uninstall(&state.paths, &def)
}

#[tauri::command]
fn list_services(state: tauri::State<AppState>) -> Vec<ServiceInfo> {
    state.services.list(&state.paths)
}

#[tauri::command]
async fn start_service(id: String, state: tauri::State<'_, AppState>) -> Result<(), ServiceError> {
    if state.moving.load(Ordering::Relaxed) {
        return Err(std::io::Error::other("a storage folder is being moved. Wait for it to finish").into());
    }
    state.services.start(&state.paths, &id).await
}

#[tauri::command]
async fn stop_service(id: String, state: tauri::State<'_, AppState>) -> Result<(), ServiceError> {
    state.services.stop(&state.paths, &id).await
}

/// The database CLI calls block, so run them on a blocking thread, not the UI's.
#[tauri::command]
async fn list_databases(state: tauri::State<'_, AppState>) -> Result<Vec<String>, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::list(&paths))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn database_sizes(state: tauri::State<'_, AppState>) -> Result<std::collections::HashMap<String, u64>, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::sizes(&paths))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn pg_database_sizes(state: tauri::State<'_, AppState>) -> Result<std::collections::HashMap<String, u64>, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::pg_sizes(&paths))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn create_database(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::create(&paths, &name))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

/// Run SQL against one database. Blocking client calls, so off the UI thread.
#[tauri::command]
async fn run_query(
    engine: query::Engine,
    database: String,
    sql: String,
    state: tauri::State<'_, AppState>,
) -> Result<query::QueryResult, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || query::run(&paths, engine, &database, &sql))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

/// Re-run a query and write every row to a .csv or .xlsx file. Returns the row count.
#[tauri::command]
async fn export_query(
    engine: query::Engine,
    database: String,
    sql: String,
    format: query::ExportFormat,
    dest: String,
    state: tauri::State<'_, AppState>,
) -> Result<usize, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || query::export(&paths, engine, &database, &sql, format, &dest))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn database_schema(
    engine: query::Engine,
    database: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<query::TableInfo>, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || query::schema(&paths, engine, &database))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

/// True when the SQL only reads data; the UI asks for confirmation otherwise.
#[tauri::command]
fn sql_is_read_only(sql: String) -> bool {
    query::is_read_only(&sql)
}

/// Let the model answer a question about a database by running read-only queries itself.
#[tauri::command]
async fn ai_agent_chat(
    engine: query::Engine,
    database: String,
    model: String,
    messages: Vec<ollama::ChatMessage>,
    state: tauri::State<'_, AppState>,
) -> Result<agent::AgentReply, OllamaError> {
    let tools = agent::DatabaseTools::new(state.paths.clone(), engine, database);
    agent::run(std::sync::Arc::new(tools), model, messages).await
}

/// Let the model troubleshoot the app: it reads service state, site checks, logs, ports and configs
/// through read-only tools. `messages` is the chat so far (user and assistant turns); the system
/// prompt is added here so the webview cannot change what the assistant is allowed to do.
#[tauri::command]
async fn ai_diagnose_chat(
    model: String,
    messages: Vec<ollama::ChatMessage>,
    state: tauri::State<'_, AppState>,
) -> Result<agent::AgentReply, OllamaError> {
    // The service manager cannot move to a blocking thread, so hand the tools a snapshot of it.
    let tools = std::sync::Arc::new(diagnostics::DiagnosticTools::new(state.paths.clone(), state.services.list(&state.paths)));

    // Run the obvious first checks for any site the question names, and give the model the results up
    // front: small models often skip them. Blocking (it makes a real request), so off the async runtime.
    let question = messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();
    let pre = {
        let t = tools.clone();
        tokio::task::spawn_blocking(move || t.precheck(&question))
            .await
            .map_err(|e| OllamaError::Api(e.to_string()))?
    };
    let mut system = diagnostics::SYSTEM_PROMPT.to_string();
    for (text, _) in &pre {
        system.push_str("\n\nChecks ServerApp already ran for you (do not ask the user to run them):\n");
        system.push_str(text);
    }

    let mut convo = vec![ollama::ChatMessage { role: "system".into(), content: system }];
    convo.extend(messages.into_iter().filter(|m| m.role != "system"));
    let mut reply = agent::run(tools, model, convo).await?;
    reply.steps.splice(0..0, pre.into_iter().map(|(_, step)| step));
    Ok(reply)
}

/// Apply a file edit the assistant proposed and the user confirmed. Checked again here: the file must be
/// inside a site's folder and the text must still match exactly once. Returns the backup file's path.
#[tauri::command]
async fn apply_ai_file_edit(path: String, find: String, replace: String, state: tauri::State<'_, AppState>) -> Result<String, String> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || diagnostics::apply_edit(&paths, &path, &find, &replace))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn ai_chat(model: String, messages: Vec<ollama::ChatMessage>) -> Result<String, OllamaError> {
    ollama::chat(&model, &messages).await
}

/// Movable folders with their current location and size (sizes are summed on a blocking thread).
#[tauri::command]
async fn get_storage(state: tauri::State<'_, AppState>) -> Result<Vec<storage::StorageLocation>, storage::StorageError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || storage::list(&paths))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()).into())
}

/// Move one folder to `dest`. Stops the services that use it first; the UI restarts the app afterwards.
#[tauri::command]
async fn move_storage(
    key: String,
    dest: String,
    on_event: Channel<storage::MoveProgress>,
    state: tauri::State<'_, AppState>,
) -> Result<storage::MoveOutcome, storage::StorageError> {
    // Check the destination before stopping anything, so a typo does not take MariaDB down.
    let src = state.paths.location(&key);
    storage::validate_destination(&src, std::path::Path::new(&dest))?;
    if state.moving.swap(true, Ordering::SeqCst) {
        return Err(storage::StorageError::Invalid("another move is already running".into()));
    }
    let result = async {
        // "packages" holds every program, so everything has to stop. Otherwise only the one service.
        let to_stop: Vec<String> = if key == "packages" {
            state.services.list(&state.paths).into_iter().filter(|s| s.running).map(|s| s.id.to_string()).collect()
        } else {
            vec![key.clone()]
        };
        for id in to_stop {
            let _ = state.services.stop(&state.paths, &id).await;
        }
        let (paths, dest) = (state.paths.clone(), std::path::PathBuf::from(dest));
        tokio::task::spawn_blocking(move || {
            storage::move_location(&paths, &key, &dest, &|p| {
                let _ = on_event.send(p);
            })
        })
        .await
        .map_err(|e| storage::StorageError::from(std::io::Error::other(e.to_string())))?
    }
    .await;
    // After a successful move the paths in memory are stale until the restart, so stay locked then.
    if result.is_err() {
        state.moving.store(false, Ordering::SeqCst);
    }
    result
}

/// Restart the app so it reads the new storage locations.
#[tauri::command]
fn restart_app(app: AppHandle, state: tauri::State<AppState>) {
    state.services.stop_all(&state.paths);
    app.restart();
}

#[tauri::command]
async fn list_ai_models() -> Result<Vec<ModelInfo>, OllamaError> {
    ollama::list().await
}

#[tauri::command]
async fn pull_ai_model(name: String, on_event: Channel<PullProgress>) -> Result<(), OllamaError> {
    ollama::pull(&name, &on_event).await
}

#[tauri::command]
async fn delete_ai_model(name: String) -> Result<(), OllamaError> {
    ollama::delete(&name).await
}

#[tauri::command]
async fn list_pg_databases(state: tauri::State<'_, AppState>) -> Result<Vec<String>, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::list_pg(&paths))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn create_pg_database(name: String, state: tauri::State<'_, AppState>) -> Result<(), ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::create_pg(&paths, &name))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn list_backups(state: tauri::State<'_, AppState>) -> Result<Vec<databases::BackupInfo>, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::list_backups(&paths))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn create_backup(database: String, state: tauri::State<'_, AppState>) -> Result<String, ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::create_backup(&paths, &database))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn restore_backup(
    file: String,
    database: String,
    on_event: Channel<databases::ImportProgress>,
    state: tauri::State<'_, AppState>,
) -> Result<(), ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || {
        databases::restore_backup(&paths, &file, &database, &mut |sent, total| {
            let _ = on_event.send(databases::ImportProgress { sent, total });
        })
    })
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn import_sql_file(
    path: String,
    database: String,
    on_event: Channel<databases::ImportProgress>,
    state: tauri::State<'_, AppState>,
) -> Result<(), ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || {
        databases::import_file(&paths, std::path::Path::new(&path), &database, &mut |sent, total| {
            let _ = on_event.send(databases::ImportProgress { sent, total });
        })
    })
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
async fn delete_backup(file: String, state: tauri::State<'_, AppState>) -> Result<(), ServiceError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || databases::delete_backup(&paths, &file))
        .await
        .map_err(|e| std::io::Error::other(e.to_string()))?
}

#[tauri::command]
fn service_logs(id: String, state: tauri::State<AppState>) -> Result<String, ServiceError> {
    state.services.logs(&state.paths, &id)
}

/// Make the hosts file, Caddyfile and (if running) Caddy match the saved site list.
/// Blocking: the hosts update waits for the user to answer the UAC prompt.
fn apply_sites(paths: &AppPaths, list: &[Site], web: Option<&'static str>) -> Result<(), SiteError> {
    hosts::sync(&sites::domains(list)).map_err(|e| SiteError::Hosts(e.to_string()))?;
    reload_web_server(paths, list, web)
}

/// Rewrite the running web server's config and reload it. With none running, only refresh the
/// Caddyfile (every server regenerates its own config when it starts).
fn reload_web_server(paths: &AppPaths, list: &[Site], web: Option<&'static str>) -> Result<(), SiteError> {
    match web {
        Some(id) if id != "caddy" => webserver::reload(paths, id, list),
        running => {
            config_gen::write_caddyfile(paths, list)?;
            if running.is_some() {
                services::reload_caddy(paths)?;
            }
            Ok(())
        }
    }
}

/// Apache cannot reload in place (see `webserver::needs_restart`): after its config changed,
/// stop it and start it again.
async fn restart_if_apache(state: &tauri::State<'_, AppState>, web: Option<&'static str>) -> Result<(), SiteError> {
    if web.is_some_and(webserver::needs_restart) {
        let _ = state.services.stop(&state.paths, "apache").await;
        state.services.start(&state.paths, "apache").await.map_err(|e| SiteError::Caddy(e.to_string()))?;
    }
    Ok(())
}

fn join_err(e: tokio::task::JoinError) -> SiteError {
    SiteError::Io(std::io::Error::other(e.to_string()))
}

#[tauri::command]
fn list_sites(state: tauri::State<AppState>) -> Result<Vec<Site>, SiteError> {
    sites::load(&state.paths)
}

#[tauri::command]
async fn add_site(site: Site, state: tauri::State<'_, AppState>) -> Result<Vec<Site>, SiteError> {
    let paths = state.paths.clone();
    let web = state.services.running_web_server();
    let list = tokio::task::spawn_blocking(move || {
        let domain = site.domain.clone();
        let list = sites::add(&paths, site)?;
        // If applying fails (e.g. the user declined UAC) undo the add, so the
        // saved list never claims a site that doesn't actually work.
        if let Err(e) = apply_sites(&paths, &list, web) {
            let _ = sites::remove(&paths, &domain);
            return Err(e);
        }
        Ok(list)
    })
    .await
    .map_err(join_err)??;
    restart_if_apache(&state, web).await?;
    Ok(list)
}

/// Command: change a site's domain, folder, type, port, PHP version or dev command.
/// The hosts file (administrator prompt) is only touched when the domain changed.
#[tauri::command]
async fn update_site(
    old_domain: String,
    site: Site,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<Site>, SiteError> {
    let paths = state.paths.clone();
    let web = state.services.running_web_server();
    let list = tokio::task::spawn_blocking(move || {
        let new_domain = site.domain.clone();
        let (list, previous) = sites::update(&paths, &old_domain, site)?;
        let applied = if new_domain != old_domain {
            apply_sites(&paths, &list, web)
        } else {
            reload_web_server(&paths, &list, web)
        };
        // Undo on failure (e.g. the user declined the administrator prompt) so the saved list stays truthful.
        if let Err(e) = applied {
            let _ = sites::restore(&paths, &new_domain, previous);
            return Err(e);
        }
        Ok(list)
    })
    .await
    .map_err(join_err)??;
    restart_if_apache(&state, web).await?;
    Ok(list)
}

#[tauri::command]
async fn remove_site(
    domain: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<Site>, SiteError> {
    let paths = state.paths.clone();
    let web = state.services.running_web_server();
    let list = tokio::task::spawn_blocking(move || {
        let list = sites::remove(&paths, &domain)?;
        apply_sites(&paths, &list, web)?;
        Ok::<_, SiteError>(list)
    })
    .await
    .map_err(join_err)??;
    restart_if_apache(&state, web).await?;
    Ok(list)
}

/// Command: create a new Laravel or Vue project in `target` (a folder that must not exist yet).
/// Output streams to the UI through `on_event`; the command resolves when the tools finish.
#[tauri::command]
async fn create_project(
    kind: ScaffoldKind,
    target: String,
    php: Option<String>,
    on_event: Channel<ScaffoldEvent>,
    state: tauri::State<'_, AppState>,
) -> Result<(), ScaffoldError> {
    let paths = state.paths.clone();
    scaffold::create(&paths, kind, std::path::Path::new(&target), php.as_deref(), &on_event).await
}

#[tauri::command]
fn detect_project(path: String) -> Result<sites::Detection, SiteError> {
    sites::detect(&path)
}

/// Command: choose which PHP version a Laravel site uses. Rewrites the Caddyfile and reloads Caddy;
/// the hosts file is untouched, so there is no administrator prompt.
#[tauri::command]
async fn set_site_php(
    domain: String,
    php: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<Site>, SiteError> {
    let paths = state.paths.clone();
    let web = state.services.running_web_server();
    let list = tokio::task::spawn_blocking(move || {
        let list = sites::set_php(&paths, &domain, php)?;
        reload_web_server(&paths, &list, web)?;
        Ok::<_, SiteError>(list)
    })
    .await
    .map_err(join_err)??;
    restart_if_apache(&state, web).await?;
    Ok(list)
}

/// The end of a site's log. `source` is "access" or "laravel". Returns the text and the file it came from.
#[tauri::command]
fn site_log(domain: String, source: String, state: tauri::State<AppState>) -> Result<SiteLog, SiteError> {
    let (text, file) = sites::read_log(&state.paths, &domain, &source)?;
    Ok(SiteLog { text, path: file.map(|f| f.display().to_string()) })
}

#[derive(serde::Serialize)]
struct SiteLog {
    text: String,
    path: Option<String>,
}

/// Start a built-in terminal. `domain` opens it in that site's folder; without one it opens in the
/// user's home folder. The app's PHP is put first on PATH so `php artisan` just works.
#[tauri::command]
fn terminal_open(
    domain: Option<String>,
    cols: u16,
    rows: u16,
    on_event: Channel<terminal::TerminalEvent>,
    state: tauri::State<AppState>,
) -> Result<u32, String> {
    // A site's own PHP version wins over the default one, so `php artisan` matches what the site serves.
    let mut php_id = "php".to_string();
    let cwd = match domain {
        Some(d) => {
            let list = sites::load(&state.paths).map_err(|e| e.to_string())?;
            let site = list.iter().find(|s| s.domain == d).ok_or_else(|| SiteError::NotFound(d.clone()).to_string())?;
            if site.path.trim().is_empty() || !std::path::Path::new(&site.path).is_dir() {
                return Err(SiteError::PathMissing(site.path.clone()).to_string());
            }
            if let Some(id) = site.php.as_deref().filter(|id| config_gen::is_php(id)) {
                php_id = id.to_string();
            }
            site.path.clone()
        }
        None => std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string()),
    };
    let mut prefix = Vec::new();
    // Fall back to the default PHP if the site's version isn't installed.
    let php_def = packages::find(&php_id)
        .ok()
        .filter(|d| packages::is_installed(&state.paths, d))
        .or_else(|| packages::find("php").ok());
    if let Some(def) = php_def {
        let exe = packages::install_dir(&state.paths, &def).join(&def.exe);
        if let Some(dir) = exe.parent().filter(|_| exe.is_file()) {
            prefix.push(dir.display().to_string());
        }
    }
    state.terminals.open(&cwd, prefix, cols, rows, on_event).map_err(|e| e.to_string())
}

#[tauri::command]
fn terminal_write(id: u32, data: String, state: tauri::State<AppState>) -> Result<(), terminal::TerminalError> {
    state.terminals.write(id, &data)
}

#[tauri::command]
fn terminal_resize(id: u32, cols: u16, rows: u16, state: tauri::State<AppState>) -> Result<(), terminal::TerminalError> {
    state.terminals.resize(id, cols, rows)
}

#[tauri::command]
fn terminal_close(id: u32, state: tauri::State<AppState>) {
    state.terminals.close(id);
}

/// Open a terminal window in the site's project folder (Windows Terminal if present, else cmd).
#[tauri::command]
fn open_terminal(domain: String, state: tauri::State<AppState>) -> Result<(), SiteError> {
    let list = sites::load(&state.paths)?;
    let site = list.iter().find(|s| s.domain == domain).ok_or_else(|| SiteError::NotFound(domain.clone()))?;
    if site.path.trim().is_empty() || !std::path::Path::new(&site.path).is_dir() {
        return Err(SiteError::PathMissing(site.path.clone()));
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    // Windows Terminal hands off to its own window and exits; only trust it if it exited cleanly.
    let wt = std::process::Command::new("wt.exe")
        .current_dir(&site.path)
        .args(["-d", "."])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    if matches!(wt, Ok(s) if s.success()) {
        return Ok(());
    }
    // Fallback: a plain console window of its own, started in the project folder.
    std::process::Command::new("cmd.exe")
        .current_dir(&site.path)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()?;
    Ok(())
}

#[tauri::command]
async fn trust_https(state: tauri::State<'_, AppState>) -> Result<(), SiteError> {
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || tls::trust_local_ca(&paths)).await.map_err(join_err)?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // `setup` runs once at startup, before the window shows.
        .setup(|app| {
            let root = app.path().local_data_dir()?.join("ServerApp");
            let paths = AppPaths::load(root);
            paths.ensure()?;
            app.manage(AppState {
                paths,
                services: ServiceManager::default(),
                close_to_tray: AtomicBool::new(false),
                moving: AtomicBool::new(false),
                terminals: terminal::Terminals::default(),
            });
            build_tray(app.handle())?;
            spawn_status_watcher(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let hide = window
                    .try_state::<AppState>()
                    .is_some_and(|s| s.close_to_tray.load(Ordering::Relaxed));
                if hide {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_paths,
            list_packages,
            install_package,
            uninstall_package,
            list_services,
            start_service,
            stop_service,
            service_logs,
            list_databases,
            database_sizes,
            pg_database_sizes,
            create_database,
            run_query,
            export_query,
            database_schema,
            sql_is_read_only,
            ai_chat,
            ai_agent_chat,
            ai_diagnose_chat,
            apply_ai_file_edit,
            get_storage,
            move_storage,
            restart_app,
            list_ai_models,
            pull_ai_model,
            delete_ai_model,
            list_pg_databases,
            create_pg_database,
            list_backups,
            create_backup,
            restore_backup,
            import_sql_file,
            delete_backup,
            list_sites,
            add_site,
            update_site,
            site_log,
            remove_site,
            set_site_php,
            detect_project,
            create_project,
            set_close_to_tray,
            trust_https,
            open_terminal,
            terminal_open,
            terminal_write,
            terminal_resize,
            terminal_close,
            team_chat,
            team_key_is_set,
            team_set_key,
            team_list_dir,
            team_list_folder,
            team_read_file,
            team_write_file,
            team_run_cmd,
            team_http_probe,
            town_load,
            town_add_message,
            town_save_agent,
            town_clear_chat,
            town_save_task,
            town_add_memory,
            town_add_event
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // Run the event loop. When the app exits, stop every child process so
    // Caddy/PHP are not left running invisibly in the background.
    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.terminals.close_all();
                state.services.stop_all(&state.paths);
            }
        }
    });
}

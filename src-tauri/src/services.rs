//! Starting, stopping and inspecting the long-running programs.
//!
//! Each service is a child process whose stdout/stderr go to `logs/<id>.log`.
//! `ServiceManager` remembers the running children so we can stop them later,
//! including when the app itself quits.

use crate::{config_gen, packages, paths::AppPaths, sites};
use serde::{Serialize, Serializer};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
use thiserror::Error;

/// Static description of a service we know how to run.
struct ServiceDef {
    id: &'static str,
    name: &'static str,
    /// Catalog package that provides the executable.
    package: &'static str,
    port: u16,
    /// Second port for a web page the user can open (Mailpit's inbox).
    web_port: Option<u16>,
    /// More ports that must be free to start (web servers also need 443).
    extra_ports: &'static [u16],
}

const SERVICES: &[ServiceDef] = &[
    ServiceDef { id: "caddy", name: "Caddy", package: "caddy", port: config_gen::HTTP_PORT, web_port: None, extra_ports: &[443] },
    ServiceDef { id: "php", name: "PHP 8.4 (FastCGI)", package: "php", port: config_gen::FASTCGI_PORT, web_port: None, extra_ports: &[] },
    ServiceDef { id: "php83", name: "PHP 8.3 (FastCGI)", package: "php83", port: config_gen::FASTCGI_PORT_83, web_port: None, extra_ports: &[] },
    ServiceDef { id: "php85", name: "PHP 8.5 (FastCGI)", package: "php85", port: config_gen::FASTCGI_PORT_85, web_port: None, extra_ports: &[] },
    ServiceDef { id: "mariadb", name: "MariaDB", package: "mariadb", port: config_gen::MYSQL_PORT, web_port: None, extra_ports: &[] },
    ServiceDef { id: "redis", name: "Redis", package: "redis", port: config_gen::REDIS_PORT, web_port: None, extra_ports: &[] },
    ServiceDef { id: "postgresql", name: "PostgreSQL", package: "postgresql", port: config_gen::POSTGRES_PORT, web_port: None, extra_ports: &[] },
    ServiceDef { id: "ollama", name: "Ollama", package: "ollama", port: config_gen::OLLAMA_PORT, web_port: None, extra_ports: &[] },
    ServiceDef {
        id: "mailpit",
        name: "Mailpit",
        package: "mailpit",
        port: config_gen::MAILPIT_SMTP_PORT,
        web_port: Some(config_gen::MAILPIT_WEB_PORT),
        extra_ports: &[],
    },
    ServiceDef { id: "nginx", name: "Nginx", package: "nginx", port: config_gen::HTTP_PORT, web_port: None, extra_ports: &[443] },
    ServiceDef { id: "apache", name: "Apache", package: "apache", port: config_gen::HTTP_PORT, web_port: None, extra_ports: &[443] },
];

#[derive(Debug, Serialize)]
pub struct ServiceInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub installed: bool,
    pub running: bool,
    pub port: u16,
    /// Port of a web page to open in the browser (Mailpit's inbox), if the service has one.
    pub web_port: Option<u16>,
    /// Full path of the program, once installed.
    pub exe_path: Option<String>,
    /// Folder holding the service's data (databases, certificates). PHP has none.
    pub data_dir: Option<String>,
    pub config_path: String,
    pub log_path: String,
}

/// The config file to show for a service. Mailpit and Ollama are configured by flags and
/// environment variables, so they point at the config folder; PostgreSQL's lives in its data folder.
fn config_path(paths: &AppPaths, id: &str) -> PathBuf {
    match id {
        "caddy" => paths.conf.join("Caddyfile"),
        id if config_gen::is_php(id) => paths.conf.join(config_gen::php_ini_name(id)),
        "mariadb" => paths.conf.join("my.ini"),
        "postgresql" => paths.postgres_dir().join("postgresql.conf"),
        "nginx" | "apache" => crate::webserver::config_file(paths, id),
        "mailpit" | "ollama" => paths.conf.clone(),
        _ => paths.conf.join("redis.conf"),
    }
}

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("unknown service: {0}")]
    Unknown(String),
    #[error("{0} is not installed yet. Install it from the Packages list first")]
    NotInstalled(String),
    #[error("already running")]
    AlreadyRunning,
    #[error("{0} is running and already uses ports 80 and 443. Stop it first: only one web server can run at a time")]
    OtherWebServer(String),
    #[error("port {0} is already in use by another program")]
    PortInUse(u16),
    #[error("{name} exited right after starting. Last log lines:\n{log}")]
    ExitedEarly { name: String, log: String },
    #[error("first-time database setup failed:\n{0}")]
    InitFailed(String),
    #[error("MariaDB is not running. Start it first")]
    DbNotRunning,
    #[error("database error: {0}")]
    Db(String),
    #[error("invalid database name: use letters, numbers and underscores (max 64)")]
    InvalidName,
    #[error("file error: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Package(#[from] packages::PackageError),
    #[error(transparent)]
    Sites(#[from] sites::SiteError),
}

impl Serialize for ServiceError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[derive(Default)]
pub struct ServiceManager {
    // A Mutex lets several commands share this map safely. Only one holds the
    // lock at a time. We never hold it across an `.await`.
    running: Mutex<HashMap<String, Child>>,
}

fn find_def(id: &str) -> Result<&'static ServiceDef, ServiceError> {
    SERVICES.iter().find(|s| s.id == id).ok_or_else(|| ServiceError::Unknown(id.to_string()))
}

fn log_path(paths: &AppPaths, id: &str) -> PathBuf {
    paths.logs.join(format!("{id}.log"))
}

/// Hide the black console window that Windows would otherwise open per child.
#[cfg(windows)]
pub fn hide_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
pub fn hide_window(_cmd: &mut Command) {}

/// Is nothing else listening on this local port? Binding then dropping the listener tells us.
fn port_is_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Can we open a connection to this local port right now?
pub fn port_accepts(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

/// Read roughly the last `max_bytes` of a file as text (so huge logs stay cheap).
pub fn tail(path: &PathBuf, max_bytes: u64) -> String {
    let Ok(mut f) = File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(max_bytes)));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Kill a process and everything it spawned. `taskkill /T` walks the process tree.
fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &child.id().to_string(), "/T", "/F"]);
        hide_window(&mut cmd);
        let _ = cmd.output();
    }
    let _ = child.kill(); // no-op if already dead
    let _ = child.wait(); // reap it so it doesn't linger as a zombie
}

/// Stop a child. MariaDB gets a polite shutdown first so InnoDB can flush
/// cleanly; everything else (and MariaDB if the polite way fails) is killed.
fn shutdown(paths: &AppPaths, id: &str, mut child: Child) {
    if id == "postgresql" {
        // `pg_ctl stop -m fast` lets PostgreSQL finish a clean shutdown (no crash recovery next time).
        if let Ok(pkg) = packages::find("postgresql") {
            let pg_ctl = packages::install_dir(paths, &pkg).join("bin").join("pg_ctl.exe");
            let mut cmd = Command::new(pg_ctl);
            cmd.args(["stop", "-m", "fast", "-w", "-t", "10", "-D"]).arg(paths.postgres_dir());
            hide_window(&mut cmd);
            let _ = cmd.output();
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    if id == "mariadb" {
        if let Ok(pkg) = packages::find("mariadb") {
            let admin = packages::install_dir(paths, &pkg).join("bin").join("mariadb-admin.exe");
            let mut cmd = Command::new(admin);
            cmd.args(["-u", "root", "-h", "127.0.0.1", "--connect-timeout=3", "shutdown"]);
            hide_window(&mut cmd);
            let _ = cmd.output();
            // Give it up to 10 seconds to exit on its own.
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    kill_tree(&mut child);
}

/// Where Caddy keeps its state (we point `XDG_DATA_HOME` here when starting it).
pub fn caddy_data_dir(paths: &AppPaths) -> PathBuf {
    paths.data.join("caddy")
}

/// Tell a running Caddy to re-read the Caddyfile without dropping connections.
pub fn reload_caddy(paths: &AppPaths) -> Result<(), sites::SiteError> {
    let pkg = packages::find("caddy").map_err(|e| sites::SiteError::Caddy(e.to_string()))?;
    let dir = packages::install_dir(paths, &pkg);
    let mut cmd = Command::new(dir.join(&pkg.exe));
    cmd.current_dir(&dir)
        .args(["reload", "--config"])
        .arg(paths.conf.join("Caddyfile"))
        .args(["--adapter", "caddyfile"]);
    cmd.env("XDG_DATA_HOME", caddy_data_dir(paths)).env("XDG_CONFIG_HOME", caddy_data_dir(paths));
    hide_window(&mut cmd);
    let out = cmd.output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(sites::SiteError::Caddy(String::from_utf8_lossy(&out.stderr).trim().to_string()))
    }
}

/// First start only: create MariaDB's system tables. Safe to call every time.
fn initialize_mariadb(paths: &AppPaths) -> Result<(), ServiceError> {
    let pkg = packages::find("mariadb")?;
    let dir = packages::install_dir(paths, &pkg);
    let datadir = paths.mariadb_dir();
    if datadir.join("mysql").is_dir() {
        return Ok(());
    }
    fs::create_dir_all(&datadir)?;

    let mut cmd = Command::new(dir.join("bin").join("mariadb-install-db.exe"));
    cmd.current_dir(&dir).arg(format!("--datadir={}", datadir.display()));
    hide_window(&mut cmd);
    let out = cmd.output()?;
    if !out.status.success() {
        // Remove the half-built folder so the next attempt starts clean.
        let _ = fs::remove_dir_all(&datadir);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return Err(ServiceError::InitFailed(text));
    }
    Ok(())
}

/// First start only: `initdb` creates the PostgreSQL cluster. Trust auth on localhost, like MariaDB's
/// passwordless root, since the server only listens on 127.0.0.1.
fn initialize_postgres(paths: &AppPaths) -> Result<(), ServiceError> {
    let pkg = packages::find("postgresql")?;
    let dir = packages::install_dir(paths, &pkg);
    let datadir = paths.postgres_dir();
    if datadir.join("PG_VERSION").is_file() {
        return Ok(());
    }
    fs::create_dir_all(&datadir)?;

    let mut cmd = Command::new(dir.join("bin").join("initdb.exe"));
    cmd.current_dir(&dir)
        .arg("-D")
        .arg(&datadir)
        .args(["-U", "postgres", "--auth=trust", "--encoding=UTF8", "--no-instructions"]);
    hide_window(&mut cmd);
    let out = cmd.output()?;
    if !out.status.success() {
        let _ = fs::remove_dir_all(&datadir);
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        return Err(ServiceError::InitFailed(text));
    }
    Ok(())
}

impl ServiceManager {
    /// Which web server (caddy, nginx or apache) is running right now, if any.
    pub fn running_web_server(&self) -> Option<&'static str> {
        let mut running = self.running.lock().unwrap();
        crate::webserver::WEB_SERVERS.iter().copied().find(|id| match running.get_mut(*id) {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        })
    }

    pub fn list(&self, paths: &AppPaths) -> Vec<ServiceInfo> {
        let mut running = self.running.lock().unwrap();
        SERVICES
            .iter()
            .map(|def| {
                // A child that exited on its own (crash) must show as stopped.
                let alive = match running.get_mut(def.id) {
                    Some(child) => matches!(child.try_wait(), Ok(None)),
                    None => false,
                };
                if !alive {
                    running.remove(def.id);
                }
                let pkg = packages::find(def.package).ok();
                let installed = pkg.as_ref().map(|p| packages::is_installed(paths, p)).unwrap_or(false);
                let exe_path = pkg
                    .as_ref()
                    .filter(|_| installed)
                    .map(|p| packages::install_dir(paths, p).join(&p.exe).display().to_string());
                let data_dir = (!config_gen::is_php(def.id)).then(|| {
                    let dir = if crate::paths::STORAGE_KEYS.contains(&def.id) { paths.location(def.id) } else { paths.data.join(def.id) };
                    dir.display().to_string()
                });
                ServiceInfo {
                    id: def.id,
                    name: def.name,
                    installed,
                    running: alive,
                    port: def.port,
                    web_port: def.web_port,
                    exe_path,
                    data_dir,
                    config_path: config_path(paths, def.id).display().to_string(),
                    log_path: paths.logs.join(format!("{}.log", def.id)).display().to_string(),
                }
            })
            .collect()
    }

    /// Spawn the process. Returns once it has been launched (not once it is healthy).
    fn spawn(&self, paths: &AppPaths, def: &ServiceDef) -> Result<(), ServiceError> {
        let pkg = packages::find(def.package)?;
        if !packages::is_installed(paths, &pkg) {
            return Err(ServiceError::NotInstalled(def.name.to_string()));
        }
        if self.running.lock().unwrap().contains_key(def.id) {
            return Err(ServiceError::AlreadyRunning);
        }
        if crate::webserver::is_web_server(def.id) {
            if let Some(other) = self.running_web_server().filter(|o| *o != def.id) {
                let name = SERVICES.iter().find(|s| s.id == other).map_or(other, |s| s.name);
                return Err(ServiceError::OtherWebServer(name.to_string()));
            }
        }
        if !port_is_free(def.port) {
            return Err(ServiceError::PortInUse(def.port));
        }
        for extra in def.web_port.iter().chain(def.extra_ports) {
            if !port_is_free(*extra) {
                return Err(ServiceError::PortInUse(*extra));
            }
        }

        let dir = packages::install_dir(paths, &pkg);
        let mut cmd = Command::new(dir.join(&pkg.exe));
        cmd.current_dir(&dir);

        match def.id {
            "caddy" => {
                config_gen::ensure_default_site(paths)?;
                let sites = sites::load(paths)?;
                let caddyfile = config_gen::write_caddyfile(paths, &sites)?;
                let caddy_data = caddy_data_dir(paths);
                fs::create_dir_all(&caddy_data)?;
                cmd.args(["run", "--config"]).arg(&caddyfile).args(["--adapter", "caddyfile"]);
                // Keep Caddy's own state inside our data folder, not the user's AppData.
                cmd.env("XDG_DATA_HOME", &caddy_data).env("XDG_CONFIG_HOME", &caddy_data);
            }
            id if config_gen::is_php(id) => {
                let ini = config_gen::write_php_ini(paths, id, &dir)?;
                cmd.args(["-b", &format!("127.0.0.1:{}", def.port), "-c"]).arg(&ini);
                cmd.env("PHP_FCGI_MAX_REQUESTS", "0");
            }
            "mariadb" => {
                let ini = config_gen::write_mariadb_ini(paths, &dir)?;
                // `--defaults-file` must be the first argument. `--console` sends logs to stdout.
                cmd.arg(format!("--defaults-file={}", ini.display())).arg("--console");
            }
            "redis" => {
                let conf = config_gen::write_redis_conf(paths)?;
                cmd.arg(conf);
            }
            "nginx" | "apache" => {
                let list = sites::load(paths)?;
                let conf = crate::webserver::prepare(paths, def.id, &list)?;
                crate::webserver::check(paths, def.id)?;
                if def.id == "nginx" {
                    cmd.arg("-p").arg(crate::webserver::run_dir(paths, def.id)).arg("-c").arg(conf);
                } else {
                    cmd.arg("-f").arg(conf);
                }
            }
            "postgresql" => {
                cmd.args(config_gen::postgres_args(&paths.postgres_dir()));
            }
            "ollama" => {
                let models = paths.ollama_models_dir();
                fs::create_dir_all(&models)?;
                cmd.arg("serve")
                    .env("OLLAMA_HOST", format!("127.0.0.1:{}", config_gen::OLLAMA_PORT))
                    .env("OLLAMA_MODELS", &models);
            }
            "mailpit" => {
                let dir = paths.data.join("mailpit");
                fs::create_dir_all(&dir)?;
                cmd.args(config_gen::mailpit_args(&dir.join("mailpit.db")));
            }
            other => return Err(ServiceError::Unknown(other.to_string())),
        }

        // Send both output streams to the same log file.
        let log = OpenOptions::new().create(true).append(true).open(log_path(paths, def.id))?;
        if def.id == "apache" {
            // Apache writes its own error log to the same file (see the generated `ErrorLog`).
            // A second handle from us would fight it for the file on Windows.
            cmd.stdout(Stdio::null()).stderr(Stdio::null()).stdin(Stdio::null());
        } else {
            cmd.stdout(Stdio::from(log.try_clone()?)).stderr(Stdio::from(log)).stdin(Stdio::null());
        }
        hide_window(&mut cmd);

        let child = cmd.spawn()?;
        crate::job::add(&child); // Windows kills it if the app dies without a normal quit
        self.running.lock().unwrap().insert(def.id.to_string(), child);
        Ok(())
    }

    /// Start a service and wait until it accepts connections (up to 20s).
    /// If it dies first (bad config, missing DLL...) return its last log lines.
    pub async fn start(&self, paths: &AppPaths, id: &str) -> Result<(), ServiceError> {
        let def = find_def(id)?;

        if id == "mariadb" {
            // Disk-heavy and slow on first run, so keep it off the async threads.
            let p = paths.clone();
            tokio::task::spawn_blocking(move || initialize_mariadb(&p))
                .await
                .map_err(|e| io::Error::other(e.to_string()))??;
        }

        if id == "postgresql" {
            let p = paths.clone();
            tokio::task::spawn_blocking(move || initialize_postgres(&p))
                .await
                .map_err(|e| io::Error::other(e.to_string()))??;
        }

        self.spawn(paths, def)?;

        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            {
                let mut running = self.running.lock().unwrap();
                if let Some(child) = running.get_mut(def.id) {
                    if let Ok(Some(_status)) = child.try_wait() {
                        running.remove(def.id);
                        return Err(ServiceError::ExitedEarly {
                            name: def.name.to_string(),
                            log: tail(&log_path(paths, def.id), 2000),
                        });
                    }
                }
            } // lock released before we sleep
            if port_accepts(def.port) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        // Still alive but not answering yet: leave it running; the logs will say why.
        Ok(())
    }

    pub async fn stop(&self, paths: &AppPaths, id: &str) -> Result<(), ServiceError> {
        let def = find_def(id)?;
        // Take the child out of the map first so the lock is not held while we wait.
        let child = self.running.lock().unwrap().remove(def.id);
        if let Some(child) = child {
            let p = paths.clone();
            tokio::task::spawn_blocking(move || shutdown(&p, def.id, child))
                .await
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        Ok(())
    }

    /// Called when the app quits so nothing is left running in the background.
    pub fn stop_all(&self, paths: &AppPaths) {
        let children: Vec<(String, Child)> = self.running.lock().unwrap().drain().collect();
        for (id, child) in children {
            shutdown(paths, &id, child);
        }
    }

    pub fn logs(&self, paths: &AppPaths, id: &str) -> Result<String, ServiceError> {
        let def = find_def(id)?;
        Ok(tail(&log_path(paths, def.id), 16 * 1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_service_is_rejected() {
        assert!(matches!(find_def("nope"), Err(ServiceError::Unknown(_))));
    }

    #[test]
    fn all_services_are_registered() {
        let ids: Vec<_> = SERVICES.iter().map(|s| s.id).collect();
        assert_eq!(ids, ["caddy", "php", "php83", "php85", "mariadb", "redis", "postgresql", "ollama", "mailpit", "nginx", "apache"]);
    }

    #[test]
    fn occupied_port_is_detected() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!port_is_free(port));
        assert!(port_accepts(port));
        drop(listener);
        assert!(port_is_free(port));
    }

    #[test]
    fn tail_returns_only_the_end() {
        let file = std::env::temp_dir().join("serverapp-test-tail.log");
        fs::write(&file, "0123456789").unwrap();
        assert_eq!(tail(&file, 4), "6789");
        assert_eq!(tail(&file, 100), "0123456789");
        fs::remove_file(&file).unwrap();
    }
}

//! The list of local websites, saved in `sites.json`.
//!
//! Everything here is plain data + validation. Applying a change (hosts file,
//! Caddyfile, reload) is orchestrated by the commands in `lib.rs`.

use crate::paths::AppPaths;
use serde::{Deserialize, Serialize, Serializer};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use thiserror::Error;

/// Folder holding one access log per site.
pub fn site_logs_dir(paths: &AppPaths) -> PathBuf {
    paths.logs.join("sites")
}

/// `<logs>/sites/blog.test.log`: written by whichever web server is running.
pub fn site_log_file(dir: &Path, domain: &str) -> PathBuf {
    dir.join(format!("{domain}.log"))
}

/// The newest `*.log` in a Laravel project's `storage/logs` (it is `laravel.log` or `laravel-DATE.log`).
fn newest_laravel_log(project: &Path) -> Option<PathBuf> {
    let dir = project.join("storage").join("logs");
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// WordPress writes its debug log here when `WP_DEBUG_LOG` is on (ServerApp's generated wp-config does).
fn wordpress_log(project: &Path) -> Option<PathBuf> {
    let file = project.join("wp-content").join("debug.log");
    file.is_file().then_some(file)
}

/// The end of one of a site's logs: `access` (what the web server served), `laravel` or `wordpress` (the app's own log).
pub fn read_log(paths: &AppPaths, domain: &str, source: &str) -> Result<(String, Option<PathBuf>), SiteError> {
    read_log_bytes(paths, domain, source, 64 * 1024)
}

/// Like [`read_log`], reading up to `max_bytes` from the end (the assistant searches further back).
pub fn read_log_bytes(paths: &AppPaths, domain: &str, source: &str, max_bytes: u64) -> Result<(String, Option<PathBuf>), SiteError> {
    let site = load(paths)?.into_iter().find(|s| s.domain == domain).ok_or_else(|| SiteError::NotFound(domain.to_string()))?;
    let file = match source {
        "access" => Some(site_log_file(&site_logs_dir(paths), domain)),
        "laravel" if site.kind == SiteKind::Laravel => newest_laravel_log(Path::new(&site.path)),
        "wordpress" if site.kind == SiteKind::Php => wordpress_log(Path::new(&site.path)),
        _ => None,
    };
    let text = file.as_ref().map(|f| crate::services::tail(f, max_bytes)).unwrap_or_default();
    Ok((text, file))
}

/// Serializes read-modify-write cycles on `sites.json` so two commands can't clobber each other.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SiteKind {
    /// Laravel project: serves `<path>/public` through PHP.
    Laravel,
    /// Plain folder of files.
    Static,
    /// Single-page app build (e.g. Vue `dist/`): unknown URLs fall back to index.html.
    Spa,
    /// Forward to a running dev server (e.g. `npm run dev` on port 5173).
    Proxy,
    /// A PHP application served from the project folder itself, with pretty URLs routed to `index.php`
    /// (WordPress and most other PHP apps).
    Php,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub domain: String,
    pub kind: SiteKind,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub port: Option<u16>,
    /// PHP service id (`php`, `php83`, ...) for Laravel sites. `None` means the default version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub php: Option<String>,
    /// Command that starts the dev server of a `proxy` site (default `npm run dev`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_command: Option<String>,
}

impl Site {
    /// The folder Caddy should serve files from.
    pub fn docroot(&self) -> PathBuf {
        let base = PathBuf::from(&self.path);
        match self.kind {
            SiteKind::Laravel => base.join("public"),
            _ => base,
        }
    }
}

#[derive(Debug, Error)]
pub enum SiteError {
    #[error("invalid domain: use letters, numbers and hyphens, ending in .test (e.g. blog.test)")]
    InvalidDomain,
    #[error("{0} already exists")]
    Duplicate(String),
    #[error("folder does not exist: {0}")]
    PathMissing(String),
    #[error("that folder path contains characters that are not allowed")]
    InvalidPath,
    #[error("a dev server port between 1 and 65535 is required")]
    InvalidPort,
    #[error("the dev server command must be one line of at most 300 characters")]
    InvalidCommand,
    #[error("unknown PHP version: {0}")]
    InvalidPhp(String),
    #[error("no such site: {0}")]
    NotFound(String),
    #[error("could not update the hosts file: {0}")]
    Hosts(String),
    #[error("web server: {0}")]
    Caddy(String),
    #[error("HTTPS certificate: {0}")]
    Trust(String),
    #[error("sites.json is damaged: {0}")]
    Parse(String),
    #[error("file error: {0}")]
    Io(#[from] io::Error),
}

impl Serialize for SiteError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// `something.test`, lowercase, labels of letters/digits/hyphens (no leading or trailing hyphen).
pub fn is_valid_domain(d: &str) -> bool {
    if d.len() > 253 || !d.ends_with(".test") {
        return false;
    }
    d.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    }) && d.split('.').count() >= 2
}

pub fn validate(site: &Site) -> Result<(), SiteError> {
    if !is_valid_domain(&site.domain) {
        return Err(SiteError::InvalidDomain);
    }
    if let Some(id) = &site.php {
        if !crate::config_gen::is_php(id) {
            return Err(SiteError::InvalidPhp(id.clone()));
        }
    }
    // The path is written inside quotes in the Caddyfile, so reject anything that could break out.
    if site.path.chars().any(|c| c == '"' || c.is_control()) {
        return Err(SiteError::InvalidPath);
    }
    if let Some(cmd) = &site.dev_command {
        if cmd.len() > 300 || cmd.chars().any(|c| c.is_control()) {
            return Err(SiteError::InvalidCommand);
        }
    }
    match site.kind {
        SiteKind::Proxy => {
            if site.port.is_none_or(|p| p == 0) {
                return Err(SiteError::InvalidPort);
            }
        }
        _ => {
            if !Path::new(&site.path).is_dir() {
                return Err(SiteError::PathMissing(site.path.clone()));
            }
        }
    }
    Ok(())
}

fn file(paths: &AppPaths) -> PathBuf {
    paths.root.join("sites.json")
}

fn read(paths: &AppPaths) -> Result<Vec<Site>, SiteError> {
    match fs::read_to_string(file(paths)) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| SiteError::Parse(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

/// Write to a temp file then rename, so a crash can't leave a half-written list.
fn write(paths: &AppPaths, sites: &[Site]) -> Result<(), SiteError> {
    let tmp = file(paths).with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(sites).expect("sites serialize"))?;
    fs::rename(tmp, file(paths))?;
    Ok(())
}

pub fn load(paths: &AppPaths) -> Result<Vec<Site>, SiteError> {
    let _guard = LOCK.lock().unwrap();
    read(paths)
}

pub fn add(paths: &AppPaths, site: Site) -> Result<Vec<Site>, SiteError> {
    validate(&site)?;
    let _guard = LOCK.lock().unwrap();
    let mut sites = read(paths)?;
    if sites.iter().any(|s| s.domain == site.domain) {
        return Err(SiteError::Duplicate(site.domain));
    }
    sites.push(site);
    write(paths, &sites)?;
    Ok(sites)
}

pub fn remove(paths: &AppPaths, domain: &str) -> Result<Vec<Site>, SiteError> {
    let _guard = LOCK.lock().unwrap();
    let mut sites = read(paths)?;
    let before = sites.len();
    sites.retain(|s| s.domain != domain);
    if sites.len() == before {
        return Err(SiteError::NotFound(domain.to_string()));
    }
    write(paths, &sites)?;
    Ok(sites)
}

/// Replace the site saved as `old_domain` with `site` (same position in the list). Returns the new
/// list and the previous entry, so the caller can undo if applying the change fails.
pub fn update(paths: &AppPaths, old_domain: &str, site: Site) -> Result<(Vec<Site>, Site), SiteError> {
    validate(&site)?;
    let _guard = LOCK.lock().unwrap();
    let mut sites = read(paths)?;
    let i = sites.iter().position(|s| s.domain == old_domain).ok_or_else(|| SiteError::NotFound(old_domain.to_string()))?;
    if site.domain != old_domain && sites.iter().any(|s| s.domain == site.domain) {
        return Err(SiteError::Duplicate(site.domain));
    }
    let previous = std::mem::replace(&mut sites[i], site);
    write(paths, &sites)?;
    Ok((sites, previous))
}

/// Put `previous` back after a failed `update`.
pub fn restore(paths: &AppPaths, current_domain: &str, previous: Site) -> Result<(), SiteError> {
    let _guard = LOCK.lock().unwrap();
    let mut sites = read(paths)?;
    if let Some(i) = sites.iter().position(|s| s.domain == current_domain) {
        sites[i] = previous;
        write(paths, &sites)?;
    }
    Ok(())
}

/// Change which PHP version a site uses. `None` goes back to the default version.
pub fn set_php(paths: &AppPaths, domain: &str, php: Option<String>) -> Result<Vec<Site>, SiteError> {
    if let Some(id) = &php {
        if !crate::config_gen::is_php(id) {
            return Err(SiteError::InvalidPhp(id.clone()));
        }
    }
    let _guard = LOCK.lock().unwrap();
    let mut sites = read(paths)?;
    let site = sites.iter_mut().find(|s| s.domain == domain).ok_or_else(|| SiteError::NotFound(domain.to_string()))?;
    site.php = php;
    write(paths, &sites)?;
    Ok(sites)
}

pub fn domains(sites: &[Site]) -> Vec<String> {
    sites.iter().map(|s| s.domain.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_validation() {
        assert!(is_valid_domain("blog.test"));
        assert!(is_valid_domain("my-app.sub.test"));
        assert!(!is_valid_domain("blog.com"));
        assert!(!is_valid_domain("Blog.test"));
        assert!(!is_valid_domain("-bad.test"));
        assert!(!is_valid_domain(".test"));
        assert!(!is_valid_domain("a b.test"));
        assert!(!is_valid_domain("x.test\n127.0.0.1 evil.com"));
    }

    #[test]
    fn laravel_docroot_is_public() {
        let s = Site { domain: "a.test".into(), kind: SiteKind::Laravel, path: "C:/p/blog".into(), port: None, php: None, dev_command: None };
        assert_eq!(s.docroot(), PathBuf::from("C:/p/blog").join("public"));
    }

    #[test]
    fn proxy_needs_a_port_and_static_needs_a_folder() {
        let proxy = Site { domain: "a.test".into(), kind: SiteKind::Proxy, path: String::new(), port: None, php: None, dev_command: None };
        assert!(matches!(validate(&proxy), Err(SiteError::InvalidPort)));
        // A missing folder under temp (not a made-up drive letter, which can be slow to probe).
        let missing = std::env::temp_dir().join("serverapp-definitely-missing");
        let stat = Site { domain: "a.test".into(), kind: SiteKind::Static, path: missing.to_string_lossy().into(), port: None, php: None, dev_command: None };
        assert!(matches!(validate(&stat), Err(SiteError::PathMissing(_))));
    }

    #[test]
    fn update_replaces_in_place_and_can_be_restored() {
        let root = std::env::temp_dir().join("serverapp-test-sites-update");
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.clone());
        paths.ensure().unwrap();
        let www: String = paths.www.to_string_lossy().into();
        let mk = |d: &str| Site { domain: d.into(), kind: SiteKind::Static, path: www.clone(), port: None, php: None, dev_command: None };
        add(&paths, mk("a.test")).unwrap();
        add(&paths, mk("b.test")).unwrap();
        // Renaming onto another site's domain is refused; renaming to a free one keeps the position.
        assert!(matches!(update(&paths, "a.test", mk("b.test")), Err(SiteError::Duplicate(_))));
        let (list, previous) = update(&paths, "a.test", mk("c.test")).unwrap();
        assert_eq!(domains(&list), vec!["c.test", "b.test"]);
        assert_eq!(previous.domain, "a.test");
        restore(&paths, "c.test", previous).unwrap();
        assert_eq!(domains(&load(&paths).unwrap()), vec!["a.test", "b.test"]);
        assert!(matches!(update(&paths, "zzz.test", mk("d.test")), Err(SiteError::NotFound(_))));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn add_remove_roundtrip() {
        let root = std::env::temp_dir().join("serverapp-test-sites");
        let _ = fs::remove_dir_all(&root);
        let paths = AppPaths::new(root.clone());
        paths.ensure().unwrap();
        let site = Site { domain: "demo.test".into(), kind: SiteKind::Static, path: paths.www.to_string_lossy().into(), port: None, php: None, dev_command: None };
        assert_eq!(add(&paths, site.clone()).unwrap().len(), 1);
        assert!(matches!(add(&paths, site), Err(SiteError::Duplicate(_))));
        assert_eq!(load(&paths).unwrap().len(), 1);
        assert!(remove(&paths, "demo.test").unwrap().is_empty());
        assert!(matches!(remove(&paths, "demo.test"), Err(SiteError::NotFound(_))));
        fs::remove_dir_all(&root).unwrap();
    }
}

/// What we found in a folder. Detection only reads; it never modifies project files.
#[derive(Debug, Clone, Serialize)]
pub struct Detection {
    /// Best guess; the user always confirms it in the wizard.
    pub kind: SiteKind,
    /// Plain-language reason, shown next to the suggestion.
    pub reason: String,
    pub has_dist: bool,
}

/// Look at a folder and guess how to serve it.
pub fn detect(path: &str) -> Result<Detection, SiteError> {
    if path.chars().any(|c| c == '"' || c.is_control()) {
        return Err(SiteError::InvalidPath);
    }
    let dir = Path::new(path);
    if !dir.is_dir() {
        return Err(SiteError::PathMissing(path.to_string()));
    }
    let has_dist = dir.join("dist").join("index.html").is_file();
    let (kind, reason) = if dir.join("artisan").is_file() && dir.join("composer.json").is_file() {
        (SiteKind::Laravel, "Found artisan and composer.json: a Laravel project")
    } else if dir.join("wp-config.php").is_file() || (dir.join("wp-load.php").is_file() && dir.join("wp-includes").is_dir()) {
        (SiteKind::Php, "Found WordPress files: served with PHP, pretty permalinks work")
    } else if dir.join("package.json").is_file() && has_dist {
        (SiteKind::Spa, "Found package.json and a built dist/ folder: a single-page app")
    } else if dir.join("package.json").is_file() {
        (SiteKind::Proxy, "Found package.json without a build: run its dev server and proxy to it")
    } else if dir.join("index.php").is_file() && !dir.join("index.html").is_file() {
        (SiteKind::Php, "Found index.php: a PHP site")
    } else if dir.join("index.html").is_file() {
        (SiteKind::Static, "Found index.html: a static site")
    } else {
        (SiteKind::Static, "No known project files found: serving the folder as static files")
    };
    Ok(Detection { kind, reason: reason.to_string(), has_dist })
}

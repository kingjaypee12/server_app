//! Create new Laravel / Vue projects by running Composer or npm.
//!
//! Composer (a single `composer.phar`) and a CA bundle are downloaded on first use,
//! each checked against the SHA-256 its publisher posts next to it. Command output is
//! streamed line by line to the UI so a minutes-long `composer create-project` is not a black box.

use crate::{config_gen, databases, packages, paths::AppPaths, services::hide_window};
use serde::{Deserialize, Serialize, Serializer};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tauri::ipc::Channel;
use thiserror::Error;

const COMPOSER_URL: &str = "https://getcomposer.org/download/latest-stable/composer.phar";
const COMPOSER_SUM_URL: &str = "https://getcomposer.org/download/latest-stable/composer.phar.sha256sum";
const CACERT_URL: &str = "https://curl.se/ca/cacert.pem";
const CACERT_SUM_URL: &str = "https://curl.se/ca/cacert.pem.sha256";
const WORDPRESS_URL: &str = "https://wordpress.org/latest.zip";
const WORDPRESS_SUM_URL: &str = "https://wordpress.org/latest.zip.sha1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScaffoldKind {
    Laravel,
    Vue,
    Wordpress,
}

/// Progress streamed to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum ScaffoldEvent {
    /// A new step began (shown as the current stage).
    Stage { label: String },
    /// One line of output from Composer / npm.
    Line { text: String },
}

#[derive(Debug, Error)]
pub enum ScaffoldError {
    #[error("PHP is not installed. Install it on the Services page first")]
    PhpMissing,
    #[error("Node.js was not found. Install Node.js (https://nodejs.org) and restart ServerApp")]
    NodeMissing,
    #[error("{0}")]
    InvalidTarget(String),
    #[error("could not download {what}: {why}")]
    Download { what: &'static str, why: String },
    #[error("{what} failed the checksum check, so it was not used")]
    Checksum { what: &'static str },
    #[error("{step} failed (exit code {code}). See the output above for the reason")]
    StepFailed { step: String, code: String },
    #[error("file error: {0}")]
    Io(#[from] io::Error),
    #[error("package error: {0}")]
    Package(#[from] packages::PackageError),
    #[error("{0}")]
    Database(String),
}

impl Serialize for ScaffoldError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// The folder must not exist yet (or be an empty folder): we never write into an existing project.
pub fn validate_target(target: &Path) -> Result<(), ScaffoldError> {
    let text = target.to_string_lossy();
    if text.chars().any(|c| c == '"' || c.is_control()) {
        return Err(ScaffoldError::InvalidTarget("that folder path contains characters that are not allowed".into()));
    }
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return Err(ScaffoldError::InvalidTarget(
            "the project folder name may only use letters, numbers, dots, hyphens and underscores".into(),
        ));
    }
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty());
    if !parent.is_some_and(Path::is_dir) {
        return Err(ScaffoldError::InvalidTarget("the parent folder does not exist".into()));
    }
    if target.exists() {
        let empty = target.is_dir() && fs::read_dir(target)?.next().is_none();
        if !empty {
            return Err(ScaffoldError::InvalidTarget(format!(
                "{} already exists and is not empty. Choose a new folder name",
                target.display()
            )));
        }
    }
    Ok(())
}

pub fn composer_phar(paths: &AppPaths) -> PathBuf {
    paths.packages.join("composer").join("composer.phar")
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Download `url`, check it against the hash published at `sum_url`, then write it to `dest`.
async fn fetch_verified(
    what: &'static str,
    url: &str,
    sum_url: &str,
    dest: &Path,
) -> Result<(), ScaffoldError> {
    let dl = |why: reqwest::Error| ScaffoldError::Download { what, why: why.to_string() };
    let sums = reqwest::get(sum_url).await.map_err(dl)?.error_for_status().map_err(dl)?.text().await.map_err(dl)?;
    // Both publishers use "<hash>  <filename>"; the hash is the first word.
    let expected = sums.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let bytes = reqwest::get(url).await.map_err(dl)?.error_for_status().map_err(dl)?.bytes().await.map_err(dl)?;
    if hex(&bytes) != expected {
        return Err(ScaffoldError::Checksum { what });
    }
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    // Write beside the destination, then rename, so a crash never leaves a half-written file.
    let tmp = dest.with_extension("part");
    fs::write(&tmp, &bytes)?;
    fs::rename(&tmp, dest)?;
    Ok(())
}

/// Make sure Composer and the CA bundle exist locally. Safe to call every time.
async fn ensure_tools(paths: &AppPaths, send: &impl Fn(ScaffoldEvent)) -> Result<(), ScaffoldError> {
    let cacert = paths.conf.join(config_gen::CACERT_FILE);
    if !cacert.is_file() {
        send(ScaffoldEvent::Stage { label: "Downloading the CA certificate bundle".into() });
        fetch_verified("the CA certificate bundle", CACERT_URL, CACERT_SUM_URL, &cacert).await?;
    }
    let phar = composer_phar(paths);
    if !phar.is_file() {
        send(ScaffoldEvent::Stage { label: "Downloading Composer".into() });
        fetch_verified("Composer", COMPOSER_URL, COMPOSER_SUM_URL, &phar).await?;
    }
    Ok(())
}

/// Run a command to completion, forwarding every output line. Blocking: call from `spawn_blocking`.
fn run_step(mut cmd: Command, step: &str, on_event: &Channel<ScaffoldEvent>) -> Result<(), ScaffoldError> {
    hide_window(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;

    let forward = |stream: Box<dyn io::Read + Send>| {
        let channel = on_event.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let text = line.trim_end().to_string();
                if !text.is_empty() {
                    let _ = channel.send(ScaffoldEvent::Line { text });
                }
            }
        })
    };
    let out = forward(Box::new(child.stdout.take().expect("piped")));
    let err = forward(Box::new(child.stderr.take().expect("piped")));
    let status = child.wait()?;
    let _ = out.join();
    let _ = err.join();

    if status.success() {
        Ok(())
    } else {
        Err(ScaffoldError::StepFailed {
            step: step.to_string(),
            code: status.code().map_or("unknown".into(), |c| c.to_string()),
        })
    }
}

/// `cmd /C npm ...`: npm is a .cmd script on Windows, which cannot be spawned directly.
fn npm(args: &[&str], cwd: &Path) -> Command {
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", "npm"]).args(args).current_dir(cwd).env("CI", "true");
    cmd
}

/// The database a new WordPress folder gets: `wp_` plus the folder name with anything odd turned into `_`.
pub fn wordpress_db_name(folder: &str) -> String {
    let body: String = folder.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let mut name = format!("wp_{body}");
    name.truncate(64);
    name
}

/// 64 random characters for one WordPress key/salt. Only characters that are safe inside a PHP
/// single-quoted string, so no escaping is ever needed.
fn random_salt() -> io::Result<String> {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.,;:!@#%^&*()[]{}~|";
    let mut raw = [0u8; 64];
    getrandom::fill(&mut raw).map_err(|e| io::Error::other(e.to_string()))?;
    // 256 is not a multiple of the alphabet size; the slight bias is irrelevant for a local dev salt.
    Ok(raw.iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect())
}

/// Turn WordPress's `wp-config-sample.php` into a working config for the local MariaDB:
/// root with no password, unique salts, debug logging to `wp-content/debug.log` (never shown on the page).
pub fn wordpress_config(sample: &str, db_name: &str, port: u16, mut salt: impl FnMut() -> String) -> String {
    let mut out = sample
        .replace("database_name_here", db_name)
        .replace("username_here", "root")
        .replace("password_here", "")
        .replace("'localhost'", &format!("'127.0.0.1:{port}'"));
    while out.contains("put your unique phrase here") {
        out = out.replacen("put your unique phrase here", &salt(), 1);
    }
    let extras = "define( 'WP_DEBUG', true );\ndefine( 'WP_DEBUG_LOG', true );\ndefine( 'WP_DEBUG_DISPLAY', false );\ndefine( 'FS_METHOD', 'direct' );\n";
    // The sample already defines WP_DEBUG (false); replace that line, or else add ours before the stop-editing marker.
    if let Some(start) = out.find("define( 'WP_DEBUG', false );") {
        out.replace_range(start..start + "define( 'WP_DEBUG', false );".len(), extras.trim_end());
    } else if let Some(at) = out.find("/* That's all, stop editing!") {
        out.insert_str(at, extras);
    } else {
        out.push_str(extras);
    }
    out
}

/// Download WordPress, check it against the SHA-1 wordpress.org publishes, unpack it into `target`,
/// create its database and write `wp-config.php`. The browser installer (site title, admin user) is left to the user.
async fn create_wordpress(
    paths: &AppPaths,
    target: &Path,
    name: &str,
    send: &impl Fn(ScaffoldEvent),
) -> Result<(), ScaffoldError> {
    let db = wordpress_db_name(name);
    // Fail before downloading 44 MB if the database cannot be reached.
    if !crate::services::port_accepts(config_gen::MYSQL_PORT) {
        return Err(ScaffoldError::Database("MariaDB is not running. Start it on the Services page, then try again".into()));
    }
    send(ScaffoldEvent::Stage { label: "Downloading WordPress".into() });
    let dl = |why: reqwest::Error| ScaffoldError::Download { what: "WordPress", why: why.to_string() };
    let sums = reqwest::get(WORDPRESS_SUM_URL).await.map_err(dl)?.error_for_status().map_err(dl)?.text().await.map_err(dl)?;
    let expected = sums.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let bytes = reqwest::get(WORDPRESS_URL).await.map_err(dl)?.error_for_status().map_err(dl)?.bytes().await.map_err(dl)?;
    let actual: String = Sha1::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected {
        return Err(ScaffoldError::Checksum { what: "WordPress" });
    }

    send(ScaffoldEvent::Stage { label: "Unpacking WordPress".into() });
    let zip = paths.packages.join("wordpress-latest.zip");
    if let Some(dir) = zip.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&zip, &bytes)?;
    let (zip_for_task, dest) = (zip.clone(), target.to_path_buf());
    let unpacked = tokio::task::spawn_blocking(move || packages::extract_zip(&zip_for_task, &dest))
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    let _ = fs::remove_file(&zip);
    unpacked?;

    send(ScaffoldEvent::Stage { label: "Creating the database and wp-config.php".into() });
    let paths_for_db = paths.clone();
    let db_for_task = db.clone();
    tokio::task::spawn_blocking(move || databases::create(&paths_for_db, &db_for_task))
        .await
        .map_err(|e| io::Error::other(e.to_string()))?
        .map_err(|e| ScaffoldError::Database(e.to_string()))?;
    let sample = fs::read_to_string(target.join("wp-config-sample.php"))?;
    let mut salt_error = None;
    let config = wordpress_config(&sample, &db, config_gen::MYSQL_PORT, || {
        random_salt().unwrap_or_else(|e| {
            salt_error = Some(e);
            String::new()
        })
    });
    if let Some(e) = salt_error {
        return Err(e.into());
    }
    fs::write(target.join("wp-config.php"), config)?;
    send(ScaffoldEvent::Line { text: format!("Database \"{db}\" created (user root, no password).") });
    send(ScaffoldEvent::Line { text: "Open the site in your browser to finish the WordPress install (site title and admin account).".into() });
    Ok(())
}

pub async fn create(
    paths: &AppPaths,
    kind: ScaffoldKind,
    target: &Path,
    php_id: Option<&str>,
    on_event: &Channel<ScaffoldEvent>,
) -> Result<(), ScaffoldError> {
    validate_target(target)?;
    let send = |e: ScaffoldEvent| {
        let _ = on_event.send(e);
    };
    let parent = target.parent().expect("validated").to_path_buf();
    let name = target.file_name().and_then(|n| n.to_str()).expect("validated").to_string();

    match kind {
        ScaffoldKind::Laravel => {
            let id = php_id.unwrap_or("php");
            if !config_gen::is_php(id) {
                return Err(ScaffoldError::InvalidTarget(format!("unknown PHP version: {id}")));
            }
            let php = packages::find(id)?;
            if !packages::is_installed(paths, &php) {
                return Err(ScaffoldError::PhpMissing);
            }
            let php_dir = packages::install_dir(paths, &php);
            ensure_tools(paths, &send).await?;
            // A php.ini for THIS version (extension_dir differs per version), including the CA bundle.
            // It lives in its own folder because PHPRC must point at a directory containing php.ini.
            let ini_dir = paths.conf.join("composer-php");
            fs::create_dir_all(&ini_dir)?;
            let cacert = paths.conf.join(config_gen::CACERT_FILE);
            fs::write(
                ini_dir.join("php.ini"),
                config_gen::php_ini_content(&php_dir, cacert.is_file().then_some(cacert.as_path())),
            )?;

            send(ScaffoldEvent::Stage { label: "Creating the Laravel project with Composer (this can take a few minutes)".into() });
            let mut cmd = Command::new(php_dir.join("php.exe"));
            cmd.arg(composer_phar(paths))
                .args(["create-project", "laravel/laravel"])
                .arg(target)
                .args(["--prefer-dist", "--no-interaction", "--no-ansi", "--no-progress"])
                .current_dir(&parent)
                // PHPRC makes every php.exe that Composer launches (artisan scripts) use our php.ini too.
                .env("PHPRC", &ini_dir)
                .env("COMPOSER_HOME", paths.data.join("composer"));
            let channel = on_event.clone();
            tokio::task::spawn_blocking(move || run_step(cmd, "Composer", &channel))
                .await
                .map_err(|e| io::Error::other(e.to_string()))??;
        }
        ScaffoldKind::Wordpress => create_wordpress(paths, target, &name, &send).await?,
        ScaffoldKind::Vue => {
            let channel = on_event.clone();
            tokio::task::spawn_blocking(move || -> Result<(), ScaffoldError> {
                let probe = Command::new("cmd").args(["/C", "node", "--version"]).output();
                if !probe.map(|o| o.status.success()).unwrap_or(false) {
                    return Err(ScaffoldError::NodeMissing);
                }
                let _ = channel.send(ScaffoldEvent::Stage { label: "Creating the Vue project".into() });
                run_step(
                    npm(&["create", "vite@latest", name.as_str(), "--", "--template", "vue-ts", "--no-interactive"], &parent),
                    "npm create vite",
                    &channel,
                )?;
                let _ = channel.send(ScaffoldEvent::Stage { label: "Installing npm packages (this can take a minute)".into() });
                run_step(npm(&["install"], &parent.join(&name)), "npm install", &channel)
            })
            .await
            .map_err(|e| io::Error::other(e.to_string()))??;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_known_value() {
        // sha256("abc")
        assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn rejects_bad_names_and_existing_nonempty_folders() {
        let base = std::env::temp_dir().join("serverapp-scaffold-test");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        assert!(validate_target(&base.join("my app")).is_err()); // space
        assert!(validate_target(&base.join("ok-name_1.0")).is_ok());
        assert!(validate_target(&base.join("missing-parent").join("x")).is_err());

        let full = base.join("full");
        fs::create_dir_all(&full).unwrap();
        fs::write(full.join("a.txt"), "x").unwrap();
        assert!(validate_target(&full).is_err()); // non-empty: never overwrite

        let empty = base.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(validate_target(&empty).is_ok());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn wordpress_config_fills_database_salts_and_debug_log() {
        let sample = "define( 'DB_NAME', 'database_name_here' );\ndefine( 'DB_USER', 'username_here' );\ndefine( 'DB_PASSWORD', 'password_here' );\ndefine( 'DB_HOST', 'localhost' );\ndefine( 'AUTH_KEY',  'put your unique phrase here' );\ndefine( 'SECURE_AUTH_KEY',  'put your unique phrase here' );\ndefine( 'WP_DEBUG', false );\n/* That's all, stop editing! */\n";
        let mut n = 0;
        let c = wordpress_config(sample, "wp_blog", 3306, || {
            n += 1;
            format!("salt{n}")
        });
        assert!(c.contains("'DB_NAME', 'wp_blog'"));
        assert!(c.contains("'DB_USER', 'root'"));
        assert!(c.contains("'DB_PASSWORD', ''"));
        assert!(c.contains("'DB_HOST', '127.0.0.1:3306'"));
        assert!(c.contains("'AUTH_KEY',  'salt1'") && c.contains("'SECURE_AUTH_KEY',  'salt2'"));
        assert!(!c.contains("put your unique phrase here"));
        assert!(c.contains("define( 'WP_DEBUG', true );") && c.contains("'WP_DEBUG_LOG', true") && c.contains("'WP_DEBUG_DISPLAY', false"));
        assert!(!c.contains("'WP_DEBUG', false"));
    }

    #[test]
    fn wordpress_config_adds_debug_when_sample_lacks_it() {
        let c = wordpress_config("<?php\n/* That's all, stop editing! */\n", "d", 3306, String::new);
        assert!(c.contains("WP_DEBUG_LOG") && c.find("WP_DEBUG_LOG") < c.find("stop editing"));
    }

    #[test]
    fn wordpress_database_names_are_valid() {
        assert_eq!(wordpress_db_name("My-Blog.test"), "wp_my_blog_test");
        assert!(databases::is_valid_name(&wordpress_db_name("a-b.c")));
        assert!(wordpress_db_name(&"x".repeat(100)).len() <= 64);
    }

    #[test]
    fn salts_are_unique_and_php_string_safe() {
        let (a, b) = (random_salt().unwrap(), random_salt().unwrap());
        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
        assert!(!a.contains('\'') && !a.contains('\\') && !a.contains('$') && !a.contains('"'));
    }
}

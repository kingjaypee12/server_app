//! Create new Laravel / Vue projects by running Composer or npm.
//!
//! Composer (a single `composer.phar`) and a CA bundle are downloaded on first use,
//! each checked against the SHA-256 its publisher posts next to it. Command output is
//! streamed line by line to the UI so a minutes-long `composer create-project` is not a black box.

use crate::{config_gen, packages, paths::AppPaths, services::hide_window};
use serde::{Deserialize, Serialize, Serializer};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScaffoldKind {
    Laravel,
    Vue,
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
}

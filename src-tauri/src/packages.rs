//! Download, verify and unpack the third-party programs ServerApp manages
//! (Caddy, PHP, MariaDB, Redis).
//!
//! Flow for `install`:
//!   download (streamed, hashing as we go) -> verify sha256 -> extract to a
//!   temp folder -> rename into place. The final rename means a crash midway
//!   never leaves a half-installed package that looks complete.

use crate::paths::AppPaths;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
};
use tauri::ipc::Channel;
use thiserror::Error;
use tokio::io::AsyncWriteExt;

/// The catalog is compiled into the binary. `include_str!` reads the file at build time.
const CATALOG_JSON: &str = include_str!("../catalog.json");

/// One downloadable program, as described in `catalog.json`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PackageDef {
    pub id: String,
    pub name: String,
    pub version: String,
    pub url: String,
    /// `Option` because some upstreams publish no checksum. `None` skips verification.
    pub sha256: Option<String>,
    /// Path of the main executable inside the package, used to tell if it is installed.
    pub exe: String,
}

/// What the UI sees: the definition plus whether it is installed.
#[derive(Debug, Clone, Serialize)]
pub struct PackageStatus {
    #[serde(flatten)]
    pub def: PackageDef,
    pub installed: bool,
}

/// Progress messages streamed to the UI during `install`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum InstallEvent {
    Downloading { received: u64, total: Option<u64> },
    Verifying,
    Extracting,
    Done,
}

/// `thiserror` writes the `Display` impl from the `#[error]` text, and `#[from]`
/// lets `?` convert those library errors into ours automatically.
#[derive(Debug, Error)]
pub enum PackageError {
    #[error("unknown package: {0}")]
    Unknown(String),
    #[error("download failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("file error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    Checksum { expected: String, actual: String },
    #[error("background task failed: {0}")]
    Join(String),
}

// Tauri needs command errors to be serializable; send them as plain strings.
impl Serialize for PackageError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub fn catalog() -> Vec<PackageDef> {
    // The file ships with the app, so a parse failure is a programmer error.
    serde_json::from_str(CATALOG_JSON).expect("catalog.json is invalid")
}

pub fn find(id: &str) -> Result<PackageDef, PackageError> {
    catalog()
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| PackageError::Unknown(id.to_string()))
}

pub fn install_dir(paths: &AppPaths, def: &PackageDef) -> PathBuf {
    paths.packages.join(&def.id).join(&def.version)
}

pub fn is_installed(paths: &AppPaths, def: &PackageDef) -> bool {
    install_dir(paths, def).join(&def.exe).is_file()
}

pub fn list(paths: &AppPaths) -> Vec<PackageStatus> {
    catalog()
        .into_iter()
        .map(|def| {
            let installed = is_installed(paths, &def);
            PackageStatus { def, installed }
        })
        .collect()
}

pub fn uninstall(paths: &AppPaths, def: &PackageDef) -> Result<(), PackageError> {
    let dir = install_dir(paths, def);
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

pub async fn install(
    paths: &AppPaths,
    def: &PackageDef,
    on_event: &Channel<InstallEvent>,
) -> Result<(), PackageError> {
    let downloads = paths.packages.join(".downloads");
    fs::create_dir_all(&downloads)?;
    let zip_path = downloads.join(format!("{}-{}.zip", def.id, def.version));

    // --- 1. download, hashing each chunk as it arrives ---
    let response = reqwest::get(&def.url).await?.error_for_status()?;
    let total = response.content_length();
    let mut stream = response.bytes_stream();
    let mut file = tokio::fs::File::create(&zip_path).await?;
    let mut hasher = Sha256::new();
    let (mut received, mut last_sent) = (0u64, 0u64);

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        received += chunk.len() as u64;
        // Report roughly every 256 KiB so we don't flood the UI.
        if received - last_sent >= 256 * 1024 {
            last_sent = received;
            let _ = on_event.send(InstallEvent::Downloading { received, total });
        }
    }
    file.flush().await?;
    drop(file);
    let _ = on_event.send(InstallEvent::Downloading { received, total });

    // --- 2. verify ---
    let _ = on_event.send(InstallEvent::Verifying);
    if let Some(expected) = &def.sha256 {
        // Turn the raw hash bytes into a lowercase hex string, two digits per byte.
        let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&zip_path);
            return Err(PackageError::Checksum { expected: expected.clone(), actual });
        }
    }

    // --- 3. extract on a blocking thread (zip is synchronous, CPU/disk heavy) ---
    let _ = on_event.send(InstallEvent::Extracting);
    let dest = install_dir(paths, def);
    if def.url.ends_with(".exe") {
        // A single program (mkcert), not an archive: just put it where the exe is expected.
        fs::create_dir_all(&dest)?;
        fs::copy(&zip_path, dest.join(&def.exe))?;
    } else {
        let zip_for_task = zip_path.clone();
        tokio::task::spawn_blocking(move || extract_zip(&zip_for_task, &dest))
            .await
            .map_err(|e| PackageError::Join(e.to_string()))??;
    }

    let _ = fs::remove_file(&zip_path);
    let _ = on_event.send(InstallEvent::Done);
    Ok(())
}

/// Extract `zip_path` into `dest`. If every entry sits inside one top-level
/// folder (MariaDB does this), that folder is stripped so `dest` holds the files directly.
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), PackageError> {
    let mut archive = zip::ZipArchive::new(fs::File::open(zip_path)?)?;

    // Decide whether to strip a single wrapping folder.
    let mut roots = HashSet::new();
    let mut has_root_file = false;
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if let Some(name) = entry.enclosed_name() {
            let mut parts = name.components();
            if let Some(Component::Normal(first)) = parts.next() {
                roots.insert(first.to_os_string());
                if parts.next().is_none() && !entry.is_dir() {
                    has_root_file = true;
                }
            }
        }
    }
    let strip = roots.len() == 1 && !has_root_file;

    let partial = dest.with_extension("partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        // `enclosed_name` returns None for paths like `../../evil`, blocking zip-slip.
        let Some(name) = entry.enclosed_name() else { continue };
        let relative: PathBuf = if strip { name.components().skip(1).collect() } else { name };
        if relative.as_os_str().is_empty() {
            continue;
        }
        let out = partial.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            io::copy(&mut entry, &mut fs::File::create(&out)?)?;
        }
    }

    if dest.exists() {
        fs::remove_dir_all(dest)?;
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&partial, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn make_zip(path: &Path, files: &[&str]) {
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for name in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn catalog_parses_and_has_expected_ids() {
        let ids: Vec<_> = catalog().into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["caddy", "php", "php83", "php85", "mariadb", "redis", "mailpit", "postgresql", "ollama", "nginx", "apache", "mkcert"]);
    }

    #[test]
    fn strips_single_top_level_folder() {
        let tmp = std::env::temp_dir().join("serverapp-test-zip-strip");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let zip = tmp.join("a.zip");
        make_zip(&zip, &["mariadb-1.0/bin/mariadbd.exe", "mariadb-1.0/README"]);
        let dest = tmp.join("out");
        extract_zip(&zip, &dest).unwrap();
        assert!(dest.join("bin/mariadbd.exe").is_file());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn keeps_layout_when_files_at_root() {
        let tmp = std::env::temp_dir().join("serverapp-test-zip-root");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let zip = tmp.join("a.zip");
        make_zip(&zip, &["caddy.exe", "LICENSE"]);
        let dest = tmp.join("out");
        extract_zip(&zip, &dest).unwrap();
        assert!(dest.join("caddy.exe").is_file());
        fs::remove_dir_all(&tmp).unwrap();
    }
}

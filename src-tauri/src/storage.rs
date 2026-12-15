//! Move big folders (Ollama models, MariaDB and PostgreSQL data, downloaded programs) to another drive.
//!
//! The order is chosen so that nothing is lost if something goes wrong: the new copy is verified
//! before `storage.json` points at it, and the old folder is deleted last. The caller stops the
//! affected services first and restarts the app afterwards (paths are read once at startup).

use crate::paths::{write_overrides, AppPaths, STORAGE_KEYS};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use thiserror::Error;

const CHUNK: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("unknown storage location: {0}")]
    UnknownKey(String),
    #[error("{0}")]
    Invalid(String),
    #[error("file error: {0}")]
    Io(#[from] io::Error),
}

impl Serialize for StorageError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct StorageLocation {
    pub key: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub path: String,
    pub default_path: String,
    pub is_default: bool,
    pub exists: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MoveProgress {
    /// "copying" or "finishing".
    pub phase: &'static str,
    pub copied_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct MoveOutcome {
    /// False when the old folder could not be fully deleted (a file was in use). The move itself worked.
    pub old_removed: bool,
}

fn meta(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match key {
        "ollama" => Some(("ollama", "Ollama models", "Downloaded AI models. Often many GB.")),
        "mariadb" => Some(("mariadb", "MariaDB databases", "The folder holding all MariaDB databases.")),
        "postgresql" => Some(("postgresql", "PostgreSQL databases", "The folder holding all PostgreSQL databases.")),
        "packages" => Some(("packages", "Program files", "Downloaded PHP, Caddy, MariaDB, Ollama and the other programs.")),
        _ => None,
    }
}

/// Total size in bytes and file count of a folder tree (links are not followed).
fn tree_stats(dir: &Path) -> io::Result<(u64, u64)> {
    let (mut bytes, mut files) = (0, 0);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_dir() {
                stack.push(entry.path());
            } else if ty.is_file() {
                bytes += entry.metadata()?.len();
                files += 1;
            }
        }
    }
    Ok((bytes, files))
}

pub fn list(paths: &AppPaths) -> Vec<StorageLocation> {
    STORAGE_KEYS
        .iter()
        .filter_map(|key| {
            let (key, label, description) = meta(key)?;
            let path = paths.location(key);
            let default = paths.default_location(key);
            let exists = path.is_dir();
            Some(StorageLocation {
                key,
                label,
                description,
                is_default: same_path(&path, &default),
                exists,
                size_bytes: if exists { tree_stats(&path).map(|(b, _)| b).unwrap_or(0) } else { 0 },
                path: path.display().to_string(),
                default_path: default.display().to_string(),
            })
        })
        .collect()
}

/// Windows paths compare case-insensitively and accept both slashes.
fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn same_path(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

fn is_inside(child: &Path, parent: &Path) -> bool {
    let (c, p) = (norm(child), norm(parent));
    c.len() > p.len() && c.starts_with(&p) && c.as_bytes()[p.len()] == b'\\'
}

/// Check the destination before touching anything.
pub fn validate_destination(src: &Path, dst: &Path) -> Result<(), StorageError> {
    let bad = |m: &str| Err(StorageError::Invalid(m.to_string()));
    if !dst.is_absolute() || dst.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return bad("Choose a full folder path, for example D:\\ServerApp\\ollama.");
    }
    if dst.parent().is_none() {
        return bad("Choose a folder, not a whole drive.");
    }
    if same_path(src, dst) {
        return bad("That is already the current location.");
    }
    if is_inside(dst, src) {
        return bad("The new folder cannot be inside the current one.");
    }
    if is_inside(src, dst) {
        return bad("The new folder cannot contain the current one.");
    }
    // The drive (or first existing parent) has to exist.
    if !dst.ancestors().any(|a| a.is_dir()) {
        return bad("That drive or folder does not exist.");
    }
    if dst.exists() {
        if !dst.is_dir() {
            return bad("The destination is a file, not a folder.");
        }
        if fs::read_dir(dst)?.next().is_some() {
            return bad("The destination folder must be empty.");
        }
    }
    Ok(())
}

/// Copy a whole tree, reporting bytes as they go. Returns (bytes, files) copied.
fn copy_tree(src: &Path, dst: &Path, total: u64, progress: &dyn Fn(MoveProgress)) -> Result<(u64, u64), StorageError> {
    fs::create_dir_all(dst)?;
    let (mut bytes, mut files) = (0u64, 0u64);
    let mut last = Instant::now();
    let mut buf = vec![0u8; CHUNK];
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((from, to)) = stack.pop() {
        for entry in fs::read_dir(&from)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            let target = to.join(entry.file_name());
            if ty.is_dir() {
                fs::create_dir_all(&target)?;
                stack.push((entry.path(), target));
            } else if ty.is_file() {
                let mut input = File::open(entry.path())?;
                let mut output = File::create(&target)?;
                loop {
                    let n = input.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    output.write_all(&buf[..n])?;
                    bytes += n as u64;
                    if last.elapsed() >= Duration::from_millis(150) {
                        progress(MoveProgress { phase: "copying", copied_bytes: bytes, total_bytes: total });
                        last = Instant::now();
                    }
                }
                output.sync_all()?;
                files += 1;
            } else {
                return Err(StorageError::Invalid(format!(
                    "{} is a link, which cannot be moved safely",
                    entry.path().display()
                )));
            }
        }
    }
    Ok((bytes, files))
}

/// Move one location. Services using it must already be stopped.
pub fn move_location(
    paths: &AppPaths,
    key: &str,
    dest: &Path,
    progress: &dyn Fn(MoveProgress),
) -> Result<MoveOutcome, StorageError> {
    if meta(key).is_none() {
        return Err(StorageError::UnknownKey(key.to_string()));
    }
    let src = paths.location(key);
    validate_destination(&src, dest)?;

    // Nothing there yet (service never ran): just point at the new place.
    let src_exists = src.is_dir();
    let (total, files) = if src_exists { tree_stats(&src)? } else { (0, 0) };

    // Same drive: renaming is instant and needs no extra space. It fails across drives, then we copy.
    let mut renamed = false;
    if src_exists {
        let _ = fs::remove_dir(dest); // an empty destination folder blocks the rename
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        renamed = fs::rename(&src, dest).is_ok();
    } else {
        fs::create_dir_all(dest)?;
    }

    if src_exists && !renamed {
        match copy_tree(&src, dest, total, progress) {
            Ok((bytes, copied_files)) if bytes == total && copied_files == files => {}
            Ok(_) => {
                let _ = fs::remove_dir_all(dest);
                return Err(StorageError::Invalid("The copy did not match the original (files changed while copying?). Nothing was changed.".into()));
            }
            Err(e) => {
                let _ = fs::remove_dir_all(dest);
                return Err(e);
            }
        }
    }
    progress(MoveProgress { phase: "finishing", copied_bytes: total, total_bytes: total });

    // Point the app at the new folder. If this fails, put things back as they were.
    let mut overrides = paths.overrides.clone();
    if same_path(dest, &paths.default_location(key)) {
        overrides.remove(key);
    } else {
        overrides.insert(key.to_string(), PathBuf::from(dest));
    }
    if let Err(e) = write_overrides(&paths.storage_file(), &overrides) {
        if renamed {
            let _ = fs::rename(dest, &src);
        } else if src_exists {
            let _ = fs::remove_dir_all(dest);
        }
        return Err(e.into());
    }

    // Last step: the old copy. A locked file only costs some disk space, so it is a warning, not an error.
    let old_removed = renamed || !src_exists || fs::remove_dir_all(&src).is_ok();
    Ok(MoveOutcome { old_removed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("serverapp-storage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rejects_unsafe_destinations() {
        let src = Path::new(r"C:\app\data\mariadb");
        assert!(validate_destination(src, Path::new(r"relative\dir")).is_err());
        assert!(validate_destination(src, Path::new(r"C:\app\..\x")).is_err());
        assert!(validate_destination(src, Path::new(r"C:\")).is_err());
        assert!(validate_destination(src, Path::new(r"c:/APP/data/mariadb/")).is_err()); // same, other spelling
        assert!(validate_destination(src, Path::new(r"C:\app\data\mariadb\sub")).is_err());
        assert!(validate_destination(src, Path::new(r"C:\app\data")).is_err()); // contains the source
        assert!(validate_destination(src, Path::new(r"Q:\nope\x")).is_err() || Path::new(r"Q:\").exists());
        assert!(is_inside(Path::new(r"C:\a\b"), Path::new(r"C:\a")));
        assert!(!is_inside(Path::new(r"C:\ab"), Path::new(r"C:\a")));
    }

    #[test]
    fn rejects_non_empty_destination() {
        let tmp = scratch("nonempty");
        let dst = tmp.join("dst");
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("x"), "x").unwrap();
        assert!(validate_destination(&tmp.join("src"), &dst).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn copy_tree_copies_everything_and_counts() {
        let tmp = scratch("copy");
        let src = tmp.join("src");
        fs::create_dir_all(src.join("a").join("b")).unwrap();
        fs::write(src.join("one.txt"), "hello").unwrap();
        fs::write(src.join("a").join("two.bin"), vec![7u8; 10_000]).unwrap();
        fs::write(src.join("a").join("b").join("three"), "").unwrap();
        let (total, files) = tree_stats(&src).unwrap();
        assert_eq!((total, files), (10_005, 3));
        let dst = tmp.join("dst");
        let (bytes, copied) = copy_tree(&src, &dst, total, &|_| {}).unwrap();
        assert_eq!((bytes, copied), (total, files));
        assert_eq!(fs::read(dst.join("a").join("two.bin")).unwrap().len(), 10_000);
        assert!(dst.join("a").join("b").join("three").is_file());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn move_switches_location_and_can_be_reset() {
        let tmp = scratch("move");
        let paths = AppPaths::new(tmp.join("root"));
        paths.ensure().unwrap();
        let data = paths.default_location("mariadb");
        fs::create_dir_all(data.join("mysql")).unwrap();
        fs::write(data.join("mysql").join("user.MYD"), "rows").unwrap();

        let dest = tmp.join("elsewhere").join("db");
        let out = move_location(&paths, "mariadb", &dest, &|_| {}).unwrap();
        assert!(out.old_removed);
        assert!(!data.exists());
        assert_eq!(fs::read_to_string(dest.join("mysql").join("user.MYD")).unwrap(), "rows");
        // A restart reads the saved override.
        let reloaded = AppPaths::load(tmp.join("root"));
        assert_eq!(reloaded.mariadb_dir(), dest);

        // Move back to the default: the override disappears.
        move_location(&reloaded, "mariadb", &data, &|_| {}).unwrap();
        assert!(data.join("mysql").join("user.MYD").is_file());
        assert_eq!(AppPaths::load(tmp.join("root")).mariadb_dir(), data);
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn unknown_key_is_refused() {
        let paths = AppPaths::new(std::env::temp_dir());
        assert!(matches!(move_location(&paths, "www", Path::new(r"D:\x"), &|_| {}), Err(StorageError::UnknownKey(_))));
    }
}

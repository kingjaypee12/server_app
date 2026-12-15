//! Where ServerApp keeps everything on disk.
//!
//! Layout under `%LOCALAPPDATA%\ServerApp\`:
//!   packages/  downloaded binaries (php, caddy, mariadb, ...)
//!   data/      database/redis data directories
//!   conf/      generated config files
//!   logs/      service logs
//!   certs/     local HTTPS certificates

use serde::Serialize;
use std::{collections::HashMap, fs, io, path::{Path, PathBuf}};

/// `#[derive(Serialize)]` lets serde turn this struct into JSON,
/// which is how Tauri sends Rust values to the Vue frontend.
#[derive(Debug, Clone, Serialize)]
pub struct AppPaths {
    pub root: PathBuf,
    pub packages: PathBuf,
    pub data: PathBuf,
    pub conf: PathBuf,
    pub logs: PathBuf,
    pub certs: PathBuf,
    /// Database backups (.sql dumps).
    pub backups: PathBuf,
    /// Default document root served on the first port (a sandbox page).
    pub www: PathBuf,
    /// Folders the user moved elsewhere (key from `STORAGE_KEYS`), read from `storage.json`.
    pub overrides: HashMap<String, PathBuf>,
}

/// The folders the user can move (Settings > Storage). Everything else stays under the app root.
pub const STORAGE_KEYS: [&str; 4] = ["ollama", "mariadb", "postgresql", "packages"];

impl AppPaths {
    /// Build the path set from a root directory (no disk access yet).
    pub fn new(root: PathBuf) -> Self {
        Self {
            packages: root.join("packages"),
            data: root.join("data"),
            conf: root.join("conf"),
            logs: root.join("logs"),
            certs: root.join("certs"),
            backups: root.join("backups"),
            www: root.join("www"),
            overrides: HashMap::new(),
            root,
        }
    }

    /// Like `new`, then apply the moved folders saved in `storage.json` (written by `storage::move_location`).
    pub fn load(root: PathBuf) -> Self {
        let mut paths = Self::new(root);
        paths.overrides = read_overrides(&paths.storage_file());
        if let Some(dir) = paths.overrides.get("packages") {
            paths.packages = dir.clone();
        }
        paths
    }

    pub fn storage_file(&self) -> PathBuf {
        self.root.join("storage.json")
    }

    /// Where a movable folder lives when the user has not moved it.
    pub fn default_location(&self, key: &str) -> PathBuf {
        match key {
            "packages" => self.root.join("packages"),
            "ollama" => self.data.join("ollama").join("models"),
            other => self.data.join(other),
        }
    }

    /// Where a movable folder lives now.
    pub fn location(&self, key: &str) -> PathBuf {
        self.overrides.get(key).cloned().unwrap_or_else(|| self.default_location(key))
    }

    pub fn mariadb_dir(&self) -> PathBuf {
        self.location("mariadb")
    }

    pub fn postgres_dir(&self) -> PathBuf {
        self.location("postgresql")
    }

    /// Ollama's `OLLAMA_MODELS` folder.
    pub fn ollama_models_dir(&self) -> PathBuf {
        self.location("ollama")
    }

    /// Create every directory. `create_dir_all` is a no-op if it already exists.
    /// `io::Result<()>` means "either success with nothing, or an I/O error";
    /// the `?` operator returns early on error.
    pub fn ensure(&self) -> io::Result<()> {
        for dir in [&self.packages, &self.data, &self.conf, &self.logs, &self.certs, &self.backups, &self.www] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Saved overrides: only known keys with absolute paths count, so a hand-edited or damaged file
/// cannot point a service at something odd. A missing or unreadable file means "nothing moved".
pub fn read_overrides(file: &Path) -> HashMap<String, PathBuf> {
    let Ok(text) = fs::read_to_string(file) else { return HashMap::new() };
    let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&text) else { return HashMap::new() };
    map.into_iter()
        .filter(|(k, v)| STORAGE_KEYS.contains(&k.as_str()) && Path::new(v).is_absolute())
        .map(|(k, v)| (k, PathBuf::from(v)))
        .collect()
}

/// Write the overrides atomically (temp file, then rename) so a crash cannot leave half a file.
pub fn write_overrides(file: &Path, overrides: &HashMap<String, PathBuf>) -> io::Result<()> {
    let map: HashMap<&String, String> = overrides.iter().map(|(k, v)| (k, v.display().to_string())).collect();
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(&map).map_err(io::Error::other)?)?;
    fs::rename(&tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_roundtrip_and_ignore_junk() {
        let tmp = std::env::temp_dir().join(format!("serverapp-test-overrides-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let file = tmp.join("storage.json");
        assert!(read_overrides(&file).is_empty());
        let mut map = HashMap::new();
        map.insert("ollama".to_string(), PathBuf::from(r"D:\models"));
        write_overrides(&file, &map).unwrap();
        assert_eq!(read_overrides(&file).get("ollama"), Some(&PathBuf::from(r"D:\models")));
        fs::write(&file, r#"{"ollama":"relative","bogus":"D:/x","mariadb":"D:/db"}"#).unwrap();
        let got = read_overrides(&file);
        assert_eq!(got.len(), 1);
        assert!(got.contains_key("mariadb"));
        fs::write(&file, "not json").unwrap();
        assert!(read_overrides(&file).is_empty());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn locations_default_and_override() {
        let mut p = AppPaths::new(PathBuf::from(r"C:\app"));
        assert_eq!(p.mariadb_dir(), PathBuf::from(r"C:\app\data\mariadb"));
        assert_eq!(p.ollama_models_dir(), PathBuf::from(r"C:\app\data\ollama\models"));
        p.overrides.insert("mariadb".into(), PathBuf::from(r"D:\db"));
        assert_eq!(p.mariadb_dir(), PathBuf::from(r"D:\db"));
        assert_eq!(p.default_location("mariadb"), PathBuf::from(r"C:\app\data\mariadb"));
    }

    #[test]
    fn ensure_creates_all_dirs() {
        let tmp = std::env::temp_dir().join("serverapp-test-paths");
        let _ = fs::remove_dir_all(&tmp);
        let paths = AppPaths::new(tmp.clone());
        paths.ensure().unwrap();
        assert!(paths.packages.is_dir());
        assert!(paths.certs.is_dir());
        fs::remove_dir_all(&tmp).unwrap();
    }
}

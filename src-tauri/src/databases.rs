//! List and create MariaDB databases by driving the bundled `mariadb.exe` client.
//! Shelling out keeps this free of a database driver dependency.

use crate::{
    packages,
    paths::AppPaths,
    services::{hide_window, port_accepts, ServiceError},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const SYSTEM_DBS: &[&str] = &["information_schema", "mysql", "performance_schema", "sys"];

/// Letters, digits and underscore only. This also makes the name safe to put
/// inside a SQL statement (we cannot use bind parameters through the CLI).
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Run one SQL statement as root and return its stdout.
fn run_sql(paths: &AppPaths, sql: &str) -> Result<String, ServiceError> {
    if !port_accepts(crate::config_gen::MYSQL_PORT) {
        return Err(ServiceError::DbNotRunning);
    }
    let pkg = packages::find("mariadb")?;
    let client = packages::install_dir(paths, &pkg).join("bin").join("mariadb.exe");
    let mut cmd = Command::new(client);
    cmd.args(["-u", "root", "-h", "127.0.0.1", "--connect-timeout=3", "-N", "-B", "-e", sql]);
    hide_window(&mut cmd);
    let out = cmd.output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(ServiceError::Db(String::from_utf8_lossy(&out.stderr).trim().to_string()))
    }
}

pub fn list(paths: &AppPaths) -> Result<Vec<String>, ServiceError> {
    let out = run_sql(paths, "SHOW DATABASES")?;
    Ok(out
        .lines()
        .map(str::trim)
        .filter(|n| !n.is_empty() && !SYSTEM_DBS.contains(n))
        .map(String::from)
        .collect())
}

/// Parse "name<TAB>bytes" lines into a map. Unparseable lines are skipped.
fn parse_sizes(out: &str, sep: char) -> HashMap<String, u64> {
    out.lines()
        .filter_map(|l| {
            let (name, size) = l.split_once(sep)?;
            Some((name.trim().to_string(), size.trim().parse().ok()?))
        })
        .collect()
}

/// Size on disk (data + indexes) of each MariaDB database. Databases without tables are absent (0 bytes).
pub fn sizes(paths: &AppPaths) -> Result<HashMap<String, u64>, ServiceError> {
    let out = run_sql(
        paths,
        "SELECT table_schema, CAST(COALESCE(SUM(data_length + index_length), 0) AS UNSIGNED) FROM information_schema.tables GROUP BY table_schema",
    )?;
    Ok(parse_sizes(&out, '\t'))
}

pub fn pg_sizes(paths: &AppPaths) -> Result<HashMap<String, u64>, ServiceError> {
    let out = run_pg(paths, "SELECT datname, pg_database_size(datname) FROM pg_database WHERE NOT datistemplate")?;
    Ok(parse_sizes(&out, '|'))
}

pub fn create(paths: &AppPaths, name: &str) -> Result<(), ServiceError> {
    if !is_valid_name(name) {
        return Err(ServiceError::InvalidName);
    }
    run_sql(
        paths,
        &format!("CREATE DATABASE `{name}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"),
    )?;
    Ok(())
}

/// Run one SQL statement on PostgreSQL as `postgres` and return stdout (tuples only, unaligned).
fn run_pg(paths: &AppPaths, sql: &str) -> Result<String, ServiceError> {
    if !port_accepts(crate::config_gen::POSTGRES_PORT) {
        return Err(ServiceError::Db("PostgreSQL is not running. Start it first".into()));
    }
    let pkg = packages::find("postgresql")?;
    let psql = packages::install_dir(paths, &pkg).join("bin").join("psql.exe");
    let mut cmd = Command::new(psql);
    cmd.args(["-h", "127.0.0.1", "-p"])
        .arg(crate::config_gen::POSTGRES_PORT.to_string())
        .args(["-U", "postgres", "-d", "postgres", "-X", "-A", "-t", "-v", "ON_ERROR_STOP=1", "-c", sql]);
    hide_window(&mut cmd);
    let out = cmd.output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(ServiceError::Db(short_error(&String::from_utf8_lossy(&out.stderr))))
    }
}

pub fn list_pg(paths: &AppPaths) -> Result<Vec<String>, ServiceError> {
    let out = run_pg(
        paths,
        "SELECT datname FROM pg_database WHERE NOT datistemplate AND datname <> 'postgres' ORDER BY datname",
    )?;
    Ok(out.lines().map(str::trim).filter(|n| !n.is_empty()).map(String::from).collect())
}

pub fn create_pg(paths: &AppPaths, name: &str) -> Result<(), ServiceError> {
    if !is_valid_name(name) {
        return Err(ServiceError::InvalidName);
    }
    run_pg(paths, &format!("CREATE DATABASE \"{name}\" ENCODING 'UTF8'"))?;
    Ok(())
}

/// One `.sql` dump in the backups folder.
#[derive(Debug, Serialize)]
pub struct BackupInfo {
    pub file: String,
    pub database: String,
    pub size: u64,
    /// Seconds since 1970 (UTC), from the file's modified time.
    pub created: u64,
}

/// `YYYYMMDD-HHMMSS` (UTC) for a unix time, without a date library
/// (civil-from-days algorithm by Howard Hinnant).
fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}-{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// `blog_20260102-030405.sql` -> `blog`. Files that don't follow the pattern keep their stem.
fn database_of(file: &str) -> String {
    let stem = file.strip_suffix(".sql").unwrap_or(file);
    match stem.len().checked_sub(16) {
        Some(i) if stem.is_char_boundary(i) && stem[i..].starts_with('_') => stem[..i].to_string(),
        _ => stem.to_string(),
    }
}

/// A backup is addressed by bare file name; reject anything that could point outside the folder.
fn backup_path(paths: &AppPaths, file: &str) -> Result<PathBuf, ServiceError> {
    let ok = file.ends_with(".sql")
        && !file.contains(['/', '\\', ':'])
        && !file.contains("..");
    if !ok {
        return Err(ServiceError::Db("invalid backup file name".into()));
    }
    Ok(paths.backups.join(file))
}

pub fn list_backups(paths: &AppPaths) -> Result<Vec<BackupInfo>, ServiceError> {
    let Ok(entries) = fs::read_dir(&paths.backups) else { return Ok(Vec::new()) };
    let mut out: Vec<BackupInfo> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            if !file.ends_with(".sql") {
                return None;
            }
            let meta = e.metadata().ok()?;
            let created = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            Some(BackupInfo { database: database_of(&file), file, size: meta.len(), created })
        })
        .collect();
    out.sort_by(|a, b| b.created.cmp(&a.created));
    Ok(out)
}

/// Dump one database to `backups/<db>_<timestamp>.sql`. Returns the file name.
pub fn create_backup(paths: &AppPaths, name: &str) -> Result<String, ServiceError> {
    if !is_valid_name(name) {
        return Err(ServiceError::InvalidName);
    }
    if !port_accepts(crate::config_gen::MYSQL_PORT) {
        return Err(ServiceError::DbNotRunning);
    }
    fs::create_dir_all(&paths.backups)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let file = format!("{name}_{}.sql", utc_stamp(now));
    let target = paths.backups.join(&file);
    // Write to a temp name first so a half-written dump never shows up as a backup.
    let part = paths.backups.join(format!("{file}.part"));

    let pkg = packages::find("mariadb")?;
    let dump = packages::install_dir(paths, &pkg).join("bin").join("mariadb-dump.exe");
    let mut cmd = Command::new(dump);
    cmd.args(["-u", "root", "-h", "127.0.0.1", "--single-transaction", "--routines", "--events", "--triggers"])
        .arg("--default-character-set=utf8mb4")
        .arg(format!("--result-file={}", part.display()))
        .arg(name);
    hide_window(&mut cmd);
    let out = cmd.output()?;
    if !out.status.success() {
        let _ = fs::remove_file(&part);
        return Err(ServiceError::Db(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    fs::rename(&part, &target)?;
    Ok(file)
}

/// Load a backup into `database` (created if missing). Tables with the same names are replaced.
pub fn restore_backup(
    paths: &AppPaths,
    file: &str,
    database: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), ServiceError> {
    if !is_valid_name(database) {
        return Err(ServiceError::InvalidName);
    }
    import_file(paths, &backup_path(paths, file)?, database, progress)
}

/// How far a restore/import is: bytes of the file handed to the database client so far.
#[derive(Debug, Clone, Serialize)]
pub struct ImportProgress {
    pub sent: u64,
    pub total: u64,
}

/// Load any `.sql` file (a MySQL/MariaDB dump from anywhere on disk) into `database`.
/// `progress(sent, total)` is called as the file is fed to the client, so the UI can show a bar.
pub fn import_file(
    paths: &AppPaths,
    source: &Path,
    database: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), ServiceError> {
    if !is_valid_name(database) {
        return Err(ServiceError::InvalidName);
    }
    if !source.is_file() {
        return Err(ServiceError::Db(format!("file not found: {}", source.display())));
    }
    let mut input = File::open(source)?;
    let total = input.metadata()?.len();
    create_if_missing(paths, database)?;

    let pkg = packages::find("mariadb")?;
    let client = packages::install_dir(paths, &pkg).join("bin").join("mariadb.exe");
    let mut cmd = Command::new(client);
    // Dumps from older MySQL often break MariaDB's stricter InnoDB checks (e.g. error 1118,
    // "Row size too large", for wide latin1 tables). Relax them for this import session only.
    cmd.args(["-u", "root", "-h", "127.0.0.1", "--default-character-set=utf8mb4"])
        .arg("--init-command=SET SESSION innodb_strict_mode=0")
        .arg(database)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);
    let mut child = cmd.spawn()?;

    // Read stderr on its own thread so a chatty client can never block on a full pipe.
    let mut stderr = child.stderr.take().expect("stderr was piped");
    let stderr_reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });

    // Feed the file in chunks, reporting progress. If the client exits early (an SQL error),
    // writing fails with a broken pipe: stop and report the client's own error below.
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let mut buf = vec![0u8; 256 * 1024];
    let mut sent = 0u64;
    progress(0, total);
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 || stdin.write_all(&buf[..n]).is_err() {
            break;
        }
        sent += n as u64;
        progress(sent, total);
    }
    drop(stdin); // closing stdin tells the client the script has ended

    let status = child.wait()?;
    let stderr_text = stderr_reader.join().unwrap_or_default();
    if status.success() {
        progress(total, total);
        Ok(())
    } else {
        Err(ServiceError::Db(short_error(&stderr_text)))
    }
}

/// The client can echo whole SQL statements into stderr. Keep just the `ERROR ...` line(s),
/// capped, so the message fits in a toast.
pub(crate) fn short_error(stderr: &str) -> String {
    let errors: Vec<&str> = stderr.lines().filter(|l| l.contains("ERROR ")).collect();
    let text = if errors.is_empty() { stderr.trim().to_string() } else { errors.join("\n") };
    // Statement echoes can put the error mid-line: keep the text from "ERROR" on.
    let text = text.find("ERROR ").map_or(text.clone(), |i| text[i..].to_string());
    if text.chars().count() > 300 {
        format!("{}…", text.chars().take(300).collect::<String>())
    } else {
        text
    }
}

fn create_if_missing(paths: &AppPaths, name: &str) -> Result<(), ServiceError> {
    run_sql(
        paths,
        &format!("CREATE DATABASE IF NOT EXISTS `{name}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"),
    )?;
    Ok(())
}

pub fn delete_backup(paths: &AppPaths, file: &str) -> Result<(), ServiceError> {
    fs::remove_file(backup_path(paths, file)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_lines_are_parsed() {
        let m = parse_sizes("blog\t1234\ncrm\t0\nbad line\n", '\t');
        assert_eq!(m.get("blog"), Some(&1234));
        assert_eq!(m.get("crm"), Some(&0));
        assert_eq!(m.len(), 2);
        assert_eq!(parse_sizes("app|99\n", '|').get("app"), Some(&99));
    }

    #[test]
    fn stamp_is_utc_and_zero_padded() {
        assert_eq!(utc_stamp(0), "19700101-000000");
        assert_eq!(utc_stamp(1_767_322_825), "20260102-030025"); // 2026-01-02 03:00:25 UTC
        assert_eq!(utc_stamp(951_782_400), "20000229-000000"); // leap day
    }

    #[test]
    fn long_client_errors_are_shortened() {
        let noisy = format!("CREATE TABLE t ({}) -------- ERROR 1118 (42000) at line 715: Row size too large", "x".repeat(900));
        assert_eq!(short_error(&noisy), "ERROR 1118 (42000) at line 715: Row size too large");
        assert!(short_error(&"y".repeat(1000)).chars().count() <= 301);
    }

    #[test]
    fn database_name_comes_from_file_name() {
        assert_eq!(database_of("blog_20260102-030025.sql"), "blog");
        assert_eq!(database_of("my_app_2_20260102-030025.sql"), "my_app_2");
        assert_eq!(database_of("manual.sql"), "manual");
    }

    #[test]
    fn backup_names_cannot_escape_the_folder() {
        let paths = AppPaths::new(PathBuf::from(r"C:\x"));
        assert!(backup_path(&paths, "blog_20260102-030025.sql").is_ok());
        assert!(backup_path(&paths, r"..\evil.sql").is_err());
        assert!(backup_path(&paths, "a/b.sql").is_err());
        assert!(backup_path(&paths, r"C:\x\y.sql").is_err());
        assert!(backup_path(&paths, "notes.txt").is_err());
    }

    #[test]
    fn accepts_normal_names() {
        assert!(is_valid_name("blog"));
        assert!(is_valid_name("my_app_2"));
    }

    #[test]
    fn rejects_unsafe_names() {
        assert!(!is_valid_name(""));
        assert!(!is_valid_name("a b"));
        assert!(!is_valid_name("x`; DROP DATABASE mysql; --"));
        assert!(!is_valid_name(&"a".repeat(65)));
    }
}

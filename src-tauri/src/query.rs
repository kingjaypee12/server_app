//! Run SQL against MariaDB or PostgreSQL by driving the bundled command-line clients (like
//! `databases.rs`), and export results to CSV or Excel. Results shown in the UI are capped; exports
//! re-run the query and write every row.

use crate::{
    config_gen::{MYSQL_PORT, POSTGRES_PORT},
    databases::{is_valid_name, short_error},
    packages,
    paths::AppPaths,
    services::{hide_window, port_accepts, ServiceError},
};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Rows sent to the UI. Anything beyond is counted but not returned.
pub const DISPLAY_ROWS: usize = 1000;
/// Excel's hard limit is 1,048,576 rows including the header.
const XLSX_MAX_ROWS: usize = 1_048_575;
const TIMEOUT: Duration = Duration::from_secs(60);
/// Limits for queries the AI assistant runs on its own.
pub const AGENT_ROWS: usize = 50;
const AGENT_TIMEOUT: Duration = Duration::from_secs(15);
/// Stands in for SQL NULL in psql's output (`-P null=`), so it can be told apart from an empty string.
const PG_NULL: &str = "\u{1}NULL\u{1}";

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Mariadb,
    Postgresql,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Xlsx,
}

#[derive(Debug, Serialize)]
pub struct QueryResult {
    pub columns: Vec<String>,
    /// `None` is SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Rows the query produced (may exceed `rows.len()`).
    pub total_rows: usize,
    pub truncated: bool,
    /// For statements without a result set: "3 rows affected", "CREATE TABLE", ...
    pub message: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct ColumnInfo {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: String,
}

#[derive(Debug, Serialize)]
pub struct TableInfo {
    pub name: String,
    pub columns: Vec<ColumnInfo>,
}

struct Fetched {
    columns: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
    total: usize,
    message: Option<String>,
}

// ------------------------------------------------------------ classification

/// Split on `;` outside quotes. Good enough to classify statements; not a SQL parser.
fn split_statements(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in sql.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' | '`' => {
                    quote = Some(c);
                    cur.push(c);
                }
                ';' => out.push(std::mem::take(&mut cur)),
                _ => cur.push(c),
            },
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// First SQL keyword, uppercased, skipping leading whitespace and comments.
fn first_keyword(stmt: &str) -> String {
    let mut s = stmt.trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("--").or_else(|| s.strip_prefix('#')) {
            s = rest.split_once('\n').map_or("", |(_, r)| r).trim_start();
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = rest.split_once("*/").map_or("", |(_, r)| r).trim_start();
        } else {
            break;
        }
    }
    s.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_uppercase()
}

/// True when every statement only reads (SELECT, SHOW, DESCRIBE, EXPLAIN ...). Anything else, or
/// anything that cannot be classified, counts as a change and needs confirmation in the UI.
pub fn is_read_only(sql: &str) -> bool {
    let stmts = split_statements(sql);
    !stmts.is_empty()
        && stmts.iter().all(|s| {
            let kw = first_keyword(s);
            // EXPLAIN ANALYZE really executes the statement in PostgreSQL.
            let analyze = kw == "EXPLAIN" && s.to_ascii_uppercase().contains("ANALYZE");
            !analyze && matches!(kw.as_str(), "SELECT" | "SHOW" | "DESC" | "DESCRIBE" | "EXPLAIN" | "VALUES" | "TABLE")
        })
}

// ------------------------------------------------------------------ running

/// Run a client with a hard timeout, returning (stdout, stderr, success).
fn exec(mut cmd: Command, timeout: Duration) -> Result<(Vec<u8>, String, bool), ServiceError> {
    hide_window(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut out_pipe = child.stdout.take().expect("piped stdout");
    let mut err_pipe = child.stderr.take().expect("piped stderr");
    // Drain both pipes on threads so a large result cannot fill a pipe and stall the client.
    let out = thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out_pipe.read_to_end(&mut v);
        v
    });
    let err = thread::spawn(move || {
        let mut v = Vec::new();
        let _ = err_pipe.read_to_end(&mut v);
        String::from_utf8_lossy(&v).into_owned()
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ServiceError::Db(format!("query timed out after {} seconds", timeout.as_secs())));
        }
        thread::sleep(Duration::from_millis(25));
    };
    Ok((out.join().unwrap_or_default(), err.join().unwrap_or_default(), status.success()))
}

fn mariadb_command(paths: &AppPaths, database: &str, sql: &str) -> Result<Command, ServiceError> {
    if !port_accepts(MYSQL_PORT) {
        return Err(ServiceError::DbNotRunning);
    }
    let pkg = packages::find("mariadb")?;
    let client = packages::install_dir(paths, &pkg).join("bin").join("mariadb.exe");
    let mut cmd = Command::new(client);
    cmd.args(["-u", "root", "-h", "127.0.0.1", "--connect-timeout=3", "--default-character-set=utf8mb4", "-B", "-D", database, "-e", sql]);
    Ok(cmd)
}

fn psql_command(paths: &AppPaths, database: &str, sql: &str) -> Result<Command, ServiceError> {
    if !port_accepts(POSTGRES_PORT) {
        return Err(ServiceError::Db("PostgreSQL is not running. Start it first".into()));
    }
    let pkg = packages::find("postgresql")?;
    let psql = packages::install_dir(paths, &pkg).join("bin").join("psql.exe");
    let mut cmd = Command::new(psql);
    cmd.args(["-h", "127.0.0.1", "-p"])
        .arg(POSTGRES_PORT.to_string())
        .args(["-U", "postgres", "-d", database, "-X", "--csv", "-v", "ON_ERROR_STOP=1", "-P"])
        .arg(format!("null={PG_NULL}"))
        .arg("-c")
        .arg(sql);
    Ok(cmd)
}

/// mariadb `-B` output: tab-separated, header first, `\t \n \\ \0` escaped, NULL printed as `NULL`
/// (so a text value of exactly "NULL" is shown as NULL: a limitation of the batch format).
fn unescape_tsv(field: &str) -> Option<String> {
    if field == "NULL" {
        return None;
    }
    let mut out = String::with_capacity(field.len());
    let mut it = field.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    Some(out)
}

/// Parse into (columns, rows, total). Only the first `cap` rows are kept; the rest are counted.
fn parse_tsv(text: &str, cap: Option<usize>) -> (Vec<String>, Vec<Vec<Option<String>>>, usize) {
    let mut lines = text.lines();
    let Some(head) = lines.next() else { return (vec![], vec![], 0) };
    let columns: Vec<String> = head.split('\t').map(|c| c.to_string()).collect();
    let (mut rows, mut total) = (Vec::new(), 0);
    for line in lines {
        total += 1;
        if cap.is_none_or(|c| rows.len() < c) {
            rows.push(line.split('\t').map(unescape_tsv).collect());
        }
    }
    (columns, rows, total)
}

fn parse_csv(text: &str, cap: Option<usize>) -> Result<(Vec<String>, Vec<Vec<Option<String>>>, usize), ServiceError> {
    let mut rdr = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut recs = rdr.records();
    let Some(head) = recs.next() else { return Ok((vec![], vec![], 0)) };
    let columns: Vec<String> = head.map_err(|e| ServiceError::Db(e.to_string()))?.iter().map(String::from).collect();
    let (mut rows, mut total) = (Vec::new(), 0);
    for rec in recs {
        let rec = rec.map_err(|e| ServiceError::Db(e.to_string()))?;
        total += 1;
        if cap.is_none_or(|c| rows.len() < c) {
            rows.push(rec.iter().map(|f| (f != PG_NULL).then(|| f.to_string())).collect());
        }
    }
    Ok((columns, rows, total))
}

/// How one query is run: row cap, time limit, and whether the session itself is made read-only.
#[derive(Clone, Copy)]
struct Opts {
    cap: Option<usize>,
    timeout: Duration,
    /// Read-only transaction mode in the database session, a second guard beside `is_read_only`.
    locked: bool,
}

impl Opts {
    const DISPLAY: Opts = Opts { cap: Some(DISPLAY_ROWS), timeout: TIMEOUT, locked: false };
    const FULL: Opts = Opts { cap: None, timeout: TIMEOUT, locked: false };
    /// What the AI assistant may do: few rows, short time, no writes.
    const AGENT: Opts = Opts { cap: Some(AGENT_ROWS), timeout: AGENT_TIMEOUT, locked: true };
}

fn fetch(paths: &AppPaths, engine: Engine, database: &str, sql: &str, opts: Opts) -> Result<Fetched, ServiceError> {
    let cap = opts.cap;
    if !is_valid_name(database) {
        return Err(ServiceError::InvalidName);
    }
    let sql = sql.trim();
    if sql.is_empty() {
        return Err(ServiceError::Db("type a query first".into()));
    }
    let read_only = is_read_only(sql);
    if opts.locked && !read_only {
        return Err(ServiceError::Db("only read-only queries (SELECT, SHOW, DESCRIBE, EXPLAIN) are allowed here".into()));
    }
    match engine {
        Engine::Mariadb => {
            // Statements without a result set print nothing, so ask for the affected row count too.
            let body = if read_only { sql.to_string() } else { format!("{}; SELECT ROW_COUNT() AS affected_rows", sql.trim_end_matches(';').trim_end()) };
            let full = if opts.locked { format!("SET SESSION TRANSACTION READ ONLY; {body}") } else { body };
            let (out, err, ok) = exec(mariadb_command(paths, database, &full)?, opts.timeout)?;
            if !ok {
                return Err(ServiceError::Db(short_error(&err)));
            }
            let (columns, rows, total) = parse_tsv(&String::from_utf8_lossy(&out), cap);
            if !read_only && columns == ["affected_rows"] {
                // ROW_COUNT() is -1 for statements that have no row count (DDL).
                let n: i64 = rows.first().and_then(|r| r.first()).cloned().flatten().and_then(|v| v.trim().parse().ok()).unwrap_or(-1);
                let message = if n < 0 { "Statement executed".to_string() } else if n == 1 { "1 row affected".to_string() } else { format!("{n} rows affected") };
                return Ok(Fetched { columns: vec![], rows: vec![], total: 0, message: Some(message) });
            }
            Ok(Fetched { columns, rows, total, message: None })
        }
        Engine::Postgresql => {
            let mut cmd = psql_command(paths, database, sql)?;
            if opts.locked {
                cmd.env("PGOPTIONS", "-c default_transaction_read_only=on");
            }
            let (out, err, ok) = exec(cmd, opts.timeout)?;
            if !ok {
                return Err(ServiceError::Db(short_error(&err)));
            }
            let text = String::from_utf8_lossy(&out).into_owned();
            if read_only {
                let (columns, rows, total) = parse_csv(&text, cap)?;
                Ok(Fetched { columns, rows, total, message: None })
            } else {
                // psql prints the command tag ("UPDATE 3", "CREATE TABLE") for statements that change data.
                let tag = text.lines().last().unwrap_or("").trim();
                let message = if tag.is_empty() { "Statement executed".to_string() } else { tag.to_string() };
                Ok(Fetched { columns: vec![], rows: vec![], total: 0, message: Some(message) })
            }
        }
    }
}

pub fn run(paths: &AppPaths, engine: Engine, database: &str, sql: &str) -> Result<QueryResult, ServiceError> {
    let start = Instant::now();
    let f = fetch(paths, engine, database, sql, Opts::DISPLAY)?;
    Ok(to_result(f, start))
}

/// Run a read-only query for the AI assistant: capped rows, short timeout, read-only session.
pub fn run_agent(paths: &AppPaths, engine: Engine, database: &str, sql: &str) -> Result<QueryResult, ServiceError> {
    // Files cannot be written from a SELECT.
    let upper = sql.to_ascii_uppercase();
    if upper.contains("INTO OUTFILE") || upper.contains("INTO DUMPFILE") {
        return Err(ServiceError::Db("writing to files is not allowed".into()));
    }
    let start = Instant::now();
    let f = fetch(paths, engine, database, sql, Opts::AGENT)?;
    Ok(to_result(f, start))
}

fn to_result(f: Fetched, start: Instant) -> QueryResult {
    QueryResult {
        truncated: f.total > f.rows.len(),
        columns: f.columns,
        total_rows: f.total,
        rows: f.rows,
        message: f.message,
        elapsed_ms: start.elapsed().as_millis() as u64,
    }
}

// ------------------------------------------------------------------- schema

pub fn schema(paths: &AppPaths, engine: Engine, database: &str) -> Result<Vec<TableInfo>, ServiceError> {
    let sql = match engine {
        Engine::Mariadb => "SELECT table_name, column_name, column_type FROM information_schema.columns WHERE table_schema = DATABASE() ORDER BY table_name, ordinal_position",
        Engine::Postgresql => "SELECT table_name, column_name, data_type FROM information_schema.columns WHERE table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY table_schema, table_name, ordinal_position",
    };
    let f = fetch(paths, engine, database, sql, Opts::FULL)?;
    Ok(group_schema(f.rows))
}

fn group_schema(rows: Vec<Vec<Option<String>>>) -> Vec<TableInfo> {
    let mut tables: Vec<TableInfo> = Vec::new();
    for r in rows {
        let cell = |i: usize| r.get(i).cloned().flatten().unwrap_or_default();
        let (table, name, data_type) = (cell(0), cell(1), cell(2));
        if tables.last().is_none_or(|t| t.name != table) {
            tables.push(TableInfo { name: table, columns: vec![] });
        }
        tables.last_mut().expect("just pushed").columns.push(ColumnInfo { name, data_type });
    }
    tables
}

// ------------------------------------------------------------------- export

/// Cells that look like plain numbers are written as numbers in Excel. Leading zeros ("007") and
/// very long digit strings (IDs, phone numbers) stay text so nothing is silently changed.
fn as_number(s: &str) -> Option<f64> {
    let digits = s.trim_start_matches('-');
    let int_part = digits.split('.').next().unwrap_or("");
    let plain = !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && !digits.starts_with('.')
        && !digits.ends_with('.')
        && digits.len() <= 15
        && (int_part == "0" || !int_part.starts_with('0'));
    if plain { s.parse().ok() } else { None }
}

pub fn write_csv(dest: &Path, columns: &[String], rows: &[Vec<Option<String>>]) -> Result<(), ServiceError> {
    use std::io::Write;
    let mut file = std::fs::File::create(dest)?;
    file.write_all(b"\xEF\xBB\xBF")?; // BOM: Excel needs it to read UTF-8
    let mut w = csv::Writer::from_writer(file);
    w.write_record(columns).map_err(|e| ServiceError::Db(e.to_string()))?;
    for r in rows {
        w.write_record(r.iter().map(|c| c.as_deref().unwrap_or(""))).map_err(|e| ServiceError::Db(e.to_string()))?;
    }
    w.flush()?;
    Ok(())
}

pub fn write_xlsx(dest: &Path, columns: &[String], rows: &[Vec<Option<String>>]) -> Result<(), ServiceError> {
    use rust_xlsxwriter::{Format, Workbook};
    if rows.len() > XLSX_MAX_ROWS {
        return Err(ServiceError::Db(format!("{} rows is more than an Excel sheet holds ({XLSX_MAX_ROWS}). Export as CSV instead", rows.len())));
    }
    let xl = |e: rust_xlsxwriter::XlsxError| ServiceError::Db(e.to_string());
    let mut wb = Workbook::new();
    let sheet = wb.add_worksheet();
    let bold = Format::new().set_bold();
    for (c, name) in columns.iter().enumerate() {
        sheet.write_string_with_format(0, c as u16, name, &bold).map_err(xl)?;
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let Some(text) = cell else { continue };
            let (rr, cc) = (r as u32 + 1, c as u16);
            match as_number(text) {
                Some(n) => sheet.write_number(rr, cc, n).map_err(xl)?,
                // Excel cells hold at most 32,767 characters.
                None => sheet.write_string(rr, cc, text.chars().take(32_767).collect::<String>()).map_err(xl)?,
            };
        }
    }
    wb.save(dest).map_err(xl)?;
    Ok(())
}

/// Re-run the query without the display cap and write it to `dest`. Returns the row count.
pub fn export(paths: &AppPaths, engine: Engine, database: &str, sql: &str, format: ExportFormat, dest: &str) -> Result<usize, ServiceError> {
    let ext = match format {
        ExportFormat::Csv => "csv",
        ExportFormat::Xlsx => "xlsx",
    };
    let dest = Path::new(dest);
    if dest.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() != Some(ext) {
        return Err(ServiceError::Db(format!("the file name must end in .{ext}")));
    }
    let f = fetch(paths, engine, database, sql, Opts::FULL)?;
    if f.columns.is_empty() {
        return Err(ServiceError::Db("this query returned no rows to export".into()));
    }
    match format {
        ExportFormat::Csv => write_csv(dest, &f.columns, &f.rows)?,
        ExportFormat::Xlsx => write_xlsx(dest, &f.columns, &f.rows)?,
    }
    Ok(f.total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_reads_and_writes() {
        assert!(is_read_only("select * from t"));
        assert!(is_read_only("  -- hi\n SELECT 1; show tables;"));
        assert!(is_read_only("/* c */ describe users"));
        assert!(!is_read_only("UPDATE t SET a = 1"));
        assert!(!is_read_only("select 1; drop table t"));
        assert!(!is_read_only("with x as (select 1) delete from t"));
        assert!(!is_read_only("explain analyze select 1"));
        assert!(!is_read_only(""));
        // A ';' inside a string is not a statement break.
        assert!(is_read_only("select 'a; drop table t' as x"));
    }

    #[test]
    fn tsv_is_unescaped_and_capped() {
        let (cols, rows, total) = parse_tsv("id\tname\n1\ta\\tb\n2\tNULL\n3\tx\\ny\n", Some(2));
        assert_eq!(cols, ["id", "name"]);
        assert_eq!(total, 3);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1].as_deref(), Some("a\tb"));
        assert_eq!(rows[1][1], None);
        let (_, all, _) = parse_tsv("a\nx\\\\y\n", None);
        assert_eq!(all[0][0].as_deref(), Some("x\\y"));
    }

    #[test]
    fn psql_csv_keeps_null_apart_from_empty() {
        let text = format!("id,name\n1,\"a,b\"\n2,{PG_NULL}\n3,\n");
        let (cols, rows, total) = parse_csv(&text, None).unwrap();
        assert_eq!(cols, ["id", "name"]);
        assert_eq!(total, 3);
        assert_eq!(rows[0][1].as_deref(), Some("a,b"));
        assert_eq!(rows[1][1], None);
        assert_eq!(rows[2][1].as_deref(), Some(""));
    }

    #[test]
    fn schema_rows_group_by_table() {
        let s = |a: &str, b: &str, c: &str| vec![Some(a.into()), Some(b.into()), Some(c.into())];
        let t = group_schema(vec![s("users", "id", "int"), s("users", "name", "text"), s("posts", "id", "int")]);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].columns.len(), 2);
        assert_eq!(t[1].name, "posts");
    }

    #[test]
    fn numbers_keep_leading_zeros_as_text() {
        assert_eq!(as_number("42"), Some(42.0));
        assert_eq!(as_number("-3.5"), Some(-3.5));
        assert_eq!(as_number("0.5"), Some(0.5));
        assert_eq!(as_number("007"), None);
        assert_eq!(as_number("1234567890123456"), None);
        assert_eq!(as_number("1e5"), None);
        assert_eq!(as_number("abc"), None);
        assert_eq!(as_number(""), None);
    }

    #[test]
    fn exports_csv_with_bom_and_xlsx() {
        let dir = std::env::temp_dir().join(format!("serverapp-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cols = vec!["id".to_string(), "name".to_string()];
        let rows = vec![vec![Some("1".to_string()), Some("é, \"q\"".to_string())], vec![Some("2".to_string()), None]];
        let csv_path = dir.join("o.csv");
        write_csv(&csv_path, &cols, &rows).unwrap();
        let bytes = std::fs::read(&csv_path).unwrap();
        assert_eq!(&bytes[..3], b"\xEF\xBB\xBF");
        let body = String::from_utf8(bytes[3..].to_vec()).unwrap();
        assert_eq!(body, "id,name\n1,\"é, \"\"q\"\"\"\n2,\n");
        let xlsx_path = dir.join("o.xlsx");
        write_xlsx(&xlsx_path, &cols, &rows).unwrap();
        assert_eq!(&std::fs::read(&xlsx_path).unwrap()[..2], b"PK"); // a zip container
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_bad_database_name() {
        let paths = AppPaths::new(std::env::temp_dir());
        assert!(matches!(fetch(&paths, Engine::Mariadb, "a;b", "select 1", Opts::FULL), Err(ServiceError::InvalidName)));
    }
}

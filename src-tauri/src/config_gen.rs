//! Generates the config files the managed programs read.
//!
//! The `*_content` functions are pure (string in, string out) so they are easy
//! to unit test; the `write_*` functions put the result on disk.

use crate::paths::AppPaths;
use crate::sites::{Site, SiteKind};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Standard web ports, so sites open as plain `https://blog.test`.
pub const HTTP_PORT: u16 = 80;
pub const FASTCGI_PORT: u16 = 9000;
pub const FASTCGI_PORT_83: u16 = 9083;
pub const FASTCGI_PORT_85: u16 = 9085;

/// Every PHP service id and the FastCGI port it listens on. `php` is the default version.
pub const PHP_SERVICES: &[(&str, u16)] =
    &[("php", FASTCGI_PORT), ("php83", FASTCGI_PORT_83), ("php85", FASTCGI_PORT_85)];

pub fn is_php(id: &str) -> bool {
    PHP_SERVICES.iter().any(|(p, _)| *p == id)
}

pub fn php_port(id: &str) -> Option<u16> {
    PHP_SERVICES.iter().find(|(p, _)| *p == id).map(|(_, port)| *port)
}

/// Each PHP version needs its own ini because `extension_dir` differs per install.
pub fn php_ini_name(id: &str) -> String {
    if id == "php" { "php.ini".to_string() } else { format!("{id}.ini") }
}
pub const MYSQL_PORT: u16 = 3306;
pub const REDIS_PORT: u16 = 6379;
/// Mailpit: apps send mail to the SMTP port; the inbox web page is on the other.
pub const POSTGRES_PORT: u16 = 5432;
pub const OLLAMA_PORT: u16 = 11434;
pub const MAILPIT_SMTP_PORT: u16 = 1025;
pub const MAILPIT_WEB_PORT: u16 = 8025;

/// Server flags for PostgreSQL. Everything is passed on the command line so there is no
/// config file of ours to keep in sync with the one `initdb` writes into the data folder.
pub fn postgres_args(datadir: &Path) -> Vec<String> {
    vec![
        "-D".to_string(),
        fwd(datadir),
        "-p".to_string(),
        POSTGRES_PORT.to_string(),
        "-c".to_string(),
        "listen_addresses=127.0.0.1".to_string(),
    ]
}

/// Command-line arguments for Mailpit (it has no config file). Localhost only, mail kept on disk.
pub fn mailpit_args(db_file: &Path) -> Vec<String> {
    vec![
        "--smtp".to_string(),
        format!("127.0.0.1:{MAILPIT_SMTP_PORT}"),
        "--listen".to_string(),
        format!("127.0.0.1:{MAILPIT_WEB_PORT}"),
        "--database".to_string(),
        fwd(db_file),
    ]
}

/// Caddy and PHP both accept forward slashes on Windows, and backslashes
/// would need escaping in their config syntax, so always convert.
fn fwd(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// One `domain { ... }` block for a site.
fn site_block(site: &Site, default_port: u16, site_logs: &Path) -> String {
    let root = fwd(&site.docroot());
    // A site can pick its own PHP version; otherwise it uses the default one.
    let fastcgi_port = site.php.as_deref().and_then(php_port).unwrap_or(default_port);
    let body = match site.kind {
        SiteKind::Laravel => {
            format!("\troot * \"{root}\"\n\tphp_fastcgi 127.0.0.1:{fastcgi_port}\n\tfile_server\n")
        }
        // `php_fastcgi` also routes unknown URLs to index.php, which is what WordPress permalinks need.
        SiteKind::Php => {
            format!("\troot * \"{root}\"\n\tphp_fastcgi 127.0.0.1:{fastcgi_port}\n\tfile_server\n")
        }
        // A static site only runs PHP when a version was chosen for it explicitly.
        SiteKind::Static if site.php.is_some() => {
            format!("\troot * \"{root}\"\n\tphp_fastcgi 127.0.0.1:{fastcgi_port}\n\tfile_server\n")
        }
        SiteKind::Static => format!("\troot * \"{root}\"\n\tfile_server\n"),
        SiteKind::Spa => {
            format!("\troot * \"{root}\"\n\ttry_files {{path}} /index.html\n\tfile_server\n")
        }
        SiteKind::Proxy => {
            let port = site.port.unwrap_or(5173);
            // Vite rejects unknown Host headers, so present it as localhost.
            format!(
                "\treverse_proxy localhost:{port} {{\n\t\theader_up Host localhost:{port}\n\t}}\n"
            )
        }
    };
    // Per-site access log, shown on the site's Logs button. Small and rotated so it cannot grow forever.
    let log = fwd(&crate::sites::site_log_file(site_logs, &site.domain));
    format!(
        "{} {{\n{body}\tlog {{\n\t\toutput file \"{log}\" {{\n\t\t\troll_size 5MiB\n\t\t\troll_keep 2\n\t\t}}\n\t\tformat console\n\t}}\n}}\n",
        site.domain
    )
}

/// `local_certs` makes Caddy sign HTTPS certificates with its own local CA.
/// The `http://localhost` block is the plain-HTTP sandbox page.
pub fn caddyfile_content(www: &Path, fastcgi_port: u16, site_logs: &Path, sites: &[Site]) -> String {
    let mut out = String::from("{\n\tlocal_certs\n}\n\n");
    out.push_str(&format!(
        "http://localhost {{\n\troot * \"{}\"\n\tphp_fastcgi 127.0.0.1:{fastcgi_port}\n\tfile_server\n}}\n",
        fwd(www)
    ));
    for site in sites {
        out.push('\n');
        out.push_str(&site_block(site, fastcgi_port, site_logs));
    }
    out
}

/// Name of the CA bundle PHP/Composer use to verify HTTPS downloads (fetched by `scaffold`).
pub const CACERT_FILE: &str = "cacert.pem";

pub fn php_ini_content(php_dir: &Path, cacert: Option<&Path>) -> String {
    let extensions = [
        "curl", "fileinfo", "gd", "intl", "mbstring", "exif", "mysqli", "openssl", "pdo_mysql",
        "pdo_sqlite", "pdo_pgsql", "pgsql", "sqlite3", "zip",
    ];
    let mut ini = format!(
        "[PHP]\nextension_dir = \"{}/ext\"\nmemory_limit = 512M\nupload_max_filesize = 64M\npost_max_size = 64M\nmax_execution_time = 120\ndate.timezone = UTC\ndisplay_errors = On\nerror_reporting = E_ALL\n\n",
        fwd(php_dir)
    );
    for ext in extensions {
        ini.push_str(&format!("extension={ext}\n"));
    }
    if let Some(ca) = cacert {
        // Without these, Composer cannot verify https:// downloads on Windows.
        let ca = fwd(ca);
        ini.push_str(&format!("\n[openssl]\nopenssl.cafile=\"{ca}\"\n[curl]\ncurl.cainfo=\"{ca}\"\n"));
    }
    ini
}

/// MariaDB listens on localhost only and defaults to utf8mb4 (what Laravel expects).
pub fn mariadb_ini_content(basedir: &Path, datadir: &Path, port: u16) -> String {
    format!(
        "[mysqld]\nbasedir=\"{base}\"\ndatadir=\"{data}\"\nport={port}\nbind-address=127.0.0.1\ncharacter-set-server=utf8mb4\ncollation-server=utf8mb4_unicode_ci\nskip-name-resolve\nmax_allowed_packet=64M\ninnodb_buffer_pool_size=128M\ninnodb_buffer_pool_size_max=128M\n\n[client]\nport={port}\ndefault-character-set=utf8mb4\n",
        base = fwd(basedir),
        data = fwd(datadir),
    )
}

pub fn redis_conf_content(dir: &Path, port: u16) -> String {
    format!(
        "bind 127.0.0.1\nport {port}\ndir \"{dir}\"\ndaemonize no\nappendonly no\n",
        dir = fwd(dir),
    )
}

pub fn write_mariadb_ini(paths: &AppPaths, basedir: &Path) -> io::Result<PathBuf> {
    let file = paths.conf.join("my.ini");
    fs::write(&file, mariadb_ini_content(basedir, &paths.mariadb_dir(), MYSQL_PORT))?;
    Ok(file)
}

pub fn write_redis_conf(paths: &AppPaths) -> io::Result<PathBuf> {
    let dir = paths.data.join("redis");
    fs::create_dir_all(&dir)?;
    let file = paths.conf.join("redis.conf");
    fs::write(&file, redis_conf_content(&dir, REDIS_PORT))?;
    Ok(file)
}

pub fn write_caddyfile(paths: &AppPaths, sites: &[Site]) -> io::Result<PathBuf> {
    let file = paths.conf.join("Caddyfile");
    let site_logs = crate::sites::site_logs_dir(paths);
    fs::create_dir_all(&site_logs)?;
    fs::write(&file, caddyfile_content(&paths.www, FASTCGI_PORT, &site_logs, sites))?;
    Ok(file)
}

pub fn write_php_ini(paths: &AppPaths, id: &str, php_dir: &Path) -> io::Result<PathBuf> {
    let file = paths.conf.join(php_ini_name(id));
    let cacert = paths.conf.join(CACERT_FILE);
    fs::write(&file, php_ini_content(php_dir, cacert.is_file().then_some(cacert.as_path())))?;
    Ok(file)
}

/// Create the sandbox page once. Never overwrite: the user may have edited it.
pub fn ensure_default_site(paths: &AppPaths) -> io::Result<()> {
    let index = paths.www.join("index.php");
    if !index.exists() {
        fs::write(
            index,
            "<?php\necho '<h1>ServerApp is running</h1>';\necho '<p>PHP ' . PHP_VERSION . '</p>';\nphpinfo();\n",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(domain: &str, kind: SiteKind, path: &str, port: Option<u16>) -> Site {
        Site { domain: domain.into(), kind, path: path.into(), port, php: None, dev_command: None }
    }

    #[test]
    fn caddyfile_has_sandbox_and_uses_forward_slashes() {
        let c = caddyfile_content(Path::new(r"C:\Users\x\www"), 9000, Path::new("C:/logs/sites"), &[]);
        assert!(c.contains("local_certs"));
        assert!(c.contains("http://localhost {"));
        assert!(c.contains("root * \"C:/Users/x/www\""));
        assert!(!c.contains('\\'));
    }

    #[test]
    fn laravel_site_serves_public_through_php() {
        let s = site("blog.test", SiteKind::Laravel, r"C:\p\blog", None);
        let c = caddyfile_content(Path::new("C:/www"), 9000, Path::new("C:/logs/sites"), &[s]);
        assert!(c.contains("blog.test {"));
        assert!(c.contains("root * \"C:/p/blog/public\""));
        assert!(c.contains("php_fastcgi 127.0.0.1:9000"));
    }

    #[test]
    fn spa_falls_back_to_index_and_proxy_rewrites_host() {
        let spa = site("app.test", SiteKind::Spa, "C:/p/dist", None);
        let proxy = site("dev.test", SiteKind::Proxy, "", Some(5173));
        let c = caddyfile_content(Path::new("C:/www"), 9000, Path::new("C:/logs/sites"), &[spa, proxy]);
        assert!(c.contains("try_files {path} /index.html"));
        assert!(c.contains("reverse_proxy localhost:5173"));
        assert!(c.contains("header_up Host localhost:5173"));
    }

    #[test]
    fn mariadb_ini_binds_localhost_with_utf8mb4() {
        let ini = mariadb_ini_content(Path::new(r"C:\db\11"), Path::new(r"C:\data\mariadb"), 3306);
        assert!(ini.contains("datadir=\"C:/data/mariadb\""));
        assert!(ini.contains("bind-address=127.0.0.1"));
        assert!(ini.contains("character-set-server=utf8mb4"));
        assert!(!ini.contains('\\'));
    }

    #[test]
    fn mailpit_args_bind_localhost_and_store_mail() {
        let a = mailpit_args(Path::new(r"C:\data\mailpit\mailpit.db"));
        assert_eq!(
            a,
            ["--smtp", "127.0.0.1:1025", "--listen", "127.0.0.1:8025", "--database", "C:/data/mailpit/mailpit.db"]
        );
    }

    #[test]
    fn postgres_listens_on_localhost_only() {
        let a = postgres_args(Path::new(r"C:\data\postgresql"));
        assert_eq!(a, ["-D", "C:/data/postgresql", "-p", "5432", "-c", "listen_addresses=127.0.0.1"]);
    }

    #[test]
    fn redis_conf_binds_localhost() {
        let c = redis_conf_content(Path::new(r"C:\data\redis"), 6379);
        assert!(c.contains("bind 127.0.0.1"));
        assert!(c.contains("port 6379"));
        assert!(c.contains("dir \"C:/data/redis\""));
    }

    #[test]
    fn php_ini_points_at_ext_dir_and_loads_extensions() {
        let ini = php_ini_content(Path::new(r"C:\php\8.4"), None);
        assert!(!ini.contains("cafile"));
        assert!(ini.contains("extension_dir = \"C:/php/8.4/ext\""));
        assert!(ini.contains("extension=mbstring"));
        assert!(ini.contains("extension=pdo_mysql"));
    }

    #[test]
    fn php_ini_adds_ca_bundle_when_present() {
        let ini = php_ini_content(Path::new(r"C:\php"), Some(Path::new(r"C:\conf\cacert.pem")));
        assert!(ini.contains("openssl.cafile=\"C:/conf/cacert.pem\""));
        assert!(ini.contains("curl.cainfo=\"C:/conf/cacert.pem\""));
    }

    #[test]
    fn laravel_site_uses_its_own_php_port() {
        let mut s = site("a.test", SiteKind::Laravel, "C:/p/a", None);
        assert!(site_block(&s, 9000, Path::new("C:/logs/sites")).contains("127.0.0.1:9000"));
        s.php = Some("php83".into());
        assert!(site_block(&s, 9000, Path::new("C:/logs/sites")).contains("127.0.0.1:9083"));
        s.php = Some("bogus".into());
        assert!(site_block(&s, 9000, Path::new("C:/logs/sites")).contains("127.0.0.1:9000")); // unknown falls back to default
    }

    #[test]
    fn static_site_runs_php_only_when_a_version_is_chosen() {
        let mut s = site("a.test", SiteKind::Static, "C:/p/a", None);
        assert!(!site_block(&s, 9000, Path::new("C:/logs/sites")).contains("php_fastcgi"));
        s.php = Some("php83".into());
        assert!(site_block(&s, 9000, Path::new("C:/logs/sites")).contains("php_fastcgi 127.0.0.1:9083"));
    }

    #[test]
    fn php_ini_names_are_per_version() {
        assert_eq!(php_ini_name("php"), "php.ini");
        assert_eq!(php_ini_name("php83"), "php83.ini");
        assert!(is_php("php85") && !is_php("redis"));
    }

    #[test]
    fn php_site_serves_its_own_folder_with_php() {
        let s = site("wp.test", SiteKind::Php, r"C:\p\wp", None);
        let c = caddyfile_content(Path::new("C:/www"), 9000, Path::new("C:/logs"), &[s]);
        assert!(c.contains("root * \"C:/p/wp\"") && !c.contains("C:/p/wp/public"));
        assert!(c.contains("php_fastcgi 127.0.0.1:9000"));
    }
}

//! The alternative web servers (Nginx and Apache). Caddy is the default and lives in
//! `config_gen` / `services`; this module generates the other two servers' config from the same
//! site list, makes HTTPS certificates for them with `mkcert`, and reloads them.
//!
//! Only one web server can own ports 80 and 443 at a time, so the user picks one.

use crate::{
    config_gen::{php_port, HTTP_PORT},
    packages,
    paths::AppPaths,
    services::hide_window,
    sites::{Site, SiteError, SiteKind},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Every web server id, default first.
pub const WEB_SERVERS: &[&str] = &["caddy", "nginx", "apache"];

pub fn is_web_server(id: &str) -> bool {
    WEB_SERVERS.contains(&id)
}

/// Forward slashes work in both servers' config and need no escaping.
fn fwd(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Where each server's generated config goes.
pub fn config_file(paths: &AppPaths, id: &str) -> PathBuf {
    paths.conf.join(if id == "nginx" { "nginx.conf" } else { "httpd.conf" })
}

/// Folder for pid files and nginx's temp directories.
pub fn run_dir(paths: &AppPaths, id: &str) -> PathBuf {
    paths.data.join(id)
}

/// mkcert's CA lives here (separate from Caddy's own authority).
pub fn ca_root(paths: &AppPaths) -> PathBuf {
    paths.certs.join("ca")
}

pub fn ca_cert(paths: &AppPaths) -> PathBuf {
    ca_root(paths).join("rootCA.pem")
}

/// `<certs>/web/blog.test.pem` and `...-key.pem`.
pub fn cert_files(paths: &AppPaths, domain: &str) -> (PathBuf, PathBuf) {
    let dir = paths.certs.join("web");
    (dir.join(format!("{domain}.pem")), dir.join(format!("{domain}-key.pem")))
}

/// The folder holding the server's own files (`conf/mime.types`, `modules/`...).
pub fn server_root(paths: &AppPaths, id: &str) -> Result<PathBuf, SiteError> {
    let pkg = packages::find(id).map_err(|e| SiteError::Caddy(e.to_string()))?;
    let dir = packages::install_dir(paths, &pkg);
    // The Apache Lounge zip wraps everything in an `Apache24` folder.
    Ok(if id == "apache" { dir.join("Apache24") } else { dir })
}

// ---------------------------------------------------------------- Nginx

fn nginx_body(site: &Site, default_port: u16, fcgi_params: &str) -> String {
    let root = fwd(&site.docroot());
    let fastcgi_port = site.php.as_deref().and_then(php_port).unwrap_or(default_port);
    match site.kind {
        SiteKind::Laravel => format!(
            "\troot \"{root}\";\n\tindex index.php;\n\tlocation / {{\n\t\ttry_files $uri $uri/ /index.php?$query_string;\n\t}}\n\tlocation ~ \\.php$ {{\n\t\tfastcgi_pass 127.0.0.1:{fastcgi_port};\n\t\tfastcgi_param SCRIPT_FILENAME $realpath_root$fastcgi_script_name;\n\t\tinclude \"{fcgi_params}\";\n\t}}\n\tlocation ~ /\\.(?!well-known) {{\n\t\tdeny all;\n\t}}\n"
        ),
        SiteKind::Php => format!(
            "\troot \"{root}\";\n\tindex index.php index.html;\n\tclient_max_body_size 64m;\n\tlocation / {{\n\t\ttry_files $uri $uri/ /index.php?$args;\n\t}}\n\tlocation ~ \\.php$ {{\n\t\tfastcgi_pass 127.0.0.1:{fastcgi_port};\n\t\tfastcgi_param SCRIPT_FILENAME $realpath_root$fastcgi_script_name;\n\t\tinclude \"{fcgi_params}\";\n\t}}\n\tlocation ~ /\\.(?!well-known) {{\n\t\tdeny all;\n\t}}\n"
        ),
        SiteKind::Static if site.php.is_some() => format!(
            "\troot \"{root}\";\n\tindex index.php index.html index.htm;\n\tlocation / {{\n\t\ttry_files $uri $uri/ =404;\n\t}}\n\tlocation ~ \\.php$ {{\n\t\tfastcgi_pass 127.0.0.1:{fastcgi_port};\n\t\tfastcgi_param SCRIPT_FILENAME $realpath_root$fastcgi_script_name;\n\t\tinclude \"{fcgi_params}\";\n\t}}\n"
        ),
        SiteKind::Static => format!(
            "\troot \"{root}\";\n\tindex index.html index.htm;\n\tlocation / {{\n\t\ttry_files $uri $uri/ =404;\n\t}}\n"
        ),
        SiteKind::Spa => format!(
            "\troot \"{root}\";\n\tindex index.html;\n\tlocation / {{\n\t\ttry_files $uri /index.html;\n\t}}\n"
        ),
        SiteKind::Proxy => {
            let port = site.port.unwrap_or(5173);
            // Vite rejects unknown Host headers, so present it as localhost (like the Caddy config).
            format!(
                "\tlocation / {{\n\t\tproxy_pass http://localhost:{port};\n\t\tproxy_http_version 1.1;\n\t\tproxy_set_header Host localhost:{port};\n\t\tproxy_set_header Upgrade $http_upgrade;\n\t\tproxy_set_header Connection \"upgrade\";\n\t}}\n"
            )
        }
    }
}

/// Complete `nginx.conf`. `certs` gives the (cert, key) paths for a domain.
pub fn nginx_conf_content(
    server_root: &Path,
    www: &Path,
    run: &Path,
    default_fastcgi: u16,
    site_logs: &Path,
    sites: &[Site],
    certs: &dyn Fn(&str) -> (PathBuf, PathBuf),
) -> String {
    let mut out = format!(
        "worker_processes 1;\nerror_log stderr warn;\npid \"{pid}\";\n\nevents {{\n\tworker_connections 1024;\n}}\n\nhttp {{\n\tinclude \"{mime}\";\n\tdefault_type application/octet-stream;\n\taccess_log off;\n\tsendfile off;\n\tclient_max_body_size 64m;\n\tserver_names_hash_bucket_size 128;\n",
        pid = fwd(&run.join("nginx.pid")),
        mime = fwd(&server_root.join("conf").join("mime.types")),
    );
    // `include` paths are relative to our conf folder, so point at nginx's own file explicitly.
    let fcgi_params = fwd(&server_root.join("conf").join("fastcgi_params"));
    // Plain-HTTP sandbox page, like Caddy's `http://localhost` block.
    out.push_str(&format!(
        "\n\tserver {{\n\t\tlisten {HTTP_PORT};\n\t\tserver_name localhost;\n\t\troot \"{www}\";\n\t\tindex index.php index.html;\n\t\tlocation / {{\n\t\t\ttry_files $uri $uri/ =404;\n\t\t}}\n\t\tlocation ~ \\.php$ {{\n\t\t\tfastcgi_pass 127.0.0.1:{default_fastcgi};\n\t\t\tfastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;\n\t\t\tinclude \"{fcgi_params}\";\n\t\t}}\n\t}}\n",
        www = fwd(www),
    ));
    for site in sites {
        let (cert, key) = certs(&site.domain);
        let body: String = nginx_body(site, default_fastcgi, &fcgi_params)
            .lines()
            .map(|l| format!("\t{l}\n"))
            .collect();
        out.push_str(&format!(
            "\n\tserver {{\n\t\tlisten {HTTP_PORT};\n\t\tserver_name {d};\n\t\treturn 301 https://$host$request_uri;\n\t}}\n\n\tserver {{\n\t\tlisten 443 ssl;\n\t\tserver_name {d};\n\t\tssl_certificate \"{c}\";\n\t\tssl_certificate_key \"{k}\";\n\t\taccess_log \"{l}\";\n{body}\t}}\n",
            d = site.domain,
            c = fwd(&cert),
            k = fwd(&key),
            l = fwd(&crate::sites::site_log_file(site_logs, &site.domain)),
        ));
    }
    out.push_str("}\n");
    out
}

// --------------------------------------------------------------- Apache

const APACHE_MODULES: &[&str] = &[
    "authz_core", "authz_host", "log_config", "dir", "mime", "alias", "headers", "rewrite", "ssl", "socache_shmcb",
    "proxy", "proxy_fcgi", "proxy_http", "proxy_wstunnel",
];

/// Send `.php` files to php-cgi. Two Windows details, both verified against the real servers: the
/// backend URL needs a trailing slash (else the drive letter in `C:/...` is read as part of the
/// port), and SCRIPT_FILENAME must be set by hand (else PHP gets `/C:/...` and answers
/// "No input file specified").
fn apache_php_handler(port: u16) -> String {
    format!(
        "<FilesMatch \"\\.php$\">\n\tSetHandler \"proxy:fcgi://127.0.0.1:{port}/\"\n</FilesMatch>\nProxyFCGISetEnvIf \"true\" SCRIPT_FILENAME \"%{{DOCUMENT_ROOT}}%{{reqenv:SCRIPT_NAME}}\"\n"
    )
}

fn apache_body(site: &Site, default_port: u16) -> String {
    let root = fwd(&site.docroot());
    let fastcgi_port = site.php.as_deref().and_then(php_port).unwrap_or(default_port);
    let php_handler = apache_php_handler(fastcgi_port);
    match site.kind {
        SiteKind::Laravel => format!(
            "DocumentRoot \"{root}\"\n<Directory \"{root}\">\n\tOptions -Indexes +FollowSymLinks\n\tAllowOverride None\n\tRequire all granted\n\tDirectoryIndex index.php\n\tFallbackResource /index.php\n</Directory>\n{php_handler}"
        ),
        SiteKind::Php => format!(
            "DocumentRoot \"{root}\"\n<Directory \"{root}\">\n\tOptions -Indexes +FollowSymLinks\n\tAllowOverride None\n\tRequire all granted\n\tDirectoryIndex index.php index.html\n\tFallbackResource /index.php\n</Directory>\n{php_handler}"
        ),
        SiteKind::Static if site.php.is_some() => format!(
            "DocumentRoot \"{root}\"\n<Directory \"{root}\">\n\tOptions -Indexes +FollowSymLinks\n\tAllowOverride None\n\tRequire all granted\n\tDirectoryIndex index.php index.html\n</Directory>\n{php_handler}"
        ),
        SiteKind::Static => format!(
            "DocumentRoot \"{root}\"\n<Directory \"{root}\">\n\tOptions -Indexes +FollowSymLinks\n\tAllowOverride None\n\tRequire all granted\n</Directory>\n"
        ),
        SiteKind::Spa => format!(
            "DocumentRoot \"{root}\"\n<Directory \"{root}\">\n\tOptions -Indexes +FollowSymLinks\n\tAllowOverride None\n\tRequire all granted\n\tFallbackResource /index.html\n</Directory>\n"
        ),
        SiteKind::Proxy => {
            let port = site.port.unwrap_or(5173);
            format!(
                "ProxyPreserveHost On\nRequestHeader set Host \"localhost:{port}\" early\nRewriteEngine On\nRewriteCond %{{HTTP:Upgrade}} =websocket [NC]\nRewriteRule ^/(.*)$ ws://localhost:{port}/$1 [P,L]\nProxyPass / http://localhost:{port}/\nProxyPassReverse / http://localhost:{port}/\n"
            )
        }
    }
}

/// Complete `httpd.conf`.
pub fn apache_conf_content(
    server_root: &Path,
    www: &Path,
    run: &Path,
    log_file: &Path,
    default_fastcgi: u16,
    site_logs: &Path,
    sites: &[Site],
    certs: &dyn Fn(&str) -> (PathBuf, PathBuf),
) -> String {
    let mut out = format!(
        "ServerRoot \"{root}\"\nListen {HTTP_PORT}\nListen 443\nServerName localhost:{HTTP_PORT}\nPidFile \"{pid}\"\nErrorLog \"{log}\"\nLogLevel warn\nTypesConfig \"{mime}\"\n\n",
        root = fwd(server_root),
        pid = fwd(&run.join("httpd.pid")),
        log = fwd(log_file),
        mime = fwd(&server_root.join("conf").join("mime.types")),
    );
    for m in APACHE_MODULES {
        out.push_str(&format!("LoadModule {m}_module modules/mod_{m}.so\n"));
    }
    out.push_str(&format!(
        "\n<Directory />\n\tAllowOverride None\n\tRequire all denied\n</Directory>\n\n# Plain-HTTP sandbox page (the first virtual host is the default one).\n<VirtualHost *:{HTTP_PORT}>\n\tServerName localhost\n\tDocumentRoot \"{www}\"\n\t<Directory \"{www}\">\n\t\tRequire all granted\n\t\tDirectoryIndex index.php index.html\n\t</Directory>\n{sandbox_php}</VirtualHost>\n",
        www = fwd(www),
        sandbox_php = apache_php_handler(default_fastcgi).lines().map(|l| format!("\t{l}\n")).collect::<String>(),
    ));
    for site in sites {
        let (cert, key) = certs(&site.domain);
        let body: String = apache_body(site, default_fastcgi)
            .lines()
            .map(|l| format!("\t{l}\n"))
            .collect();
        out.push_str(&format!(
            "\n<VirtualHost *:{HTTP_PORT}>\n\tServerName {d}\n\tRedirect permanent / https://{d}/\n</VirtualHost>\n\n<VirtualHost *:443>\n\tServerName {d}\n\tSSLEngine on\n\tSSLCertificateFile \"{c}\"\n\tSSLCertificateKeyFile \"{k}\"\n\tCustomLog \"{l}\" \"%h %t \\\"%r\\\" %>s %b\"\n{body}</VirtualHost>\n",
            d = site.domain,
            c = fwd(&cert),
            k = fwd(&key),
            l = fwd(&crate::sites::site_log_file(site_logs, &site.domain)),
        ));
    }
    out
}

// ------------------------------------------------------- run-time actions

/// Make sure every site has a certificate from the local CA (made by `mkcert`).
fn ensure_certs(paths: &AppPaths, sites: &[Site]) -> Result<(), SiteError> {
    let pkg = packages::find("mkcert").map_err(|e| SiteError::Trust(e.to_string()))?;
    let exe = packages::install_dir(paths, &pkg).join(&pkg.exe);
    let missing: Vec<&Site> = sites
        .iter()
        .filter(|s| {
            let (c, k) = cert_files(paths, &s.domain);
            !(c.is_file() && k.is_file())
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    if !exe.is_file() {
        return Err(SiteError::Trust("mkcert is not installed. Reinstall the web server from the Services page".into()));
    }
    fs::create_dir_all(ca_root(paths))?;
    fs::create_dir_all(paths.certs.join("web"))?;
    for site in missing {
        let (cert, key) = cert_files(paths, &site.domain);
        let mut cmd = Command::new(&exe);
        cmd.env("CAROOT", ca_root(paths))
            .arg("-cert-file")
            .arg(&cert)
            .arg("-key-file")
            .arg(&key)
            .arg(&site.domain);
        hide_window(&mut cmd);
        let out = cmd.output()?;
        if !out.status.success() {
            return Err(SiteError::Trust(format!(
                "could not create a certificate for {}: {}",
                site.domain,
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
    }
    Ok(())
}

/// Write the config for `id` ("nginx" or "apache") and create any missing certificates.
/// Returns the config file path.
pub fn prepare(paths: &AppPaths, id: &str, sites: &[Site]) -> Result<PathBuf, SiteError> {
    ensure_certs(paths, sites)?;
    let root = server_root(paths, id)?;
    let run = run_dir(paths, id);
    fs::create_dir_all(&run)?;
    let certs = |d: &str| cert_files(paths, d);
    let default_fastcgi = crate::config_gen::FASTCGI_PORT;
    let site_logs = crate::sites::site_logs_dir(paths);
    fs::create_dir_all(&site_logs)?;
    let text = if id == "nginx" {
        // nginx creates its temp folders under the prefix, and wants the logs folder to exist.
        fs::create_dir_all(run.join("logs"))?;
        fs::create_dir_all(run.join("temp"))?;
        nginx_conf_content(&root, &paths.www, &run, default_fastcgi, &site_logs, sites, &certs)
    } else {
        apache_conf_content(&root, &paths.www, &run, &paths.logs.join("apache.log"), default_fastcgi, &site_logs, sites, &certs)
    };
    let file = config_file(paths, id);
    // Write beside the target and rename, so a reload never reads a half-written file.
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &file)?;
    Ok(file)
}

/// The server executable and the arguments that select our config (`-t`, `-s reload` are added by callers).
fn base_command(paths: &AppPaths, id: &str) -> Result<Command, SiteError> {
    let pkg = packages::find(id).map_err(|e| SiteError::Caddy(e.to_string()))?;
    let exe = packages::install_dir(paths, &pkg).join(&pkg.exe);
    let mut cmd = Command::new(exe);
    if id == "nginx" {
        cmd.arg("-p").arg(run_dir(paths, id)).arg("-c").arg(config_file(paths, id));
    } else {
        cmd.arg("-f").arg(config_file(paths, id));
    }
    hide_window(&mut cmd);
    Ok(cmd)
}

fn run_checked(mut cmd: Command, what: &str) -> Result<(), SiteError> {
    let out = cmd.output()?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(SiteError::Caddy(format!("{what}: {}", text.trim())))
}

/// Ask the server to check the config it would load. Catches mistakes before the process starts.
pub fn check(paths: &AppPaths, id: &str) -> Result<(), SiteError> {
    let mut cmd = base_command(paths, id)?;
    cmd.arg("-t"); // both servers use -t for "test the configuration"
    run_checked(cmd, "the config is not valid")
}

/// Apache running from a console has no reload signal (`-k restart` looks for a Windows service),
/// so the caller must stop and start it again after `reload` wrote the new config.
pub fn needs_restart(id: &str) -> bool {
    id == "apache"
}

/// Rewrite the config and, for Nginx, tell the running server to pick it up.
pub fn reload(paths: &AppPaths, id: &str, sites: &[Site]) -> Result<(), SiteError> {
    prepare(paths, id, sites)?;
    if needs_restart(id) {
        return Ok(());
    }
    let mut cmd = base_command(paths, id)?;
    cmd.args(["-s", "reload"]);
    run_checked(cmd, "reload failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(kind: SiteKind, path: &str, port: Option<u16>, php: Option<&str>) -> Site {
        Site { domain: "blog.test".into(), kind, path: path.into(), port, php: php.map(String::from), dev_command: None }
    }
    fn certs(d: &str) -> (PathBuf, PathBuf) {
        (PathBuf::from(format!("C:/c/{d}.pem")), PathBuf::from(format!("C:/c/{d}-key.pem")))
    }
    fn nginx(sites: &[Site]) -> String {
        nginx_conf_content(Path::new(r"C:\ng"), Path::new(r"C:\www"), Path::new(r"C:\run"), 9000, Path::new("C:/logs/sites"), sites, &certs)
    }
    fn apache(sites: &[Site]) -> String {
        apache_conf_content(Path::new(r"C:\ap"), Path::new(r"C:\www"), Path::new(r"C:\run"), Path::new(r"C:\logs\apache.log"), 9000, Path::new("C:/logs/sites"), sites, &certs)
    }

    #[test]
    fn nginx_has_sandbox_https_and_redirect() {
        let c = nginx(&[site(SiteKind::Static, r"C:\sites\a", None, None)]);
        assert!(c.contains("pid \"C:/run/nginx.pid\";"));
        assert!(c.contains("include \"C:/ng/conf/mime.types\";"));
        assert!(c.contains("server_name localhost;"));
        assert!(c.contains("return 301 https://$host$request_uri;"));
        assert!(c.contains("listen 443 ssl;"));
        assert!(c.contains("ssl_certificate \"C:/c/blog.test.pem\";"));
    }

    #[test]
    fn static_site_gets_php_handler_only_with_a_version() {
        let plain = site(SiteKind::Static, r"C:\sites\a", None, None);
        let php = site(SiteKind::Static, r"C:\sites\a", None, Some("php83"));
        assert!(!nginx(&[plain.clone()]).contains("fastcgi_pass 127.0.0.1:9083"));
        assert!(nginx(&[php.clone()]).contains("fastcgi_pass 127.0.0.1:9083"));
        assert!(!apache(&[plain]).contains("proxy:fcgi://127.0.0.1:9083"));
        assert!(apache(&[php]).contains("proxy:fcgi://127.0.0.1:9083"));
    }

    #[test]
    fn nginx_laravel_serves_public_through_its_own_php() {
        let c = nginx(&[site(SiteKind::Laravel, r"C:\sites\blog", None, Some("php83"))]);
        assert!(c.contains("root \"C:/sites/blog/public\";"));
        assert!(c.contains("fastcgi_pass 127.0.0.1:9083;"));
        assert!(c.contains("try_files $uri $uri/ /index.php?$query_string;"));
    }

    #[test]
    fn nginx_spa_and_proxy() {
        let spa = nginx(&[site(SiteKind::Spa, r"C:\s\dist", None, None)]);
        assert!(spa.contains("try_files $uri /index.html;"));
        let proxy = nginx(&[site(SiteKind::Proxy, "", Some(5173), None)]);
        assert!(proxy.contains("proxy_pass http://localhost:5173;"));
        assert!(proxy.contains("proxy_set_header Host localhost:5173;"));
    }

    #[test]
    fn apache_loads_modules_and_default_vhost_first() {
        let c = apache(&[site(SiteKind::Static, r"C:\sites\a", None, None)]);
        assert!(c.contains("ServerRoot \"C:/ap\""));
        assert!(c.contains("LoadModule proxy_fcgi_module modules/mod_proxy_fcgi.so"));
        assert!(c.contains("LoadModule ssl_module modules/mod_ssl.so"));
        let sandbox = c.find("ServerName localhost\n").unwrap();
        let site_vhost = c.find("ServerName blog.test").unwrap();
        assert!(sandbox < site_vhost, "sandbox must be the default (first) virtual host");
        assert!(c.contains("Redirect permanent / https://blog.test/"));
        assert!(c.contains("SSLCertificateKeyFile \"C:/c/blog.test-key.pem\""));
    }

    #[test]
    fn apache_laravel_and_proxy() {
        let l = apache(&[site(SiteKind::Laravel, r"C:\sites\blog", None, None)]);
        assert!(l.contains("DocumentRoot \"C:/sites/blog/public\""));
        assert!(l.contains("SetHandler \"proxy:fcgi://127.0.0.1:9000/\""));
        assert!(l.contains("ProxyFCGISetEnvIf \"true\" SCRIPT_FILENAME \"%{DOCUMENT_ROOT}%{reqenv:SCRIPT_NAME}\""));
        assert!(l.contains("FallbackResource /index.php"));
        let p = apache(&[site(SiteKind::Proxy, "", Some(3000), None)]);
        assert!(p.contains("ProxyPass / http://localhost:3000/"));
        assert!(p.contains("ws://localhost:3000/$1"));
    }

    #[test]
    fn only_known_web_servers_are_listed() {
        assert!(is_web_server("caddy") && is_web_server("nginx") && is_web_server("apache"));
        assert!(!is_web_server("php"));
    }

    #[test]
    fn php_sites_route_pretty_urls_to_index_php_on_both_servers() {
        let n = nginx(&[site(SiteKind::Php, r"C:\sites\wp", None, None)]);
        assert!(n.contains("root \"C:/sites/wp\";"), "WordPress serves the folder itself, not public/");
        assert!(n.contains("try_files $uri $uri/ /index.php?$args;"));
        assert!(n.contains("fastcgi_pass"));
        let a = apache(&[site(SiteKind::Php, r"C:\sites\wp", None, None)]);
        assert!(a.contains("FallbackResource /index.php") && a.contains("DirectoryIndex index.php index.html"));
        assert!(a.contains("proxy:fcgi://"));
    }
}

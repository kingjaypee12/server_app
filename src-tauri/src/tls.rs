//! Make the browser trust the HTTPS certificates Caddy signs for `.test` sites.
//!
//! Caddy creates its own root certificate authority. We add that one root
//! certificate to the *current user's* trusted roots (no administrator needed).
//! Windows shows its own confirmation dialog, which the user must accept.

use crate::{paths::AppPaths, services::{caddy_data_dir, hide_window}, sites::SiteError};
use std::{path::PathBuf, process::Command};

/// Caddy writes its root cert under `<XDG_DATA_HOME>/caddy/pki/...`.
pub fn root_cert_path(paths: &AppPaths) -> PathBuf {
    caddy_data_dir(paths).join("caddy").join("pki").join("authorities").join("local").join("root.crt")
}

/// Trust every local certificate authority that exists: Caddy's, and the mkcert one that
/// Nginx and Apache certificates are signed by.
pub fn trust_local_ca(paths: &AppPaths) -> Result<(), SiteError> {
    let roots: Vec<PathBuf> =
        [root_cert_path(paths), crate::webserver::ca_cert(paths)].into_iter().filter(|p| p.is_file()).collect();
    if roots.is_empty() {
        return Err(SiteError::Trust(
            "no certificate yet. Start your web server once with at least one site, then try again".into(),
        ));
    }
    for cert in roots {
        let mut cmd = Command::new("certutil");
        cmd.args(["-user", "-addstore", "Root"]).arg(&cert);
        hide_window(&mut cmd);
        let out = cmd.output()?;
        if !out.status.success() {
            let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            return Err(SiteError::Trust(format!("Windows did not accept the certificate (declined?): {}", text.trim())));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_cert_lives_under_caddy_data() {
        let paths = AppPaths::new(PathBuf::from("C:/x"));
        let p = root_cert_path(&paths);
        assert!(p.ends_with("root.crt"));
        assert!(p.starts_with(caddy_data_dir(&paths)));
    }
}

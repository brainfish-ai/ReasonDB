//! Path sanitization helpers for upload and filesystem endpoints.

use std::path::{Component, Path, PathBuf};

/// Strip directory components from a client-supplied filename.
///
/// Rejects empty names and names that are only `.` / `..` after sanitization.
pub fn sanitize_upload_filename(filename: &str) -> Result<String, String> {
    let name = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .ok_or_else(|| "Invalid upload filename".to_string())?;

    // Reject embedded NUL / control characters that can confuse downstream tools.
    if name.chars().any(|c| c.is_control() || c == '\0') {
        return Err("Invalid upload filename".to_string());
    }

    Ok(name.to_string())
}

/// Resolve `user_path` and ensure it stays under `allowed_root` after canonicalization.
///
/// Relative paths are joined to `allowed_root`. Absolute paths must still resolve
/// inside `allowed_root`. Parent-directory traversal outside the root is rejected.
pub fn resolve_under_root(allowed_root: &Path, user_path: &str) -> Result<PathBuf, String> {
    if user_path.trim().is_empty() {
        return Err("Path must not be empty".to_string());
    }

    let root = std::fs::canonicalize(allowed_root).unwrap_or_else(|_| {
        // Root may not exist yet (e.g. first backup) — use absolute form.
        if allowed_root.is_absolute() {
            normalize_lexically(allowed_root)
        } else {
            normalize_lexically(
                &std::env::current_dir()
                    .unwrap_or_default()
                    .join(allowed_root),
            )
        }
    });

    let candidate = {
        let raw = PathBuf::from(user_path);
        if raw.is_absolute() {
            raw
        } else {
            root.join(raw)
        }
    };

    // Prefer canonicalize when the path (or a parent) exists; otherwise normalize lexically.
    let resolved = if candidate.exists() {
        std::fs::canonicalize(&candidate)
            .map_err(|e| format!("Failed to resolve path '{}': {}", user_path, e))?
    } else if let Some(parent) = candidate.parent() {
        if parent.as_os_str().is_empty() {
            normalize_lexically(&candidate)
        } else if parent.exists() {
            let canon_parent = std::fs::canonicalize(parent)
                .map_err(|e| format!("Failed to resolve path '{}': {}", user_path, e))?;
            let file_name = candidate
                .file_name()
                .ok_or_else(|| format!("Invalid path '{}'", user_path))?;
            canon_parent.join(file_name)
        } else {
            normalize_lexically(&candidate)
        }
    } else {
        normalize_lexically(&candidate)
    };

    if !resolved.starts_with(&root) {
        return Err(format!(
            "Path '{}' escapes allowed directory '{}'",
            user_path,
            root.display()
        ));
    }

    Ok(resolved)
}

/// Lexical normalization that removes `.` and resolves `..` without touching the filesystem.
fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(c) => out.push(c),
        }
    }
    out
}

/// Return true if a URL is safe to fetch for ingestion (blocks SSRF primitives).
pub fn is_safe_ingest_url(raw: &str) -> Result<(), String> {
    let url = url::Url::parse(raw).map_err(|e| format!("Invalid URL: {}", e))?;

    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(format!(
                "Unsupported URL scheme '{}'; only http and https are allowed",
                other
            ));
        }
    }

    let host = url
        .host_str()
        .ok_or_else(|| "URL must include a host".to_string())?;

    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower == "metadata.google.internal"
    {
        return Err("URL host is not allowed".to_string());
    }

    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        if is_blocked_ip(ip) {
            return Err("URL host is not allowed".to_string());
        }
    }

    Ok(())
}

fn is_blocked_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.octets()[0] == 0
                // AWS/GCP/Azure metadata
                || v4.octets() == [169, 254, 169, 254]
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // link-local
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // unique local
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn sanitize_strips_path_components() {
        assert_eq!(
            sanitize_upload_filename("../../etc/passwd").unwrap(),
            "passwd"
        );
        assert_eq!(
            sanitize_upload_filename("safe_doc.pdf").unwrap(),
            "safe_doc.pdf"
        );
        assert!(sanitize_upload_filename("..").is_err());
        assert!(sanitize_upload_filename("").is_err());
    }

    #[test]
    fn resolve_rejects_escape() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("backups")).unwrap();

        let ok = resolve_under_root(root, "backups/snap").unwrap();
        assert!(ok.starts_with(root));

        assert!(resolve_under_root(root, "../outside").is_err());
        assert!(resolve_under_root(root, "/etc/passwd").is_err());
    }

    #[test]
    fn url_ssrf_guards() {
        assert!(is_safe_ingest_url("https://example.com/doc.pdf").is_ok());
        assert!(is_safe_ingest_url("file:///etc/passwd").is_err());
        assert!(is_safe_ingest_url("http://127.0.0.1/secret").is_err());
        assert!(is_safe_ingest_url("http://169.254.169.254/latest").is_err());
        assert!(is_safe_ingest_url("http://localhost/x").is_err());
    }
}

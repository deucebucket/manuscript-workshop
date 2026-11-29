//! The research-assistant source allowlist: glob patterns under a root, never through symlinks.
use crate::error::{ApiError, ApiResult};
use std::path::{Component, Path, PathBuf};

/// Every regular file under `root` matching one of `patterns`, as sorted `/`-joined relative paths.
/// Symlinks (files or directories) are never followed or listed.
pub(crate) fn list(root: &Path, patterns: &[String]) -> ApiResult<Vec<String>> {
    let mut found = Vec::new();
    for pattern in patterns {
        let parts: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
        walk(root, &parts, String::new(), &mut found)?;
    }
    found.sort();
    found.dedup();
    Ok(found)
}

fn walk(dir: &Path, parts: &[&str], prefix: String, found: &mut Vec<String>) -> ApiResult<()> {
    let Some((first, rest)) = parts.split_first() else { return Ok(()) };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(ApiError::internal("read assistant sources", e)),
    };
    for entry in entries {
        let entry = entry.map_err(|e| ApiError::internal("read assistant sources", e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !matches(first, &name) {
            continue;
        }
        // `file_type` does not follow symlinks, so a link is neither a file nor a directory here.
        let kind = entry.file_type().map_err(|e| ApiError::internal("read assistant sources", e))?;
        let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if rest.is_empty() {
            if kind.is_file() {
                found.push(relative);
            }
        } else if kind.is_dir() {
            walk(&entry.path(), rest, relative, found)?;
        }
    }
    Ok(())
}

/// `*` matches any run of characters inside one path component.
pub(crate) fn matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[u8], n: &[u8]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some((b'*', rest)) => (0..=n.len()).any(|i| go(rest, &n[i..])),
            Some((c, rest)) => n.first() == Some(c) && go(rest, &n[1..]),
        }
    }
    go(pattern.as_bytes(), name.as_bytes())
}

/// The canonical path of an allowlisted `source`: only plain relative components, listed by
/// `list`, and with no symlink anywhere on the way (the canonical path must be exactly
/// canonical root + source, so it also stays under the canonical root).
pub(crate) fn validate(root: &Path, patterns: &[String], source: &str) -> ApiResult<PathBuf> {
    let path = Path::new(source);
    if source.is_empty()
        || path.is_absolute()
        || !path.components().all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(ApiError::BadRequest("source must be a relative allowlisted path".into()));
    }
    if !list(root, patterns)?.iter().any(|s| s == source) {
        return Err(ApiError::BadRequest("source is not allowlisted".into()));
    }
    let canonical_root = root.canonicalize().map_err(|e| ApiError::internal("canonicalize source root", e))?;
    let canonical = root
        .join(path)
        .canonicalize()
        .map_err(|_| ApiError::BadRequest("source is not allowlisted".into()))?;
    if canonical != canonical_root.join(path) || !canonical.starts_with(&canonical_root) {
        return Err(ApiError::BadRequest("source must not go through a symlink".into()));
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn patterns() -> Vec<String> {
        ["REPORT*.md", "scripts*/REPORT*.md", "docs/history/*.md", "docs/HANDOFF.md"].map(String::from).to_vec()
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        for d in ["scripts19", "docs/history"] {
            std::fs::create_dir_all(p.join(d)).unwrap();
        }
        std::fs::write(p.join("scripts19/REPORT_TEST.md"), "report").unwrap();
        std::fs::write(p.join("scripts19/other.md"), "other").unwrap();
        std::fs::write(p.join("docs/history/INDEX.md"), "index").unwrap();
        std::fs::write(p.join("docs/history/notes.txt"), "no").unwrap();
        std::fs::write(p.join("docs/HANDOFF.md"), "handoff").unwrap();
        dir
    }

    #[test]
    fn patterns_list_matching_files_only() {
        let dir = tree();
        let got = list(dir.path(), &patterns()).unwrap();
        assert_eq!(got, ["docs/HANDOFF.md", "docs/history/INDEX.md", "scripts19/REPORT_TEST.md"]);
    }

    #[test]
    fn plain_paths_validate_and_bad_ones_do_not() {
        let dir = tree();
        assert!(validate(dir.path(), &patterns(), "docs/history/INDEX.md").is_ok());
        for bad in ["../REPORT_TEST.md", "/etc/passwd", "scripts19/other.md", "scripts19/../scripts19/REPORT_TEST.md", "", "./docs/HANDOFF.md"] {
            assert!(validate(dir.path(), &patterns(), bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn symlinked_file_is_neither_listed_nor_readable() {
        let dir = tree();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.md"), "secret").unwrap();
        symlink(outside.path().join("secret.md"), dir.path().join("REPORT_LINK.md")).unwrap();
        symlink(dir.path().join("docs/HANDOFF.md"), dir.path().join("docs/history/LINK.md")).unwrap();
        assert!(!list(dir.path(), &patterns()).unwrap().iter().any(|s| s.contains("LINK")));
        assert!(validate(dir.path(), &patterns(), "REPORT_LINK.md").is_err());
        assert!(validate(dir.path(), &patterns(), "docs/history/LINK.md").is_err());
    }

    #[test]
    fn symlinked_directory_is_not_entered() {
        let dir = tree();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("REPORT_OUT.md"), "secret").unwrap();
        symlink(outside.path(), dir.path().join("scripts99")).unwrap();
        assert!(!list(dir.path(), &patterns()).unwrap().iter().any(|s| s.starts_with("scripts99")));
        assert!(validate(dir.path(), &patterns(), "scripts99/REPORT_OUT.md").is_err());
    }

    #[test]
    fn a_symlink_to_the_root_itself_is_not_an_escape_either() {
        // Even a link that stays inside the root is refused: nothing is read through a link.
        let dir = tree();
        symlink(dir.path().join("scripts19"), dir.path().join("scripts20")).unwrap();
        assert!(validate(dir.path(), &patterns(), "scripts20/REPORT_TEST.md").is_err());
    }

    #[test]
    fn escape_attempts_are_rejected() {
        let dir = tree();
        let inner = dir.path().join("docs");
        std::fs::write(dir.path().join("REPORT_SIBLING.md"), "x").unwrap();
        for bad in ["../REPORT_SIBLING.md", "history/../../REPORT_SIBLING.md", "/REPORT_SIBLING.md"] {
            assert!(validate(&inner, &patterns(), bad).is_err(), "accepted {bad}");
        }
        // An allowlisted name that is a link out of the root.
        let root = tempfile::tempdir().unwrap();
        symlink(dir.path().join("REPORT_SIBLING.md"), root.path().join("HANDOFF.md")).unwrap();
        assert!(validate(root.path(), &["HANDOFF.md".to_string()], "HANDOFF.md").is_err());
    }
}

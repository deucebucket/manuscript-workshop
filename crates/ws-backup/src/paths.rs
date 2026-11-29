//! Expansion of the configured backup paths against the project root.
use crate::BackupError;
use std::path::{Component, Path, PathBuf};

/// `name` matches `pattern`, which holds at most one `*`.
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((pre, post)) => name.len() >= pre.len() + post.len() && name.starts_with(pre) && name.ends_with(post),
    }
}

/// The existing paths (relative to `root`) that `pattern` names, sorted.
/// A pattern that names nothing yields nothing: not every project has every directory.
pub fn expand(root: &Path, pattern: &str) -> Result<Vec<PathBuf>, BackupError> {
    let rel = Path::new(pattern);
    let mut parts: Vec<_> = rel.components().collect();
    let plain = parts.iter().all(|c| matches!(c, Component::Normal(_)));
    let last = parts.pop();
    let wildcard_only_last = parts.iter().all(|c| !c.as_os_str().to_string_lossy().contains('*'));
    let Some(last) = last.filter(|_| plain && wildcard_only_last && pattern.matches('*').count() <= 1) else {
        return Err(BackupError::Invalid(format!(
            "backup path {pattern:?} must be relative, without `..`, with at most one `*` in its last component"
        )));
    };
    let parent: PathBuf = parts.iter().collect();
    let last = last.as_os_str().to_string_lossy();
    let dir = root.join(&parent);
    if !last.contains('*') {
        return Ok(if dir.join(&*last).exists() { vec![parent.join(&*last)] } else { vec![] });
    }
    let Ok(entries) = std::fs::read_dir(&dir) else { return Ok(vec![]) };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_str().is_some_and(|n| matches(&last, n)))
        .map(|e| parent.join(e.file_name()))
        .collect();
    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_wildcards_and_rejects_escapes() {
        let d = tempfile::tempdir().unwrap();
        for n in ["data1", "data2", "other"] {
            std::fs::create_dir(d.path().join(n)).unwrap();
        }
        std::fs::write(d.path().join("summary3.md"), "").unwrap();
        assert_eq!(expand(d.path(), "data*").unwrap(), [PathBuf::from("data1"), PathBuf::from("data2")]);
        assert_eq!(expand(d.path(), "summary*.md").unwrap(), [PathBuf::from("summary3.md")]);
        assert_eq!(expand(d.path(), "other").unwrap(), [PathBuf::from("other")]);
        assert!(expand(d.path(), "nothing*").unwrap().is_empty());
        assert!(expand(d.path(), "../x").is_err());
        assert!(expand(d.path(), "/etc").is_err());
        assert!(expand(d.path(), "a*/b").is_err());
    }
}

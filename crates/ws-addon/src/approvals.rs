//! The approval list: which add-on (id plus wasm hash) the user allowed, and
//! with which permissions. Effective permissions are always
//! `requested ∩ approved`; a manifest never grants itself anything.
use crate::manifest::Manifest;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ApprovalError {
    #[error("approvals file {path}: {msg}")]
    File { path: PathBuf, msg: String },
    #[error("{0}")]
    Invalid(String),
}

enum TrustError {
    Missing,
    Io(std::io::Error),
    Untrusted(Vec<String>),
}

/// Open once without following a symlink, check the handle, and read from it. Mirrors the config
/// loader (`ws-api` `config/file.rs`); `ws-addon` cannot depend on `ws-api`, so the checks are
/// ported rather than shared.
fn read_trusted(path: &Path) -> Result<String, TrustError> {
    use std::io::Read;
    let mut problems: Vec<String> = Vec::new();
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = match opts.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(TrustError::Missing),
        #[cfg(unix)]
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Err(TrustError::Untrusted(vec!["it is a symlink".into()])),
        Err(e) => return Err(TrustError::Io(e)),
    };
    let meta = file.metadata().map_err(TrustError::Io)?;
    if !meta.is_file() {
        return Err(TrustError::Untrusted(vec!["it is not a regular file".into()]));
    }
    owner_problems(&meta, path, &mut problems);
    if !problems.is_empty() {
        return Err(TrustError::Untrusted(problems));
    }
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(TrustError::Io)?;
    Ok(text)
}

#[cfg(unix)]
fn owner_problems(meta: &std::fs::Metadata, path: &Path, problems: &mut Vec<String>) {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if meta.uid() != me {
        problems.push(format!("it is owned by uid {}, not by you (uid {me})", meta.uid()));
    }
    if meta.mode() & 0o022 != 0 {
        problems.push("group or others can write to it (run `chmod go-w` on it)".into());
    }
    // A directory others can write to (without the sticky bit) lets them replace the file.
    let dir = std::path::absolute(path).ok().and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(dir) = dir {
        match std::fs::metadata(&dir) {
            Ok(d) if d.mode() & 0o022 != 0 && d.mode() & 0o1000 == 0 => {
                problems.push(format!("its directory {} is writable by group or others", dir.display()));
            }
            Ok(_) => {}
            Err(_) => problems.push("its directory cannot be checked".into()),
        }
    }
}

#[cfg(not(unix))]
fn owner_problems(_meta: &std::fs::Metadata, _path: &Path, _problems: &mut Vec<String>) {}

/// One approved add-on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    /// sha256 of the wasm (hex); `builtin:<version>` for linked-in add-ons.
    pub sha256: String,
    /// Permissions as `group:name` (see [`Manifest::granted`]).
    pub permissions: Vec<String>,
    /// When it was approved, ms since the epoch.
    pub approved_ms: i64,
}

/// The contents of `approvals.toml` (one `[[approval]]` table per add-on).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approvals {
    #[serde(default, rename = "approval")]
    entries: Vec<Approval>,
}

/// What a manifest gets for a given hash: the approved part of what it requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// An approval for this exact id and hash exists.
    pub approved: bool,
    /// `requested ∩ approved`.
    pub granted: Vec<String>,
    /// Requested but not approved (what the UI should ask about again).
    pub missing: Vec<String>,
}

impl Approvals {
    /// Read the file; a missing file is an empty list, a malformed one an error. The file gets
    /// the same trust checks as the config file: opened without following a symlink, owned by the
    /// current user, not writable by group or others, in a directory others cannot swap it in.
    /// A file that fails them is an error, never an approval.
    pub fn load(path: &Path) -> Result<Approvals, ApprovalError> {
        let fail = |msg: String| ApprovalError::File { path: path.to_path_buf(), msg };
        let text = match read_trusted(path) {
            Ok(t) => t,
            Err(TrustError::Missing) => return Ok(Approvals::default()),
            Err(TrustError::Io(e)) => return Err(fail(e.to_string())),
            Err(TrustError::Untrusted(problems)) => return Err(fail(format!("{}; refusing to load it, so no add-on is approved", problems.join(", ")))),
        };
        toml::from_str(&text).map_err(|e| fail(e.to_string()))
    }

    /// Write the file atomically (temp file in the same directory created with mode 0600, then
    /// renamed over the target).
    pub fn save(&self, path: &Path) -> Result<(), ApprovalError> {
        use std::io::Write;
        let fail = |msg: String| ApprovalError::File { path: path.to_path_buf(), msg };
        let text = toml::to_string_pretty(self).map_err(|e| fail(e.to_string()))?;
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(|e| fail(e.to_string()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let tmp = dir.join(format!(".{name}.tmp{}", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
        }
        let mut f = opts.open(&tmp).map_err(|e| fail(e.to_string()))?;
        if let Err(e) = f.write_all(text.as_bytes()).and_then(|()| f.sync_all()) {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            return Err(fail(e.to_string()));
        }
        drop(f);
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            fail(e.to_string())
        })
    }

    pub fn entries(&self) -> &[Approval] {
        &self.entries
    }

    pub fn get(&self, id: &str) -> Option<&Approval> {
        self.entries.iter().find(|a| a.id == id)
    }

    /// Approve `manifest` at hash `sha256`, replacing any earlier approval of the id.
    /// `only` limits the permissions to a subset of what the manifest requests.
    pub fn approve(&mut self, manifest: &Manifest, sha256: &str, only: Option<&[String]>, now_ms: i64) -> Result<&Approval, ApprovalError> {
        let requested = manifest.granted();
        let permissions = match only {
            None => requested,
            Some(o) => {
                if let Some(p) = o.iter().find(|p| !requested.contains(p)) {
                    return Err(ApprovalError::Invalid(format!("{} does not request {p}", manifest.id)));
                }
                requested.into_iter().filter(|p| o.contains(p)).collect()
            }
        };
        self.entries.retain(|a| a.id != manifest.id);
        self.entries.push(Approval { id: manifest.id.clone(), sha256: sha256.into(), permissions, approved_ms: now_ms });
        Ok(self.entries.last().expect("just pushed"))
    }

    /// Remove the approval of `id`. Returns whether there was one.
    pub fn revoke(&mut self, id: &str) -> bool {
        let n = self.entries.len();
        self.entries.retain(|a| a.id != id);
        self.entries.len() != n
    }

    /// The implicit approval of a linked-in first-party add-on: what its own manifest declares.
    pub(crate) fn builtin(manifest: &Manifest) -> (Approvals, String) {
        let sha = format!("builtin:{}", manifest.version);
        let mut a = Approvals::default();
        a.entries.push(Approval { id: manifest.id.clone(), sha256: sha.clone(), permissions: manifest.granted(), approved_ms: 0 });
        (a, sha)
    }
}

/// Effective permissions of `manifest` at hash `sha256` under `approvals`.
pub fn resolve(manifest: &Manifest, sha256: &str, approvals: &Approvals) -> Resolved {
    let requested = manifest.granted();
    let hit = approvals.get(&manifest.id).filter(|a| a.sha256 == sha256);
    let granted: Vec<String> = match hit {
        Some(a) => requested.iter().filter(|p| a.permissions.contains(p)).cloned().collect(),
        None => Vec::new(),
    };
    let missing = requested.into_iter().filter(|p| !granted.contains(p)).collect();
    Resolved { approved: hit.is_some(), granted, missing }
}

/// A permission in plain words, for every approval prompt.
pub fn describe_permission(perm: &str) -> String {
    let own_records = |rest: &str| rest.starts_with("records:addon.");
    match perm {
        "read:pages" => "see the list of pages, with their labels and sizes".into(),
        "read:counts" => "read the counts recorded on pages".into(),
        "read:overlays" => "read the overlay layers drawn on pages".into(),
        "read:discover" => "search open manuscript catalogues on the internet".into(),
        "write:import" => "add new manuscripts to the library (downloads images)".into(),
        "write:counts" => "change the counts recorded on the page you are viewing".into(),
        "write:any-page" => "change data on ANY page, not only the one you are viewing".into(),
        "ui:panel" => "show a panel in the side bar".into(),
        "ui:layer" => "draw a layer over the page".into(),
        "ui:tool" => "add commands to the menus, toolbars and command palette".into(),
        p if p.strip_prefix("read:").is_some_and(own_records) => "read the records it saved itself".into(),
        p if p.strip_prefix("write:").is_some_and(own_records) => "save its own records on the page you are viewing".into(),
        p => format!("unknown capability {p:?} (will not be granted)"),
    }
}

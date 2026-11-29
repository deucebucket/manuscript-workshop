//! Reading the config file once, through one handle, with its trust checks.
use super::ConfigError;
use std::path::Path;

/// How a config file was found.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOptions {
    /// Found by the `--dev` lookup in the current directory rather than named explicitly.
    pub found_by_dev_lookup: bool,
}

/// What was learned about the config file from the handle it was read through.
#[derive(Debug, Default)]
pub struct FileTrust {
    problems: Vec<String>,
}

impl FileTrust {
    /// Every config must be trustworthy: a regular file (not a symlink), owned by
    /// the current user, not writable by group or others, in a directory others cannot swap it in.
    pub fn require(&self, path: &Path) -> Result<(), ConfigError> {
        if self.problems.is_empty() {
            return Ok(());
        }
        Err(ConfigError::Invalid(format!("config {}: {}; refusing to load it", path.display(), self.problems.join(", "))))
    }
}

/// Open the config once, without following a symlink, and read it and its metadata from that
/// handle. Trust problems are collected for [`FileTrust::require`]; a `--dev` config ignores them
/// because it keeps none of its privileged keys.
pub(super) fn read_config_file(path: &Path) -> Result<(String, FileTrust), ConfigError> {
    use std::io::Read;
    let read_err = |source: std::io::Error| match source.kind() {
        std::io::ErrorKind::NotFound => ConfigError::Missing(path.to_path_buf()),
        _ => ConfigError::Read { path: path.to_path_buf(), source },
    };
    let mut trust = FileTrust::default();
    let mut file = match open_no_follow(path) {
        Ok(f) => f,
        // A symlink: never trusted (refused, except under --dev where its keys are ignored anyway).
        Err(e) if is_symlink_error(&e) => {
            trust.problems.push("it is a symlink".into());
            std::fs::File::open(path).map_err(read_err)?
        }
        Err(e) => return Err(read_err(e)),
    };
    let meta = file.metadata().map_err(read_err)?;
    if !meta.is_file() {
        return Err(ConfigError::Invalid(format!("{} is not a regular file", path.display())));
    }
    owner_problems(&meta, path, &mut trust);
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(read_err)?;
    Ok((text, trust))
}

#[cfg(unix)]
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(path)
}

#[cfg(not(unix))]
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

fn is_symlink_error(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(libc::ELOOP)
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

#[cfg(unix)]
fn owner_problems(meta: &std::fs::Metadata, path: &Path, trust: &mut FileTrust) {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if meta.uid() != me {
        trust.problems.push(format!("it is owned by uid {}, not by you (uid {me})", meta.uid()));
    }
    if meta.mode() & 0o022 != 0 {
        trust.problems.push("group or others can write to it (run `chmod go-w` on it)".into());
    }
    // A directory others can write to (without the sticky bit) lets them replace the file.
    let dir = std::path::absolute(path).ok().and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(dir) = dir {
        match std::fs::metadata(&dir) {
            Ok(d) if d.mode() & 0o022 != 0 && d.mode() & 0o1000 == 0 => {
                trust.problems.push(format!("its directory {} is writable by group or others", dir.display()));
            }
            Ok(_) => {}
            Err(_) => trust.problems.push("its directory cannot be checked".into()),
        }
    }
}

#[cfg(not(unix))]
fn owner_problems(_meta: &std::fs::Metadata, _path: &Path, _trust: &mut FileTrust) {}

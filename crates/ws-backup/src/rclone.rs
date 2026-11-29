//! Thin wrapper that shells out to `rclone` with explicit arguments.
use crate::BackupError;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct Rclone {
    /// An rclone config to use instead of the user's default (tests use a throwaway one).
    pub config: Option<PathBuf>,
}

impl Rclone {
    fn run(&self, verb: &str, src: &OsStr, dst: &OsStr) -> Result<(), BackupError> {
        let mut cmd = Command::new("rclone");
        if let Some(cfg) = &self.config {
            cmd.arg("--config").arg(cfg);
        }
        cmd.arg(verb).arg(src).arg(dst);
        let out = cmd.output().map_err(|e| BackupError::Rclone(format!("cannot run rclone: {e}")))?;
        if out.status.success() {
            return Ok(());
        }
        Err(BackupError::Rclone(format!(
            "rclone {verb} {} -> {} failed ({}): {}",
            src.to_string_lossy(),
            dst.to_string_lossy(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }

    /// Copy `src_dir`'s contents into `dst`. Never deletes anything at the destination.
    pub fn copy_dir(&self, src_dir: &Path, dst: &str) -> Result<(), BackupError> {
        self.run("copy", src_dir.as_os_str(), OsStr::new(dst))
    }

    /// Copy one file to exactly `dst`. Never deletes anything at the destination.
    pub fn copy_file(&self, src: &Path, dst: &str) -> Result<(), BackupError> {
        self.run("copyto", src.as_os_str(), OsStr::new(dst))
    }

    /// Make `dst` identical to `src_dir`, deleting extra files at `dst`.
    /// Only for a directory whose retention is managed locally.
    pub fn sync_dir(&self, src_dir: &Path, dst: &str) -> Result<(), BackupError> {
        self.run("sync", src_dir.as_os_str(), OsStr::new(dst))
    }

    /// Copy the remote's contents into the local directory `dst_dir`.
    pub fn fetch(&self, remote: &str, dst_dir: &Path) -> Result<(), BackupError> {
        self.run("copy", OsStr::new(remote), dst_dir.as_os_str())
    }
}

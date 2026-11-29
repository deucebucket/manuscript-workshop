//! One app per data directory: an advisory lock on `<data_dir>/native.lock`. A second app on the
//! same data gets a friendly notice (quit, or carry on) instead of silently racing the first.
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

pub const LOCK_FILE: &str = "native.lock";

/// Held for the life of the app; dropping it releases the lock.
pub struct InstanceLock {
    _file: File,
}

pub enum Acquired {
    Mine(InstanceLock),
    /// Another app holds it.
    Taken,
    /// The lock file could not be opened (read-only data, unusual file systems): run anyway.
    Unavailable(String),
}

pub fn acquire(data_dir: &Path) -> Acquired {
    let path = data_dir.join(LOCK_FILE);
    let file = match OpenOptions::new().create(true).truncate(false).write(true).open(&path) {
        Ok(f) => f,
        Err(e) => return Acquired::Unavailable(format!("{}: {e}", path.display())),
    };
    match file.try_lock() {
        Ok(()) => Acquired::Mine(InstanceLock { _file: file }),
        Err(TryLockError::WouldBlock) => Acquired::Taken,
        Err(TryLockError::Error(e)) => Acquired::Unavailable(format!("{}: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_holder_is_refused_until_the_first_lets_go() {
        let dir = tempfile::tempdir().unwrap();
        let first = acquire(dir.path());
        assert!(matches!(first, Acquired::Mine(_)));
        assert!(matches!(acquire(dir.path()), Acquired::Taken));
        drop(first);
        assert!(matches!(acquire(dir.path()), Acquired::Mine(_)));
    }
}

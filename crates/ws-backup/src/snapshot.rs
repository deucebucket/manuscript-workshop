//! Timestamped SQLite snapshots and their retention.
use crate::BackupError;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use ws_store::Store;

pub const PREFIX: &str = "workshop-";
pub const SUFFIX: &str = ".db";

/// `YYYYMMDDTHHMMSSZ` for `secs` since the Unix epoch (proleptic Gregorian, UTC).
pub fn utc_stamp(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Civil-from-days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Write a consistent online copy of the database to `dir/workshop-<utc>.db`.
pub fn create(store: &Store, dir: &Path) -> Result<PathBuf, BackupError> {
    std::fs::create_dir_all(dir)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let path = dir.join(format!("{PREFIX}{}{SUFFIX}", utc_stamp(now)));
    // Written under a name `is_snapshot` rejects, then renamed: a crash never leaves a truncated snapshot.
    let tmp = dir.join(format!(".{PREFIX}{}{SUFFIX}.tmp", utc_stamp(now)));
    let _ = std::fs::remove_file(&tmp);
    let written = store.backup_to(&tmp).map_err(BackupError::from).and_then(|()| Ok(std::fs::rename(&tmp, &path)?));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written?;
    Ok(path)
}

pub fn is_snapshot(name: &str) -> bool {
    name.starts_with(PREFIX) && name.ends_with(SUFFIX)
}

/// Delete all but the newest `keep` snapshots in `dir` (newest by name, which sorts by time).
/// Other files are left alone. Returns how many were deleted.
pub fn prune(dir: &Path, keep: usize) -> std::io::Result<usize> {
    let mut names: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| is_snapshot(n))
        .collect();
    names.sort();
    let doomed = names.len().saturating_sub(keep);
    for name in &names[..doomed] {
        std::fs::remove_file(dir.join(name))?;
    }
    Ok(doomed)
}

/// The newest snapshot anywhere under `dir`, by file name.
pub fn newest_under(dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let mut best: Option<PathBuf> = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|n| n.to_str()).is_some_and(is_snapshot)
                && best.as_ref().and_then(|b| b.file_name()) < path.file_name()
            {
                best = Some(path);
            }
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::utc_stamp;

    #[test]
    fn stamp_matches_known_dates() {
        assert_eq!(utc_stamp(0), "19700101T000000Z");
        assert_eq!(utc_stamp(1_709_164_800 + 3661), "20240229T010101Z");
        assert_eq!(utc_stamp(1_794_000_000), "20261106T212000Z");
    }
}

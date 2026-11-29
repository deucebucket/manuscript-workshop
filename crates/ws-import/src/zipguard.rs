//! Reading a zip without trusting it. Nothing is ever extracted to a path:
//! image entries are read into memory by their index, and stored under
//! names the importer makes itself. Entries are skipped when their name is
//! unsafe (absolute, `..`, drive prefix, backslashes) or they are links, and
//! the archive is refused when it is too big to be an image collection.
//! Declared sizes are checked, and the bytes actually read are counted too.
use crate::loader::IMAGE_EXTENSIONS;
use std::fs::File;
use std::io::Read;
use zip::ZipArchive;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Entries of any kind in the archive.
    pub max_entries: usize,
    /// Image entries taken.
    pub max_images: usize,
    /// Uncompressed bytes of one entry.
    pub max_entry_bytes: u64,
    /// Uncompressed bytes of all entries read.
    pub max_total_bytes: u64,
    /// Uncompressed over compressed size of an entry (checked above `ratio_floor` bytes).
    pub max_ratio: u64,
    pub ratio_floor: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_entries: 100_000,
            max_images: 20_000,
            max_entry_bytes: 512 << 20,
            max_total_bytes: 16 << 30,
            max_ratio: 200,
            ratio_floor: 1 << 20,
        }
    }
}

const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;
const S_IFREG: u32 = 0o100000;

/// A name that stays inside the archive's own tree.
pub(crate) fn safe_name(name: &str) -> bool {
    if name.is_empty() || name.contains('\\') || name.contains('\0') || name.starts_with('/') {
        return false;
    }
    let first = name.split('/').next().unwrap_or("");
    if first.len() == 2 && first.ends_with(':') {
        return false; // drive prefix
    }
    !name.split('/').any(|part| part == "..")
}

pub(crate) fn has_image_ext(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn ratio_ok(l: &Limits, size: u64, compressed: u64) -> bool {
    size <= l.ratio_floor || size / compressed.max(1) <= l.max_ratio
}

/// Names of the safe image entries (what to read later with [`read_entry`]),
/// plus notes about what was skipped. `Err` when the archive itself breaks a limit.
pub fn list_images(z: &mut ZipArchive<File>, l: &Limits) -> Result<(Vec<String>, Vec<String>), String> {
    if z.len() > l.max_entries {
        return Err(format!("the zip has {} entries; the limit is {}", z.len(), l.max_entries));
    }
    let (mut names, mut notes, mut declared_total) = (Vec::new(), Vec::new(), 0u64);
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|e| format!("entry {i}: {e}"))?;
        let Ok(name) = f.name().map(|n| n.into_owned()) else {
            notes.push(format!("entry {i}: skipped (unreadable name)"));
            continue;
        };
        if f.is_dir() || name.ends_with('/') || !has_image_ext(&name) {
            continue;
        }
        let mode = f.unix_mode().map_or(S_IFREG, |m| m & S_IFMT);
        if mode == S_IFLNK || (mode != S_IFREG && mode != 0) {
            notes.push(format!("{name}: skipped (a link or special file)"));
            continue;
        }
        if !safe_name(&name) {
            notes.push(format!("{name:?}: skipped (unsafe name)"));
            continue;
        }
        if name.split('/').any(|p| p.starts_with('.') || p == "__MACOSX") {
            continue; // resource forks and hidden files
        }
        if f.encrypted() {
            notes.push(format!("{name}: skipped (encrypted)"));
            continue;
        }
        if f.size() > l.max_entry_bytes || !ratio_ok(l, f.size(), f.compressed_size()) {
            return Err(format!(
                "{name}: declares {} bytes from {} compressed; over the size or compression-ratio limit",
                f.size(),
                f.compressed_size()
            ));
        }
        declared_total = declared_total.saturating_add(f.size());
        if declared_total > l.max_total_bytes {
            return Err(format!("the images declare more than {} bytes in total", l.max_total_bytes));
        }
        names.push(name);
        if names.len() > l.max_images {
            return Err(format!("the zip lists more than {} images", l.max_images));
        }
    }
    Ok((names, notes))
}

/// Read one entry, counting the bytes really produced against `budget`
/// (the archive's remaining total allowance), whatever the header said.
pub fn read_entry(z: &mut ZipArchive<File>, name: &str, l: &Limits, budget: &mut u64) -> Result<Vec<u8>, String> {
    if !safe_name(name) {
        return Err(format!("{name:?}: unsafe name"));
    }
    let entry = z.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let (declared, compressed) = (entry.size(), entry.compressed_size());
    if declared > l.max_entry_bytes || !ratio_ok(l, declared, compressed) {
        return Err(format!("{name}: over the size or compression-ratio limit"));
    }
    let cap = l.max_entry_bytes.min(*budget);
    let mut bytes = Vec::new();
    entry.take(cap + 1).read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
    let got = bytes.len() as u64;
    if got > cap || got > declared {
        return Err(format!("{name}: more data than its header declares, or over the limits"));
    }
    if !ratio_ok(l, got, compressed) {
        return Err(format!("{name}: over the compression-ratio limit"));
    }
    *budget -= got;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn archive(dir: &std::path::Path, build: impl FnOnce(&mut zip::ZipWriter<File>)) -> ZipArchive<File> {
        let path = dir.join("t.zip");
        let mut w = zip::ZipWriter::new(File::create(&path).unwrap());
        build(&mut w);
        w.finish().unwrap();
        ZipArchive::new(File::open(path).unwrap()).unwrap()
    }

    #[test]
    fn names() {
        for bad in ["../a.png", "a/../../b.png", "/etc/a.png", "C:/a.png", "a\\b.png", ""] {
            assert!(!safe_name(bad), "{bad}");
        }
        assert!(safe_name("scans/p1.png") && safe_name("a..b.png"));
    }

    #[test]
    fn traversal_absolute_and_symlink_entries_are_skipped() {
        let d = tempfile::tempdir().unwrap();
        let mut z = archive(d.path(), |w| {
            let o = SimpleFileOptions::default();
            for n in ["ok/p1.png", "../evil.png", "/abs.png", "a/../../b.png", "C:/drive.png"] {
                w.start_file(n, o).unwrap();
                w.write_all(b"x").unwrap();
            }
            w.add_symlink("link.png", "/etc/hostname", o).unwrap();
        });
        let (names, notes) = list_images(&mut z, &Limits::default()).unwrap();
        assert_eq!(names, ["ok/p1.png"]);
        assert!(notes.iter().any(|n| n.starts_with("link.png")), "{notes:?}");
        assert!(notes.len() >= 4, "{notes:?}");
    }

    #[test]
    fn too_many_entries_and_images_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let mut z = archive(d.path(), |w| {
            for i in 0..12 {
                w.start_file(format!("{i}.png"), SimpleFileOptions::default()).unwrap();
            }
        });
        let few = Limits { max_entries: 10, ..Limits::default() };
        assert!(list_images(&mut z, &few).unwrap_err().contains("12 entries"));
        let few = Limits { max_images: 5, ..Limits::default() };
        assert!(list_images(&mut z, &few).unwrap_err().contains("more than 5"));
    }

    #[test]
    fn high_ratio_oversize_and_total_are_stopped() {
        let d = tempfile::tempdir().unwrap();
        let mut z = archive(d.path(), |w| {
            let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            w.start_file("bomb.png", o).unwrap();
            w.write_all(&vec![0u8; 8 << 20]).unwrap();
        });
        let small = Limits { ratio_floor: 1024, ..Limits::default() };
        assert!(list_images(&mut z, &small).unwrap_err().contains("ratio"));
        let big = Limits { max_entry_bytes: 1 << 20, ratio_floor: u64::MAX, ..Limits::default() };
        assert!(list_images(&mut z, &big).is_err());
        let total = Limits { max_total_bytes: 1 << 20, ratio_floor: u64::MAX, ..Limits::default() };
        assert!(list_images(&mut z, &total).unwrap_err().contains("in total"));
        // Reading honours the same limits, and a spent budget.
        let mut budget = 1 << 20;
        let lax = Limits { ratio_floor: u64::MAX, ..Limits::default() };
        assert!(read_entry(&mut z, "bomb.png", &lax, &mut budget).is_err());
    }

    #[test]
    fn a_lying_header_cannot_deliver_more_than_it_declares() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("lie.zip");
        let mut w = zip::ZipWriter::new(File::create(&path).unwrap());
        w.start_file("big.png", SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        w.write_all(&vec![7u8; 4096]).unwrap();
        w.finish().unwrap();
        // Rewrite the uncompressed size in the central directory (offset 24 of its header) to 10.
        let mut raw = std::fs::read(&path).unwrap();
        let at = raw.windows(4).rposition(|x| x == [0x50, 0x4b, 0x01, 0x02]).unwrap();
        raw[at + 24..at + 28].copy_from_slice(&10u32.to_le_bytes());
        std::fs::write(&path, raw).unwrap();
        let Ok(mut z) = ZipArchive::new(File::open(&path).unwrap()) else { return }; // refused outright: fine
        let mut budget = 1 << 20;
        if let Ok(b) = read_entry(&mut z, "big.png", &Limits::default(), &mut budget) {
            assert!(b.len() <= 10, "{}", b.len());
        }
        assert!(budget >= (1 << 20) - 10);
    }
}

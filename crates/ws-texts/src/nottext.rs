//! Refuse input that is not text, before any parser reads it: a binary file given as a text is
//! almost always a mistake (a wrong file picked), and would otherwise import as lines of noise.
use crate::{Result, TextError};

/// Known binary formats, by their first bytes.
const MAGIC: [(&[u8], &str); 14] = [
    (b"\x89PNG", "a PNG image"),
    (b"\xff\xd8\xff", "a JPEG image"),
    (b"GIF8", "a GIF image"),
    (b"%PDF", "a PDF"),
    (b"PK\x03\x04", "a zip archive (or a .docx, .xlsx or .odt document)"),
    (b"\x1f\x8b", "a gzip file"),
    (b"\x7fELF", "a program"),
    (b"II*\0", "a TIFF image"),
    (b"MM\0*", "a TIFF image"),
    (b"\xd0\xcf\x11\xe0", "an old Office document"),
    (b"SQLite format 3", "a SQLite database"),
    (b"Rar!", "a RAR archive"),
    (b"7z\xbc\xaf", "a 7-Zip archive"),
    (b"BZh", "a bzip2 file"),
];
/// Invalid UTF-8 sequences tolerated: one per this many bytes (a stray Latin-1 character in a
/// long transcription is not a reason to refuse it).
const BYTES_PER_BAD_SEQUENCE: usize = 200;

fn refuse<T>(what: &str) -> Result<T> {
    Err(TextError::NotText(format!("this is not a text file: it looks like {what}")))
}

pub(crate) fn check(bytes: &[u8]) -> Result<()> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Some((_, what)) = MAGIC.iter().find(|(m, _)| bytes.starts_with(m)) {
        // "BZh" and "GIF8" are also plausible text openings; the rest of the head decides.
        let head = &bytes[..bytes.len().min(64)];
        if !(head.starts_with(b"BZh") || head.starts_with(b"GIF8")) || head.iter().any(|&b| b == 0 || b >= 0x80) {
            return refuse(what);
        }
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(TextError::NotText("this text is UTF-16: save it as UTF-8 and import it again".into()));
    }
    if bytes.contains(&0) {
        return refuse("a binary file (it contains NUL bytes)");
    }
    let lossy = String::from_utf8_lossy(bytes);
    let bad = lossy.chars().filter(|&c| c == '\u{FFFD}').count();
    if bad > 0 && bad * BYTES_PER_BAD_SEQUENCE > bytes.len() {
        return Err(TextError::NotText(format!("this is not UTF-8 text: {bad} invalid sequence(s) in {} bytes; save it as UTF-8 and import it again", bytes.len())));
    }
    let control = bytes.iter().filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0c)).count();
    if control * 50 > bytes.len().max(1) {
        return refuse("a binary file (many control characters)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn text_passes_in_any_script_and_with_a_stray_bad_byte() {
        assert!(check("fol. 1r\nsome text\n".as_bytes()).is_ok());
        assert!(check("Ὁ λόγος καὶ τὸ ῥῆμα\n".as_bytes()).is_ok());
        assert!(check(&[0xEF, 0xBB, 0xBF, b'a', b'\n']).is_ok());
        let mut long = "line of text\n".repeat(400).into_bytes();
        long.push(0xE9); // one Latin-1 byte in 5 kB
        assert!(check(&long).is_ok());
        assert!(check(b"").is_ok());
    }

    #[test]
    fn binary_is_refused_with_a_name_for_it() {
        for (bytes, word) in [
            (&b"\x89PNG\r\n\x1a\n\0\0"[..], "PNG"),
            (b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n", "PDF"),
            (b"PK\x03\x04\x14\0\0\0", "zip"),
            (b"\xff\xd8\xff\xe0\0\x10JFIF", "JPEG"),
            (b"abc\0def\n", "NUL"),
            (b"\xff\xfeh\0i\0", "UTF-16"),
        ] {
            let e = check(bytes).unwrap_err().to_string();
            assert!(e.contains(word), "{e}");
        }
        let junk: Vec<u8> = (0..2000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8 | 0x80).collect();
        assert!(check(&junk).is_err(), "mostly invalid UTF-8");
    }

    #[test]
    fn gif_and_bzh_as_plain_openings_are_not_binary() {
        assert!(check(b"GIF8 is a word here\n").is_ok());
        assert!(check(b"BZhao\n").is_ok());
    }
}

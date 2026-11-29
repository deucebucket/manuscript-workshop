//! Defensive font checks, shared by the server (`PUT /api/manuscripts/{m}/font`) and the native
//! app (File › Add a font, and every font it loads from the store).
//!
//! A font is a third-party file by nature, so nothing here trusts it: header lengths are checked
//! before anything is read, the table directory must lie inside the file with no overlapping or
//! duplicate tables, the table count and every size are capped, WOFF tables are unpacked into one
//! buffer whose size is fixed (and capped) before any byte is inflated, and the result must then
//! open in the same font parser egui uses (skrifa) with a character map, sane metrics and glyph
//! outlines that draw. A file that fails any check is refused with a reason; nothing panics.
//!
//! WOFF2 is checked at the header level only (its tables need a Brotli decoder and glyph
//! reconstruction): the browser's own font sanitiser checks the rest, and the native app does not
//! load WOFF2 at all.
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::collections::BTreeSet;

/// The largest unpacked font (sfnt) accepted, WOFF tables inflated.
pub const MAX_SFNT_BYTES: usize = 20 << 20;
/// The largest single table.
pub const MAX_TABLE_BYTES: usize = 16 << 20;
/// The most tables a font may have (real fonts have 10-40).
pub const MAX_TABLES: usize = 128;
/// Glyphs whose outlines are drawn as a check (every glyph the character map reaches, up to this).
const MAX_CHECKED_GLYPHS: usize = 70_000;
/// Path commands one glyph may produce before it is called damaged.
const MAX_GLYPH_COMMANDS: usize = 200_000;

const SFNT_TTF: u32 = 0x0001_0000;
const SFNT_TRUE: u32 = u32::from_be_bytes(*b"true");
const SFNT_OTTO: u32 = u32::from_be_bytes(*b"OTTO");

/// The font formats by their magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ttf,
    Otf,
    Woff,
    Woff2,
}

impl Kind {
    pub fn sniff(bytes: &[u8]) -> Option<Kind> {
        match bytes.get(..4)? {
            [0, 1, 0, 0] | b"true" => Some(Kind::Ttf),
            b"OTTO" => Some(Kind::Otf),
            b"wOFF" => Some(Kind::Woff),
            b"wOF2" => Some(Kind::Woff2),
            _ => None,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Ttf => "ttf",
            Kind::Otf => "otf",
            Kind::Woff => "woff",
            Kind::Woff2 => "woff2",
        }
    }
    pub fn media_type(self) -> &'static str {
        match self {
            Kind::Ttf => "font/ttf",
            Kind::Otf => "font/otf",
            Kind::Woff => "font/woff",
            Kind::Woff2 => "font/woff2",
        }
    }
}

/// A font that passed [`check`].
#[derive(Debug, Clone)]
pub struct Checked {
    pub kind: Kind,
    /// The plain TTF/OTF bytes, ready for a font engine (WOFF unpacked). `None` for WOFF2.
    pub sfnt: Option<Vec<u8>>,
    pub glyphs: u16,
    pub mapped_chars: usize,
}

fn be16(b: &[u8], at: usize) -> Result<u16, String> {
    at.checked_add(2).and_then(|end| b.get(at..end)).map(|x| u16::from_be_bytes([x[0], x[1]])).ok_or_else(|| "the file is truncated".into())
}
fn be32(b: &[u8], at: usize) -> Result<u32, String> {
    at.checked_add(4).and_then(|end| b.get(at..end)).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| "the file is truncated".into())
}
fn tag_name(tag: u32) -> String {
    tag.to_be_bytes().iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '?' }).collect()
}

/// Check a font file of any of the four formats; see the module docs for what is checked.
pub fn check(bytes: &[u8]) -> Result<Checked, String> {
    if bytes.len() > MAX_SFNT_BYTES {
        return Err(format!("the font is larger than {} MB", MAX_SFNT_BYTES >> 20));
    }
    let kind = Kind::sniff(bytes).ok_or("not a TTF, OTF, WOFF or WOFF2 font")?;
    match kind {
        Kind::Ttf | Kind::Otf => {
            let (glyphs, mapped_chars) = check_sfnt(bytes)?;
            Ok(Checked { kind, sfnt: Some(bytes.to_vec()), glyphs, mapped_chars })
        }
        Kind::Woff => {
            let sfnt = woff_to_sfnt(bytes)?;
            let (glyphs, mapped_chars) = check_sfnt(&sfnt)?;
            Ok(Checked { kind, sfnt: Some(sfnt), glyphs, mapped_chars })
        }
        Kind::Woff2 => {
            check_woff2_header(bytes)?;
            Ok(Checked { kind, sfnt: None, glyphs: 0, mapped_chars: 0 })
        }
    }
}

fn valid_flavor(v: u32) -> bool {
    matches!(v, SFNT_TTF | SFNT_TRUE | SFNT_OTTO)
}

/// Ranges `(start, len, tag)` must not overlap; zero-length ranges are ignored.
fn no_overlap(mut ranges: Vec<(usize, usize, u32)>) -> Result<(), String> {
    ranges.retain(|r| r.1 > 0);
    ranges.sort_unstable();
    for w in ranges.windows(2) {
        if w[0].0 + w[0].1 > w[1].0 {
            return Err(format!("tables {} and {} overlap", tag_name(w[0].2), tag_name(w[1].2)));
        }
    }
    Ok(())
}

/// The table directory of a plain TTF/OTF, checked: `(tag, offset, length)`.
fn sfnt_directory(b: &[u8]) -> Result<Vec<(u32, usize, usize)>, String> {
    if b.len() < 12 {
        return Err("the file is truncated (no font header)".into());
    }
    if !valid_flavor(be32(b, 0)?) {
        return Err("not a TrueType or OpenType font".into());
    }
    let n = be16(b, 4)? as usize;
    if n == 0 || n > MAX_TABLES {
        return Err(format!("bad table count {n} (1-{MAX_TABLES})"));
    }
    let dir_end = 12 + n * 16;
    if dir_end > b.len() {
        return Err("the file is truncated (table directory)".into());
    }
    let mut out = Vec::with_capacity(n);
    let mut tags = BTreeSet::new();
    for i in 0..n {
        let e = 12 + i * 16;
        let (tag, off, len) = (be32(b, e)?, be32(b, e + 8)? as usize, be32(b, e + 12)? as usize);
        if !tags.insert(tag) {
            return Err(format!("table {} appears twice", tag_name(tag)));
        }
        if len > MAX_TABLE_BYTES {
            return Err(format!("table {} is too large", tag_name(tag)));
        }
        if off < dir_end || off.checked_add(len).is_none_or(|end| end > b.len()) {
            return Err(format!("table {} lies outside the file", tag_name(tag)));
        }
        out.push((tag, off, len));
    }
    no_overlap(out.iter().map(|&(t, o, l)| (o, l, t)).collect())?;
    Ok(out)
}

struct CountingPen(usize);
impl OutlinePen for CountingPen {
    fn move_to(&mut self, _: f32, _: f32) {
        self.0 += 1;
    }
    fn line_to(&mut self, _: f32, _: f32) {
        self.0 += 1;
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 += 1;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 += 1;
    }
    fn close(&mut self) {
        self.0 += 1;
    }
}

/// Check a plain TTF/OTF: the directory, then the parse egui does, then metrics, character map
/// and outlines. Returns (glyph count, mapped characters).
pub fn check_sfnt(b: &[u8]) -> Result<(u16, usize), String> {
    let dir = sfnt_directory(b)?;
    let has = |t: &[u8; 4]| dir.iter().any(|d| d.0 == u32::from_be_bytes(*t));
    for t in [b"cmap", b"head", b"hhea", b"hmtx", b"maxp"] {
        if !has(t) {
            return Err(format!("the font has no {} table", tag_name(u32::from_be_bytes(*t))));
        }
    }
    let has_outlines = (has(b"glyf") && has(b"loca")) || has(b"CFF ") || has(b"CFF2");
    if !has_outlines {
        return Err("the font has no glyph outlines (glyf/loca or CFF)".into());
    }
    let font = FontRef::new(b).map_err(|e| format!("the font cannot be read: {e}"))?;
    let head = font.head().map_err(|e| format!("the head table cannot be read: {e}"))?;
    let upem = head.units_per_em();
    if !(16..=16384).contains(&upem) {
        return Err(format!("bad units per em {upem} (16-16384)"));
    }
    let glyphs = font.maxp().map_err(|e| format!("the maxp table cannot be read: {e}"))?.num_glyphs();
    if glyphs == 0 {
        return Err("the font has no glyphs".into());
    }
    font.hhea().map_err(|e| format!("the hhea table cannot be read: {e}"))?;
    font.hmtx().map_err(|e| format!("the hmtx table cannot be read: {e}"))?;
    let charmap = font.charmap();
    if !charmap.has_map() {
        return Err("the font has no usable character map (cmap)".into());
    }
    let mut targets = BTreeSet::new();
    let mut mapped = 0usize;
    for (_, gid) in charmap.mappings() {
        mapped += 1;
        if gid.to_u32() >= glyphs as u32 {
            return Err(format!("the character map points at glyph {} of {glyphs}", gid.to_u32()));
        }
        if targets.len() < MAX_CHECKED_GLYPHS {
            targets.insert(gid.to_u32());
        }
    }
    if mapped == 0 {
        return Err("the character map maps no characters".into());
    }
    // the parse egui runs when the font is installed (a failure there is a panic inside egui)
    let _ = font.metrics(Size::unscaled(), LocationRef::default());
    let outlines = font.outline_glyphs();
    for gid in targets {
        let gid = GlyphId::new(gid);
        let Some(g) = outlines.get(gid) else {
            return Err(format!("glyph {} has no outline", gid.to_u32()));
        };
        let mut pen = CountingPen(0);
        g.draw(DrawSettings::unhinted(Size::new(64.0), LocationRef::default()), &mut pen).map_err(|e| format!("glyph {} is damaged: {e}", gid.to_u32()))?;
        if pen.0 > MAX_GLYPH_COMMANDS {
            return Err(format!("glyph {} is unreasonably complex", gid.to_u32()));
        }
    }
    Ok((glyphs, mapped))
}

/// WOFF 1.0 to the plain sfnt (TTF/OTF) it wraps: each table inflated if compressed, the table
/// directory rebuilt with 4-byte aligned offsets. The output size is computed from the checked
/// directory and capped before anything is inflated; tables may not overlap or leave the file.
pub fn woff_to_sfnt(w: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read;
    if w.get(..4) != Some(b"wOFF") {
        return Err("not a WOFF file".into());
    }
    if w.len() < 44 {
        return Err("the file is truncated (no WOFF header)".into());
    }
    let flavor = be32(w, 4)?;
    if !valid_flavor(flavor) {
        return Err("the WOFF does not wrap a TrueType or OpenType font".into());
    }
    if be32(w, 8)? as usize != w.len() {
        return Err("the WOFF length field does not match the file".into());
    }
    let n = be16(w, 12)? as usize;
    if n == 0 || n > MAX_TABLES {
        return Err(format!("bad table count {n} (1-{MAX_TABLES})"));
    }
    if be16(w, 14)? != 0 {
        return Err("bad WOFF header (reserved field)".into());
    }
    if be32(w, 16)? as usize > MAX_SFNT_BYTES {
        return Err(format!("the unpacked font would be larger than {} MB", MAX_SFNT_BYTES >> 20));
    }
    let dir_end = 44 + n * 20;
    if dir_end > w.len() {
        return Err("the file is truncated (table directory)".into());
    }
    let mut tables = Vec::with_capacity(n);
    let mut tags = BTreeSet::new();
    let mut total = 12 + n * 16;
    for i in 0..n {
        let e = 44 + i * 20;
        let (tag, off, comp, orig, sum) = (be32(w, e)?, be32(w, e + 4)? as usize, be32(w, e + 8)? as usize, be32(w, e + 12)? as usize, be32(w, e + 16)?);
        if !tags.insert(tag) {
            return Err(format!("table {} appears twice", tag_name(tag)));
        }
        if orig > MAX_TABLE_BYTES {
            return Err(format!("table {} is too large", tag_name(tag)));
        }
        if comp > orig {
            return Err(format!("table {}: compressed size larger than the original", tag_name(tag)));
        }
        if off < dir_end || off.checked_add(comp).is_none_or(|end| end > w.len()) {
            return Err(format!("table {} lies outside the file", tag_name(tag)));
        }
        total += orig.div_ceil(4) * 4;
        if total > MAX_SFNT_BYTES {
            return Err(format!("the unpacked font would be larger than {} MB", MAX_SFNT_BYTES >> 20));
        }
        tables.push((tag, sum, off, comp, orig));
    }
    no_overlap(tables.iter().map(|&(t, _, o, c, _)| (o, c, t)).collect())?;
    // sfnt header and directory
    let mut pow = 1usize;
    let mut log = 0u16;
    while pow * 2 <= n {
        pow *= 2;
        log += 1;
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&((pow * 16) as u16).to_be_bytes());
    out.extend_from_slice(&log.to_be_bytes());
    out.extend_from_slice(&((n * 16 - pow * 16) as u16).to_be_bytes());
    let mut off = 12 + n * 16;
    for &(tag, sum, _, _, orig) in &tables {
        out.extend_from_slice(&tag.to_be_bytes());
        out.extend_from_slice(&sum.to_be_bytes());
        out.extend_from_slice(&(off as u32).to_be_bytes());
        out.extend_from_slice(&(orig as u32).to_be_bytes());
        off += orig.div_ceil(4) * 4;
    }
    // table data, inflated straight into the output (never more than `orig + 1` bytes per table)
    for &(tag, _, at, comp, orig) in &tables {
        let raw = &w[at..at + comp];
        let start = out.len();
        if comp < orig {
            flate2::read::ZlibDecoder::new(raw).take(orig as u64 + 1).read_to_end(&mut out).map_err(|e| format!("table {}: {e}", tag_name(tag)))?;
            if out.len() - start != orig {
                return Err(format!("table {}: unpacked size does not match", tag_name(tag)));
            }
        } else {
            out.extend_from_slice(raw);
        }
        out.resize(start + orig.div_ceil(4) * 4, 0);
    }
    debug_assert_eq!(out.len(), total);
    Ok(out)
}

/// The WOFF2 header: lengths that agree with the file, a sane table count and a capped unpacked
/// size. The tables themselves are not decoded here.
pub fn check_woff2_header(w: &[u8]) -> Result<(), String> {
    if w.get(..4) != Some(b"wOF2") {
        return Err("not a WOFF2 file".into());
    }
    if w.len() < 48 {
        return Err("the file is truncated (no WOFF2 header)".into());
    }
    if !valid_flavor(be32(w, 4)?) {
        return Err("the WOFF2 does not wrap a TrueType or OpenType font".into());
    }
    if be32(w, 8)? as usize != w.len() {
        return Err("the WOFF2 length field does not match the file".into());
    }
    let n = be16(w, 12)? as usize;
    if n == 0 || n > MAX_TABLES {
        return Err(format!("bad table count {n} (1-{MAX_TABLES})"));
    }
    if be16(w, 14)? != 0 {
        return Err("bad WOFF2 header (reserved field)".into());
    }
    let total = be32(w, 16)? as usize;
    if total > MAX_SFNT_BYTES || total < 12 + n * 16 {
        return Err("bad WOFF2 header (unpacked size)".into());
    }
    if be32(w, 20)? as usize > w.len() {
        return Err("bad WOFF2 header (compressed size)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generated test font (see `crates/ws-native/tests/fixtures/make_liga_font.py`).
    const FONT: &[u8] = include_bytes!("../../ws-native/tests/fixtures/liga-test.ttf");

    /// A WOFF of the given tables: `(tag, raw, compress)`.
    pub(crate) fn woff(tables: &[([u8; 4], Vec<u8>, bool)], flavor: u32) -> Vec<u8> {
        use std::io::Write;
        let n = tables.len();
        let mut dir = Vec::new();
        let mut data = Vec::new();
        let mut off = 44 + n * 20;
        for (tag, raw, compress) in tables {
            // as the format asks: compressed only when that is smaller
            let stored = if *compress {
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(raw).unwrap();
                let z = e.finish().unwrap();
                if z.len() < raw.len() { z } else { raw.clone() }
            } else {
                raw.clone()
            };
            dir.extend_from_slice(tag);
            dir.extend_from_slice(&(off as u32).to_be_bytes());
            dir.extend_from_slice(&(stored.len() as u32).to_be_bytes());
            dir.extend_from_slice(&(raw.len() as u32).to_be_bytes());
            dir.extend_from_slice(&0u32.to_be_bytes());
            off += stored.len();
            data.extend(stored);
        }
        let total = (44 + n * 20 + data.len()) as u32;
        let mut w = b"wOFF".to_vec();
        w.extend_from_slice(&flavor.to_be_bytes());
        w.extend_from_slice(&total.to_be_bytes());
        w.extend_from_slice(&(n as u16).to_be_bytes());
        w.extend_from_slice(&[0u8; 30]);
        w.extend(dir);
        w.extend(data);
        w
    }

    /// The tables of a plain sfnt.
    fn tables_of(s: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        sfnt_directory(s).unwrap().into_iter().map(|(t, o, l)| (t.to_be_bytes(), s[o..o + l].to_vec())).collect()
    }

    #[test]
    fn the_test_font_passes_as_ttf_and_as_woff() {
        let c = check(FONT).unwrap();
        assert_eq!((c.kind, c.sfnt.as_deref() == Some(FONT)), (Kind::Ttf, true));
        assert!(c.glyphs >= 3 && c.mapped_chars >= 2, "{c:?}");
        let w = woff(&tables_of(FONT).into_iter().map(|(t, d)| (t, d, true)).collect::<Vec<_>>(), SFNT_TTF);
        let c = check(&w).unwrap();
        assert_eq!(c.kind, Kind::Woff);
        // the unpacked font has the same tables, 4-byte aligned
        let s = c.sfnt.unwrap();
        for (t, o, _) in sfnt_directory(&s).unwrap() {
            assert_eq!(o % 4, 0, "{}", tag_name(t));
        }
        assert_eq!(tables_of(&s), tables_of(FONT));
    }

    #[test]
    fn truncated_files_are_refused_for_every_magic() {
        for magic in [&[0u8, 1, 0, 0][..], b"true", b"OTTO", b"wOFF", b"wOF2"] {
            for len in 0..=16 {
                let mut b = magic.to_vec();
                b.resize(len.max(4), 0);
                b.truncate(len);
                assert!(check(&b).is_err(), "{magic:?} truncated to {len}");
            }
        }
        // every prefix of a real font
        for len in 0..FONT.len() {
            assert!(check(&FONT[..len]).is_err(), "prefix of {len} bytes");
        }
    }

    #[test]
    fn a_woff_bomb_is_refused_before_inflating() {
        // the audit's file: 512 directory entries sharing one 16 kB zlib stream of 16 MiB
        use std::io::Write;
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(&vec![0u8; 16 << 20]).unwrap();
        let z = e.finish().unwrap();
        let build = |n: usize| {
            let mut w = b"wOFF".to_vec();
            w.extend_from_slice(&SFNT_TTF.to_be_bytes());
            let len = 44 + n * 20 + z.len();
            w.extend_from_slice(&(len as u32).to_be_bytes());
            w.extend_from_slice(&(n as u16).to_be_bytes());
            w.extend_from_slice(&[0u8; 30]);
            for i in 0..n {
                w.extend_from_slice(&(i as u32).to_be_bytes());
                w.extend_from_slice(&((44 + n * 20) as u32).to_be_bytes());
                w.extend_from_slice(&(z.len() as u32).to_be_bytes());
                w.extend_from_slice(&((16u32) << 20).to_be_bytes());
                w.extend_from_slice(&0u32.to_be_bytes());
            }
            w.extend_from_slice(&z);
            w
        };
        let e512 = check(&build(512)).unwrap_err();
        assert!(e512.contains("table count"), "{e512}");
        let e2 = check(&build(2)).unwrap_err();
        assert!(e2.contains("larger than") || e2.contains("overlap"), "{e2}");
        // one table of 16 MiB of zeros is within the caps but is not a font
        assert!(check(&build(1)).is_err());
    }

    #[test]
    fn overlapping_oversized_and_outside_tables_are_refused() {
        let dir_entry = |s: &mut Vec<u8>, i: usize, off: u32, len: u32| {
            let e = 12 + i * 16;
            s[e + 8..e + 12].copy_from_slice(&off.to_be_bytes());
            s[e + 12..e + 16].copy_from_slice(&len.to_be_bytes());
        };
        let dir = sfnt_directory(FONT).unwrap();
        // overlap: table 1 starts inside table 0
        let mut s = FONT.to_vec();
        dir_entry(&mut s, 1, dir[0].1 as u32 + 1, 4);
        assert!(check(&s).unwrap_err().contains("overlap"));
        // past the end
        let mut s = FONT.to_vec();
        dir_entry(&mut s, 2, FONT.len() as u32 - 2, 64);
        assert!(check(&s).unwrap_err().contains("outside"));
        // offset + length overflows
        let mut s = FONT.to_vec();
        dir_entry(&mut s, 2, u32::MAX, u32::MAX);
        assert!(check(&s).is_err());
        // into the directory itself
        let mut s = FONT.to_vec();
        dir_entry(&mut s, 0, 4, 8);
        assert!(check(&s).is_err());
        // table count over the cap
        let mut s = FONT.to_vec();
        s[4..6].copy_from_slice(&((MAX_TABLES + 1) as u16).to_be_bytes());
        assert!(check(&s).is_err());
        // a duplicate tag
        let mut s = FONT.to_vec();
        let t0 = s[12..16].to_vec();
        s[28..32].copy_from_slice(&t0);
        assert!(check(&s).is_err());
        // units per em 0 (the audit's 976 MB case)
        let mut s = FONT.to_vec();
        let head = dir.iter().find(|d| d.0 == u32::from_be_bytes(*b"head")).unwrap().1;
        s[head + 18..head + 20].copy_from_slice(&0u16.to_be_bytes());
        assert!(check(&s).unwrap_err().contains("units per em"));
        // a WOFF table pointing outside, overlapping, or growing past the cap
        let t = tables_of(FONT);
        let mut w = woff(&t.iter().map(|(a, b)| (*a, b.clone(), false)).collect::<Vec<_>>(), SFNT_TTF);
        let end = w.len() as u32;
        w[44 + 4..44 + 8].copy_from_slice(&end.to_be_bytes());
        assert!(check(&w).is_err());
        let mut w = woff(&t.iter().map(|(a, b)| (*a, b.clone(), false)).collect::<Vec<_>>(), SFNT_TTF);
        let off0 = w[44 + 4..44 + 8].to_vec();
        w[64 + 4..64 + 8].copy_from_slice(&off0);
        assert!(check(&w).unwrap_err().contains("overlap"));
        let mut w = woff(&t.iter().map(|(a, b)| (*a, b.clone(), false)).collect::<Vec<_>>(), SFNT_TTF);
        w[44 + 12..44 + 16].copy_from_slice(&((MAX_TABLE_BYTES + 1) as u32).to_be_bytes());
        assert!(check(&w).is_err());
        // a WOFF whose length field lies
        let mut w = woff(&t.iter().map(|(a, b)| (*a, b.clone(), true)).collect::<Vec<_>>(), SFNT_TTF);
        w.push(0);
        assert!(check(&w).is_err());
    }

    /// A small xorshift, so the "fuzz" runs are the same every time.
    fn rng(seed: u64) -> impl FnMut() -> u64 {
        let mut x = seed | 1;
        move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        }
    }

    #[test]
    fn random_and_mutated_files_never_panic() {
        let mut r = rng(0x5eed);
        // random bytes behind each magic
        for magic in [&[0u8, 1, 0, 0][..], b"true", b"OTTO", b"wOFF", b"wOF2"] {
            for _ in 0..200 {
                let len = (r() % 2048) as usize;
                let mut b = magic.to_vec();
                b.extend((0..len).map(|_| r() as u8));
                let _ = check(&b);
            }
        }
        // the real font (and its WOFF) with random bytes overwritten: may pass or fail, never panic
        let w = woff(&tables_of(FONT).into_iter().map(|(t, d)| (t, d, true)).collect::<Vec<_>>(), SFNT_TTF);
        for base in [FONT.to_vec(), w] {
            for _ in 0..3000 {
                let mut b = base.clone();
                for _ in 0..1 + r() % 8 {
                    let i = (r() as usize) % b.len();
                    b[i] = r() as u8;
                }
                if let Ok(c) = check(&b) {
                    // what passes must also open in egui's parser path
                    let s = c.sfnt.unwrap();
                    assert!(FontRef::new(&s).is_ok());
                }
            }
        }
    }
}

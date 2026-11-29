//! Manuscript fonts in the native app: the font pack of each manuscript (see
//! `ws_api::fontpack`), loaded into egui as one font family per font, with the app's own fonts
//! as fallback so digits and punctuation the pack lacks still draw. TTF and OTF load as they are,
//! WOFF is unpacked here; WOFF2 is listed but needs converting to TTF first (the browser UI reads
//! all four).
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use ws_api::fontpack::{self, FontEntry};
use ws_core::Author;
use ws_store::Store;

/// A font's state in egui.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// Registered; usable from the next frame on.
    Family(String),
    Failed(String),
}

pub struct FontPacks {
    store: Store,
    library_dir: PathBuf,
    author: Author,
    /// The fonts of the manuscript last asked for.
    list: Option<(String, Result<Vec<FontEntry>, String>)>,
    loaded: HashMap<(String, String), Loaded>,
    /// The font chosen per manuscript (variant), when not the default.
    pub choice: HashMap<String, String>,
    picking: Option<(String, Receiver<Option<PathBuf>>)>,
    /// The last add's outcome, for the panel.
    pub message: Option<Result<String, String>>,
}

impl FontPacks {
    pub fn new(store: Store, library_dir: PathBuf, author: Author) -> FontPacks {
        FontPacks { store, library_dir, author, list: None, loaded: HashMap::new(), choice: HashMap::new(), picking: None, message: None }
    }

    /// The fonts of `m` (read once; [`FontPacks::refresh`] reads again).
    pub fn fonts(&mut self, m: &str) -> &[FontEntry] {
        if self.list.as_ref().is_none_or(|(x, _)| x != m) {
            self.list = Some((m.to_string(), fontpack::list(&self.store, m)));
        }
        match &self.list {
            Some((_, Ok(v))) => v,
            _ => &[],
        }
    }

    pub fn refresh(&mut self) {
        self.list = None;
    }

    /// The scribe fonts (alphabet fonts, variants `alpha_*`, belong to their alphabet layer).
    pub fn text_fonts(&mut self, m: &str) -> Vec<FontEntry> {
        self.fonts(m).iter().filter(|f| !f.variant.starts_with(crate::textpane::ALPHA_PREFIX)).cloned().collect()
    }

    /// The font to draw text of `m` with: the chosen one, else the default, else the first.
    pub fn current(&mut self, m: &str) -> Option<FontEntry> {
        let fonts = self.text_fonts(m);
        let chosen = self.choice.get(m).cloned();
        fonts.iter().find(|f| Some(&f.variant) == chosen.as_ref()).or_else(|| fonts.iter().find(|f| f.variant == "default")).or(fonts.first()).cloned()
    }

    /// The font of an alphabet layer (`alpha_<id>` has the variant of the same name).
    pub fn alphabet_font(&mut self, m: &str, layer: &str) -> Option<FontEntry> {
        self.fonts(m).iter().find(|f| f.variant == layer).cloned()
    }

    /// The egui family of a font, registering it on first use. `None` until it is usable.
    pub fn family(&mut self, ctx: &egui::Context, m: &str, f: &FontEntry) -> Option<egui::FontFamily> {
        let key = (m.to_string(), f.variant.clone());
        if !self.loaded.contains_key(&key) {
            let r = self.register(ctx, m, f);
            if let Loaded::Failed(e) = &r {
                crate::applog::warn(format!("font {} of {m}: {e}", f.name()));
            }
            self.loaded.insert(key.clone(), r);
        }
        match self.loaded.get(&key) {
            Some(Loaded::Family(name)) => {
                let fam = egui::FontFamily::Name(name.as_str().into());
                // fonts set this frame are in use from the next one
                ctx.fonts(|x| x.definitions().families.contains_key(&fam)).then_some(fam)
            }
            _ => None,
        }
    }

    /// Why a font did not load, if it did not.
    pub fn problem(&self, m: &str, f: &FontEntry) -> Option<String> {
        match self.loaded.get(&(m.to_string(), f.variant.clone())) {
            Some(Loaded::Failed(e)) => Some(e.clone()),
            _ => None,
        }
    }

    fn register(&self, ctx: &egui::Context, m: &str, f: &FontEntry) -> Loaded {
        let bytes = match std::fs::read(f.path(&self.library_dir, m)) {
            Ok(b) => b,
            Err(e) => return Loaded::Failed(format!("cannot read the font file: {e}")),
        };
        let sfnt = match fontpack::sniff(&bytes) {
            Some(("ttf" | "otf", _)) => bytes,
            Some(("woff", _)) => match woff_to_sfnt(&bytes) {
                Ok(b) => b,
                Err(e) => return Loaded::Failed(format!("WOFF: {e}")),
            },
            Some(("woff2", _)) => return Loaded::Failed("WOFF2 fonts show in the browser UI; for this app, add the font as TTF or OTF".into()),
            _ => return Loaded::Failed("not a font file".into()),
        };
        let name = format!("ms-font:{m}:{}:{}", f.variant, &f.sha256.get(..12).unwrap_or(""));
        install(ctx, &name, sfnt);
        Loaded::Family(name)
    }

    /// Ask for a font file for `m` (a file dialog off the UI thread).
    pub fn pick(&mut self, m: &str) {
        if self.picking.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let p = rfd::FileDialog::new().set_title("Choose a font for this manuscript (TTF, OTF, WOFF or WOFF2)").add_filter("Fonts", &["ttf", "otf", "woff", "woff2"]).pick_file();
            let _ = tx.send(p);
        });
        self.picking = Some((m.to_string(), rx));
    }

    /// Take a picked file and add it. Returns true when the fonts changed.
    pub fn poll(&mut self) -> bool {
        let Some((m, rx)) = &self.picking else { return false };
        let Ok(path) = rx.try_recv() else { return false };
        let m = m.clone();
        self.picking = None;
        match path {
            Some(p) => {
                let r = self.add_file(&m, &p);
                self.message = Some(r);
                true
            }
            None => false,
        }
    }

    /// Add the font at `path` to `m`: the default when it has none, else a variant named after the
    /// file.
    pub fn add_file(&mut self, m: &str, path: &std::path::Path) -> Result<String, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("font");
        let has_default = self.fonts(m).iter().any(|f| f.variant == "default");
        let variant = if has_default { variant_name(stem) } else { "default".into() };
        let e = fontpack::save(&self.store, &self.library_dir, m, &variant, Some(stem), &bytes, &self.author)?;
        self.refresh();
        self.loaded.retain(|k, _| !(k.0 == m && k.1 == variant));
        crate::applog::info(format!("font {} added to {m} as {}", e.name(), e.variant));
        Ok(format!("Added {} ({})", e.name(), if e.variant == "default" { "the default font".to_string() } else { format!("variant {}", e.variant) }))
    }
}

/// Add a font (TTF/OTF bytes) to egui as the family `name`, with the app's fonts as fallback.
/// Text in it is shaped by egui (harfrust): the font's ligatures and contextual forms (`liga`,
/// `rlig`, `calt`, kerning) apply, as in the browser. Usable from the next pass.
pub fn install(ctx: &egui::Context, name: &str, sfnt: Vec<u8>) -> egui::FontFamily {
    let mut defs = ctx.fonts(|x| x.definitions().clone());
    defs.font_data.insert(name.to_string(), std::sync::Arc::new(egui::FontData::from_owned(sfnt)));
    let mut chain = vec![name.to_string()];
    chain.extend(defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
    let fam = egui::FontFamily::Name(name.into());
    defs.families.insert(fam.clone(), chain);
    ctx.set_fonts(defs);
    fam
}

/// A variant name from a file name: letters, digits, `_` and `-`, at most 40.
pub fn variant_name(stem: &str) -> String {
    let s: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() || s == "default" { "font".into() } else { s }
}

fn be16(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2).map(|x| u16::from_be_bytes([x[0], x[1]])).ok_or_else(|| "truncated".into())
}
fn be32(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| "truncated".into())
}

/// WOFF 1.0 to the plain sfnt (TTF/OTF) it wraps: each table inflated if compressed, the table
/// directory rebuilt with 4-byte aligned offsets.
pub fn woff_to_sfnt(w: &[u8]) -> Result<Vec<u8>, String> {
    if w.get(..4) != Some(b"wOFF") {
        return Err("not a WOFF file".into());
    }
    let flavor = be32(w, 4)?;
    let n = be16(w, 12)? as usize;
    if n == 0 || n > 512 {
        return Err("bad table count".into());
    }
    let mut tables = Vec::with_capacity(n);
    for i in 0..n {
        let e = 44 + i * 20;
        let (tag, off, comp, orig, sum) = (be32(w, e)?, be32(w, e + 4)? as usize, be32(w, e + 8)? as usize, be32(w, e + 12)? as usize, be32(w, e + 16)?);
        if orig > fontpack::MAX_FONT_BYTES * 4 {
            return Err("table too large".into());
        }
        let raw = w.get(off..off + comp).ok_or("table outside the file")?;
        let data = if comp < orig {
            use std::io::Read;
            let mut out = Vec::with_capacity(orig);
            flate2::read::ZlibDecoder::new(raw).take(orig as u64 + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
            if out.len() != orig {
                return Err("table size mismatch".into());
            }
            out
        } else {
            raw.to_vec()
        };
        tables.push((tag, sum, data));
    }
    // sfnt header
    let mut pow = 1usize;
    let mut log = 0u16;
    while pow * 2 <= n {
        pow *= 2;
        log += 1;
    }
    let mut out = Vec::new();
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&((pow * 16) as u16).to_be_bytes());
    out.extend_from_slice(&log.to_be_bytes());
    out.extend_from_slice(&((n * 16 - pow * 16) as u16).to_be_bytes());
    let mut off = 12 + n * 16;
    let mut dir = Vec::new();
    let mut body = Vec::new();
    for (tag, sum, data) in &tables {
        dir.extend_from_slice(&tag.to_be_bytes());
        dir.extend_from_slice(&sum.to_be_bytes());
        dir.extend_from_slice(&(off as u32).to_be_bytes());
        dir.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        let pad = (4 - data.len() % 4) % 4;
        body.extend(std::iter::repeat_n(0u8, pad));
        off += data.len() + pad;
    }
    out.extend(dir);
    out.extend(body);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WOFF of two tables, one stored and one compressed.
    fn woff(tables: &[(&[u8; 4], &[u8], bool)]) -> Vec<u8> {
        use std::io::Write;
        let n = tables.len();
        let mut dir = Vec::new();
        let mut data = Vec::new();
        let mut off = 44 + n * 20;
        for (tag, raw, compress) in tables {
            let stored = if *compress {
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(raw).unwrap();
                e.finish().unwrap()
            } else {
                raw.to_vec()
            };
            dir.extend_from_slice(*tag);
            dir.extend_from_slice(&(off as u32).to_be_bytes());
            dir.extend_from_slice(&(stored.len() as u32).to_be_bytes());
            dir.extend_from_slice(&(raw.len() as u32).to_be_bytes());
            dir.extend_from_slice(&0u32.to_be_bytes());
            off += stored.len();
            data.extend(stored);
        }
        let mut w = b"wOFF".to_vec();
        w.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        w.extend_from_slice(&0u32.to_be_bytes()); // length (unchecked)
        w.extend_from_slice(&(n as u16).to_be_bytes());
        w.extend_from_slice(&[0u8; 30]);
        assert_eq!(w.len(), 44);
        w.extend(dir);
        w.extend(data);
        w
    }

    #[test]
    fn woff_unpacks_to_an_aligned_sfnt() {
        let big = vec![b'a'; 300];
        let w = woff(&[(b"cmap", b"abc", false), (b"glyf", &big, true)]);
        let s = woff_to_sfnt(&w).unwrap();
        assert_eq!(&s[..4], &[0, 1, 0, 0]);
        assert_eq!(be16(&s, 4).unwrap(), 2);
        let off0 = be32(&s, 12 + 8).unwrap() as usize;
        let off1 = be32(&s, 12 + 16 + 8).unwrap() as usize;
        assert_eq!(&s[off0..off0 + 3], b"abc");
        assert_eq!(off1 % 4, 0, "tables are 4-byte aligned");
        assert_eq!(&s[off1..off1 + 300], &big[..]);
        assert!(woff_to_sfnt(b"wOFFxxxx").is_err());
        assert!(woff_to_sfnt(b"OTTO").is_err());
    }

    /// The fixture font (generated, see `tests/fixtures/make_liga_font.py`) has `c`, `h` (300 units
    /// each) and a `liga` rule c h -> c_h (900 units).
    const LIGA_FONT: &[u8] = include_bytes!("../tests/fixtures/liga-test.ttf");

    #[test]
    fn manuscript_fonts_are_shaped_with_their_ligatures() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let fam = install(&ctx, "liga-test", LIGA_FONT.to_vec());
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let width = |text: &str| ctx.fonts_mut(|f| f.layout_no_wrap(text.into(), egui::FontId::new(100.0, fam.clone()), egui::Color32::WHITE)).size().x;
        let (ch, c, h) = (width("ch"), width("c"), width("h"));
        assert!((c - 30.0).abs() < 1.0 && (h - 30.0).abs() < 1.0, "c {c} h {h}");
        assert!((ch - 90.0).abs() < 1.0, "\"ch\" is the 900-unit ligature, not c + h (60): {ch}");
        assert!((width("c h") - (30.0 + 25.0 + 30.0)).abs() < 1.0, "a space breaks the ligature");
        // egui keeps one entry per character for cursors; the ligature's ink is all on the first
        let g = ctx.fonts_mut(|f| f.layout_no_wrap("ch".into(), egui::FontId::new(100.0, fam.clone()), egui::Color32::WHITE));
        let widths: Vec<f32> = g.rows[0].glyphs.iter().map(|x| x.advance_width).collect();
        assert!((widths[0] - 90.0).abs() < 1.0 && widths.iter().skip(1).all(|w| w.abs() < 1.0), "{widths:?}");
    }

    #[test]
    fn variant_names_are_plain() {
        assert_eq!(variant_name("My Font (v2)"), "My-Font--v2");
        assert_eq!(variant_name("???"), "font");
        assert_eq!(variant_name("default"), "font");
        assert_eq!(variant_name(&"x".repeat(80)).len(), 40);
    }
}

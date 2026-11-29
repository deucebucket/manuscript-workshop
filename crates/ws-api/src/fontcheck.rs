//! Defensive font checks. Only the font-check worker runs them (see [`crate::fontguard`]): the
//! server, the CLI and the native app hand a font to a separate process with hard memory, CPU and
//! wall-clock limits and read back a verdict, so a font that defeats these checks still cannot
//! take the app down. Nothing outside the worker parses an unchecked font.
//!
//! A font is a third-party file by nature, so nothing here trusts it, and every check is bounded:
//!
//! * structure: header lengths checked before anything is read, the table directory inside the
//!   file with no overlapping or duplicate tables, the table count and every size capped, WOFF
//!   unpacked into one buffer whose size is fixed (and capped) before any byte is inflated;
//! * the parse egui runs (skrifa): a character map, sane units per em and vertical metrics;
//! * composite glyphs walked before any outline is drawn: nesting depth, components per glyph
//!   and the points of a glyph with every component expanded are capped, cycles refused;
//! * `GSUB`/`GPOS`: the lookup, subtable and feature counts capped, then a shaping trial
//!   (harfrust, as egui shapes) over the mapped characters;
//! * every glyph id, not only those the character map reaches (`GSUB` outputs included): drawn
//!   with a pen that stops the draw as soon as the glyph or the whole font passes its command
//!   budget, its box limited to [`MAX_EXTENT_EM`] em from the origin and its advance to
//!   [`MAX_ADVANCE_EM`] em, then rasterised the way egui rasterises (vello_cpu) at a text size,
//!   and the largest glyph once at the largest size the native app allows ([`MAX_GLYPH_PX`]);
//! * a total time budget, tested while drawing.
//!
//! A file that fails any check is refused with a reason; nothing panics.
//!
//! WOFF2 is checked at the header level only (its tables need a Brotli decoder and glyph
//! reconstruction): the browser's own font sanitiser checks the rest, and the native app does not
//! load WOFF2 at all.
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlineGlyph, OutlinePen};
use skrifa::raw::tables::glyf::Glyph;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use vello_cpu::kurbo;

/// Bump when the rules change: verdicts cached under an older version are checked again.
pub const CHECK_VERSION: u32 = 3;
/// The largest unpacked font (sfnt) accepted, WOFF tables inflated.
pub const MAX_SFNT_BYTES: usize = 20 << 20;
/// The largest single table.
pub const MAX_TABLE_BYTES: usize = 16 << 20;
/// The most tables a font may have (real fonts have 10-40).
pub const MAX_TABLES: usize = 128;
/// Units per em accepted.
pub const UPEM_RANGE: std::ops::RangeInclusive<u16> = 16..=16384;
/// How far from its origin any point of a glyph outline may lie, in em (most fonts stay within 3;
/// long Arabic connecting glyphs reach about 12).
pub const MAX_EXTENT_EM: f32 = 16.0;
/// The largest advance width, in em (Arabic kashida glyphs reach about 10).
pub const MAX_ADVANCE_EM: f32 = 16.0;
/// The largest ascent, descent or line gap, in em.
const MAX_METRIC_EM: f32 = 4.0;
/// The largest glyph, in pixels across, the native app ever asks egui to rasterise: it caps the
/// text size of a manuscript font so that its largest glyph stays within this (see `ws-native`).
pub const MAX_GLYPH_PX: f32 = 1024.0;
/// Path commands one glyph may produce; the draw is stopped as soon as it passes this.
const MAX_GLYPH_COMMANDS: usize = 20_000;
/// Path commands of all glyphs together (each glyph is drawn twice).
const MAX_TOTAL_COMMANDS: usize = 8_000_000;
/// Points of one glyph with every component expanded (checked before drawing).
const MAX_GLYPH_POINTS: u64 = 20_000;
/// Components of one glyph, every level expanded.
const MAX_COMPONENTS: u64 = 1_024;
/// How deeply composite glyphs may nest (real fonts use 1-3).
const MAX_COMPONENT_DEPTH: u32 = 8;
/// `GSUB`/`GPOS` lookups, subtables and features.
const MAX_LOOKUPS: usize = 4_096;
const MAX_SUBTABLES: usize = 32_768;
const MAX_FEATURES: usize = 4_096;
/// The text size (pixels) every glyph is rasterised at as a trial.
const TRIAL_PX: f32 = 48.0;
/// Characters shaped as a trial, and how many per run.
const SHAPE_SAMPLE: usize = 4_096;
const SHAPE_RUN: usize = 24;
/// The total time a check may take inside the worker (the worker's own limits stop it anyway).
pub const DEFAULT_BUDGET: Duration = Duration::from_secs(4);

const SFNT_TTF: u32 = 0x0001_0000;
const SFNT_TRUE: u32 = u32::from_be_bytes(*b"true");
const SFNT_OTTO: u32 = u32::from_be_bytes(*b"OTTO");

/// The font formats by their magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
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

/// A font that passed the checks.
#[derive(Debug, Clone)]
pub struct Checked {
    pub kind: Kind,
    /// The plain TTF/OTF bytes, ready for a font engine (WOFF unpacked). `None` for WOFF2.
    pub sfnt: Option<Vec<u8>>,
    pub glyphs: u16,
    pub mapped_chars: usize,
    /// The widest or tallest glyph box, in em: the native app sizes text so that this stays
    /// within [`MAX_GLYPH_PX`].
    pub glyph_span_em: f32,
    /// Up to 4,096 mapped characters (filled inside the worker; empty after a verdict).
    pub sample: Vec<char>,
}

/// The time a check may still take.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    deadline: Instant,
}

impl Budget {
    pub fn new(d: Duration) -> Budget {
        Budget { deadline: Instant::now() + d }
    }
    pub fn over(&self) -> bool {
        Instant::now() > self.deadline
    }
    pub fn check(&self) -> Result<(), String> {
        if self.over() {
            Err("the font takes too long to check".into())
        } else {
            Ok(())
        }
    }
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

/// Check a font file of any of the four formats in this process; see the module docs for what
/// is checked. Only the font-check worker calls this (see [`crate::fontguard`]): a font that
/// defeats a check could still exhaust the process that runs it.
pub fn check_here(bytes: &[u8], budget: Budget) -> Result<Checked, String> {
    if bytes.len() > MAX_SFNT_BYTES {
        return Err(format!("the font is larger than {} MB", MAX_SFNT_BYTES >> 20));
    }
    let kind = Kind::sniff(bytes).ok_or("not a TTF, OTF, WOFF or WOFF2 font")?;
    let sfnt = match kind {
        Kind::Ttf | Kind::Otf => bytes.to_vec(),
        Kind::Woff => woff_to_sfnt(bytes)?,
        Kind::Woff2 => {
            check_woff2_header(bytes)?;
            return Ok(Checked { kind, sfnt: None, glyphs: 0, mapped_chars: 0, glyph_span_em: 0.0, sample: Vec::new() });
        }
    };
    let s = check_sfnt(&sfnt, budget)?;
    Ok(Checked { kind, sfnt: Some(sfnt), glyphs: s.glyphs, mapped_chars: s.mapped, glyph_span_em: s.span_em, sample: s.sample })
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

/// Why a draw was stopped from inside the pen (carried by an unwinding panic, caught right away).
#[derive(Debug)]
struct Abort(&'static str);

/// Keep the panics the pen uses to stop a draw out of stderr; every other panic reports as usual.
fn quiet_aborts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !info.payload().is::<Abort>() {
                prev(info)
            }
        }));
    });
}

/// A pen that counts commands and stops the draw the moment a budget runs out, tracks the
/// outline's box (control points included, as egui's rasteriser sizes it), and can record the
/// path for a trial rasterisation.
struct BudgetPen<'a> {
    commands: usize,
    total: &'a mut usize,
    budget: Budget,
    min: [f32; 2],
    max: [f32; 2],
    not_finite: bool,
    path: Option<&'a mut kurbo::BezPath>,
}

impl<'a> BudgetPen<'a> {
    fn new(total: &'a mut usize, budget: Budget, path: Option<&'a mut kurbo::BezPath>) -> Self {
        BudgetPen { commands: 0, total, budget, min: [f32::MAX; 2], max: [f32::MIN; 2], not_finite: false, path }
    }
    fn tick(&mut self) {
        self.commands += 1;
        *self.total += 1;
        if self.commands > MAX_GLYPH_COMMANDS {
            std::panic::panic_any(Abort("glyph"));
        }
        if *self.total > MAX_TOTAL_COMMANDS {
            std::panic::panic_any(Abort("total"));
        }
        if self.commands.is_multiple_of(1024) && self.budget.over() {
            std::panic::panic_any(Abort("time"));
        }
    }
    fn pt(&mut self, x: f32, y: f32) -> (f64, f64) {
        if x.is_finite() && y.is_finite() {
            self.min = [self.min[0].min(x), self.min[1].min(y)];
            self.max = [self.max[0].max(x), self.max[1].max(y)];
        } else {
            self.not_finite = true;
        }
        (x as f64, -y as f64)
    }
    /// The box `(min, max)`, or `None` for an empty outline.
    fn bounds(&self) -> Option<([f32; 2], [f32; 2])> {
        (self.min[0] <= self.max[0]).then_some((self.min, self.max))
    }
}

impl OutlinePen for BudgetPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.tick();
        let p = self.pt(x, y);
        if let Some(path) = self.path.as_deref_mut() {
            path.move_to(p);
        }
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.tick();
        let p = self.pt(x, y);
        if let Some(path) = self.path.as_deref_mut() {
            path.line_to(p);
        }
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.tick();
        let (c, p) = (self.pt(cx, cy), self.pt(x, y));
        if let Some(path) = self.path.as_deref_mut() {
            path.quad_to(c, p);
        }
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.tick();
        let (c0, c1, p) = (self.pt(cx0, cy0), self.pt(cx1, cy1), self.pt(x, y));
        if let Some(path) = self.path.as_deref_mut() {
            path.curve_to(c0, c1, p);
        }
    }
    fn close(&mut self) {
        self.tick();
        if let Some(path) = self.path.as_deref_mut() {
            path.close_path();
        }
    }
}

/// Draw glyph `gid` unhinted at `size` into `pen`; a pen that ran out of budget stops the draw.
fn draw(g: &OutlineGlyph, gid: u32, size: Size, pen: &mut BudgetPen) -> Result<(), String> {
    quiet_aborts();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.draw(DrawSettings::unhinted(size, LocationRef::default()), &mut *pen)));
    match r {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(format!("glyph {gid} is damaged: {e}")),
        Err(p) => Err(match p.downcast_ref::<Abort>() {
            Some(Abort("glyph")) => format!("glyph {gid} is unreasonably complex (over {MAX_GLYPH_COMMANDS} path commands)"),
            Some(Abort("total")) => format!("the glyphs are unreasonably complex together (over {MAX_TOTAL_COMMANDS} path commands)"),
            Some(_) => "the font takes too long to check".into(),
            None => format!("glyph {gid} cannot be drawn (the font parser failed)"),
        }),
    }
}

/// Composite glyphs (`glyf`), walked before any outline is drawn: depth, components and the
/// points of each glyph with every component expanded are capped; a cycle is refused. Linear in
/// the font: each glyph is measured once.
fn check_composites(font: &FontRef, glyphs: u16, budget: Budget) -> Result<(), String> {
    if font.table_data(Tag::new(b"glyf")).is_none() {
        return Ok(());
    }
    let glyf = font.glyf().map_err(|e| format!("the glyf table cannot be read: {e}"))?;
    let loca = font.loca(None).map_err(|e| format!("the loca table cannot be read: {e}"))?;
    #[derive(Clone, Copy)]
    enum Seen {
        No,
        Busy,
        /// (points, components, nesting depth below)
        Done(u64, u64, u32),
    }
    struct Walk<'a> {
        glyf: skrifa::raw::tables::glyf::Glyf<'a>,
        loca: skrifa::raw::tables::loca::Loca<'a>,
        seen: Vec<Seen>,
        budget: Budget,
    }
    fn visit(w: &mut Walk, g: u32, depth: u32) -> Result<(u64, u64, u32), String> {
        if depth > MAX_COMPONENT_DEPTH {
            return Err(format!("glyph {g}: composite glyphs nest more than {MAX_COMPONENT_DEPTH} deep"));
        }
        match w.seen[g as usize] {
            Seen::Done(_, _, d) if depth + d > MAX_COMPONENT_DEPTH => return Err(format!("glyph {g}: composite glyphs nest more than {MAX_COMPONENT_DEPTH} deep")),
            Seen::Done(p, c, d) => return Ok((p, c, d)),
            Seen::Busy => return Err(format!("glyph {g} contains itself as a component")),
            Seen::No => {}
        }
        w.seen[g as usize] = Seen::Busy;
        let r = match w.loca.get_glyf(GlyphId::new(g), &w.glyf) {
            Err(e) => return Err(format!("glyph {g} is damaged: {e}")),
            Ok(None) => (0, 0, 0),
            Ok(Some(Glyph::Simple(s))) => (s.num_points() as u64, 0, 0),
            Ok(Some(Glyph::Composite(c))) => {
                let (mut points, mut comps, mut d) = (0u64, 0u64, 0u32);
                for comp in c.components() {
                    let child = comp.glyph.to_u32();
                    if child as usize >= w.seen.len() {
                        return Err(format!("glyph {g} uses a missing glyph ({child}) as a component"));
                    }
                    let (p, cc, dd) = visit(w, child, depth + 1)?;
                    points = points.saturating_add(p);
                    comps = comps.saturating_add(cc).saturating_add(1);
                    d = d.max(dd + 1);
                    if comps > MAX_COMPONENTS {
                        return Err(format!("glyph {g} has more than {MAX_COMPONENTS} components"));
                    }
                    if points > MAX_GLYPH_POINTS {
                        return Err(format!("glyph {g} is unreasonably complex (over {MAX_GLYPH_POINTS} points)"));
                    }
                }
                (points, comps, d)
            }
        };
        if r.0 > MAX_GLYPH_POINTS {
            return Err(format!("glyph {g} is unreasonably complex (over {MAX_GLYPH_POINTS} points)"));
        }
        w.seen[g as usize] = Seen::Done(r.0, r.1, r.2);
        Ok(r)
    }
    let mut w = Walk { glyf, loca, seen: vec![Seen::No; glyphs as usize], budget };
    for g in 0..glyphs as u32 {
        if g.is_multiple_of(256) {
            w.budget.check()?;
        }
        visit(&mut w, g, 0)?;
    }
    Ok(())
}

/// `GSUB` or `GPOS`: lookup, subtable and feature counts within the caps.
fn check_layout(font: &FontRef, tag: &[u8; 4]) -> Result<(), String> {
    let Some(data) = font.table_data(Tag::new(tag)) else { return Ok(()) };
    let b = data.as_bytes();
    let name = tag_name(u32::from_be_bytes(*tag));
    let bad = |what: &str| format!("the {name} table is damaged ({what})");
    let features = be16(b, 6).map_err(|_| bad("header"))? as usize;
    if features != 0 && be16(b, features).map_err(|_| bad("feature list"))? as usize > MAX_FEATURES {
        return Err(format!("the {name} table has more than {MAX_FEATURES} features"));
    }
    let list = be16(b, 8).map_err(|_| bad("header"))? as usize;
    if list == 0 {
        return Ok(());
    }
    let n = be16(b, list).map_err(|_| bad("lookup list"))? as usize;
    if n > MAX_LOOKUPS {
        return Err(format!("the {name} table has more than {MAX_LOOKUPS} lookups"));
    }
    let mut subtables = 0usize;
    for i in 0..n {
        let off = be16(b, list + 2 + 2 * i).map_err(|_| bad("lookup list"))? as usize;
        subtables += be16(b, list + off + 4).map_err(|_| bad("lookup"))? as usize;
    }
    if subtables > MAX_SUBTABLES {
        return Err(format!("the {name} table has more than {MAX_SUBTABLES} subtables"));
    }
    Ok(())
}

/// Shape the sample the way egui does (harfrust), in short runs, within the time budget.
fn shape_trial(font: &FontRef, sample: &[char], budget: Budget) -> Result<(), String> {
    let data = harfrust::ShaperData::new(font);
    let shaper = data.shaper(font).build();
    let mut buf = harfrust::UnicodeBuffer::new();
    for run in sample.chunks(SHAPE_RUN) {
        budget.check()?;
        buf.push_str(&run.iter().collect::<String>());
        buf.guess_segment_properties();
        let out = shaper.shape(buf, &[]);
        if out.len() > 64 * run.len() + 64 {
            return Err("the font's substitutions multiply the text unreasonably".into());
        }
        buf = out.clear();
    }
    Ok(())
}

/// Rasterise a glyph path the way egui does (control box, then vello_cpu).
fn rasterise(path: &kurbo::BezPath, gid: u32, res: &mut vello_cpu::Resources) -> Result<(), String> {
    let b = path.control_box().expand();
    let (w, h) = (b.width(), b.height());
    if !(w.is_finite() && h.is_finite()) || w > (MAX_GLYPH_PX * 1.5) as f64 || h > (MAX_GLYPH_PX * 1.5) as f64 {
        return Err(format!("glyph {gid} is too large to draw"));
    }
    let (w, h) = (w as u16, h as u16);
    if w == 0 || h == 0 {
        return Ok(());
    }
    let mut ctx = vello_cpu::RenderContext::new(w, h);
    ctx.set_transform(kurbo::Affine::translate((-b.x0, -b.y0)));
    ctx.set_paint(vello_cpu::color::OpaqueColor::<vello_cpu::color::Srgb>::WHITE);
    ctx.fill_path(path);
    let mut dest = vello_cpu::Pixmap::new(w, h);
    ctx.render_to_pixmap(res, &mut dest);
    Ok(())
}

/// What [`check_sfnt`] learns about a font that passes.
#[derive(Debug, Clone)]
pub struct SfntFacts {
    pub glyphs: u16,
    pub mapped: usize,
    pub span_em: f32,
    pub sample: Vec<char>,
}

/// Check a plain TTF/OTF: the directory, the parse egui does, metrics, character map, composite
/// glyphs, layout tables, then every glyph drawn, measured and rasterised (see the module docs).
pub fn check_sfnt(b: &[u8], budget: Budget) -> Result<SfntFacts, String> {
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
    if !UPEM_RANGE.contains(&upem) {
        return Err(format!("bad units per em {upem} ({}-{})", UPEM_RANGE.start(), UPEM_RANGE.end()));
    }
    let em = upem as f32;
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
    let mut sample = Vec::new();
    let mut mapped = 0usize;
    for (c, gid) in charmap.mappings() {
        mapped += 1;
        if mapped.is_multiple_of(4096) {
            budget.check()?;
        }
        if gid.to_u32() >= glyphs as u32 {
            return Err(format!("the character map points at glyph {} of {glyphs}", gid.to_u32()));
        }
        targets.insert(gid.to_u32());
        if sample.len() < SHAPE_SAMPLE {
            if let Some(ch) = char::from_u32(c) {
                sample.push(ch);
            }
        }
    }
    if mapped == 0 {
        return Err("the character map maps no characters".into());
    }
    // the parse egui runs when the font is installed, and the line metrics it lays text out with
    let m = font.metrics(Size::unscaled(), LocationRef::default());
    for (what, v) in [("ascent", m.ascent), ("descent", m.descent), ("line gap", m.leading)] {
        if !v.is_finite() || v.abs() > MAX_METRIC_EM * em {
            return Err(format!("the font's {what} ({v} units) is more than {MAX_METRIC_EM} em"));
        }
    }
    // composites and layout tables before anything is drawn or shaped
    check_composites(&font, glyphs, budget)?;
    check_layout(&font, b"GSUB")?;
    check_layout(&font, b"GPOS")?;
    shape_trial(&font, &sample, budget)?;
    // every glyph: advance, outline drawn within budget, box, trial rasterisation
    let outlines = font.outline_glyphs();
    let advances = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let reach = MAX_EXTENT_EM * em;
    let mut total = 0usize;
    let mut res = vello_cpu::Resources::new();
    let mut biggest: Option<(u32, f32)> = None;
    for gid in 0..glyphs as u32 {
        if gid.is_multiple_of(64) {
            budget.check()?;
        }
        let id = GlyphId::new(gid);
        if let Some(a) = advances.advance_width(id) {
            if !a.is_finite() || a.abs() > MAX_ADVANCE_EM * em {
                return Err(format!("glyph {gid} advances {a} units, more than {MAX_ADVANCE_EM} em"));
            }
        }
        let Some(g) = outlines.get(id) else {
            if targets.contains(&gid) {
                return Err(format!("glyph {gid} has no outline"));
            }
            // egui draws nothing for a glyph without an outline
            continue;
        };
        let mut pen = BudgetPen::new(&mut total, budget, None);
        draw(&g, gid, Size::unscaled(), &mut pen)?;
        if pen.not_finite {
            return Err(format!("glyph {gid} has a point that is not a number"));
        }
        let Some((lo, hi)) = pen.bounds() else { continue };
        if lo[0] < -reach || lo[1] < -reach || hi[0] > reach || hi[1] > reach {
            let far = [-lo[0], -lo[1], hi[0], hi[1]].into_iter().fold(0f32, f32::max) / em;
            return Err(format!("glyph {gid} reaches {far:.1} em from its origin (the limit is {MAX_EXTENT_EM} em)"));
        }
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]) / em;
        if biggest.is_none_or(|(_, s)| span > s) {
            biggest = Some((gid, span));
        }
        let mut path = kurbo::BezPath::new();
        let mut pen = BudgetPen::new(&mut total, budget, Some(&mut path));
        draw(&g, gid, Size::new(TRIAL_PX), &mut pen)?;
        rasterise(&path, gid, &mut res)?;
    }
    // the largest glyph once at the largest size the native app lets egui draw it
    let span_em = biggest.map_or(0.0, |b| b.1);
    if let Some((gid, span)) = biggest.filter(|b| b.1 > 0.0) {
        let g = outlines.get(GlyphId::new(gid)).ok_or("the font changed while it was checked")?;
        let mut path = kurbo::BezPath::new();
        let mut pen = BudgetPen::new(&mut total, budget, Some(&mut path));
        draw(&g, gid, Size::new(MAX_GLYPH_PX / span), &mut pen)?;
        rasterise(&path, gid, &mut res)?;
    }
    budget.check()?;
    Ok(SfntFacts { glyphs, mapped, span_em, sample })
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

    fn check(b: &[u8]) -> Result<Checked, String> {
        check_here(b, Budget::new(DEFAULT_BUDGET))
    }

    /// The hostile fonts of `tests/fixtures/hostile-fonts` (see `make_hostile_fonts.py` there):
    /// each passed the structural check of audit 3 and then hurt the native app or the checker.
    pub(crate) const HOSTILE: &[(&str, &[u8], &str)] = &[
        // a 16-unit em: refused on the vertical metrics already (and on the glyph box after that)
        ("m1_panic", include_bytes!("../tests/fixtures/hostile-fonts/m1_panic.ttf"), " em"),
        ("m1_tall", include_bytes!("../tests/fixtures/hostile-fonts/m1_tall.ttf"), " em"),
        ("m1_gsub_only", include_bytes!("../tests/fixtures/hostile-fonts/m1_gsub_only.ttf"), " em"),
        ("m2_memory", include_bytes!("../tests/fixtures/hostile-fonts/m2_memory.ttf"), " em"),
        // ordinary metrics, only the glyph is wrong
        ("wide_glyph", include_bytes!("../tests/fixtures/hostile-fonts/wide_glyph.ttf"), "em from its origin"),
        ("tall_glyph", include_bytes!("../tests/fixtures/hostile-fonts/tall_glyph.ttf"), "em from its origin"),
        ("wide_gsub_only", include_bytes!("../tests/fixtures/hostile-fonts/wide_gsub_only.ttf"), "em from its origin"),
        ("huge_advance", include_bytes!("../tests/fixtures/hostile-fonts/huge_advance.ttf"), "advances"),
        ("m2_freeze", include_bytes!("../tests/fixtures/hostile-fonts/m2_freeze.ttf"), "nest more than"),
        ("m3_slow_check", include_bytes!("../tests/fixtures/hostile-fonts/m3_slow_check.ttf"), "nest more than"),
        ("m3_endless_check", include_bytes!("../tests/fixtures/hostile-fonts/m3_endless_check.ttf"), "nest more than"),
        ("m3_wide_composite", include_bytes!("../tests/fixtures/hostile-fonts/m3_wide_composite.ttf"), "components"),
    ];
    const CONTROL: &[u8] = include_bytes!("../tests/fixtures/hostile-fonts/control.ttf");

    #[test]
    fn the_audit_fonts_are_refused_quickly_and_the_control_passes() {
        let c = check(CONTROL).unwrap();
        assert!(c.glyph_span_em > 0.5 && c.glyph_span_em < 1.0, "{c:?}");
        assert_eq!(c.sample.len(), 27);
        for (name, bytes, why) in HOSTILE {
            let t = Instant::now();
            let e = check(bytes).unwrap_err();
            assert!(e.contains(why), "{name}: {e}");
            assert!(t.elapsed() < Duration::from_secs(1), "{name} took {:?}", t.elapsed());
        }
    }

    #[test]
    fn a_draw_is_stopped_by_its_budget_not_after_it() {
        // a budget already spent: the first glyph's draw is stopped from inside the pen
        let e = check_here(FONT, Budget::new(Duration::ZERO)).unwrap_err();
        assert!(e.contains("too long"), "{e}");
        // a pen stops at the command limit while drawing, not after the glyph
        let font = FontRef::new(CONTROL).unwrap();
        let g = font.outline_glyphs().get(GlyphId::new(2)).unwrap();
        let mut total = MAX_TOTAL_COMMANDS - 2;
        let mut pen = BudgetPen::new(&mut total, Budget::new(DEFAULT_BUDGET), None);
        let e = draw(&g, 2, Size::unscaled(), &mut pen).unwrap_err();
        assert!(e.contains("together"), "{e}");
        assert_eq!(pen.commands, 3, "stopped at the command that passed the budget");
    }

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
            for _ in 0..600 {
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

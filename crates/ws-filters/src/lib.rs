//! Built-in image filters: alternative renderings of a page image made in-process, with no
//! external program and no network.
//!
//! Every filter maps an RGB image to an RGB image of the same size ([`apply`]). They are written
//! for large scans (tens of megapixels): each one works row-parallel with rayon (on the caller's
//! pool, so the caller decides how many threads), reads the source once or twice, and needs at
//! most a few bytes per pixel besides the source and the output (`sharpen`: 3, the others: none).
//!
//! The set and its parameters are fixed; [`VERSION`] names them, so a cache keyed by it is
//! invalidated whenever an algorithm or a parameter here changes. Change [`VERSION`] with them.
mod clahe;
mod dstretch;
mod sharpen;
mod tone;

pub use clahe::{local_contrast, ClaheParams};
pub use dstretch::decorrelation_stretch;
pub use image::RgbImage;
pub use sharpen::unsharp_mask;
pub use tone::{auto_contrast, channel, gamma, grayscale, invert, red_free, Channel};

/// Version of the filter set (a plain name: letters, digits, `-`). Bump it whenever an
/// algorithm, a parameter or the list changes.
pub const VERSION: &str = "builtin-2";

/// One filter of the set as a viewer lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterInfo {
    /// A plain name (letters, digits, `-`), stable across versions.
    pub id: &'static str,
    pub label: &'static str,
    /// Groups the viewers know: `contrast`, `gamma`, `colour`, `channels`, `decorrelation`.
    pub group: &'static str,
    /// One or two plain sentences: what it does and what it is good for.
    pub info: &'static str,
}

/// Gamma of the `gamma` filter (below 1 brightens the midtones).
pub const GAMMA_BRIGHT: f32 = 0.6;
/// Gamma of the `gamma-dark` filter (above 1 darkens the midtones, so faint marks get darker).
pub const GAMMA_DARK: f32 = 1.8;

/// Clip limit of the `clahe-2-5` preset and of the first step of `manuscript-ink`.
pub const CLAHE_PRESET_CLIP: f32 = 2.5;
/// Tiles along the longer side for the presets (the usual 8 x 8 grid on a square image).
pub const CLAHE_PRESET_TILES: u32 = 8;
/// Gamma of the `manuscript-ink` preset's second step (above 1 darkens the midtones).
pub const INK_GAMMA: f32 = 1.3;
/// Unsharp mask of the `manuscript-ink` preset's last step: Gaussian radius and amount.
pub const INK_SHARPEN: (f32, f32) = (1.5, 0.6);

/// The id of the recommended default preset (listed first).
pub const RECOMMENDED: &str = "manuscript-ink";

/// The two presets: rendered first on their own (a quick partial rendering), the other filters
/// when one of them is asked for.
pub const PRESETS: [&str; 2] = ["manuscript-ink", "clahe-2-5"];

/// The filters, in the order viewers list them. The two presets come first: `manuscript-ink`
/// (the recommended one) and `clahe-2-5`.
pub const FILTERS: &[FilterInfo] = &[
    FilterInfo { id: "manuscript-ink", label: "Manuscript ink", group: "contrast", info: "The recommended preset for reading ink on parchment or paper: CLAHE with clip limit 2.5 on an 8 x 8 grid, then gamma 1.3 to darken faint strokes, then a light unsharp mask (radius 1.5 px, amount 0.6). Strokes get darker and crisper while the ground stays even." },
    FilterInfo { id: "clahe-2-5", label: "CLAHE 2.5", group: "contrast", info: "Contrast-limited adaptive histogram equalisation of the lightness with clip limit 2.5 on an 8 x 8 grid (the common default of image tools). Each region gets its own contrast stretch; brings out faint marks in dark and light areas alike." },
    FilterInfo { id: "contrast", label: "Auto contrast", group: "contrast", info: "Auto levels: the darkest 0.5% of values become black and the brightest 0.5% white, the rest stretched linearly in between. Colours keep their balance." },
    FilterInfo { id: "local-contrast", label: "Local contrast", group: "contrast", info: "Contrast-limited adaptive histogram equalisation (CLAHE) of the lightness: each region of the image gets its own contrast stretch, limited so flat areas are not turned into noise, blended smoothly between regions. Brings out faint marks in dark and light areas alike." },
    FilterInfo { id: "sharpen", label: "Sharpen", group: "contrast", info: "Unsharp mask of the lightness (Gaussian radius 2 px, amount 1): edges and fine strokes get crisper." },
    FilterInfo { id: "gamma", label: "Gamma 0.6 (lighter)", group: "gamma", info: "Gamma 0.6: midtones are brightened, black and white stay. Shows detail in dark areas." },
    FilterInfo { id: "gamma-dark", label: "Gamma 1.8 (darker)", group: "gamma", info: "Gamma 1.8: midtones are darkened, black and white stay. Faint marks on a light ground get darker." },
    FilterInfo { id: "invert", label: "Inverted", group: "colour", info: "Every value turned around (negative image). Light marks on a dark ground can be easier to follow." },
    FilterInfo { id: "grayscale", label: "Grayscale", group: "colour", info: "Lightness only (Rec. 709 weights), colour removed." },
    FilterInfo { id: "false-colour", label: "False colour (decorrelation stretch)", group: "decorrelation", info: "Decorrelation stretch: the colour channels are rotated to their principal components, each stretched to the same spread and rotated back. Small colour differences, such as faded ink against its ground, become strong colour differences. The colours are not the real ones." },
    FilterInfo { id: "red-free", label: "Red-free", group: "channels", info: "The green channel alone with its contrast stretched, as a red-free filter shows it: red and brown tones turn dark, so faded iron-gall or red ink stands out against a light ground." },
    FilterInfo { id: "channel-red", label: "Red channel", group: "channels", info: "The red channel alone, as gray." },
    FilterInfo { id: "channel-green", label: "Green channel", group: "channels", info: "The green channel alone, as gray." },
    FilterInfo { id: "channel-blue", label: "Blue channel", group: "channels", info: "The blue channel alone, as gray." },
];

/// The filter named `id`.
pub fn find(id: &str) -> Option<&'static FilterInfo> {
    FILTERS.iter().find(|f| f.id == id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterError {
    /// No filter of that name.
    Unknown(String),
    /// The output buffer is not the size of the source.
    Size { src: (u32, u32), out: (u32, u32) },
}

impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FilterError::Unknown(id) => write!(f, "no built-in filter {id:?}"),
            FilterError::Size { src, out } => write!(f, "output is {}x{}, source {}x{}", out.0, out.1, src.0, src.1),
        }
    }
}

impl std::error::Error for FilterError {}

/// Render filter `id` of `src` into `out` (same size; every pixel is written, so `out` can be
/// reused between filters). Runs on the current rayon pool.
pub fn apply(id: &str, src: &RgbImage, out: &mut RgbImage) -> Result<(), FilterError> {
    if src.dimensions() != out.dimensions() {
        return Err(FilterError::Size { src: src.dimensions(), out: out.dimensions() });
    }
    match id {
        "manuscript-ink" => manuscript_ink(src, out),
        "clahe-2-5" => local_contrast(src, out, preset_clahe()),
        "contrast" => auto_contrast(src, out),
        "local-contrast" => local_contrast(src, out, ClaheParams::default()),
        "sharpen" => unsharp_mask(src, out, 2.0, 1.0),
        "gamma" => gamma(src, out, GAMMA_BRIGHT),
        "gamma-dark" => gamma(src, out, GAMMA_DARK),
        "invert" => invert(src, out),
        "grayscale" => grayscale(src, out),
        "false-colour" => decorrelation_stretch(src, out),
        "red-free" => red_free(src, out),
        "channel-red" => channel(src, out, Channel::Red),
        "channel-green" => channel(src, out, Channel::Green),
        "channel-blue" => channel(src, out, Channel::Blue),
        other => return Err(FilterError::Unknown(other.to_string())),
    }
    Ok(())
}

/// The CLAHE parameters of the presets.
pub fn preset_clahe() -> ClaheParams {
    ClaheParams { clip_limit: CLAHE_PRESET_CLIP, tiles_long: CLAHE_PRESET_TILES, ..ClaheParams::default() }
}

/// The `manuscript-ink` preset: CLAHE 2.5 (8 x 8), gamma [`INK_GAMMA`], unsharp mask
/// [`INK_SHARPEN`]. Needs one extra image (3 bytes per pixel) besides the sharpen buffers.
pub fn manuscript_ink(src: &RgbImage, out: &mut RgbImage) {
    let mut tmp = RgbImage::new(src.width(), src.height());
    local_contrast(src, &mut tmp, preset_clahe());
    gamma(&tmp, out, INK_GAMMA);
    std::mem::swap(&mut tmp, out);
    unsharp_mask(&tmp, out, INK_SHARPEN.0, INK_SHARPEN.1);
}

/// [`apply`] into a new image.
pub fn apply_new(id: &str, src: &RgbImage) -> Result<RgbImage, FilterError> {
    let mut out = RgbImage::new(src.width(), src.height());
    apply(id, src, &mut out)?;
    Ok(out)
}

/// Rows of `out` in parallel with the matching source rows: `f(y, src_row, out_row)`.
pub(crate) fn rows<F>(src: &RgbImage, out: &mut RgbImage, f: F)
where
    F: Fn(usize, &[u8], &mut [u8]) + Sync + Send,
{
    use rayon::prelude::*;
    let stride = src.width() as usize * 3;
    if stride == 0 {
        return;
    }
    let s = src.as_raw();
    out.par_chunks_mut(stride).enumerate().for_each(|(y, o)| f(y, &s[y * stride..(y + 1) * stride], o));
}

/// Lightness of one pixel, Rec. 709 weights in 8.8 fixed point (0..=255).
#[inline]
pub(crate) fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((54 * r as u32 + 183 * g as u32 + 19 * b as u32 + 128) >> 8) as u8
}

#[cfg(test)]
pub(crate) mod testimg {
    use super::RgbImage;

    /// A deterministic pseudo-random image (xorshift), values in `lo..=hi` per channel.
    pub fn noise(w: u32, h: u32, lo: u8, hi: u8, seed: u64) -> RgbImage {
        let mut s = seed | 1;
        let span = (hi - lo) as u64 + 1;
        RgbImage::from_fn(w, h, |_, _| {
            let mut next = || {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                lo + (s % span) as u8
            };
            image::Rgb([next(), next(), next()])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_ids_are_plain_unique_and_all_apply() {
        let src = testimg::noise(37, 23, 0, 255, 7);
        let mut seen = std::collections::HashSet::new();
        for f in FILTERS {
            assert!(f.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'), "{}", f.id);
            assert!(seen.insert(f.id), "duplicate {}", f.id);
            assert!(!f.label.is_empty() && !f.info.is_empty() && f.label.len() <= 80);
            assert!(["contrast", "gamma", "colour", "channels", "decorrelation"].contains(&f.group), "{}", f.group);
            let out = apply_new(f.id, &src).unwrap();
            assert_eq!(out.dimensions(), src.dimensions());
            assert_eq!(find(f.id), Some(f));
        }
        assert!(VERSION.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    }

    #[test]
    fn unknown_and_size_mismatch_are_errors() {
        let src = RgbImage::new(4, 4);
        assert_eq!(apply_new("nope", &src).unwrap_err(), FilterError::Unknown("nope".into()));
        let mut out = RgbImage::new(4, 5);
        assert!(matches!(apply("invert", &src, &mut out), Err(FilterError::Size { .. })));
    }

    #[test]
    fn tiny_and_empty_images_work() {
        for (w, h) in [(1, 1), (1, 9), (9, 1), (2, 2)] {
            let src = testimg::noise(w, h, 10, 240, 3);
            for f in FILTERS {
                assert_eq!(apply_new(f.id, &src).unwrap().dimensions(), (w, h), "{} {w}x{h}", f.id);
            }
        }
        let empty = RgbImage::new(0, 0);
        for f in FILTERS {
            assert_eq!(apply_new(f.id, &empty).unwrap().dimensions(), (0, 0), "{}", f.id);
        }
    }

    #[test]
    fn filters_are_deterministic() {
        let src = testimg::noise(64, 48, 30, 220, 11);
        for f in FILTERS {
            assert_eq!(apply_new(f.id, &src).unwrap(), apply_new(f.id, &src).unwrap(), "{}", f.id);
        }
    }

    #[test]
    fn presets_come_first_and_differ_from_the_plain_filters() {
        assert_eq!(FILTERS[0].id, RECOMMENDED);
        assert_eq!((FILTERS[1].id, FILTERS[1].label), ("clahe-2-5", "CLAHE 2.5"));
        let src = testimg::noise(400, 300, 60, 200, 5);
        let ink = apply_new("manuscript-ink", &src).unwrap();
        let clahe = apply_new("clahe-2-5", &src).unwrap();
        assert_ne!(ink, clahe, "the ink preset is more than CLAHE");
        assert_ne!(clahe, apply_new("local-contrast", &src).unwrap(), "a different grid than local contrast");
        // gamma above 1 darkens: the ink preset's mean is below CLAHE's
        let mean = |i: &RgbImage| i.as_raw().iter().map(|&v| v as u64).sum::<u64>() as f64 / i.as_raw().len() as f64;
        assert!(mean(&ink) < mean(&clahe), "{} vs {}", mean(&ink), mean(&clahe));
    }

    #[test]
    fn luma_spans_the_range() {
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(255, 255, 255), 255);
        assert!(luma(0, 255, 0) > luma(255, 0, 0) && luma(255, 0, 0) > luma(0, 0, 255));
    }
}

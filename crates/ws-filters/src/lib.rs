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
pub const VERSION: &str = "builtin-1";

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

/// The filters, in the order viewers list them.
pub const FILTERS: &[FilterInfo] = &[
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
    fn luma_spans_the_range() {
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(255, 255, 255), 255);
        assert!(luma(0, 255, 0) > luma(255, 0, 0) && luma(255, 0, 0) > luma(0, 0, 255));
    }
}

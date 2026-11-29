//! Point operations: every output pixel depends only on the same source pixel (and, for the
//! stretches, on a histogram of the whole image).
use crate::{luma, rows, RgbImage};
use rayon::prelude::*;

/// Fraction of values clipped at each end by the percentile stretches.
const CLIP: f64 = 0.005;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Red,
    Green,
    Blue,
}

impl Channel {
    fn index(self) -> usize {
        match self {
            Channel::Red => 0,
            Channel::Green => 1,
            Channel::Blue => 2,
        }
    }
}

fn map_lut(src: &RgbImage, out: &mut RgbImage, lut: &[u8; 256]) {
    rows(src, out, |_, s, o| {
        for (o, s) in o.iter_mut().zip(s) {
            *o = lut[*s as usize];
        }
    });
}

/// Gray from one value per pixel.
fn map_gray(src: &RgbImage, out: &mut RgbImage, f: impl Fn(&[u8]) -> u8 + Sync + Send) {
    rows(src, out, |_, s, o| {
        for (o, s) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)) {
            let v = f(s);
            o.copy_from_slice(&[v, v, v]);
        }
    });
}

/// Histogram of the channels in `which` (all three when `None`), in parallel.
fn histogram(src: &RgbImage, which: Option<usize>) -> [u64; 256] {
    let stride = (src.width() as usize * 3).max(1);
    src.as_raw()
        .par_chunks(stride)
        .fold(
            || [0u64; 256],
            |mut h, row| {
                match which {
                    None => row.iter().for_each(|&v| h[v as usize] += 1),
                    Some(c) => row.chunks_exact(3).for_each(|p| h[p[c] as usize] += 1),
                }
                h
            },
        )
        .reduce(
            || [0u64; 256],
            |mut a, b| {
                a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                a
            },
        )
}

/// The values below which `CLIP` and above which `CLIP` of the histogram lie.
fn percentiles(h: &[u64; 256]) -> (u8, u8) {
    let n: u64 = h.iter().sum();
    let cut = (n as f64 * CLIP).floor() as u64;
    let (mut lo, mut acc) = (0usize, 0u64);
    while lo < 255 && acc + h[lo] <= cut {
        acc += h[lo];
        lo += 1;
    }
    let (mut hi, mut acc) = (255usize, 0u64);
    while hi > 0 && acc + h[hi] <= cut {
        acc += h[hi];
        hi -= 1;
    }
    (lo as u8, hi as u8)
}

/// A linear stretch of `lo..=hi` to `0..=255` (identity when the range is empty).
fn stretch_lut(lo: u8, hi: u8) -> [u8; 256] {
    let mut lut = [0u8; 256];
    for (v, l) in lut.iter_mut().enumerate() {
        *l = if hi <= lo { v as u8 } else { (((v as f32 - lo as f32) * 255.0 / (hi - lo) as f32).round()).clamp(0.0, 255.0) as u8 };
    }
    lut
}

/// Auto levels: the joint histogram of the three channels is stretched so 0.5% of the values
/// clip at each end. One curve for all channels, so the colour balance is kept.
pub fn auto_contrast(src: &RgbImage, out: &mut RgbImage) {
    let (lo, hi) = percentiles(&histogram(src, None));
    map_lut(src, out, &stretch_lut(lo, hi));
}

/// `255 * (v / 255) ^ g` per channel.
pub fn gamma(src: &RgbImage, out: &mut RgbImage, g: f32) {
    let mut lut = [0u8; 256];
    for (v, l) in lut.iter_mut().enumerate() {
        *l = (255.0 * (v as f32 / 255.0).powf(g)).round().clamp(0.0, 255.0) as u8;
    }
    map_lut(src, out, &lut);
}

/// `255 - v` per channel.
pub fn invert(src: &RgbImage, out: &mut RgbImage) {
    let mut lut = [0u8; 256];
    for (v, l) in lut.iter_mut().enumerate() {
        *l = 255 - v as u8;
    }
    map_lut(src, out, &lut);
}

/// Lightness (Rec. 709 weights) as gray.
pub fn grayscale(src: &RgbImage, out: &mut RgbImage) {
    map_gray(src, out, |p| luma(p[0], p[1], p[2]));
}

/// One channel as gray.
pub fn channel(src: &RgbImage, out: &mut RgbImage, c: Channel) {
    let i = c.index();
    map_gray(src, out, move |p| p[i]);
}

/// The green channel as gray with a 0.5% percentile stretch (a red-free view).
pub fn red_free(src: &RgbImage, out: &mut RgbImage) {
    let (lo, hi) = percentiles(&histogram(src, Some(1)));
    let lut = stretch_lut(lo, hi);
    map_gray(src, out, move |p| lut[p[1] as usize]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply_new, testimg::noise};

    #[test]
    fn invert_twice_is_identity() {
        let src = noise(31, 17, 0, 255, 5);
        let once = apply_new("invert", &src).unwrap();
        assert_ne!(once, src);
        assert_eq!(once.get_pixel(3, 4).0[0], 255 - src.get_pixel(3, 4).0[0]);
        assert_eq!(apply_new("invert", &once).unwrap(), src);
    }

    #[test]
    fn grayscale_and_channels_have_equal_channels() {
        let src = noise(20, 20, 0, 255, 9);
        for id in ["grayscale", "red-free", "channel-red", "channel-green", "channel-blue"] {
            let out = apply_new(id, &src).unwrap();
            assert!(out.pixels().all(|p| p.0[0] == p.0[1] && p.0[1] == p.0[2]), "{id}");
        }
        for (id, c) in [("channel-red", 0), ("channel-green", 1), ("channel-blue", 2)] {
            let out = apply_new(id, &src).unwrap();
            assert!(out.pixels().zip(src.pixels()).all(|(o, s)| o.0[0] == s.0[c]), "{id}");
        }
        let gray = image::RgbImage::from_pixel(3, 3, image::Rgb([90, 90, 90]));
        assert!(apply_new("grayscale", &gray).unwrap().pixels().all(|p| p.0 == [90, 90, 90]));
    }

    #[test]
    fn contrast_stretches_a_narrow_histogram() {
        let src = noise(100, 80, 100, 120, 1);
        let out = apply_new("contrast", &src).unwrap();
        let (min, max) = out.as_raw().iter().fold((255u8, 0u8), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(min <= 5 && max >= 250, "{min}..{max}");
        // monotone: order of values is kept
        let (a, b) = (src.as_raw(), out.as_raw());
        for i in 1..a.len() {
            if a[i] > a[i - 1] {
                assert!(b[i] >= b[i - 1]);
            }
        }
        // a flat image is left alone
        let flat = image::RgbImage::from_pixel(5, 5, image::Rgb([7, 7, 7]));
        assert_eq!(apply_new("contrast", &flat).unwrap(), flat);
    }

    #[test]
    fn red_free_stretches_green() {
        let src = image::RgbImage::from_fn(50, 50, |x, _| image::Rgb([200, 100 + (x % 11) as u8, 30]));
        let out = apply_new("red-free", &src).unwrap();
        let (min, max) = out.as_raw().iter().fold((255u8, 0u8), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(min <= 5 && max >= 250, "{min}..{max}");
    }

    #[test]
    fn gamma_moves_midtones_and_keeps_the_ends() {
        let src = image::RgbImage::from_fn(3, 1, |x, _| image::Rgb([[0, 128, 255][x as usize]; 3]));
        let light = apply_new("gamma", &src).unwrap();
        let dark = apply_new("gamma-dark", &src).unwrap();
        assert_eq!((light.get_pixel(0, 0).0[0], light.get_pixel(2, 0).0[0]), (0, 255));
        assert_eq!((dark.get_pixel(0, 0).0[0], dark.get_pixel(2, 0).0[0]), (0, 255));
        assert!(light.get_pixel(1, 0).0[0] > 160, "{:?}", light.get_pixel(1, 0));
        assert!(dark.get_pixel(1, 0).0[0] < 80, "{:?}", dark.get_pixel(1, 0));
    }

    #[test]
    fn percentiles_ignore_the_tails() {
        let mut h = [0u64; 256];
        h[0] = 1;
        h[255] = 1;
        h[100] = 500;
        h[150] = 500;
        assert_eq!(percentiles(&h), (100, 150));
    }
}

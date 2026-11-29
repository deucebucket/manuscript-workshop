//! Contrast-limited adaptive histogram equalisation (CLAHE) of the lightness.
//!
//! The image is cut into a grid of tiles. Each tile gets the equalisation curve of its own
//! lightness histogram, with every bin first clipped at `clip_limit` times the mean bin height
//! (the excess spread evenly over all bins), which limits how much a flat region is stretched.
//! A pixel's new lightness is the bilinear blend of the curves of the four nearest tile centres,
//! so no tile seams show. The colour channels move by the lightness change, keeping hue.
use crate::{luma, rows, RgbImage};
use rayon::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClaheParams {
    /// Bin clip, in multiples of the mean bin height (1 = plain equalisation off; 2-4 is usual).
    pub clip_limit: f32,
    /// Tiles along the longer side of the image (the shorter side gets square-ish tiles).
    pub tiles_long: u32,
    /// Smallest tile side in pixels (small images get fewer tiles).
    pub min_tile: u32,
}

impl Default for ClaheParams {
    fn default() -> Self {
        ClaheParams { clip_limit: 2.5, tiles_long: 12, min_tile: 32 }
    }
}

/// Tile counts (x, y) for an image.
fn grid(w: u32, h: u32, p: ClaheParams) -> (u32, u32) {
    let side = (w.max(h) / p.tiles_long.max(1)).max(p.min_tile.max(1));
    (w.div_ceil(side).max(1), h.div_ceil(side).max(1))
}

/// The equalisation curve of one histogram with clipping.
fn curve(hist: &mut [u32; 256], n: u32, clip_limit: f32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    if n == 0 {
        for (v, l) in lut.iter_mut().enumerate() {
            *l = v as u8;
        }
        return lut;
    }
    if clip_limit > 0.0 {
        let limit = ((clip_limit * n as f32 / 256.0) as u32).max(1);
        let mut excess = 0u32;
        for b in hist.iter_mut() {
            if *b > limit {
                excess += *b - limit;
                *b = limit;
            }
        }
        let (each, rest) = (excess / 256, excess % 256);
        for (i, b) in hist.iter_mut().enumerate() {
            *b += each;
            // the remainder is spread over evenly spaced bins
            if rest > 0 && (i as u32 * rest) % 256 < rest {
                *b += 1;
            }
        }
    }
    let total: u32 = hist.iter().sum();
    let mut acc = 0u64;
    for (l, b) in lut.iter_mut().zip(hist.iter()) {
        acc += *b as u64;
        *l = ((acc * 255 + total as u64 / 2) / total.max(1) as u64).min(255) as u8;
    }
    lut
}

/// Bounds of tile `i` of `n` along a side of `len` pixels.
fn span(i: u32, n: u32, len: u32) -> (u32, u32) {
    ((i as u64 * len as u64 / n as u64) as u32, ((i as u64 + 1) * len as u64 / n as u64) as u32)
}

/// For each coordinate along a side: the two tiles whose centres surround it and the weight of
/// the second.
fn weights(len: u32, n: u32) -> Vec<(u16, u16, f32)> {
    (0..len)
        .map(|x| {
            let t = (x as f32 + 0.5) * n as f32 / len as f32 - 0.5;
            if t <= 0.0 {
                (0, 0, 0.0)
            } else if t >= (n - 1) as f32 {
                ((n - 1) as u16, (n - 1) as u16, 0.0)
            } else {
                let i = t.floor() as u16;
                (i, i + 1, t - i as f32)
            }
        })
        .collect()
}

/// CLAHE of the lightness, applied to all three channels as an additive change.
pub fn local_contrast(src: &RgbImage, out: &mut RgbImage, p: ClaheParams) {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let (nx, ny) = grid(w, h, p);
    let stride = w as usize * 3;
    let raw = src.as_raw();
    // One curve per tile, tiles in parallel.
    let luts: Vec<[u8; 256]> = (0..nx * ny)
        .into_par_iter()
        .map(|t| {
            let (tx, ty) = (t % nx, t / nx);
            let (x0, x1) = span(tx, nx, w);
            let (y0, y1) = span(ty, ny, h);
            let mut hist = [0u32; 256];
            for y in y0..y1 {
                let row = &raw[y as usize * stride + x0 as usize * 3..y as usize * stride + x1 as usize * 3];
                for px in row.chunks_exact(3) {
                    hist[luma(px[0], px[1], px[2]) as usize] += 1;
                }
            }
            curve(&mut hist, (x1 - x0) * (y1 - y0), p.clip_limit)
        })
        .collect();
    let wx = weights(w, nx);
    let wy = weights(h, ny);
    rows(src, out, |y, s, o| {
        let (r0, r1, ay) = wy[y];
        let (row0, row1) = (r0 as usize * nx as usize, r1 as usize * nx as usize);
        for (x, (o, s)) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)).enumerate() {
            let (c0, c1, ax) = wx[x];
            let l = luma(s[0], s[1], s[2]);
            let li = l as usize;
            let v = |row: usize, col: u16| luts[row + col as usize][li] as f32;
            let top = v(row0, c0) * (1.0 - ax) + v(row0, c1) * ax;
            let bottom = v(row1, c0) * (1.0 - ax) + v(row1, c1) * ax;
            let delta = (top * (1.0 - ay) + bottom * ay).round() as i32 - l as i32;
            for k in 0..3 {
                o[k] = (s[k] as i32 + delta).clamp(0, 255) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply_new, testimg::noise};

    fn range(img: &RgbImage) -> (u8, u8) {
        img.as_raw().iter().fold((255u8, 0u8), |(a, b), &v| (a.min(v), b.max(v)))
    }

    #[test]
    fn output_range_widens_a_narrow_input() {
        let src = noise(300, 200, 110, 140, 4);
        let out = apply_new("local-contrast", &src).unwrap();
        let (a, b) = range(&src);
        let (c, d) = range(&out);
        assert!(d - c > 2 * (b - a), "{a}..{b} became {c}..{d}");
    }

    #[test]
    fn flat_image_is_not_blown_up() {
        let src = RgbImage::from_pixel(200, 150, image::Rgb([128, 128, 128]));
        let out = apply_new("local-contrast", &src).unwrap();
        let (c, d) = range(&out);
        assert!(d - c <= 1 && (c as i32 - 128).abs() <= 12, "{c}..{d}");
    }

    #[test]
    fn no_seams_between_tiles() {
        // A smooth ramp stays smooth: neighbouring output pixels never jump.
        let src = RgbImage::from_fn(640, 64, |x, _| {
            let v = 60 + (x / 8) as u8;
            image::Rgb([v, v, v])
        });
        let out = apply_new("local-contrast", &src).unwrap();
        for x in 1..640 {
            let (a, b) = (out.get_pixel(x - 1, 30).0[0] as i32, out.get_pixel(x, 30).0[0] as i32);
            assert!((a - b).abs() <= 12, "jump at {x}: {a} -> {b}");
        }
    }

    #[test]
    fn plain_equalisation_without_clip_uses_the_full_range() {
        let src = RgbImage::from_fn(64, 64, |x, y| {
            let v = 100 + ((x * 7 + y * 13) % 11) as u8;
            image::Rgb([v, v, v])
        });
        let mut out = RgbImage::new(64, 64);
        local_contrast(&src, &mut out, ClaheParams { clip_limit: 0.0, tiles_long: 1, min_tile: 64 });
        let (c, d) = range(&out);
        assert!(c < 40 && d == 255, "{c}..{d}");
    }

    #[test]
    fn grid_sizes() {
        let p = ClaheParams::default();
        assert_eq!(grid(6000, 8000, p), (10, 13));
        assert_eq!(grid(10, 10, p), (1, 1));
        assert_eq!(grid(100, 33, p), (4, 2));
        let w = weights(100, 4);
        assert_eq!((w[0].0, w[0].1), (0, 0));
        assert_eq!((w[99].0, w[99].1), (3, 3));
        assert!(w.iter().all(|&(a, b, t)| b >= a && (0.0..1.0).contains(&t)));
    }
}

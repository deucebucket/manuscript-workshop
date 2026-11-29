//! Unsharp mask of the lightness: `out = in + amount * (L - blur(L))` per channel, with a
//! separable Gaussian blur in fixed point. Extra memory: the lightness (1 byte per pixel) and the
//! horizontally blurred lightness (2 bytes per pixel).
use crate::{luma, rows, RgbImage};
use rayon::prelude::*;

/// Fixed-point weights (sum 4096) of a Gaussian of `sigma`, radius `ceil(3 sigma)`.
fn kernel(sigma: f32) -> Vec<u32> {
    let sigma = sigma.max(0.1);
    let r = (3.0 * sigma).ceil() as i32;
    let raw: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = raw.iter().sum();
    let mut k: Vec<u32> = raw.iter().map(|v| (v / sum * 4096.0).round() as u32).collect();
    // exact sum, the error goes to the centre
    let total: u32 = k.iter().sum();
    let mid = r as usize;
    k[mid] = (k[mid] as i64 + 4096 - total as i64) as u32;
    k
}

/// Sharpen with a Gaussian of `sigma` pixels and the given `amount` (1 = the difference added once).
pub fn unsharp_mask(src: &RgbImage, out: &mut RgbImage, sigma: f32, amount: f32) {
    let (w, h) = (src.width() as usize, src.height() as usize);
    if w == 0 || h == 0 {
        return;
    }
    let k = kernel(sigma);
    let r = (k.len() / 2) as isize;
    let raw = src.as_raw();
    let mut l = vec![0u8; w * h];
    l.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let s = &raw[y * w * 3..(y + 1) * w * 3];
        for (v, p) in row.iter_mut().zip(s.chunks_exact(3)) {
            *v = luma(p[0], p[1], p[2]);
        }
    });
    // Horizontal pass: value * 256 in u16.
    let mut hb = vec![0u16; w * h];
    hb.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let src_row = &l[y * w..(y + 1) * w];
        for (x, o) in row.iter_mut().enumerate() {
            let mut acc = 0u32;
            for (i, kw) in k.iter().enumerate() {
                let xx = (x as isize + i as isize - r).clamp(0, w as isize - 1) as usize;
                acc += kw * src_row[xx] as u32;
            }
            *o = (acc >> 4) as u16;
        }
    });
    let amount = (amount * 256.0).round() as i32;
    rows(src, out, |y, s, o| {
        for (x, (o, s)) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)).enumerate() {
            let mut acc = 0u32;
            for (i, kw) in k.iter().enumerate() {
                let yy = (y as isize + i as isize - r).clamp(0, h as isize - 1) as usize;
                acc += kw * hb[yy * w + x] as u32;
            }
            let blurred = (acc >> 12) as i32; // value * 256
            let diff = l[y * w + x] as i32 * 256 - blurred;
            let delta = (diff * amount) >> 16; // amount and diff are both * 256
            for c in 0..3 {
                o[c] = (s[c] as i32 + delta).clamp(0, 255) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply_new;

    #[test]
    fn kernel_sums_to_one() {
        for s in [0.5, 1.0, 2.0, 3.3] {
            let k = kernel(s);
            assert_eq!(k.iter().sum::<u32>(), 4096);
            assert_eq!(k.len() % 2, 1);
            assert!(k.windows(2).take(k.len() / 2).all(|p| p[0] <= p[1]), "rises to the centre");
        }
    }

    #[test]
    fn flat_image_is_unchanged() {
        let src = RgbImage::from_pixel(40, 30, image::Rgb([120, 80, 200]));
        assert_eq!(apply_new("sharpen", &src).unwrap(), src);
    }

    #[test]
    fn edges_overshoot() {
        let src = RgbImage::from_fn(40, 20, |x, _| if x < 20 { image::Rgb([60; 3]) } else { image::Rgb([180; 3]) });
        let out = apply_new("sharpen", &src).unwrap();
        assert!(out.get_pixel(20, 10).0[0] > 180, "bright side gets brighter: {:?}", out.get_pixel(20, 10));
        assert!(out.get_pixel(19, 10).0[0] < 60, "dark side gets darker: {:?}", out.get_pixel(19, 10));
        assert_eq!(out.get_pixel(0, 10).0[0], 60, "far from the edge nothing changes");
        assert_eq!(out.get_pixel(39, 10).0[0], 180);
    }
}

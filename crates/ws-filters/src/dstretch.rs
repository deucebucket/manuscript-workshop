//! Decorrelation stretch: the RGB values are rotated onto their principal components (the
//! eigenvectors of their covariance), each component is scaled to the same spread, and the
//! result is rotated back, centred on mid-gray. Colour differences that the strong correlation
//! of the channels hides (faded ink, retouching, stains) become strong colour differences.
use crate::{rows, RgbImage};
use rayon::prelude::*;

/// Spread (standard deviation) of every output channel, in 8-bit values.
const TARGET_SIGMA: f64 = 48.0;
/// The most a component is amplified relative to the strongest one (keeps noise in check when
/// the image has almost no colour).
const MAX_GAIN_RATIO: f64 = 20.0;

/// Mean and covariance of the channels.
fn stats(src: &RgbImage) -> ([f64; 3], [[f64; 3]; 3]) {
    let stride = (src.width() as usize * 3).max(1);
    // Exact integer sums per row, so the result does not depend on the thread split.
    let s = src
        .as_raw()
        .par_chunks(stride)
        .map(|row| {
            let mut a = [0u64; 9];
            for p in row.chunks_exact(3) {
                let (r, g, b) = (p[0] as u64, p[1] as u64, p[2] as u64);
                a[0] += r;
                a[1] += g;
                a[2] += b;
                a[3] += r * r;
                a[4] += g * g;
                a[5] += b * b;
                a[6] += r * g;
                a[7] += r * b;
                a[8] += g * b;
            }
            a
        })
        .reduce(
            || [0u64; 9],
            |mut x, y| {
                x.iter_mut().zip(y).for_each(|(x, y)| *x += y);
                x
            },
        );
    let n = (src.width() as u64 * src.height() as u64).max(1) as f64;
    let m = [s[0] as f64 / n, s[1] as f64 / n, s[2] as f64 / n];
    let c = |sxy: u64, i: usize, j: usize| sxy as f64 / n - m[i] * m[j];
    let (rr, gg, bb, rg, rb, gb) = (c(s[3], 0, 0), c(s[4], 1, 1), c(s[5], 2, 2), c(s[6], 0, 1), c(s[7], 0, 2), c(s[8], 1, 2));
    (m, [[rr, rg, rb], [rg, gg, gb], [rb, gb, bb]])
}

/// Eigenvalues and eigenvectors (columns of the matrix) of a symmetric 3x3 matrix (Jacobi).
pub(crate) fn eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off < 1e-12 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-15 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            // signum(0.0) is 1, so theta = 0 gives the 45 degree rotation
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            // a' = J^T a J for the rotation J in plane (p, q)
            for row in a.iter_mut() {
                let (akp, akq) = (row[p], row[q]);
                row[p] = c * akp - s * akq;
                row[q] = s * akp + c * akq;
            }
            let (rp, rq) = (a[p], a[q]);
            a[p] = std::array::from_fn(|k| c * rp[k] - s * rq[k]);
            a[q] = std::array::from_fn(|k| s * rp[k] + c * rq[k]);
            for row in v.iter_mut() {
                let (vkp, vkq) = (row[p], row[q]);
                row[p] = c * vkp - s * vkq;
                row[q] = s * vkp + c * vkq;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

/// The 3x3 transform of the stretch for a covariance.
fn transform(cov: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let (vals, v) = eigen(cov);
    let top = vals.iter().cloned().fold(0.0, f64::max).max(0.0);
    let floor = (top / (MAX_GAIN_RATIO * MAX_GAIN_RATIO)).max(1.0);
    let gains: Vec<f64> = vals.iter().map(|&l| TARGET_SIGMA / l.max(floor).sqrt()).collect();
    let mut t = [[0.0; 3]; 3];
    for (i, row) in t.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| v[i][k] * gains[k] * v[j][k]).sum();
        }
    }
    t
}

/// Decorrelation stretch of the whole image (statistics from every pixel), output centred on 128.
pub fn decorrelation_stretch(src: &RgbImage, out: &mut RgbImage) {
    if src.width() == 0 || src.height() == 0 {
        return;
    }
    let (m, cov) = stats(src);
    let t = transform(cov);
    let t: [[f32; 3]; 3] = t.map(|r| r.map(|x| x as f32));
    let m = m.map(|x| x as f32);
    rows(src, out, |_, s, o| {
        for (o, s) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)) {
            let d = [s[0] as f32 - m[0], s[1] as f32 - m[1], s[2] as f32 - m[2]];
            for (i, oc) in o.iter_mut().enumerate() {
                let v = 128.0 + t[i][0] * d[0] + t[i][1] * d[1] + t[i][2] * d[2];
                *oc = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply_new;

    fn corr(img: &RgbImage) -> [[f64; 3]; 3] {
        let (_, c) = stats(img);
        std::array::from_fn(|i| std::array::from_fn(|j| c[i][j] / (c[i][i] * c[j][j]).sqrt()))
    }

    #[test]
    fn eigen_diagonalises() {
        let a = [[4.0, 1.0, 0.5], [1.0, 3.0, 0.2], [0.5, 0.2, 1.0]];
        let (vals, v) = eigen(a);
        for k in 0..3 {
            for i in 0..3 {
                let av: f64 = (0..3).map(|j| a[i][j] * v[j][k]).sum();
                assert!((av - vals[k] * v[i][k]).abs() < 1e-9, "column {k}");
            }
        }
        assert!((vals.iter().sum::<f64>() - 8.0).abs() < 1e-9, "trace kept");
    }

    #[test]
    fn strongly_correlated_channels_come_out_decorrelated() {
        // A brightness ramp shared by all channels plus small independent colour noise.
        let mut s = 12345u64;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 21) as i32 - 10
        };
        let src = RgbImage::from_fn(200, 100, |x, _| {
            let base = 60 + (x as i32 * 140 / 200);
            image::Rgb([(base + rnd()) as u8, (base + rnd()) as u8, (base + rnd()) as u8])
        });
        let before = corr(&src);
        assert!(before[0][1] > 0.9 && before[1][2] > 0.9, "{before:?}");
        let out = apply_new("false-colour", &src).unwrap();
        let after = corr(&out);
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            assert!(after[i][j].abs() < 0.15, "channels {i},{j}: {:.3}", after[i][j]);
        }
        let (m, _) = stats(&out);
        assert!(m.iter().all(|v| (v - 128.0).abs() < 6.0), "{m:?}");
    }

    #[test]
    fn flat_image_maps_to_mid_gray() {
        let src = RgbImage::from_pixel(10, 10, image::Rgb([200, 150, 90]));
        assert!(apply_new("false-colour", &src).unwrap().pixels().all(|p| p.0 == [128, 128, 128]));
    }
}

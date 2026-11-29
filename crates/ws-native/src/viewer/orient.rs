//! How the page is turned on screen: a rotation (any angle, clockwise), then a mirror
//! (left-right) and a flip (top-bottom) of the result. The camera works in the *frame*: the
//! bounding box of the turned page, so fit, pan, zoom and clamping need no change for any
//! orientation. Everything here is plain f64 math, tested on its own.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Orient {
    /// Degrees clockwise, kept in -180..180.
    #[serde(default)]
    pub rotation: f64,
    #[serde(default)]
    pub mirror: bool,
    #[serde(default)]
    pub flip_v: bool,
}

/// An angle in -180..180 (180 stays 180).
pub fn norm_rot(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    let r = (deg % 360.0 + 540.0) % 360.0 - 180.0;
    if r == -180.0 { 180.0 } else { r }
}

impl Orient {
    pub fn is_identity(&self) -> bool {
        self.rotation == 0.0 && !self.mirror && !self.flip_v
    }

    /// sin and cos of the rotation, exact for multiples of 90°.
    fn sin_cos(&self) -> (f64, f64) {
        let r = norm_rot(self.rotation);
        match r {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            -90.0 => (-1.0, 0.0),
            _ => r.to_radians().sin_cos(),
        }
    }

    /// The linear part `[a, b, c, d]`: frame offset = (a x + b y, c x + d y) for an image
    /// offset (x, y) from the page centre (screen axes: y down, so a positive angle is clockwise).
    pub fn matrix(&self) -> [f64; 4] {
        let (s, c) = self.sin_cos();
        let mut m = [c, -s, s, c];
        if self.mirror {
            m[0] = -m[0];
            m[1] = -m[1];
        }
        if self.flip_v {
            m[2] = -m[2];
            m[3] = -m[3];
        }
        m
    }

    /// Size of the frame for an image of `img` pixels.
    pub fn frame_size(&self, img: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.sin_cos();
        let (s, c) = (s.abs(), c.abs());
        [c * img[0] + s * img[1], s * img[0] + c * img[1]]
    }

    /// Frame point of an image point.
    pub fn to_frame(self, img: [f64; 2], p: [f64; 2]) -> [f64; 2] {
        let m = self.matrix();
        let f = self.frame_size(img);
        let (x, y) = (p[0] - img[0] / 2.0, p[1] - img[1] / 2.0);
        [m[0] * x + m[1] * y + f[0] / 2.0, m[2] * x + m[3] * y + f[1] / 2.0]
    }

    /// Image point of a frame point (the inverse of [`Orient::to_frame`]).
    pub fn to_image(self, img: [f64; 2], q: [f64; 2]) -> [f64; 2] {
        let m = self.matrix();
        let f = self.frame_size(img);
        let (x, y) = (q[0] - f[0] / 2.0, q[1] - f[1] / 2.0);
        // M is a rotation times a diagonal of ±1, so its inverse is its transpose.
        [m[0] * x + m[2] * y + img[0] / 2.0, m[1] * x + m[3] * y + img[1] / 2.0]
    }

    /// Turn by `deg` more (clockwise as seen on screen).
    pub fn rotate_by(&mut self, deg: f64) {
        // With exactly one of mirror and flip on, the screen sense of the stored angle is reversed.
        let sense = if self.mirror != self.flip_v { -1.0 } else { 1.0 };
        self.rotation = norm_rot(self.rotation + sense * deg);
    }

    /// The upright page (no rotation, mirror or flip).
    pub fn reset(&mut self) {
        *self = Orient::default();
    }
}

/// The bounding box `[x0, y0, x1, y1]` of points, clipped to `0..size`.
pub fn bbox_clipped(pts: &[[f64; 2]], size: [f64; 2]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts {
        b[0] = b[0].min(p[0]);
        b[1] = b[1].min(p[1]);
        b[2] = b[2].max(p[0]);
        b[3] = b[3].max(p[1]);
    }
    [b[0].max(0.0), b[1].max(0.0), b[2].min(size[0]), b[3].min(size[1])]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn angles_are_normalised() {
        assert_eq!(norm_rot(0.0), 0.0);
        assert_eq!(norm_rot(270.0), -90.0);
        assert_eq!(norm_rot(-270.0), 90.0);
        assert_eq!(norm_rot(180.0), 180.0);
        assert_eq!(norm_rot(-180.0), 180.0);
        assert_eq!(norm_rot(540.0), 180.0);
        assert_eq!(norm_rot(f64::NAN), 0.0);
    }

    #[test]
    fn quarter_turns_swap_the_frame_and_move_corners_where_expected() {
        let img = [400.0, 100.0];
        let o = Orient { rotation: 90.0, ..Default::default() };
        assert_eq!(o.frame_size(img), [100.0, 400.0]);
        // clockwise: the top-left corner goes to the top-right
        assert!(close(o.to_frame(img, [0.0, 0.0]), [100.0, 0.0]));
        let o = Orient { rotation: -90.0, ..Default::default() };
        assert!(close(o.to_frame(img, [0.0, 0.0]), [0.0, 400.0]));
        let o = Orient { rotation: 180.0, ..Default::default() };
        assert!(close(o.to_frame(img, [0.0, 0.0]), [400.0, 100.0]));
        let m = Orient { mirror: true, ..Default::default() };
        assert!(close(m.to_frame(img, [10.0, 20.0]), [390.0, 20.0]));
        let f = Orient { flip_v: true, ..Default::default() };
        assert!(close(f.to_frame(img, [10.0, 20.0]), [10.0, 80.0]));
    }

    #[test]
    fn every_orientation_round_trips() {
        let img = [640.0, 480.0];
        for rotation in [0.0, 90.0, -90.0, 180.0, 33.0, -127.5] {
            for mirror in [false, true] {
                for flip_v in [false, true] {
                    let o = Orient { rotation, mirror, flip_v };
                    for p in [[0.0, 0.0], [640.0, 480.0], [12.5, 400.0], [320.0, 240.0]] {
                        assert!(close(o.to_image(img, o.to_frame(img, p)), p), "{o:?} {p:?}");
                    }
                    // the page fits in its frame
                    let f = o.frame_size(img);
                    for c in [[0.0, 0.0], [640.0, 0.0], [0.0, 480.0], [640.0, 480.0]] {
                        let q = o.to_frame(img, c);
                        assert!(q[0] > -1e-6 && q[1] > -1e-6 && q[0] < f[0] + 1e-6 && q[1] < f[1] + 1e-6, "{o:?} {c:?} {q:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn turning_is_clockwise_on_screen_even_when_mirrored() {
        let img = [200.0, 100.0];
        for (mirror, flip_v) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut o = Orient { mirror, flip_v, ..Default::default() };
            let before = o.to_frame(img, [200.0, 50.0]); // the middle of an edge
            let fb = o.frame_size(img);
            o.rotate_by(90.0);
            let after = o.to_frame(img, [200.0, 50.0]);
            let fa = o.frame_size(img);
            // relative to the centre: (x, y) -> (-y, x) is clockwise with y down
            let (bx, by) = (before[0] - fb[0] / 2.0, before[1] - fb[1] / 2.0);
            let (ax, ay) = (after[0] - fa[0] / 2.0, after[1] - fa[1] / 2.0);
            assert!((ax + by).abs() < 1e-6 && (ay - bx).abs() < 1e-6, "{mirror} {flip_v}: {before:?} -> {after:?}");
        }
    }

    #[test]
    fn bbox_is_clipped() {
        assert_eq!(bbox_clipped(&[[-5.0, 3.0], [50.0, 120.0]], [40.0, 100.0]), [0.0, 3.0, 40.0, 100.0]);
    }
}

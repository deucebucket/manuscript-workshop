//! Pan and zoom over one page image: which image point is at the centre of the view, and how
//! many screen points one image pixel takes. All math is in f64 and free of egui types except at
//! the edges, so it can be tested on its own.

/// Smallest zoom relative to "fit" (a little room around the page).
const MIN_FIT: f64 = 0.5;
/// Largest zoom: screen points per image pixel.
const MAX_ZOOM: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Image size in pixels.
    pub image: [f64; 2],
    /// Image point at the centre of the view.
    pub center: [f64; 2],
    /// Screen points per image pixel.
    pub zoom: f64,
}

impl Camera {
    pub fn new(image: [f64; 2]) -> Camera {
        Camera { image, center: [image[0] / 2.0, image[1] / 2.0], zoom: 1.0 }
    }

    /// Zoom that shows the whole image in a view of `view` points (with a small margin).
    pub fn fit_zoom(&self, view: [f64; 2]) -> f64 {
        (view[0] / self.image[0]).min(view[1] / self.image[1]) * 0.96
    }

    pub fn fit(&mut self, view: [f64; 2]) {
        self.zoom = self.fit_zoom(view);
        self.center = [self.image[0] / 2.0, self.image[1] / 2.0];
    }

    /// View position (points, origin at the view's top left) of an image point.
    pub fn image_to_view(&self, p: [f64; 2], view: [f64; 2]) -> [f64; 2] {
        [(p[0] - self.center[0]) * self.zoom + view[0] / 2.0, (p[1] - self.center[1]) * self.zoom + view[1] / 2.0]
    }

    /// Image point under a view position.
    pub fn view_to_image(&self, v: [f64; 2], view: [f64; 2]) -> [f64; 2] {
        [(v[0] - view[0] / 2.0) / self.zoom + self.center[0], (v[1] - view[1] / 2.0) / self.zoom + self.center[1]]
    }

    /// Move the image by `delta` view points.
    pub fn pan(&mut self, delta: [f64; 2], view: [f64; 2]) {
        self.center[0] -= delta[0] / self.zoom;
        self.center[1] -= delta[1] / self.zoom;
        self.clamp(view);
    }

    /// Multiply the zoom by `factor`, keeping the image point under `at` (view points) in place.
    pub fn zoom_about(&mut self, factor: f64, at: [f64; 2], view: [f64; 2]) {
        let before = self.view_to_image(at, view);
        self.zoom = (self.zoom * factor).clamp(self.fit_zoom(view) * MIN_FIT, MAX_ZOOM.max(self.fit_zoom(view)));
        let after = self.view_to_image(at, view);
        self.center[0] += before[0] - after[0];
        self.center[1] += before[1] - after[1];
        self.clamp(view);
    }

    /// Keep the zoom in range and the image from leaving the view entirely.
    pub fn clamp(&mut self, view: [f64; 2]) {
        let fit = self.fit_zoom(view);
        self.zoom = self.zoom.clamp(fit * MIN_FIT, MAX_ZOOM.max(fit));
        for i in 0..2 {
            self.center[i] = self.center[i].clamp(0.0, self.image[i]);
        }
    }

    /// The image rectangle in view: (x0, y0, x1, y1) in image pixels, clipped to the image.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn visible(&self, view: [f64; 2]) -> [f64; 4] {
        let a = self.view_to_image([0.0, 0.0], view);
        let b = self.view_to_image(view, view);
        [a[0].max(0.0), a[1].max(0.0), b[0].min(self.image[0]), b[1].min(self.image[1])]
    }

    /// Image pixels per physical screen pixel (`ppp`: physical pixels per point).
    pub fn image_px_per_screen_px(&self, ppp: f64) -> f64 {
        1.0 / (self.zoom * ppp)
    }
}

/// The pyramid level to draw: the coarsest scale factor that still has at least one image pixel
/// per screen pixel (`scales` finest first, each a power of two).
pub fn pick_scale(scales: &[u32], image_px_per_screen_px: f64) -> u32 {
    let mut best = scales.first().copied().unwrap_or(1);
    for &s in scales {
        if s as f64 <= image_px_per_screen_px.max(1.0) {
            best = best.max(s);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: [f64; 2] = [1000.0, 800.0];

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn fit_shows_the_whole_image() {
        let mut c = Camera::new([4000.0, 2000.0]);
        c.fit(VIEW);
        assert!((c.zoom - 0.24).abs() < 1e-9);
        let v = c.visible(VIEW);
        assert_eq!(v, [0.0, 0.0, 4000.0, 2000.0]);
    }

    #[test]
    fn view_and_image_coordinates_are_inverse() {
        let mut c = Camera::new([4000.0, 2000.0]);
        c.zoom = 0.7;
        c.center = [1234.0, 567.0];
        for p in [[0.0, 0.0], [10.0, 790.0], [999.0, 1.0]] {
            assert!(close(c.image_to_view(c.view_to_image(p, VIEW), VIEW), p));
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut c = Camera::new([4000.0, 2000.0]);
        c.fit(VIEW);
        let at = [700.0, 300.0];
        let before = c.view_to_image(at, VIEW);
        c.zoom_about(3.0, at, VIEW);
        assert!(close(c.view_to_image(at, VIEW), before));
        c.zoom_about(1e9, at, VIEW);
        assert_eq!(c.zoom, MAX_ZOOM);
        c.zoom_about(1e-9, at, VIEW);
        assert!((c.zoom - c.fit_zoom(VIEW) * MIN_FIT).abs() < 1e-12);
    }

    #[test]
    fn pan_moves_and_clamps() {
        let mut c = Camera::new([4000.0, 2000.0]);
        c.zoom = 1.0;
        c.pan([100.0, 0.0], VIEW);
        assert_eq!(c.center, [1900.0, 1000.0]);
        c.pan([1e7, 1e7], VIEW);
        assert_eq!(c.center, [0.0, 0.0]);
    }

    #[test]
    fn scale_follows_resolution() {
        let s = [1, 2, 4, 8, 16];
        assert_eq!(pick_scale(&s, 0.5), 1);
        assert_eq!(pick_scale(&s, 1.0), 1);
        assert_eq!(pick_scale(&s, 3.9), 2);
        assert_eq!(pick_scale(&s, 4.0), 4);
        assert_eq!(pick_scale(&s, 1000.0), 16);
    }
}

//! Benchmark tour and screenshot automation (command-line options only).
use crate::app::NativeApp;
use std::time::Duration;

impl NativeApp {
    pub(crate) fn automate(&mut self, ctx: &egui::Context) {
        if self.script.is_some() {
            return;
        }
        if !self.is_settled() {
            self.settled_frames = 0;
            return;
        }
        self.settled_frames += 1;
        ctx.request_repaint();
        if self.settled_frames < 3 {
            return;
        }
        if self.opts.tour > 0 {
            let t = self.viewer.timings();
            if let (Some(p), Some(f), Some(page)) = (t.first_paint, t.full_view, self.viewer.page()) {
                if self.tour.last().map(|x| &x.0) != Some(&page.page) {
                    let ovl: Vec<String> = self
                        .overlays
                        .timings()
                        .iter()
                        .map(|(l, n, pts, build, vis)| format!("{{\"layer\": {l:?}, \"items\": {n}, \"points\": {pts}, \"build_ms\": {build:.1}, \"visible_ms\": {:.1}}}", vis.unwrap_or(-1.0)))
                        .collect();
                    println!("{{\"page\": {:?}, \"first_paint_ms\": {:.1}, \"full_view_ms\": {:.1}, \"overlays\": [{}]}}", page.page, p.as_secs_f64() * 1e3, f.as_secs_f64() * 1e3, ovl.join(", "));
                    self.tour.push((page.page.clone(), p, f));
                }
            }
            if self.tour.len() >= self.opts.tour || self.current.is_some_and(|i| i + 1 >= self.pages.len()) {
                self.opts.tour = 0;
                let n = self.tour.len().max(1) as f64;
                let avg = |f: fn(&(String, Duration, Duration)) -> Duration| self.tour.iter().map(|x| f(x).as_secs_f64() * 1e3).sum::<f64>() / n;
                println!("{{\"pages\": {}, \"avg_first_paint_ms\": {:.1}, \"avg_full_view_ms\": {:.1}}}", self.tour.len(), avg(|x| x.1), avg(|x| x.2));
                if self.opts.screenshot.is_none() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else {
                self.step(1);
            }
            return;
        }
        if let (Some(_), false) = (self.opts.screenshot.as_ref(), self.shot_requested) {
            if !self.overlays_ready() {
                return;
            }
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            ctx.request_repaint();
        }
    }

    /// Save the screenshot asked for in [`Self::automate`] when it arrives, then quit.
    /// Save screenshots when they arrive: a script's to its path (and carry on), the
    /// `--screenshot` one to its path (and quit).
    pub(crate) fn take_screenshot(&mut self, ctx: &egui::Context) {
        let shots: Vec<(Option<std::path::PathBuf>, std::sync::Arc<egui::ColorImage>)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Screenshot { image, user_data, .. } => {
                        let script = user_data.data.as_ref().and_then(|d| d.downcast_ref::<crate::script::run::ScriptShot>()).map(|s| s.0.clone());
                        Some((script, image.clone()))
                    }
                    _ => None,
                })
                .collect()
        });
        for (script, img) in shots {
            let path = match (&script, &self.opts.screenshot) {
                (Some(p), _) => p.clone(),
                (None, Some(p)) => p.clone(),
                (None, None) => continue,
            };
            let [w, h] = img.size;
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            match image::RgbaImage::from_raw(w as u32, h as u32, rgba).map(|i| i.save(&path)) {
                Some(Ok(())) => crate::applog::info(format!("screenshot written to {}", path.display())),
                other => crate::script::fail(format!("screenshot {} failed: {other:?}", path.display())),
            }
            if script.is_some() {
                self.script_shot_done();
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Everything wanted for the view is drawn: tiles, overlays, page data, imports started.
    pub(crate) fn is_settled(&self) -> bool {
        let viewer_waits = self.viewer_rect.is_some() && !self.viewer.is_settled() && self.viewer.page().is_some();
        !(viewer_waits || self.building.is_some() || self.filters.rendering_now() || !self.overlays.settled() || !self.import.settled() || self.page_data.loading || self.float_pending.is_some())
    }

    fn overlays_ready(&self) -> bool {
        self.overlays.settled()
    }
}

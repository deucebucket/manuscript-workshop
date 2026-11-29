//! The view tools over the page: orientation (rotation, mirror, flip), inverted colours, the
//! loupe, the context cone, the measuring tool, the text-line and grid overlays, cropping an item
//! and placing a note. One state, changed by commands (toolbar, palette, keys, script) and read by
//! the viewer. The floating view toolbar that shows them is in `viewbar.rs`; what they draw on the
//! page is in `pagetools.rs`. The item list of the toolbar comes from `design/viewer-toolbar.json`,
//! shared with the web app.
use crate::viewer::orient::Orient;
use serde::{Deserialize, Serialize};

/// The shared toolbar spec (also read by the web app).
pub const SPEC_JSON: &str = include_str!("../../../design/viewer-toolbar.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Spec {
    pub default_place: BarPlace,
    pub auto_hide_ms: u64,
    pub items: Vec<SpecItem>,
    pub filter_presets: Vec<Preset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SpecItem {
    pub id: String,
    #[serde(default)]
    pub kind: Option<String>,
    pub label: String,
    pub tooltip: String,
    /// Only with an assistant configured.
    #[serde(default)]
    pub assistant: bool,
    /// Only when the page has text lines with positions.
    #[serde(default)]
    pub lines: bool,
}

impl SpecItem {
    pub fn is_filter(&self) -> bool {
        self.kind.as_deref() == Some("filter")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Preset {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub recommended: bool,
}

pub fn spec() -> &'static Spec {
    static S: std::sync::OnceLock<Spec> = std::sync::OnceLock::new();
    S.get_or_init(|| serde_json::from_str(SPEC_JSON).expect("design/viewer-toolbar.json is valid (checked by tests)"))
}

/// Where the view toolbar sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BarPlace {
    /// Hovering over the page, movable.
    #[default]
    Float,
    /// A row above the page.
    Top,
    /// A row below the page.
    Bottom,
}

impl BarPlace {
    pub const ALL: [BarPlace; 3] = [BarPlace::Float, BarPlace::Top, BarPlace::Bottom];
    pub fn label(self) -> &'static str {
        match self {
            BarPlace::Float => "Float over the page",
            BarPlace::Top => "Dock above the page",
            BarPlace::Bottom => "Dock below the page",
        }
    }
}

/// What is kept between runs (in the workspace file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolsConf {
    #[serde(default)]
    pub orient: Orient,
    #[serde(default)]
    pub invert: bool,
    #[serde(default = "default_loupe_zoom")]
    pub loupe_zoom: f64,
    #[serde(default = "default_place")]
    pub place: BarPlace,
    /// Top-left corner of the floating bar as fractions of the viewer (None: top centre).
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
    #[serde(default)]
    pub auto_hide: bool,
    #[serde(default = "yes")]
    pub visible: bool,
    /// The filter a newly opened page is shown through (`original`: none).
    #[serde(default = "original")]
    pub open_filter: String,
}

fn default_loupe_zoom() -> f64 {
    3.0
}
fn default_place() -> BarPlace {
    spec().default_place
}
fn yes() -> bool {
    true
}
fn original() -> String {
    crate::filters::ORIGINAL.to_string()
}

impl Default for ToolsConf {
    fn default() -> Self {
        ToolsConf { orient: Orient::default(), invert: false, loupe_zoom: 3.0, place: default_place(), pos: None, auto_hide: false, visible: true, open_filter: original() }
    }
}

/// A tool that takes primary-button drags on the page (one at a time).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Mode {
    #[default]
    None,
    Measure,
    CropItem,
    AskRegion,
    PlaceNote,
    /// Click to stamp this tag.
    PlaceTag(String),
    /// Drag a box for this text line (layer, line label).
    MarkLine(String, String),
}

/// A measured segment in image pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    pub a: [f64; 2],
    pub b: [f64; 2],
}

impl Measure {
    pub fn length(&self) -> f64 {
        ((self.b[0] - self.a[0]).powi(2) + (self.b[1] - self.a[1]).powi(2)).sqrt()
    }

    /// Angle from the horizontal in degrees, counter-clockwise positive as on a protractor
    /// (image y points down), in -180..180.
    pub fn angle(&self) -> f64 {
        (-(self.b[1] - self.a[1])).atan2(self.b[0] - self.a[0]).to_degrees()
    }
}

/// A box dragged on the page, in image pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub a: [f64; 2],
    pub b: [f64; 2],
}

impl Drag {
    /// `[x, y, w, h]` as fractions of the image, clipped to it; `None` when too small.
    pub fn normalised(&self, image: [f64; 2]) -> Option<[f64; 4]> {
        let c = |v: f64, m: f64| v.clamp(0.0, m);
        let (x0, x1) = (c(self.a[0].min(self.b[0]), image[0]), c(self.a[0].max(self.b[0]), image[0]));
        let (y0, y1) = (c(self.a[1].min(self.b[1]), image[1]), c(self.a[1].max(self.b[1]), image[1]));
        if x1 - x0 < 4.0 || y1 - y0 < 4.0 || image[0] <= 0.0 || image[1] <= 0.0 {
            return None;
        }
        Some([x0 / image[0], y0 / image[1], (x1 - x0) / image[0], (y1 - y0) / image[1]])
    }
}

/// The view tools.
#[derive(Debug, Clone, Default)]
pub struct ViewTools {
    pub conf: ToolsConf,
    pub loupe: bool,
    pub cone: bool,
    pub lines: bool,
    pub grid: bool,
    pub mode: Mode,
    /// The free-angle slider is shown.
    pub angle_open: bool,
    pub measure: Option<Measure>,
    /// The box being dragged (crop, ask, mark line).
    pub drag: Option<Drag>,
    /// The text line selected (layer, line label), shown on the page and in the text pane.
    pub line: Option<(String, String)>,
}

impl ViewTools {
    pub fn new(conf: ToolsConf) -> ViewTools {
        ViewTools { conf, ..Default::default() }
    }

    /// Anything differs from the plain upright page (what "Reset" undoes).
    pub fn transformed(&self, filter_shown: &str) -> bool {
        !self.conf.orient.is_identity() || self.conf.invert || filter_shown != crate::filters::ORIGINAL
    }

    /// Switch a drag tool on, or off when it is already on.
    pub fn toggle_mode(&mut self, m: Mode) {
        self.drag = None;
        if self.mode == m {
            self.mode = Mode::None;
        } else {
            if m != Mode::Measure {
                self.measure = None;
            }
            self.mode = m;
        }
    }

    /// Escape: leave the tool, drop what it drew.
    pub fn cancel(&mut self) -> bool {
        let busy = self.mode != Mode::None || self.measure.is_some() || self.drag.is_some();
        self.mode = Mode::None;
        self.measure = None;
        self.drag = None;
        busy
    }

    pub fn reset_view(&mut self) {
        self.conf.orient.reset();
        self.conf.invert = false;
    }
}

/// Clamp a floating bar's top-left corner (fractions of the viewer) so a bar of `size` stays
/// inside a viewer of `view` points.
pub fn clamp_pos(pos: [f32; 2], size: [f32; 2], view: [f32; 2]) -> [f32; 2] {
    let fx = if view[0] > 0.0 { ((view[0] - size[0]).max(0.0) / view[0]).max(0.0) } else { 0.0 };
    let fy = if view[1] > 0.0 { ((view[1] - size[1]).max(0.0) / view[1]).max(0.0) } else { 0.0 };
    let ok = |v: f32, hi: f32| if v.is_finite() { v.clamp(0.0, hi) } else { 0.0 };
    [ok(pos[0], fx), ok(pos[1], fy)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_spec_parses_and_names_commands_the_app_has() {
        let s = spec();
        assert!(!s.items.is_empty() && s.auto_hide_ms > 0);
        assert_eq!(s.items.iter().filter(|i| i.is_filter()).count(), 1, "one filter picker");
        let reg = crate::commands::Registry::new(crate::commands::core::core());
        for i in s.items.iter().filter(|i| !i.is_filter()) {
            assert!(reg.get(&i.id).is_some(), "{} is in the toolbar spec but not a command", i.id);
            assert!(!i.label.is_empty() && !i.tooltip.is_empty());
        }
        assert_eq!(s.filter_presets.iter().filter(|p| p.recommended).count(), 1);
        for p in &s.filter_presets {
            let f = ws_filters::find(&p.id).unwrap_or_else(|| panic!("preset {} is not a built-in filter", p.id));
            assert_eq!(f.label, p.label, "the preset's name is the filter's name");
        }
        assert_eq!(s.filter_presets.iter().find(|p| p.recommended).unwrap().id, ws_filters::RECOMMENDED);
    }

    #[test]
    fn measuring_reads_like_a_protractor() {
        let m = Measure { a: [0.0, 0.0], b: [3.0, -4.0] };
        assert!((m.length() - 5.0).abs() < 1e-9);
        assert!((Measure { a: [0.0, 0.0], b: [10.0, 0.0] }.angle()).abs() < 1e-9);
        assert!((Measure { a: [0.0, 0.0], b: [0.0, -10.0] }.angle() - 90.0).abs() < 1e-9, "up the page is +90");
        assert!((Measure { a: [0.0, 0.0], b: [10.0, 10.0] }.angle() + 45.0).abs() < 1e-9);
    }

    #[test]
    fn drags_normalise_and_tiny_ones_are_dropped() {
        let img = [1000.0, 500.0];
        assert_eq!(Drag { a: [600.0, 400.0], b: [100.0, 100.0] }.normalised(img), Some([0.1, 0.2, 0.5, 0.6]));
        assert_eq!(Drag { a: [-50.0, -50.0], b: [2000.0, 2000.0] }.normalised(img), Some([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(Drag { a: [10.0, 10.0], b: [12.0, 200.0] }.normalised(img), None);
    }

    #[test]
    fn modes_toggle_and_escape_clears() {
        let mut t = ViewTools::default();
        t.toggle_mode(Mode::Measure);
        t.measure = Some(Measure { a: [0.0, 0.0], b: [1.0, 1.0] });
        t.toggle_mode(Mode::CropItem);
        assert_eq!(t.mode, Mode::CropItem);
        assert!(t.measure.is_none(), "another tool drops the measurement");
        t.toggle_mode(Mode::CropItem);
        assert_eq!(t.mode, Mode::None);
        assert!(!t.cancel());
        t.toggle_mode(Mode::PlaceNote);
        assert!(t.cancel() && t.mode == Mode::None);
        assert!(!t.transformed("original"));
        t.conf.orient.rotate_by(90.0);
        assert!(t.transformed("original"));
        t.reset_view();
        assert!(!t.transformed("original") && t.transformed("manuscript-ink"));
    }

    #[test]
    fn the_bar_stays_inside_the_viewer() {
        assert_eq!(clamp_pos([0.9, 0.9], [200.0, 50.0], [1000.0, 500.0]), [0.8, 0.9]);
        assert_eq!(clamp_pos([-1.0, f32::NAN], [200.0, 50.0], [1000.0, 500.0]), [0.0, 0.0]);
        assert_eq!(clamp_pos([0.5, 0.5], [2000.0, 50.0], [1000.0, 500.0])[0], 0.0, "wider than the view: left edge");
        let c = ToolsConf::default();
        assert_eq!((c.place, c.visible, c.open_filter.as_str()), (BarPlace::Float, true, "original"));
        let back: ToolsConf = serde_json::from_str("{}").unwrap();
        assert_eq!(back, c, "an old workspace file reads with the defaults");
    }
}

//! The design system: `workshop/design/tokens.json`, read at compile time, turned into egui
//! styles for the light and the dark theme. The same file generates the web's `tokens.css`
//! ([`css`]); tests check WCAG AA contrast of every text and background pair ([`contrast`]).
#[cfg(test)]
pub mod contrast;
#[cfg(test)]
pub mod css;
pub mod dock;
mod visuals;

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub use visuals::style;

/// The token file as shipped.
pub const TOKENS_JSON: &str = include_str!("../../../../design/tokens.json");

/// A colour written `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hex(pub [u8; 3]);

impl Hex {
    pub fn parse(s: &str) -> Option<Hex> {
        let h = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(Hex([b(0)?, b(2)?, b(4)?]))
    }

    pub fn color(self) -> egui::Color32 {
        egui::Color32::from_rgb(self.0[0], self.0[1], self.0[2])
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Hex, D::Error> {
        let s = String::deserialize(d)?;
        Hex::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("colour {s:?} is not #rrggbb")))
    }
}

/// Every token is parsed (a malformed file fails the tests) even where the app uses only some.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct Space {
    #[serde(rename = "1")]
    pub s1: f32,
    #[serde(rename = "2")]
    pub s2: f32,
    #[serde(rename = "3")]
    pub s3: f32,
    #[serde(rename = "4")]
    pub s4: f32,
    #[serde(rename = "6")]
    pub s6: f32,
    #[serde(rename = "8")]
    pub s8: f32,
    #[serde(rename = "10")]
    pub s10: f32,
    #[serde(rename = "12")]
    pub s12: f32,
}

/// Every token is parsed (a malformed file fails the tests) even where the app uses only some.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct Radius {
    pub sm: u8,
    pub md: u8,
    pub lg: u8,
    pub xl: u8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Sizes {
    pub control: f32,
    pub control_sm: f32,
    pub icon: f32,
    pub toolbar: f32,
    pub tab: f32,
    pub statusbar: f32,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct TypeStep {
    pub size: f32,
    pub line: f32,
    pub weight: u16,
}

/// Every token is parsed (a malformed file fails the tests) even where the app uses only some.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct TypeScale {
    pub caption: TypeStep,
    pub body: TypeStep,
    pub label: TypeStep,
    pub title: TypeStep,
    pub heading: TypeStep,
    pub mono: TypeStep,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Motion {
    pub fast: f32,
    pub normal: f32,
}

/// Every token is parsed (a malformed file fails the tests) even where the app uses only some.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct Focus {
    pub width: f32,
    pub offset: f32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Elevation {
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub alpha: f32,
}

/// Colour roles of one theme.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Palette {
    pub canvas: Hex,
    pub surface: Hex,
    pub sunken: Hex,
    pub raised: Hex,
    pub overlay: Hex,
    pub hover: Hex,
    pub selection: Hex,
    pub text: Hex,
    pub text_muted: Hex,
    pub accent: Hex,
    pub on_accent: Hex,
    pub focus: Hex,
    pub danger: Hex,
    pub warning: Hex,
    pub success: Hex,
    pub border: Hex,
    pub border_strong: Hex,
    pub shadow: Hex,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Themed<T> {
    pub light: T,
    pub dark: T,
}

impl<T> Themed<T> {
    pub fn get(&self, dark: bool) -> &T {
        if dark { &self.dark } else { &self.light }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Tokens {
    pub space: Space,
    pub radius: Radius,
    pub size: Sizes,
    #[serde(rename = "type")]
    pub typ: TypeScale,
    pub motion: Motion,
    pub focus: Focus,
    pub elevation: BTreeMap<String, Elevation>,
    pub color: Themed<Palette>,
    pub author: Themed<Vec<Hex>>,
}

impl Tokens {
    pub fn parse(text: &str) -> Result<Tokens, String> {
        serde_json::from_str(text).map_err(|e| format!("design/tokens.json: {e}"))
    }

    pub fn elevation(&self, level: &str) -> Elevation {
        self.elevation.get(level).copied().unwrap_or(Elevation { y: 0.0, blur: 0.0, spread: 0.0, alpha: 0.0 })
    }
}

/// The shipped tokens (a malformed file fails the test suite, so this cannot panic in a release).
pub fn tokens() -> &'static Tokens {
    static T: OnceLock<Tokens> = OnceLock::new();
    T.get_or_init(|| Tokens::parse(TOKENS_JSON).expect("design/tokens.json is valid (checked by tests)"))
}

/// Which theme to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    /// Follow the desktop's setting.
    System,
    Light,
    /// The default: manuscript images read best on a dark surround.
    #[default]
    Dark,
}

impl ThemePref {
    pub fn parse(s: &str) -> Option<ThemePref> {
        match s {
            "system" => Some(ThemePref::System),
            "light" => Some(ThemePref::Light),
            "dark" => Some(ThemePref::Dark),
            _ => None,
        }
    }
}

/// Install fonts (default faces plus the Phosphor icons) once.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
}

/// Apply both theme styles and the preference; call again when a setting changes.
pub fn apply(ctx: &egui::Context, pref: ThemePref, reduced_motion: bool) {
    let t = tokens();
    ctx.set_style_of(egui::Theme::Light, style(t, false, reduced_motion));
    ctx.set_style_of(egui::Theme::Dark, style(t, true, reduced_motion));
    ctx.set_theme(match pref {
        ThemePref::System => egui::ThemePreference::System,
        ThemePref::Light => egui::ThemePreference::Light,
        ThemePref::Dark => egui::ThemePreference::Dark,
    });
}

/// The palette of the theme in use.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    tokens().color.get(ui.visuals().dark_mode)
}

/// A stable colour for an author name.
pub fn author_colour(dark: bool, name: &str) -> egui::Color32 {
    let list = tokens().author.get(dark);
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    list.get(h as usize % list.len().max(1)).map_or(egui::Color32::GRAY, |c| c.color())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_tokens_parse_and_sit_on_the_grid() {
        let t = Tokens::parse(TOKENS_JSON).unwrap();
        for v in [t.space.s1, t.space.s2, t.space.s3, t.space.s4, t.space.s6, t.space.s8, t.size.control, t.size.control_sm, t.size.toolbar, t.size.tab, t.size.statusbar] {
            assert_eq!(v % 4.0, 0.0, "{v} is not on the 4 px grid");
        }
        assert_eq!(t.space.s1, 4.0, "4 px base");
        assert!(t.author.light.len() == t.author.dark.len() && !t.author.light.is_empty());
        assert!(t.motion.fast > 0.0 && t.motion.fast <= t.motion.normal && t.motion.normal <= 300.0, "subtle motion only");
    }

    #[test]
    fn hex_parsing_is_strict() {
        assert_eq!(Hex::parse("#0a0B0c"), Some(Hex([10, 11, 12])));
        for bad in ["0a0b0c", "#0a0b0", "#0a0b0g", "#0a0b0c0d", ""] {
            assert_eq!(Hex::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn author_colours_are_stable() {
        assert_eq!(author_colour(true, "reader"), author_colour(true, "reader"));
    }
}

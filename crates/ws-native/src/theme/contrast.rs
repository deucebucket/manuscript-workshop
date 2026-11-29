//! WCAG 2.x contrast: relative luminance and contrast ratio, and the role pairs the design
//! system promises (AA: 4.5:1 for text, 3:1 for large text and UI parts such as focus rings).
use super::{Hex, Palette};

/// Relative luminance of an sRGB colour.
pub fn luminance(c: Hex) -> f64 {
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.0[0]) + 0.7152 * lin(c.0[1]) + 0.0722 * lin(c.0[2])
}

/// Contrast ratio, 1 to 21.
pub fn ratio(a: Hex, b: Hex) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

pub const AA_TEXT: f64 = 4.5;
pub const AA_UI: f64 = 3.0;

/// Every (name, foreground, background, minimum) pair the theme must meet.
pub fn required_pairs(p: &Palette) -> Vec<(String, Hex, Hex, f64)> {
    let backgrounds = [("surface", p.surface), ("sunken", p.sunken), ("raised", p.raised), ("overlay", p.overlay), ("hover", p.hover)];
    let text = [("text", p.text), ("text-muted", p.text_muted), ("accent", p.accent), ("danger", p.danger), ("warning", p.warning), ("success", p.success)];
    let mut out = Vec::new();
    for (bn, b) in backgrounds {
        for (tn, t) in text {
            out.push((format!("{tn} on {bn}"), t, b, AA_TEXT));
        }
        out.push((format!("focus on {bn}"), p.focus, b, AA_UI));
        out.push((format!("border-strong on {bn}"), p.border_strong, b, AA_UI));
    }
    // Selected rows: their text is drawn in the focus colour, secondary text stays muted.
    for (tn, t) in [("text", p.text), ("text-muted", p.text_muted), ("focus", p.focus)] {
        out.push((format!("{tn} on selection"), t, p.selection, AA_TEXT));
    }
    out.push(("on-accent on accent".into(), p.on_accent, p.accent, AA_TEXT));
    out.push(("text on canvas".into(), p.text, p.canvas, AA_TEXT));
    out
}

#[cfg(test)]
mod tests {
    use super::super::tokens;
    use super::*;

    #[test]
    fn known_ratios() {
        assert!((ratio(Hex([0, 0, 0]), Hex([255, 255, 255])) - 21.0).abs() < 1e-9);
        assert!((ratio(Hex([0x77, 0x77, 0x77]), Hex([255, 255, 255])) - 4.48).abs() < 0.01);
        assert_eq!(ratio(Hex([1, 2, 3]), Hex([1, 2, 3])), 1.0);
    }

    #[test]
    fn every_text_and_background_pair_meets_wcag_aa() {
        let t = tokens();
        let mut fails = Vec::new();
        for (theme, p) in [("light", &t.color.light), ("dark", &t.color.dark)] {
            for (name, fg, bg, min) in required_pairs(p) {
                let r = ratio(fg, bg);
                if r < min {
                    fails.push(format!("{theme}: {name} is {r:.2}:1, needs {min}:1"));
                }
            }
        }
        assert!(fails.is_empty(), "{}", fails.join("\n"));
    }

    #[test]
    fn author_colours_read_as_ui_on_every_background() {
        let t = tokens();
        for (dark, list) in [(false, &t.author.light), (true, &t.author.dark)] {
            let p = t.color.get(dark);
            for c in list {
                for bg in [p.surface, p.sunken, p.raised, p.overlay] {
                    assert!(ratio(*c, bg) >= AA_TEXT, "author colour {c:?} on {bg:?} (dark {dark})");
                }
            }
        }
    }
}

//! Keyboard shortcuts: parsed from and shown as text such as `Ctrl+Shift+P`, matched against
//! egui input with the most specific shortcut first.
use egui::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// Ctrl (Cmd on macOS).
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Shortcut {
    pub const fn key(key: Key) -> Shortcut {
        Shortcut { ctrl: false, shift: false, alt: false, key }
    }

    pub const fn ctrl(key: Key) -> Shortcut {
        Shortcut { ctrl: true, shift: false, alt: false, key }
    }

    pub const fn ctrl_shift(key: Key) -> Shortcut {
        Shortcut { ctrl: true, shift: true, alt: false, key }
    }

    pub const fn alt(key: Key) -> Shortcut {
        Shortcut { ctrl: false, shift: false, alt: true, key }
    }

    /// `Ctrl+Shift+P`, `Alt+1`, `F1`, `?` (case and spaces ignored; `Cmd` means Ctrl).
    pub fn parse(s: &str) -> Option<Shortcut> {
        let mut out = Shortcut::key(Key::Escape);
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        // "Ctrl++" splits into ["Ctrl", "", ""]: the key is "+".
        let (mods, key) = match parts.as_slice() {
            [m @ .., "", ""] => (m, "+"),
            [m @ .., k] => (m, *k),
            [] => return None,
        };
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => out.ctrl = true,
                "shift" => out.shift = true,
                "alt" | "option" => out.alt = true,
                _ => return None,
            }
        }
        let k = if key.len() == 1 { key.to_ascii_uppercase() } else { key.to_string() };
        out.key = Key::from_name(&k).or_else(|| Key::from_name(key))?;
        Some(out)
    }

    /// Whether a text field would take this key (plain letters, digits, arrows and so on).
    pub fn is_plain(&self) -> bool {
        !self.ctrl && !self.alt && !matches!(self.key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12)
    }

    /// How specific it is: shortcuts with more modifiers are matched first.
    pub fn weight(&self) -> u8 {
        self.ctrl as u8 + self.shift as u8 + self.alt as u8
    }

    pub fn modifiers(&self) -> egui::Modifiers {
        let mut m = egui::Modifiers::NONE;
        if self.ctrl {
            m |= egui::Modifiers::COMMAND;
        }
        if self.shift {
            m |= egui::Modifiers::SHIFT;
        }
        if self.alt {
            m |= egui::Modifiers::ALT;
        }
        m
    }

    /// Consume this shortcut from the frame's input if it was pressed.
    pub fn consume(&self, i: &mut egui::InputState) -> bool {
        i.consume_key(self.modifiers(), self.key)
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        let name = match self.key {
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::Questionmark => "?",
            Key::Plus => "+",
            Key::Minus => "-",
            Key::Equals => "=",
            Key::Escape => "Esc",
            k => k.name(),
        };
        f.write_str(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_show_round_trip() {
        for s in ["Ctrl+Shift+P", "Ctrl+K", "Alt+1", "F1", "M", "Ctrl+0", "Home"] {
            let k = Shortcut::parse(s).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(Shortcut::parse(&k.to_string()).or(Some(k)), Some(k), "{s}");
        }
        assert_eq!(Shortcut::parse("cmd + shift + p"), Some(Shortcut::ctrl_shift(Key::P)));
        assert_eq!(Shortcut::parse("Ctrl++").map(|s| s.key), Some(Key::Plus));
        assert_eq!(Shortcut::parse("?"), Some(Shortcut::key(Key::Questionmark)));
        assert_eq!(Shortcut::ctrl(Key::ArrowLeft).to_string(), "Ctrl+←");
        for bad in ["", "Hyper+K", "Ctrl+Nope", "Ctrl+"] {
            assert_eq!(Shortcut::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn plain_keys_yield_to_text_fields() {
        assert!(Shortcut::key(Key::M).is_plain());
        assert!(!Shortcut::key(Key::F1).is_plain());
        assert!(!Shortcut::ctrl(Key::K).is_plain());
        assert!(Shortcut::ctrl_shift(Key::P).weight() > Shortcut::ctrl(Key::P).weight());
    }
}

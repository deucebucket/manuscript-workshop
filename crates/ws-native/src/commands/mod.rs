//! The command registry: every action of the app is registered once (id, label, icon, shortcut,
//! where it applies, when it is enabled, where it came from), and the menu bar, toolbars, context
//! menus, command palette, shortcut sheet and keyboard handling are all generated from it.
pub mod core;
pub mod palette;
pub(crate) mod run;
pub mod shortcut;

use crate::theme::ThemePref;
use crate::workspace::Panel;
pub use shortcut::Shortcut;
use std::collections::HashMap;

/// What the app looks like this frame, as far as commands care.
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    pub focused: Option<Panel>,
    pub open_panels: Vec<Panel>,
    pub has_manuscript: bool,
    pub page_open: bool,
    pub has_prev: bool,
    pub has_next: bool,
    /// An overlay item is selected.
    pub selection: bool,
    /// The page has overlay layers, and which of them are on.
    pub layers: Vec<String>,
    pub layers_on: Vec<String>,
    /// Image filters are on (a page is open and the config has image layers).
    pub filters: bool,
    /// The filter layer shown (`original` for the page image) and whether a split compare is on.
    pub filter_shown: String,
    pub comparing: bool,
    pub mirror: bool,
    /// View tools (see `viewtools.rs`).
    pub orient: crate::viewer::orient::Orient,
    pub invert: bool,
    pub loupe: bool,
    pub cone: bool,
    pub lines: bool,
    pub grid: bool,
    pub mode: crate::viewtools::Mode,
    pub angle_open: bool,
    /// Something differs from the plain upright page (rotation, mirror, flip, invert, filter).
    pub transformed: bool,
    /// The page has text lines with positions on the image.
    pub has_lines: bool,
    /// An assistant is configured (its commands are hidden otherwise).
    pub assistant: bool,
    pub bar_visible: bool,
    /// The transcription is drawn over the image.
    pub text_over: bool,
    pub bar_auto_hide: bool,

    pub theme: ThemePref,
    pub dark: bool,
    pub reduced_motion: bool,
    pub perf: bool,
    /// A web app address is known (for "Open in browser").
    pub web: bool,
    pub jobs_finished: bool,
    pub pending_addons: bool,
    pub log_lines: bool,
}

/// A condition on [`Ctx`].
#[derive(Debug, Clone)]
pub enum When {
    Always,
    Test(fn(&Ctx) -> bool),
    /// This panel has focus.
    Focused(Panel),
    /// This panel is somewhere in the layout.
    PanelOpen(Panel),
    LayerOn(String),
    /// This filter layer is shown.
    FilterShown(String),
    Theme(ThemePref),
}

impl When {
    pub fn eval(&self, c: &Ctx) -> bool {
        match self {
            When::Always => true,
            When::Test(f) => f(c),
            When::Focused(p) => c.focused.as_ref() == Some(p),
            When::PanelOpen(p) => c.open_panels.contains(p),
            When::LayerOn(l) => c.layers_on.contains(l),
            When::FilterShown(f) => c.filters && c.filter_shown == *f,
            When::Theme(t) => c.theme == *t,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Core,
    Addon(String),
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Origin::Core => f.write_str("core"),
            Origin::Addon(id) => write!(f, "addon:{id}"),
        }
    }
}

/// Menu a command is listed in (also the section of the shortcut sheet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    File,
    Page,
    View,
    Layers,
    Filters,
    Tools,
    Panels,
    Layout,
    Theme,
    Addons,
    Help,
}

impl Group {
    pub const ALL: [Group; 11] = [Group::File, Group::Page, Group::View, Group::Layers, Group::Filters, Group::Tools, Group::Panels, Group::Layout, Group::Theme, Group::Addons, Group::Help];

    pub fn title(self) -> &'static str {
        match self {
            Group::File => "File",
            Group::Page => "Page",
            Group::View => "View",
            Group::Layers => "Layers",
            Group::Filters => "Filters",
            Group::Tools => "Tools",
            Group::Panels => "Panels",
            Group::Layout => "Layout",
            Group::Theme => "Theme",
            Group::Addons => "Add-ons",
            Group::Help => "Help",
        }
    }
}

/// Context menus a command appears in.
pub mod place {
    pub const VIEWER: u8 = 1;
    pub const PAGES: u8 = 2;
    pub const TOOLBAR: u8 = 4;
}

#[derive(Debug, Clone)]
pub struct Command {
    pub id: String,
    pub label: String,
    pub icon: &'static str,
    /// Extra words the palette matches.
    pub keywords: String,
    /// The first one is shown; all of them work.
    pub shortcuts: Vec<Shortcut>,
    pub group: Group,
    /// Where it applies (listed and runnable only then).
    pub context: When,
    /// Whether it can run now (listed but greyed out otherwise).
    pub enabled: When,
    /// A toggle's state, shown as a check mark.
    pub checked: Option<When>,
    pub origin: Origin,
    /// Bit set of [`place`] values.
    pub places: u8,
}

impl Command {
    pub fn new(id: &str, label: &str, icon: &'static str, group: Group) -> Command {
        Command { id: id.into(), label: label.into(), icon, keywords: String::new(), shortcuts: Vec::new(), group, context: When::Always, enabled: When::Always, checked: None, origin: Origin::Core, places: 0 }
    }
    pub fn keys(mut self, k: &[Shortcut]) -> Command {
        self.shortcuts = k.to_vec();
        self
    }
    pub fn words(mut self, w: &str) -> Command {
        self.keywords = w.into();
        self
    }
    pub fn context(mut self, w: When) -> Command {
        self.context = w;
        self
    }
    pub fn enabled(mut self, w: When) -> Command {
        self.enabled = w;
        self
    }
    pub fn checked(mut self, w: When) -> Command {
        self.checked = Some(w);
        self
    }
    pub fn places(mut self, p: u8) -> Command {
        self.places = p;
        self
    }
    pub fn applies(&self, c: &Ctx) -> bool {
        self.context.eval(c)
    }
    pub fn can_run(&self, c: &Ctx) -> bool {
        self.context.eval(c) && self.enabled.eval(c)
    }
    pub fn is_checked(&self, c: &Ctx) -> Option<bool> {
        self.checked.as_ref().map(|w| w.eval(c))
    }
    pub fn shortcut_text(&self) -> String {
        self.shortcuts.first().map(|s| s.to_string()).unwrap_or_default()
    }
    /// Tooltip: label and shortcut.
    pub fn hint(&self) -> String {
        match self.shortcuts.first() {
            Some(s) => format!("{} ({s})", self.label),
            None => self.label.clone(),
        }
    }
}

/// All commands: the core ones, then the dynamic ones (layers, panels of add-ons, saved layouts,
/// manuscripts) and add-on commands, rebuilt when what they depend on changes.
#[derive(Default)]
pub struct Registry {
    cmds: Vec<Command>,
    index: HashMap<String, usize>,
    core_len: usize,
    /// Add-on shortcuts that were dropped because they were taken.
    pub dropped: Vec<String>,
}

impl Registry {
    pub fn new(core: Vec<Command>) -> Registry {
        let mut r = Registry { core_len: core.len(), ..Default::default() };
        r.cmds = core;
        r.reindex();
        r
    }

    fn reindex(&mut self) {
        self.index = self.cmds.iter().enumerate().map(|(i, c)| (c.id.clone(), i)).collect();
    }

    /// Replace everything that is not core. A shortcut that is already taken (by core, or by an
    /// earlier command in `extra`) is removed from the newcomer: core shortcuts always win.
    pub fn set_extra(&mut self, extra: Vec<Command>) {
        self.cmds.truncate(self.core_len);
        self.dropped.clear();
        for mut c in extra {
            if self.cmds.iter().any(|x| x.id == c.id) {
                self.dropped.push(format!("{}: duplicate command id", c.id));
                continue;
            }
            let taken: Vec<Shortcut> = c.shortcuts.iter().copied().filter(|s| self.owner_of(*s).is_some()).collect();
            for s in taken {
                self.dropped.push(format!("{}: shortcut {s} is taken by {}", c.id, self.owner_of(s).unwrap_or_default()));
                c.shortcuts.retain(|x| *x != s);
            }
            self.cmds.push(c);
        }
        self.reindex();
    }

    fn owner_of(&self, s: Shortcut) -> Option<String> {
        self.cmds.iter().find(|c| c.shortcuts.contains(&s)).map(|c| c.id.clone())
    }

    pub fn get(&self, id: &str) -> Option<&Command> {
        self.index.get(id).map(|&i| &self.cmds[i])
    }

    pub fn all(&self) -> &[Command] {
        &self.cmds
    }

    /// Commands that apply now, in registry order.
    pub fn applicable<'a>(&'a self, c: &'a Ctx) -> impl Iterator<Item = &'a Command> + 'a {
        self.cmds.iter().filter(move |x| x.applies(c))
    }

    /// Pairs of commands that share a shortcut (must be empty for core; tested).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn conflicts(&self) -> Vec<(Shortcut, String, String)> {
        let mut seen: HashMap<Shortcut, &str> = HashMap::new();
        let mut out = Vec::new();
        for c in &self.cmds {
            for s in &c.shortcuts {
                if let Some(other) = seen.insert(*s, &c.id) {
                    out.push((*s, other.to_string(), c.id.clone()));
                }
            }
        }
        out
    }

    /// Shortcuts pressed this frame, most specific first; plain keys are skipped while a text
    /// field has the keyboard. Only commands that can run are returned.
    pub fn pressed(&self, input: &mut egui::InputState, c: &Ctx, typing: bool) -> Vec<String> {
        let mut keys: Vec<(&Shortcut, &Command)> = self.cmds.iter().flat_map(|cmd| cmd.shortcuts.iter().map(move |s| (s, cmd))).collect();
        keys.sort_by_key(|(s, _)| std::cmp::Reverse(s.weight()));
        let mut out = Vec::new();
        for (s, cmd) in keys {
            if typing && s.is_plain() {
                continue;
            }
            if cmd.can_run(c) && s.consume(input) && !out.contains(&cmd.id) {
                out.push(cmd.id.clone());
            }
        }
        out
    }
}

/// An add-on's command as the registry holds it: `addon:<addon>:<command>`.
pub fn addon_command_id(addon: &str, cmd: &str) -> String {
    format!("addon:{addon}:{cmd}")
}

/// Split an add-on command id into (add-on, command).
pub fn parse_addon_command(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("addon:")?.split_once(':')
}

#[cfg(test)]
mod tests;

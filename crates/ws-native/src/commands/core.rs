//! The core commands. Everything the app can do is here once; dynamic ones (one per overlay
//! layer, add-on panel, saved layout and manuscript) come from [`dynamic`].
use super::{place, Command, Ctx, Group, Origin, Shortcut, When};
use crate::theme::ThemePref;
use crate::workspace::Panel;
use egui::Key;
use egui_phosphor::regular as ic;

fn page(c: &Ctx) -> bool {
    c.page_open
}
fn manuscript(c: &Ctx) -> bool {
    c.has_manuscript
}
fn prev(c: &Ctx) -> bool {
    c.has_prev
}
fn next(c: &Ctx) -> bool {
    c.has_next
}
fn layers(c: &Ctx) -> bool {
    c.page_open && !c.layers.is_empty()
}
fn overlays_on(c: &Ctx) -> bool {
    !c.layers_on.is_empty()
}
fn filters(c: &Ctx) -> bool {
    c.filters
}
fn comparing(c: &Ctx) -> bool {
    c.filters && c.comparing
}
fn filtered(c: &Ctx) -> bool {
    c.filters && (c.comparing || c.filter_shown != crate::filters::ORIGINAL)
}
fn mirror(c: &Ctx) -> bool {
    c.mirror
}
fn selection(c: &Ctx) -> bool {
    c.selection
}
fn focused_some(c: &Ctx) -> bool {
    c.focused.is_some()
}
fn jobs_finished(c: &Ctx) -> bool {
    c.jobs_finished
}
fn log_lines(c: &Ctx) -> bool {
    c.log_lines
}
fn pending(c: &Ctx) -> bool {
    c.pending_addons
}
fn dark(c: &Ctx) -> bool {
    c.dark
}
fn reduced(c: &Ctx) -> bool {
    c.reduced_motion
}
fn perf(c: &Ctx) -> bool {
    c.perf
}
fn rotated(c: &Ctx) -> bool {
    c.orient.rotation != 0.0
}
fn free_angle(c: &Ctx) -> bool {
    c.angle_open || c.orient.rotation % 90.0 != 0.0
}
fn upside_down(c: &Ctx) -> bool {
    c.orient.rotation.abs() == 180.0
}
fn flip_v(c: &Ctx) -> bool {
    c.orient.flip_v
}
fn invert(c: &Ctx) -> bool {
    c.invert
}
fn loupe(c: &Ctx) -> bool {
    c.loupe
}
fn cone(c: &Ctx) -> bool {
    c.cone
}
fn lines_on(c: &Ctx) -> bool {
    c.lines
}
fn grid(c: &Ctx) -> bool {
    c.grid
}
fn lined_page(c: &Ctx) -> bool {
    c.page_open && c.has_lines
}
fn measuring(c: &Ctx) -> bool {
    c.mode == crate::viewtools::Mode::Measure
}
fn cropping(c: &Ctx) -> bool {
    c.mode == crate::viewtools::Mode::CropItem
}
fn asking(c: &Ctx) -> bool {
    c.mode == crate::viewtools::Mode::AskRegion
}
fn placing(c: &Ctx) -> bool {
    c.mode == crate::viewtools::Mode::PlaceNote
}
fn assistant_page(c: &Ctx) -> bool {
    c.assistant && c.page_open
}
fn transformed(c: &Ctx) -> bool {
    c.page_open && c.transformed
}
fn bar(c: &Ctx) -> bool {
    c.bar_visible
}
fn bar_hide(c: &Ctx) -> bool {
    c.bar_auto_hide
}
fn text_over(c: &Ctx) -> bool {
    c.text_over
}
fn web_page(c: &Ctx) -> bool {
    c.web && c.page_open
}

/// Layout presets: id suffix, label, icon.
pub const PRESETS: [(&str, &str, &str); 3] = [("reading", "Reading", ic::BOOK_OPEN), ("transcribing", "Transcribing", ic::PENCIL_LINE), ("comparing", "Comparing", ic::COLUMNS)];

pub fn core() -> Vec<Command> {
    use Shortcut as S;
    let pg = When::Test(page);
    let ms = When::Test(manuscript);
    let mut v = vec![
        Command::new("library.add", "Add manuscript…", ic::PLUS, Group::File).keys(&[S::ctrl(Key::O)]).words("import new folder link manifest pdf zip drop").places(place::PAGES | place::TOOLBAR),
        Command::new("library.add_text", "Add text to manuscript…", ic::FILE_TEXT, Group::File).keys(&[S::ctrl_shift(Key::T)]).words("transcription import tei alto hocr").enabled(ms.clone()).places(place::PAGES),
        Command::new("library.remove", "Remove manuscript…", ic::TRASH, Group::File).words("delete undo import").enabled(ms.clone()).places(place::PAGES),
        Command::new("app.quit", "Quit", ic::SIGN_OUT, Group::File).keys(&[S::ctrl(Key::Q)]).words("exit close"),
        Command::new("page.prev", "Previous page", ic::CARET_LEFT, Group::Page).keys(&[S::key(Key::ArrowLeft), S::key(Key::PageUp)]).words("back turn").enabled(When::Test(prev)).places(place::VIEWER | place::TOOLBAR),
        Command::new("page.next", "Next page", ic::CARET_RIGHT, Group::Page).keys(&[S::key(Key::ArrowRight), S::key(Key::PageDown)]).words("forward turn").enabled(When::Test(next)).places(place::VIEWER | place::TOOLBAR),
        Command::new("page.first", "First page", ic::CARET_DOUBLE_LEFT, Group::Page).keys(&[S::ctrl(Key::Home)]).enabled(When::Test(prev)),
        Command::new("page.last", "Last page", ic::CARET_DOUBLE_RIGHT, Group::Page).keys(&[S::ctrl(Key::End)]).enabled(When::Test(next)),
        Command::new("page.goto", "Go to page…", ic::HASH, Group::Page).keys(&[S::ctrl(Key::G)]).words("jump find folio").enabled(ms.clone()).places(place::PAGES),
        Command::new("page.open", "Open page", ic::IMAGE, Group::Page).words("show view").context(When::Focused(Panel::Library)).enabled(ms.clone()).places(place::PAGES),
        Command::new("page.copy_ref", "Copy page reference", ic::COPY, Group::Page).keys(&[S::ctrl_shift(Key::C)]).words("clipboard id link").enabled(pg.clone()).places(place::VIEWER | place::PAGES),
        Command::new("page.open_web", "Open in browser", ic::GLOBE, Group::Page).words("web app notes findings filters").enabled(When::Test(web_page)).places(place::VIEWER | place::PAGES),
        Command::new("page.refresh", "Reload page data", ic::ARROWS_CLOCKWISE, Group::Page).keys(&[S::key(Key::F5)]).words("refresh texts notes findings layers").enabled(pg.clone()),
        Command::new("view.fit", "Fit page", ic::FRAME_CORNERS, Group::View).keys(&[S::key(Key::Home)]).words("zoom whole reset").enabled(pg.clone()).places(place::VIEWER | place::TOOLBAR),
        Command::new("view.zoom_in", "Zoom in", ic::MAGNIFYING_GLASS_PLUS, Group::View).keys(&[S::ctrl(Key::Equals), S::ctrl(Key::Plus), S::key(Key::Plus)]).words("bigger magnify").enabled(pg.clone()).places(place::VIEWER | place::TOOLBAR),
        Command::new("view.zoom_out", "Zoom out", ic::MAGNIFYING_GLASS_MINUS, Group::View).keys(&[S::ctrl(Key::Minus), S::key(Key::Minus)]).words("smaller").enabled(pg.clone()).places(place::VIEWER | place::TOOLBAR),
        Command::new("view.actual", "Actual pixels", ic::ARROWS_OUT, Group::View).keys(&[S::ctrl(Key::Num0)]).words("100% one to one zoom").enabled(pg.clone()).places(place::VIEWER),
        Command::new("view.mirror", "Mirror page", ic::FLIP_HORIZONTAL, Group::View).keys(&[S::key(Key::M)]).words("flip reverse horizontal").enabled(pg.clone()).checked(When::Test(mirror)).places(place::VIEWER | place::TOOLBAR),
        Command::new("layers.toggle_all", "Show overlays", ic::STACK, Group::Layers).keys(&[S::key(Key::O)]).words("layers overlay toggle all hide").enabled(When::Test(layers)).checked(When::Test(overlays_on)).places(place::VIEWER | place::TOOLBAR),
        Command::new("view.rotate_left", "Rotate left 90°", ic::ARROW_COUNTER_CLOCKWISE, Group::View).keys(&[S::key(Key::OpenBracket)]).words("turn anticlockwise orientation").enabled(pg.clone()).places(place::VIEWER),
        Command::new("view.rotate_right", "Rotate right 90°", ic::ARROW_CLOCKWISE, Group::View).keys(&[S::key(Key::CloseBracket)]).words("turn clockwise orientation").enabled(pg.clone()).places(place::VIEWER),
        Command::new("view.upside_down", "Turn upside down", ic::ARROWS_CLOCKWISE, Group::View).words("rotate 180 orientation").enabled(pg.clone()).checked(When::Test(upside_down)).places(place::VIEWER),
        Command::new("view.rotate_reset", "Upright (no rotation)", ic::ARROW_UP, Group::View).words("rotate 0 straight orientation").enabled(When::Test(rotated)).places(place::VIEWER),
        Command::new("view.rotate_free", "Rotate by any angle…", ic::ANGLE, Group::View).words("angle slider free rotation degrees").enabled(pg.clone()).checked(When::Test(free_angle)),
        Command::new("view.flip_v", "Flip top to bottom", ic::FLIP_VERTICAL, Group::View).words("flip vertical upside").enabled(pg.clone()).checked(When::Test(flip_v)).places(place::VIEWER),
        Command::new("view.invert", "Invert colours", ic::CIRCLE_HALF_TILT, Group::View).keys(&[S::key(Key::I)]).words("negative colours").enabled(pg.clone()).checked(When::Test(invert)).places(place::VIEWER),
        Command::new("view.loupe", "Magnifier under the pointer", ic::MAGNIFYING_GLASS, Group::View).keys(&[S::key(Key::L)]).words("loupe lens zoom glass").enabled(pg.clone()).checked(When::Test(loupe)).places(place::VIEWER),
        Command::new("view.reset", "Reset orientation and filter", ic::ARROW_U_UP_LEFT, Group::View).words("undo rotation mirror flip invert filter").enabled(When::Test(transformed)).places(place::VIEWER),
        Command::new("viewbar.toggle", "Show the view toolbar", ic::TOOLBOX, Group::View).keys(&[S::ctrl_shift(Key::V)]).words("floating hovering tools bar").checked(When::Test(bar)),
        Command::new("viewbar.auto_hide", "Hide the view toolbar automatically", ic::EYE_SLASH, Group::View).words("floating toolbar fade").checked(When::Test(bar_hide)),
        Command::new("tools.cone", "Context cone (words above and left)", ic::TRIANGLE, Group::Tools).words("spatial neighbours context words").enabled(When::Test(lined_page)).checked(When::Test(cone)).places(place::VIEWER),
        Command::new("tools.measure", "Measure distance and angle", ic::RULER, Group::Tools).keys(&[S::key(Key::R)]).words("ruler length angle protractor").enabled(pg.clone()).checked(When::Test(measuring)).places(place::VIEWER),
        Command::new("tools.lines", "Show text line positions", ic::ROWS, Group::Tools).words("line boxes map transcription").enabled(When::Test(lined_page)).checked(When::Test(lines_on)).places(place::VIEWER),
        Command::new("tools.grid", "Show a grid over the page", ic::GRID_FOUR, Group::Tools).words("ruled guides tenths").enabled(pg.clone()).checked(When::Test(grid)).places(place::VIEWER),
        Command::new("items.crop", "Crop an item to the shelf", ic::CROP, Group::Tools).words("save motif object shelf region").enabled(pg.clone()).checked(When::Test(cropping)).places(place::VIEWER),
        Command::new("note.add", "Add a note", ic::MAP_PIN_PLUS, Group::Tools).keys(&[S::key(Key::N)]).words("pin annotate comment").enabled(pg.clone()).checked(When::Test(placing)).places(place::VIEWER),
        Command::new("chat.crop", "Ask about a region…", ic::SELECTION_PLUS, Group::Tools).words("assistant crop region question").context(When::Test(assistant_page)).checked(When::Test(asking)).places(place::VIEWER),
        Command::new("chat.send_view", "Ask about this view", ic::PAPER_PLANE_TILT, Group::Tools).words("assistant send screen").context(When::Test(assistant_page)).places(place::VIEWER),
        Command::new("text.over_image", "Show the text over the image", ic::TEXT_AA, Group::Tools).words("transcription overlay font lines boxes").enabled(When::Test(lined_page)).checked(When::Test(text_over)),
        Command::new("fonts.add", "Add a font for this manuscript…", ic::TEXT_AA, Group::File).words("font pack ttf otf woff script overlay").enabled(ms.clone()),
        Command::new("fonts.manage", "Manage fonts…", ic::TEXT_AA, Group::File).words("font pack remove broken set aside quarantine"),
        Command::new("filter.next", "Next filter", ic::CARET_CIRCLE_RIGHT, Group::Filters).keys(&[S::key(Key::Period)]).words("image filter layer enhance contrast flip").enabled(When::Test(filters)).places(place::VIEWER),
        Command::new("filter.prev", "Previous filter", ic::CARET_CIRCLE_LEFT, Group::Filters).keys(&[S::key(Key::Comma)]).words("image filter layer enhance contrast flip back").enabled(When::Test(filters)).places(place::VIEWER),
        Command::new("filter.original", "Show original", ic::IMAGE_SQUARE, Group::Filters).keys(&[S::key(Key::Num0)]).words("image filter none plain reset").enabled(When::Test(filtered)).places(place::VIEWER),
        Command::new("filter.compare", "Compare filters (split view)", ic::SQUARE_SPLIT_HORIZONTAL, Group::Filters).keys(&[S::key(Key::C)]).words("image filter split side by side divider before after").enabled(When::Test(filters)).checked(When::Test(comparing)).places(place::VIEWER | place::TOOLBAR),
        Command::new("filter.swap", "Swap compared filters", ic::ARROWS_LEFT_RIGHT, Group::Filters).words("image filter split exchange sides").enabled(When::Test(comparing)),
        Command::new("layers.clear_selection", "Clear selection", ic::X_CIRCLE, Group::Layers).keys(&[S::key(Key::Escape)]).words("deselect item").context(When::Test(selection)).places(place::VIEWER),
        Command::new("view.close_panel", "Close panel", ic::X, Group::Panels).keys(&[S::ctrl(Key::W)]).words("tab hide").enabled(When::Test(focused_some)),
        Command::new("view.float_panel", "Float panel in a window", ic::ARROW_SQUARE_OUT, Group::Panels).keys(&[S::ctrl_shift(Key::F)]).words("tear off detach undock window").enabled(When::Test(focused_some)),
        Command::new("layout.save_as", "Save layout as…", ic::FLOPPY_DISK, Group::Layout).words("workspace preset store"),
        Command::new("layout.reset", "Reset layout", ic::ARROW_COUNTER_CLOCKWISE, Group::Layout).words("default workspace restore"),
        Command::new("toolbar.customize", "Customize toolbars…", ic::WRENCH, Group::View).words("toolbar edit buttons add remove reorder"),
        Command::new("theme.toggle", "Switch light and dark", ic::CIRCLE_HALF, Group::Theme).keys(&[S::ctrl_shift(Key::L)]).words("theme dark light mode appearance").checked(When::Test(dark)),
        Command::new("theme.system", "Follow system theme", ic::DESKTOP, Group::Theme).words("appearance auto").checked(When::Theme(ThemePref::System)),
        Command::new("theme.light", "Light theme", ic::SUN, Group::Theme).words("appearance").checked(When::Theme(ThemePref::Light)),
        Command::new("theme.dark", "Dark theme", ic::MOON, Group::Theme).words("appearance night").checked(When::Theme(ThemePref::Dark)),
        Command::new("view.perf", "Show performance details", ic::GAUGE, Group::View).words("debug telemetry timings memory status").checked(When::Test(perf)),
        Command::new("view.reduce_motion", "Reduce motion", ic::WAVE_SINE, Group::Theme).words("animation accessibility calm").checked(When::Test(reduced)),
        Command::new("addons.review", "Review add-on approvals", ic::SHIELD_CHECK, Group::Addons).words("approve permissions pending").context(When::Test(pending)),
        Command::new("jobs.dismiss_finished", "Dismiss finished jobs", ic::CHECKS, Group::View).words("imports clear").context(When::Focused(Panel::Jobs)).enabled(When::Test(jobs_finished)).places(place::TOOLBAR),
        Command::new("log.clear", "Clear log", ic::BROOM, Group::View).context(When::Focused(Panel::Log)).enabled(When::Test(log_lines)).places(place::TOOLBAR),
        Command::new("log.copy", "Copy log", ic::CLIPBOARD_TEXT, Group::View).words("clipboard").context(When::Focused(Panel::Log)).enabled(When::Test(log_lines)).places(place::TOOLBAR),
        Command::new("palette.open", "Command palette…", ic::COMMAND, Group::Help).keys(&[S::ctrl(Key::K), S::ctrl_shift(Key::P)]).words("search run action find").places(place::TOOLBAR),
        Command::new("help.shortcuts", "Keyboard shortcuts", ic::KEYBOARD, Group::Help).keys(&[S::key(Key::F1), S::key(Key::Questionmark)]).words("help keys cheat sheet"),
    ];
    for (i, p) in Panel::CORE.iter().enumerate() {
        let mut c = Command::new(&format!("view.show.{}", p.id()), &format!("{} panel", p.title()), p.icon(), Group::Panels).words("show focus open tab").checked(When::PanelOpen(p.clone()));
        if i < 9 {
            c.shortcuts = vec![S::alt(num_key(i + 1))];
        }
        v.push(c);
    }
    for (i, (id, label, icon)) in PRESETS.iter().enumerate() {
        v.push(Command::new(&format!("layout.{id}"), &format!("{label} layout"), icon, Group::Layout).keys(&[Shortcut { ctrl: true, shift: false, alt: true, key: num_key(i + 1) }]).words("workspace preset arrange"));
    }
    v
}

fn num_key(n: usize) -> Key {
    [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9][n % 10]
}

/// What the dynamic commands are made from.
#[derive(Default, Hash)]
pub struct DynamicInputs {
    pub layers: Vec<String>,
    /// (id, label) of every image filter the page can be shown through (the original excluded).
    pub filters: Vec<(String, String)>,
    /// (id, name) of every add-on, for its panel.
    pub addons: Vec<(String, String)>,
    pub saved_layouts: Vec<String>,
    /// (index, title) of every manuscript.
    pub manuscripts: Vec<String>,
}

pub fn dynamic(d: &DynamicInputs) -> Vec<Command> {
    let mut v = Vec::new();
    for l in &d.layers {
        v.push(Command::new(&format!("layers.toggle.{l}"), &format!("Layer: {l}"), ic::STACK, Group::Layers).words("overlay show hide").context(When::Test(page)).checked(When::LayerOn(l.clone())));
    }
    for (id, label) in &d.filters {
        v.push(Command::new(&format!("filter.show.{id}"), &format!("Filter: {label}"), ic::SLIDERS_HORIZONTAL, Group::Filters).words("image filter layer show enhance").context(When::Test(filters)).checked(When::FilterShown(id.clone())));
    }
    for (id, name) in &d.addons {
        let p = Panel::Addon(id.clone());
        v.push(Command::new(&format!("view.show.{}", p.id()), &format!("{name} panel"), ic::PUZZLE_PIECE, Group::Panels).words("add-on addon show").checked(When::PanelOpen(p)));
    }
    for name in &d.saved_layouts {
        v.push(Command::new(&format!("layout.saved.{name}"), &format!("Layout: {name}"), ic::SQUARES_FOUR, Group::Layout).words("workspace saved"));
    }
    for (i, title) in d.manuscripts.iter().enumerate() {
        v.push(Command::new(&format!("library.open.{i}"), &format!("Open manuscript: {title}"), ic::BOOKS, Group::File).words("switch library"));
    }
    v
}

/// An add-on's command (from its panel reply). `context` is `page`, `selection`, `panel` or
/// anything else for always.
pub fn addon_command(addon: &str, cmd: &ws_addon_sdk::ToolCommand) -> Command {
    let context = match cmd.context.as_deref() {
        Some("page") => When::Test(page),
        Some("selection") => When::Test(selection),
        Some("panel") => When::Focused(Panel::Addon(addon.to_string())),
        _ => When::Always,
    };
    let mut c = Command::new(&super::addon_command_id(addon, &cmd.id), &cmd.label, ic::PUZZLE_PIECE, Group::Addons).context(context).words(&format!("add-on {addon}"));
    c.origin = Origin::Addon(addon.to_string());
    c.shortcuts = cmd.shortcut.as_deref().and_then(Shortcut::parse).into_iter().collect();
    c
}

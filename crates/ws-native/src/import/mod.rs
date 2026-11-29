//! Importing from the native app: the Add button and window-wide drop target, the Add window
//! (link or path, search, catalogue, preview form), the jobs strip, adding a text to a
//! manuscript, and removing a manuscript. All real work runs on background threads
//! ([`worker::Bg`]); this module only holds state, draws, and passes messages.
mod add_window;
mod catalogue;
mod classify;
pub mod env;
mod form;
mod jobs;
mod msgs;
mod remove;
mod search;
mod texts;
mod windows;
mod worker;

use add_window::{AddAction, AddState, Tab};
use classify::AddInput;
use env::ImportEnv;
use form::PreviewForm;
use jobs::JobBoard;
use remove::{RemoveAction, RemoveState};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use texts::{TextAction, TextState};
use worker::{Bg, Msg, Pick};

/// What the app has to do after the import UI changed something.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// Reload the manuscript list, and the page list when the open manuscript is in `pages_of`.
    Reload { pages_of: Vec<String> },
    /// Reload, then show this manuscript.
    Select(String),
    /// A manuscript was removed.
    Removed(String),
}

/// The manuscript open in the viewer, as the import UI needs to know it.
#[derive(Clone, Copy)]
pub struct Current<'a> {
    pub slug: &'a str,
    pub title: &'a str,
}

/// Options for automation: open the Add window on an input at start (`--add`), and start it.
#[derive(Debug, Clone, Default)]
pub struct AddFlags {
    pub input: Option<String>,
    pub start: bool,
}

pub struct ImportUi {
    bg: Bg,
    rx: Receiver<Msg>,
    add: AddState,
    board: JobBoard,
    /// The job started from the Add window: its manuscript is shown once it has a page.
    follow: Option<ws_import::JobId>,
    /// The job started by `--add-start` (for the screenshot).
    shot_job: Option<ws_import::JobId>,
    text: Option<TextState>,
    remove: Option<RemoveState>,
    /// A dropped transcription file offered for the open manuscript.
    text_offer: Option<PathBuf>,
    notice: Option<String>,
    flags: AddFlags,
    /// Events raised outside [`Self::poll`] (the Search panel), handed out by the next poll.
    pending: Vec<Event>,
    /// Start the next previewed import (scripts).
    start_next: bool,
}

fn is_dir(p: &Path) -> bool {
    p.is_dir()
}


impl ImportUi {
    pub fn new(env: Arc<ImportEnv>, ctx: &egui::Context, flags: AddFlags) -> ImportUi {
        let (tx, rx) = channel();
        let mut ui = ImportUi {
            bg: Bg { env, tx, ctx: ctx.clone() },
            rx,
            add: AddState::default(),
            board: JobBoard::default(),
            follow: None,
            shot_job: None,
            text: None,
            remove: None,
            text_offer: None,
            notice: None,
            flags: flags.clone(),
            pending: Vec::new(),
            start_next: false,
        };
        if let Some(input) = flags.input {
            ui.open_add(AddInput::Path(input));
        }
        ui
    }

    /// Whether the screenshot can be taken: nothing is loading, and with `--add-start` the
    /// started import has shown progress.
    pub fn settled(&self) -> bool {
        if self.add.busy || self.add.starting || self.add.search.busy {
            return false;
        }
        if !self.flags.start || self.add.error.is_some() {
            return true;
        }
        self.shot_job.and_then(|id| self.board.get(id)).is_some_and(|j| j.done >= 1 || j.state.is_finished())
    }

    fn open_add(&mut self, input: AddInput) {
        self.add.open = true;
        self.add.tab = Tab::Source;
        self.add.error = None;
        self.add.queued = None;
        self.add.form = None;
        if let AddInput::Path(p) = &input {
            self.add.input = p.clone();
        }
        self.preview(input);
    }

    fn preview(&mut self, input: AddInput) {
        self.add.seq += 1;
        self.add.busy = true;
        self.add.error = None;
        self.add.form = None;
        self.bg.preview(self.add.seq, input);
    }

    /// Take dropped files, show the drop overlay while files hover.
    pub fn handle_drops(&mut self, ctx: &egui::Context, current: Option<Current<'_>>) {
        let (hovered, dropped) = ctx.input(|i| {
            let h: Vec<PathBuf> = i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect();
            let any = !i.raw.hovered_files.is_empty();
            let d: Vec<PathBuf> = i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect();
            ((any, h), d)
        });
        if hovered.0 {
            let hint = if hovered.1.is_empty() { "Drop a folder, zip, PDF or images to add them".to_string() } else { classify::hover_hint(&hovered.1, current.is_some(), is_dir) };
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop-overlay")));
            let rect = ctx.content_rect();
            let t = crate::theme::tokens();
            let p = t.color.get(ctx.theme() == egui::Theme::Dark);
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(170));
            painter.rect_stroke(rect.shrink(t.space.s4), egui::CornerRadius::same(t.radius.xl), egui::Stroke::new(t.focus.width * 1.5, p.focus.color()), egui::StrokeKind::Inside);
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, format!("{}  {hint}", egui_phosphor::regular::DOWNLOAD_SIMPLE), egui::FontId::proportional(t.typ.heading.size), egui::Color32::WHITE);
        }
        if dropped.is_empty() {
            return;
        }
        let plan = classify::classify(&dropped, current.is_some(), is_dir);
        self.notice = plan.note.clone();
        self.text_offer = plan.text.clone();
        if let Some(add) = plan.add {
            self.open_add(add);
        }
    }

    /// Open the Add window (the "Add manuscript" command).
    pub fn open_add_window(&mut self) {
        self.add.open = true;
    }

    /// The "Add text to manuscript" command.
    pub fn open_add_text(&mut self, current: Current<'_>) {
        self.open_text(current, None);
    }

    /// The "Remove manuscript" command.
    pub fn open_remove_window(&mut self, current: Current<'_>) {
        self.open_remove(current);
    }

    /// The Search panel: the Add window's discovery search, docked. Picking a result opens the
    /// Add window on it.
    pub fn search_panel(&mut self, ui: &mut egui::Ui) {
        let mut events = Vec::new();
        if let Some(a) = self.add.search.ui(ui) {
            let a = match a {
                search::SearchAction::Run => AddAction::Search,
                search::SearchAction::Pick(url) => {
                    self.add.open = true;
                    AddAction::SearchPick(url)
                }
            };
            self.do_add_action(a, &mut events);
        }
        self.pending.extend(events);
    }

    fn open_text(&mut self, c: Current<'_>, path: Option<PathBuf>) {
        let mut t = TextState::new(c.slug, c.title);
        if let Some(p) = path {
            t.path = p.to_string_lossy().into_owned();
            t.layer = texts::default_layer_name(&t.path);
            t.seq += 1;
            t.busy = true;
            self.bg.text_preview(t.seq, t.slug.clone(), t.path.clone());
        }
        self.text = Some(t);
    }

    fn open_remove(&mut self, c: Current<'_>) {
        let mut r = RemoveState { slug: c.slug.into(), title: c.title.into(), busy: true, ..Default::default() };
        r.seq += 1;
        self.bg.remove_info(r.seq, r.slug.clone());
        self.remove = Some(r);
    }

    /// Drain the background channel and the job registry.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Event> {
        let mut events = std::mem::take(&mut self.pending);
        while let Ok(m) = self.rx.try_recv() {
            self.on_msg(m, &mut events);
        }
        let ch = self.board.poll(false);
        if !ch.is_empty() {
            events.push(Event::Reload { pages_of: ch.pages_of });
        }
        if let Some(id) = self.follow {
            if let Some(j) = self.board.get(id) {
                if j.done >= 1 || j.state.is_finished() {
                    events.push(Event::Select(j.slug.clone()));
                    self.follow = None;
                }
            }
        }
        if self.board.any_active() {
            ctx.request_repaint_after(jobs::POLL_EVERY);
        }
        events
    }

    /// `--add <input> --add-start`: start the import as soon as the preview is ready.
    /// Scripts: open the Add window on `input` and start the import once the preview is ready.
    pub fn script_add(&mut self, input: String) {
        self.start_next = true;
        self.open_add(AddInput::Path(input));
    }

    /// Nothing is previewing, starting or importing.
    pub fn idle(&self) -> bool {
        !self.add.busy && !self.add.starting && !self.start_next && self.summary().is_none()
    }

    fn autostart(&mut self) {
        if std::mem::take(&mut self.start_next) {
            self.start_import();
            return;
        }
        if self.flags.start && self.shot_job.is_none() {
            self.start_import();
        }
    }

    fn start_import(&mut self) {
        let Some(form) = self.add.form.as_ref().filter(|f| f.can_start().is_ok()) else { return };
        self.add.starting = true;
        self.bg.start(form.plan.clone(), form.edits());
    }

    fn do_add_action(&mut self, a: AddAction, events: &mut Vec<Event>) {
        match a {
            AddAction::Preview => self.preview(AddInput::Path(self.add.input.trim().to_string())),
            AddAction::PickFile => self.bg.pick(Pick::SourceFile),
            AddAction::PickFolder => self.bg.pick(Pick::SourceFolder),
            AddAction::Start => self.start_import(),
            AddAction::Close => self.add.open = false,
            AddAction::OpenExisting(slug) => {
                self.add.open = false;
                events.push(Event::Select(slug));
            }
            AddAction::PickEntry(url) | AddAction::SearchPick(url) => {
                // From remote data: only ever a remote URL, never a path.
                self.add.tab = Tab::Source;
                match AddInput::remote(&url) {
                    Ok(input) => {
                        self.add.input = url;
                        self.preview(input);
                    }
                    Err(e) => {
                        self.add.form = None;
                        self.add.error = Some(e);
                    }
                }
            }
            AddAction::Search => {
                self.add.search.seq += 1;
                self.add.search.busy = true;
                self.bg.search(self.add.search.seq, self.add.search.query.trim().to_string());
            }
            AddAction::ImportRows => {
                if let Some(c) = self.add.catalogue.as_ref() {
                    self.bg.import_rows(c.cat.clone(), c.selection());
                    self.add.queued = Some("queueing ...".into());
                }
            }
        }
    }
}

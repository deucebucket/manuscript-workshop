//! Running a script, a step or a few per frame. Input-like steps (keys, drops) are put into the
//! frame's input before anything reads it, so they travel the same path as real input.
use super::{fail, Script, Step};
use crate::app::NativeApp;
use crate::dialogs::palette::Mode;
use crate::workspace::Panel;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long a waiting step may take.
const TIMEOUT: Duration = Duration::from_secs(120);
/// Frames in a row a view must be settled before `wait-settled` passes.
const SETTLED_FRAMES: u32 = 3;

/// Screenshot request made by a script (the path travels with the request).
#[derive(Debug, Clone)]
pub struct ScriptShot(pub PathBuf);

pub struct Runner {
    script: Script,
    pc: usize,
    started: Option<Instant>,
    settled: u32,
    shot_pending: bool,
    /// Frame of a `drag` in progress.
    phase: u32,
}

impl Runner {
    pub fn new(script: Script) -> Runner {
        Runner { script, pc: 0, started: None, settled: 0, shot_pending: false, phase: 0 }
    }

    fn next(&mut self) {
        self.pc += 1;
        self.started = None;
        self.settled = 0;
        self.phase = 0;
    }
}

impl NativeApp {
    /// A script screenshot arrived and was saved.
    pub(crate) fn script_shot_done(&mut self) {
        if let Some(r) = self.script.as_mut().filter(|r| r.shot_pending) {
            r.shot_pending = false;
            r.next();
        }
    }

    /// Run script steps until one has to wait for a later frame.
    pub(crate) fn script_frame(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.script.take() else { return };
        ctx.request_repaint();
        for _ in 0..32 {
            let Some((line, step)) = r.script.steps.get(r.pc).cloned() else {
                crate::applog::info("script: done");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            };
            let started = *r.started.get_or_insert_with(Instant::now);
            let timed_out = started.elapsed() > TIMEOUT;
            let bad = |msg: String| {
                fail(format!("line {line}: {msg}"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            };
            match step {
                Step::Add(input) => {
                    self.import.script_add(input);
                    r.next();
                }
                Step::WaitJobs => {
                    if self.import.idle() {
                        r.next();
                    } else if timed_out {
                        return bad("imports still running".into());
                    } else {
                        break;
                    }
                }
                Step::OpenPage(m, p) => {
                    let Some(i) = self.manuscripts.iter().position(|x| x.slug == m) else { return bad(format!("no manuscript {m}")) };
                    if i != self.ms {
                        self.select_manuscript(i);
                    }
                    let Some(j) = self.pages.iter().position(|x| x.page == p) else { return bad(format!("no page {p} in {m}")) };
                    self.open_page(j);
                    r.next();
                }
                Step::Command(id) => match self.registry.get(&id) {
                    Some(c) if c.can_run(&self.cmd_ctx) => {
                        self.queue.push(id);
                        r.next();
                        break; // let it run before the next step looks
                    }
                    Some(_) => return bad(format!("command {id} cannot run now")),
                    None => return bad(format!("no command {id}")),
                },
                Step::Key(k) => {
                    ctx.input_mut(|i| i.events.push(egui::Event::Key { key: k.key, physical_key: None, pressed: true, repeat: false, modifiers: k.modifiers() }));
                    r.next();
                    break;
                }
                Step::Palette(text) => {
                    self.palette.open(Mode::Commands, &text);
                    r.next();
                    break;
                }
                Step::Drop(paths) => {
                    ctx.input_mut(|i| i.raw.dropped_files.extend(paths.into_iter().map(|p| egui::DroppedFile { path: Some(p), ..Default::default() })));
                    r.next();
                    break;
                }
                Step::Layout(name) => {
                    self.apply_layout(&name);
                    r.next();
                }
                Step::Theme(t) => {
                    self.set_theme(ctx, t, self.ui_state.reduced_motion);
                    r.next();
                    break;
                }
                Step::Resize(w, h) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                    r.next();
                    break;
                }
                Step::WaitSettled => {
                    if self.is_settled() {
                        r.settled += 1;
                        if r.settled >= SETTLED_FRAMES {
                            r.next();
                            continue;
                        }
                    } else {
                        r.settled = 0;
                    }
                    if timed_out {
                        return bad("the view did not settle".into());
                    }
                    break;
                }
                Step::Wait(d) => {
                    if started.elapsed() >= d {
                        r.next();
                    } else {
                        ctx.request_repaint_after(d - started.elapsed());
                        break;
                    }
                }
                Step::Screenshot(path) => {
                    if !r.shot_pending {
                        r.shot_pending = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(ScriptShot(path))));
                    } else if timed_out {
                        return bad("no screenshot arrived".into());
                    }
                    break;
                }
                Step::AssertTab(id) => {
                    if !self.ws.panels().iter().any(|p| p.id() == id) {
                        return bad(format!("panel {id} is not open"));
                    }
                    r.next();
                }
                Step::AssertFocused(id) => {
                    let f = self.ws.focused().map(|p: Panel| p.id());
                    if f.as_deref() != Some(id.as_str()) {
                        return bad(format!("focused panel is {f:?}, not {id}"));
                    }
                    r.next();
                }
                Step::AssertPage(id) => {
                    let now = self.viewer.page().map(|p| p.page.clone());
                    if now.as_deref() != Some(id.as_str()) {
                        return bad(format!("open page is {now:?}, not {id}"));
                    }
                    r.next();
                }
                Step::Filter(id) | Step::Compare(id, _, _) if !self.filters.choices().iter().any(|c| c.id == id) => {
                    return bad(format!("no filter {id} (image layers off, or not rendered for this page)"));
                }
                Step::Compare(_, b, _) if !self.filters.choices().iter().any(|c| c.id == b) => {
                    return bad(format!("no filter {b}"));
                }
                Step::Filter(id) => {
                    self.filters.compare = None;
                    self.filters.show(&id);
                    r.next();
                    break;
                }
                Step::Compare(a, b, split) => {
                    self.filters.compare_pair(&a, &b);
                    self.viewer.split = crate::viewer::clamp_split(split);
                    r.next();
                    break;
                }
                Step::AssertFilter(id) => {
                    if self.filters.shown != id {
                        return bad(format!("filter shown is {}, not {id}", self.filters.shown));
                    }
                    r.next();
                }
                Step::Hover(x, y) => {
                    let Some(v) = self.viewer_rect else { return bad("no viewer".into()) };
                    let at = v.min + egui::vec2(x * v.width(), y * v.height());
                    // the real pointer is not ours to move: the viewer takes this position instead
                    self.viewer.script_hover = Some(at);
                    ctx.input_mut(|i| i.events.push(egui::Event::PointerMoved(at)));
                    r.next();
                    break;
                }
                Step::Drag(d) => {
                    let Some(v) = self.viewer_rect else { return bad("no viewer".into()) };
                    let pt = |x: f32, y: f32| v.min + egui::vec2(x * v.width(), y * v.height());
                    const STEPS: u32 = 6;
                    let t = r.phase as f32 / STEPS as f32;
                    let at = pt(d[0] + (d[2] - d[0]) * t.min(1.0), d[1] + (d[3] - d[1]) * t.min(1.0));
                    // played to the page tools directly (as a real drag on the page would arrive)
                    self.script_pointer = Some(crate::pagetools::ScriptPointer { at, start: r.phase == 0, stop: r.phase > STEPS });
                    if r.phase > STEPS {
                        r.next();
                    } else {
                        r.phase += 1;
                    }
                    break;
                }
                Step::SelectLine(n) => {
                    let Some(Ok(d)) = &self.page_data.data else {
                        if timed_out {
                            return bad("no text loaded".into());
                        }
                        break;
                    };
                    let Some((name, l)) = crate::textpane::shown(d, &self.ui_state.text) else { return bad("no text layer on this page".into()) };
                    let Some(line) = l.lines.iter().find(|x| x.n == n) else { return bad(format!("no line {n}")) };
                    self.tools.line = Some((name.to_string(), n.clone()));
                    self.scroll_line = true;
                    match &line.r#box {
                        Some(b) => self.viewer.show_region([b.x, b.y, b.w, b.h]),
                        None => self.tools.mode = crate::viewtools::Mode::MarkLine(name.to_string(), n),
                    }
                    r.next();
                    break;
                }
                Step::AddFont(path) => {
                    let Some(m) = self.manuscripts.get(self.ms).map(|m| m.slug.clone()) else { return bad("no manuscript".into()) };
                    if let Err(e) = self.fonts.add_file(&m, &path) {
                        return bad(format!("font {}: {e}", path.display()));
                    }
                    r.next();
                }
                Step::RemoveFont(variant) => {
                    let Some(m) = self.manuscripts.get(self.ms).map(|m| m.slug.clone()) else { return bad("no manuscript".into()) };
                    if let Err(e) = self.fonts.remove(&m, &variant) {
                        return bad(format!("remove font {variant}: {e}"));
                    }
                    r.next();
                }
                Step::AssertChecked(id) => {
                    if self.registry.get(&id).and_then(|c| c.is_checked(&self.cmd_ctx)) != Some(true) {
                        return bad(format!("{id} is not on"));
                    }
                    r.next();
                }
                Step::AssertStatus(text) => {
                    if self.status.contains(&text) {
                        r.next();
                    } else if timed_out {
                        return bad(format!("status is {:?}, not {text:?}", self.status));
                    } else {
                        break;
                    }
                }
                Step::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    r.next();
                    break;
                }
            }
        }
        self.script = Some(r);
    }
}

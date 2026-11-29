//! The command palette (Ctrl+K, Ctrl+Shift+P) and its "go to page" mode (Ctrl+G): type to
//! filter, arrows to choose, Enter to run, Esc to close.
use crate::commands::palette::{fuzzy, rank, Candidate};
use crate::commands::{Ctx, Registry};
use crate::theme::{palette as colours, tokens};
use egui::Key;
use egui_phosphor::regular as ic;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Commands,
    Pages,
}

#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub mode: Mode,
    pub query: String,
    sel: usize,
    focus: bool,
}

pub enum Chosen {
    Command(String),
    Page(usize),
}

const ROWS: usize = 12;

impl Palette {
    pub fn open(&mut self, mode: Mode, query: &str) {
        *self = Palette { open: true, mode, query: query.to_string(), sel: 0, focus: true };
    }

    pub fn show(&mut self, ctx: &egui::Context, reg: &Registry, c: &Ctx, recent: &[String], pages: &[String]) -> Option<Chosen> {
        if !self.open {
            return None;
        }
        let t = tokens();
        // Rows: (key for the result, icon, label, detail, shortcut, enabled).
        let rows: Vec<(usize, &str, String, String, String, bool)> = match self.mode {
            Mode::Commands => {
                let cmds: Vec<_> = reg.applicable(c).collect();
                let cands: Vec<Candidate> = cmds.iter().map(|x| Candidate { id: &x.id, label: &x.label, keywords: &x.keywords, enabled: x.can_run(c) }).collect();
                rank(&cands, &self.query, recent)
                    .into_iter()
                    .map(|i| {
                        let x = cmds[i];
                        let detail = match &x.origin {
                            crate::commands::Origin::Core => x.group.title().to_string(),
                            o => o.to_string(),
                        };
                        let icon = if x.is_checked(c) == Some(true) { ic::CHECK } else { x.icon };
                        (reg.all().iter().position(|y| y.id == x.id).unwrap_or(0), icon, x.label.clone(), detail, x.shortcut_text(), x.can_run(c))
                    })
                    .collect()
            }
            Mode::Pages => {
                let mut scored: Vec<(usize, i32)> = pages.iter().enumerate().filter_map(|(i, p)| fuzzy(&self.query, p).map(|s| (i, s))).collect();
                scored.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
                scored.into_iter().map(|(i, _)| (i, ic::IMAGE, pages[i].clone(), format!("page {}", i + 1), String::new(), true)).collect()
            }
        };
        let (up, down, enter, esc) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, Key::ArrowDown), i.consume_key(egui::Modifiers::NONE, Key::Enter), i.consume_key(egui::Modifiers::NONE, Key::Escape)));
        let moved = up || down;
        if down && self.sel + 1 < rows.len() {
            self.sel += 1;
        }
        if up {
            self.sel = self.sel.saturating_sub(1);
        }
        self.sel = self.sel.min(rows.len().saturating_sub(1));
        let mut chosen = None;
        let modal = egui::Modal::new(egui::Id::new("command-palette")).backdrop_color(egui::Color32::from_black_alpha(90)).show(ctx, |ui| {
            let p = colours(ui);
            ui.set_width(560.0_f32.min(ctx.content_rect().width() - 2.0 * t.space.s4));
            let hint = match self.mode {
                Mode::Commands => "Type a command…",
                Mode::Pages => "Go to page…",
            };
            let edit = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(format!("{}  {hint}", ic::MAGNIFYING_GLASS)).desired_width(f32::INFINITY).font(egui::TextStyle::Heading));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, hint));
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            if edit.changed() {
                self.sel = 0;
            }
            ui.add_space(t.space.s2);
            if rows.is_empty() {
                ui.add_space(t.space.s4);
                ui.vertical_centered(|ui| ui.weak("Nothing matches."));
                ui.add_space(t.space.s4);
                return;
            }
            let row_h = t.size.control + t.space.s1;
            egui::ScrollArea::vertical().max_height(row_h * ROWS as f32).auto_shrink([false, true]).show(ui, |ui| {
                for (n, (key, icon, label, detail, shortcut, enabled)) in rows.iter().enumerate() {
                    let selected = n == self.sel;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, *enabled, selected, label));
                    if selected {
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(t.radius.md), p.selection.color());
                        if moved {
                            resp.scroll_to_me(None);
                        }
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(t.radius.md), p.hover.color());
                    }
                    let fg = if !enabled { p.text_muted.color() } else if selected { p.focus.color() } else { p.text.color() };
                    let mid = rect.left_center() + egui::vec2(t.space.s3, 0.0);
                    let painter = ui.painter_at(rect);
                    painter.text(mid, egui::Align2::LEFT_CENTER, *icon, egui::FontId::proportional(t.typ.title.size), fg);
                    painter.text(mid + egui::vec2(t.space.s8, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(t.typ.body.size), fg);
                    let right = rect.right_center() - egui::vec2(t.space.s3, 0.0);
                    let r = painter.text(right, egui::Align2::RIGHT_CENTER, shortcut, egui::FontId::monospace(t.typ.caption.size), p.text_muted.color());
                    painter.text(r.left_center() - egui::vec2(t.space.s3, 0.0), egui::Align2::RIGHT_CENTER, detail, egui::FontId::proportional(t.typ.caption.size), p.text_muted.color());
                    if resp.clicked() && *enabled {
                        chosen = Some(*key);
                    }
                }
            });
            ui.add_space(t.space.s1);
            ui.horizontal(|ui| {
                ui.weak(format!("{} {}  choose    {}  run    Esc  close", ic::ARROW_UP, ic::ARROW_DOWN, ic::KEY_RETURN));
            });
        });
        if enter {
            if let Some(r) = rows.get(self.sel).filter(|r| r.5) {
                chosen = Some(r.0);
            }
        }
        if esc || modal.should_close() || chosen.is_some() {
            self.open = false;
        }
        chosen.map(|k| match self.mode {
            Mode::Commands => Chosen::Command(reg.all()[k].id.clone()),
            Mode::Pages => Chosen::Page(k),
        })
    }
}

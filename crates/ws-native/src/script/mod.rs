//! Scripted input (`--script <file>`): one UI action per line, run through the same command
//! registry as the keyboard and the mouse, so whole flows can be driven and checked without a
//! person (or an input-injection tool) at the screen. `--script-check` only parses and checks.
//!
//! ```text
//! # comments and blank lines are ignored
//! add <folder, file or link>    open the Add window on it and start the import when ready
//! wait-jobs                     until no import runs
//! open-page <manuscript>/<page>
//! command <id>                  any command of the palette (Ctrl+K)
//! key <combo>                   e.g. key Ctrl+K, key M, key Escape
//! palette <text>                open the palette with this text typed in
//! drop <path> [<path> ...]      as if dropped on the window
//! layout <name>   theme <system|light|dark>   resize <W>x<H>
//! wait-settled                  until pages, overlays and panels have loaded
//! wait <ms>
//! screenshot <png>
//! assert-tab <panel id>         the panel is in the layout (`viewer`, `addon:<id>`, ...)
//! assert-focused <panel id>
//! assert-page <page id>
//! filter <id>                   show the page through an image filter (`original`: none)
//! compare <a> <b> [<split>]     split view, `a` left of the divider and `b` right; `split` is
//!                               the divider position, 0-1 of the width (default 0.5)
//! assert-filter <id>            the filter shown (side A when comparing)
//! hover <x> <y>                 the pointer over the page, at fractions (0-1) of the viewer
//! drag <x0> <y0> <x1> <y1>      a primary-button drag over the viewer (fractions), over frames
//! select-line <n>               click line <n> in the text pane
//! add-font <file>               add a font file to the open manuscript's font pack
//! remove-font [<variant>]       remove a font of the open manuscript (default: the default font)
//! assert-checked <id>           a toggle command is on
//! assert-status <text>          the status line contains the text
//! quit
//! ```
pub mod run;

use crate::commands::{Registry, Shortcut};
use crate::theme::ThemePref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Add(String),
    WaitJobs,
    OpenPage(String, String),
    Command(String),
    Key(Shortcut),
    Palette(String),
    Drop(Vec<PathBuf>),
    Layout(String),
    Theme(ThemePref),
    Resize(f32, f32),
    WaitSettled,
    Wait(Duration),
    Screenshot(PathBuf),
    AssertTab(String),
    AssertFocused(String),
    AssertPage(String),
    Filter(String),
    Compare(String, String, f32),
    AssertFilter(String),
    Hover(f32, f32),
    Drag([f32; 4]),
    SelectLine(String),
    AddFont(PathBuf),
    RemoveFont(String),
    AssertChecked(String),
    AssertStatus(String),
    Quit,
}

/// A parsed script: (line number, step).
#[derive(Debug, Clone, Default)]
pub struct Script {
    pub steps: Vec<(usize, Step)>,
}

fn arg<'a>(rest: &'a str, what: &str, n: usize) -> Result<&'a str, String> {
    let r = rest.trim();
    if r.is_empty() { Err(format!("line {n}: {what} needs an argument")) } else { Ok(r) }
}

pub fn parse(text: &str) -> Result<Script, String> {
    let mut steps = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let step = match verb {
            "add" => Step::Add(arg(rest, verb, n)?.to_string()),
            "wait-jobs" => Step::WaitJobs,
            "open-page" => {
                let (m, p) = arg(rest, verb, n)?.split_once('/').ok_or(format!("line {n}: open-page wants <manuscript>/<page>"))?;
                Step::OpenPage(m.to_string(), p.to_string())
            }
            "command" => Step::Command(arg(rest, verb, n)?.to_string()),
            "key" => Step::Key(Shortcut::parse(arg(rest, verb, n)?).ok_or(format!("line {n}: unknown key {rest:?}"))?),
            "palette" => Step::Palette(rest.trim().to_string()),
            "drop" => Step::Drop(arg(rest, verb, n)?.split_whitespace().map(PathBuf::from).collect()),
            "layout" => Step::Layout(arg(rest, verb, n)?.to_string()),
            "theme" => Step::Theme(ThemePref::parse(arg(rest, verb, n)?).ok_or(format!("line {n}: theme is system, light or dark"))?),
            "resize" => {
                let (w, h) = arg(rest, verb, n)?.split_once('x').ok_or(format!("line {n}: resize wants <W>x<H>"))?;
                let num = |s: &str| s.trim().parse::<f32>().map_err(|_| format!("line {n}: {s:?} is not a number"));
                Step::Resize(num(w)?, num(h)?)
            }
            "wait-settled" => Step::WaitSettled,
            "wait" => Step::Wait(Duration::from_millis(arg(rest, verb, n)?.parse().map_err(|_| format!("line {n}: wait wants milliseconds"))?)),
            "screenshot" => Step::Screenshot(PathBuf::from(arg(rest, verb, n)?)),
            "assert-tab" => Step::AssertTab(arg(rest, verb, n)?.to_string()),
            "assert-focused" => Step::AssertFocused(arg(rest, verb, n)?.to_string()),
            "assert-page" => Step::AssertPage(arg(rest, verb, n)?.to_string()),
            "filter" => Step::Filter(arg(rest, verb, n)?.to_string()),
            "compare" => {
                let parts: Vec<&str> = arg(rest, verb, n)?.split_whitespace().collect();
                let split = match parts.get(2) {
                    None => 0.5,
                    Some(s) => s.parse::<f32>().ok().filter(|f| (0.0..=1.0).contains(f)).ok_or(format!("line {n}: split {s:?} is not a number from 0 to 1"))?,
                };
                match parts.as_slice() {
                    [a, b] | [a, b, _] => Step::Compare(a.to_string(), b.to_string(), split),
                    _ => return Err(format!("line {n}: compare wants <a> <b> [<split>]")),
                }
            }
            "assert-filter" => Step::AssertFilter(arg(rest, verb, n)?.to_string()),
            "hover" | "drag" => {
                let v: Vec<f32> = arg(rest, verb, n)?.split_whitespace().map(|s| s.parse::<f32>().ok().filter(|f| (0.0..=1.0).contains(f))).collect::<Option<_>>().ok_or(format!("line {n}: {verb} wants fractions from 0 to 1"))?;
                match (verb, v.as_slice()) {
                    ("hover", [x, y]) => Step::Hover(*x, *y),
                    ("drag", [a, b, c, d]) => Step::Drag([*a, *b, *c, *d]),
                    _ => return Err(format!("line {n}: hover wants <x> <y>, drag <x0> <y0> <x1> <y1>")),
                }
            }
            "select-line" => Step::SelectLine(arg(rest, verb, n)?.to_string()),
            "add-font" => Step::AddFont(PathBuf::from(arg(rest, verb, n)?)),
            "remove-font" => Step::RemoveFont(if rest.trim().is_empty() { "default".into() } else { rest.trim().to_string() }),
            "assert-checked" => Step::AssertChecked(arg(rest, verb, n)?.to_string()),
            "assert-status" => Step::AssertStatus(arg(rest, verb, n)?.to_string()),
            "quit" => Step::Quit,
            other => return Err(format!("line {n}: unknown action {other:?}")),
        };
        steps.push((n, step));
    }
    Ok(Script { steps })
}

/// Commands made at run time (per layer, add-on, saved layout, manuscript, add-on command).
const DYNAMIC: [&str; 6] = ["layers.toggle.", "view.show.addon:", "layout.saved.", "library.open.", "addon:", "filter.show."];

/// Problems found without running: unknown command ids and panel ids.
pub fn check(s: &Script, reg: &Registry) -> Vec<String> {
    let mut out = Vec::new();
    for (n, step) in &s.steps {
        match step {
            Step::Command(id) | Step::AssertChecked(id) if reg.get(id).is_none() && !DYNAMIC.iter().any(|p| id.starts_with(p)) => out.push(format!("line {n}: no command {id:?}")),
            Step::AssertTab(p) | Step::AssertFocused(p) if crate::workspace::Panel::parse(p, |_| true).is_none() => out.push(format!("line {n}: no panel {p:?}")),
            _ => {}
        }
    }
    out
}

static EXIT: AtomicI32 = AtomicI32::new(0);

/// Exit status of a script run: 0, or 1 after a failed step.
pub fn exit_code() -> i32 {
    EXIT.load(Ordering::Relaxed)
}

pub(crate) fn fail(msg: String) {
    crate::applog::error(format!("script: {msg}"));
    EXIT.store(1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::core::core;

    const SAMPLE: &str = "# a flow\nadd ./pages\nwait-jobs\nopen-page m/p1\ncommand layout.transcribing\nkey Ctrl+K\npalette zoom\nkey Escape\ntheme light\nresize 900x700\nwait-settled\nwait 200\nscreenshot out.png\nassert-tab transcription\nassert-focused viewer\nassert-page p1\ndrop a.png b.png\nquit\n";

    #[test]
    fn parses_every_action() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.steps.len(), 17);
        assert_eq!(s.steps[0], (2, Step::Add("./pages".into())));
        assert_eq!(s.steps[2].1, Step::OpenPage("m".into(), "p1".into()));
        assert_eq!(s.steps[4].1, Step::Key(Shortcut::ctrl(egui::Key::K)));
        assert_eq!(s.steps[8].1, Step::Resize(900.0, 700.0));
        assert_eq!(s.steps[15].1, Step::Drop(vec!["a.png".into(), "b.png".into()]));
        assert!(check(&s, &Registry::new(core())).is_empty());
    }

    #[test]
    fn filter_steps() {
        let s = parse("filter local-contrast\ncompare original false-colour\ncompare original invert 0.3\nassert-filter original\ncommand filter.show.invert\ncommand filter.compare\n").unwrap();
        assert_eq!(s.steps[0].1, Step::Filter("local-contrast".into()));
        assert_eq!(s.steps[1].1, Step::Compare("original".into(), "false-colour".into(), 0.5));
        assert_eq!(s.steps[2].1, Step::Compare("original".into(), "invert".into(), 0.3));
        assert_eq!(s.steps[3].1, Step::AssertFilter("original".into()));
        assert!(check(&s, &Registry::new(core())).is_empty());
        assert!(parse("compare a").is_err());
        assert!(parse("compare a b 2").is_err());
        assert!(parse("compare a b c d").is_err());
        assert!(parse("filter").is_err());
    }

    #[test]
    fn view_tool_steps() {
        let s = parse("hover 0.5 0.4\ndrag 0.1 0.2 0.6 0.7\nselect-line 3\nadd-font f.ttf\nassert-checked view.loupe\nassert-status Saved\ncommand tools.measure\n").unwrap();
        assert_eq!(s.steps[0].1, Step::Hover(0.5, 0.4));
        assert_eq!(s.steps[1].1, Step::Drag([0.1, 0.2, 0.6, 0.7]));
        assert_eq!(s.steps[2].1, Step::SelectLine("3".into()));
        assert!(check(&s, &Registry::new(core())).is_empty());
        assert!(parse("hover 2 0").is_err() && parse("drag 0 0 1").is_err());
        assert_eq!(check(&parse("assert-checked no.such").unwrap(), &Registry::new(core())).len(), 1);
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(parse("\n\nfly away").unwrap_err(), "line 3: unknown action \"fly\"");
        assert!(parse("open-page nopage").unwrap_err().starts_with("line 1"));
        assert!(parse("key Hyper+Q").is_err());
        assert!(parse("command").is_err());
        let s = parse("command no.such\ncommand layers.toggle.anything\nassert-tab nowhere").unwrap();
        let problems = check(&s, &Registry::new(core()));
        assert_eq!(problems, vec!["line 1: no command \"no.such\"".to_string(), "line 3: no panel \"nowhere\"".to_string()]);
    }
}

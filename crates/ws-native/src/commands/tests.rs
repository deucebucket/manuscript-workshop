use super::core::{addon_command, core, dynamic, DynamicInputs};
use super::*;
use egui::Key;

fn reg() -> Registry {
    Registry::new(core())
}

#[test]
fn core_has_unique_ids_and_no_shortcut_conflicts() {
    let r = reg();
    let mut ids: Vec<&str> = r.all().iter().map(|c| c.id.as_str()).collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "duplicate command ids");
    assert!(r.conflicts().is_empty(), "{:?}", r.conflicts());
    for c in r.all() {
        assert!(!c.label.is_empty() && !c.icon.is_empty(), "{} needs a label and an icon", c.id);
        assert_eq!(c.origin, Origin::Core);
    }
}

#[test]
fn every_former_action_is_a_command() {
    let r = reg();
    for id in ["page.prev", "page.next", "view.fit", "view.mirror", "layers.toggle_all", "library.add", "library.add_text", "library.remove", "palette.open", "help.shortcuts", "layout.reading", "layout.transcribing", "layout.comparing", "layout.save_as", "layout.reset", "theme.toggle"] {
        assert!(r.get(id).is_some(), "{id}");
    }
    assert_eq!(r.get("palette.open").unwrap().shortcuts, vec![Shortcut::ctrl(Key::K), Shortcut::ctrl_shift(Key::P)]);
}

#[test]
fn context_filtering() {
    let r = reg();
    let none = Ctx::default();
    let ids = |c: &Ctx| r.applicable(c).map(|x| x.id.clone()).collect::<Vec<_>>();
    assert!(!ids(&none).contains(&"log.clear".to_string()), "log commands only with the log focused");
    assert!(!ids(&none).contains(&"layers.clear_selection".to_string()));
    let log = Ctx { focused: Some(Panel::Log), log_lines: true, ..Default::default() };
    assert!(ids(&log).contains(&"log.clear".to_string()));
    // Applies but disabled: no page open.
    let next = r.get("page.next").unwrap();
    assert!(next.applies(&none) && !next.can_run(&none));
    assert!(next.can_run(&Ctx { page_open: true, has_next: true, ..Default::default() }));
    let mirror = r.get("view.mirror").unwrap();
    assert_eq!(mirror.is_checked(&Ctx { mirror: true, ..Default::default() }), Some(true));
    assert_eq!(r.get("page.next").unwrap().is_checked(&none), None);
}

#[test]
fn addon_shortcuts_never_override_core() {
    let mut r = reg();
    let tc = |id: &str, sc: &str| ws_addon_sdk::ToolCommand { id: id.into(), label: id.into(), shortcut: Some(sc.into()), context: None };
    r.set_extra(vec![addon_command("a", &tc("steal", "Ctrl+K")), addon_command("a", &tc("free", "Ctrl+Alt+J")), addon_command("b", &tc("late", "Ctrl+Alt+J"))]);
    assert!(r.get("addon:a:steal").unwrap().shortcuts.is_empty(), "Ctrl+K stays with the palette");
    assert_eq!(r.get("addon:a:free").unwrap().shortcuts, vec![Shortcut::parse("Ctrl+Alt+J").unwrap()]);
    assert!(r.get("addon:b:late").unwrap().shortcuts.is_empty(), "first come keeps it");
    assert!(r.conflicts().is_empty());
    assert_eq!(r.dropped.len(), 2);
    assert_eq!(r.get("addon:a:free").unwrap().origin, Origin::Addon("a".into()));
    // Replacing the extras forgets the old ones.
    r.set_extra(vec![]);
    assert!(r.get("addon:a:free").is_none() && r.get("palette.open").is_some());
}

#[test]
fn addon_context_maps_to_predicates() {
    let tc = |ctx: Option<&str>| ws_addon_sdk::ToolCommand { id: "x".into(), label: "X".into(), shortcut: None, context: ctx.map(String::from) };
    let page = addon_command("a", &tc(Some("page")));
    assert!(!page.applies(&Ctx::default()) && page.applies(&Ctx { page_open: true, ..Default::default() }));
    let panel = addon_command("a", &tc(Some("panel")));
    assert!(panel.applies(&Ctx { focused: Some(Panel::Addon("a".into())), ..Default::default() }));
    assert!(!panel.applies(&Ctx { focused: Some(Panel::Addon("b".into())), ..Default::default() }));
    assert!(addon_command("a", &tc(None)).applies(&Ctx::default()));
    assert_eq!(parse_addon_command("addon:a:x"), Some(("a", "x")));
    assert_eq!(parse_addon_command("view.fit"), None);
}

#[test]
fn dynamic_commands_cover_layers_panels_layouts_and_manuscripts() {
    let d = DynamicInputs { layers: vec!["regions".into()], filters: vec![], addons: vec![("counts".into(), "Page counts".into())], saved_layouts: vec!["Mine".into()], manuscripts: vec!["A".into()] };
    let mut r = reg();
    r.set_extra(dynamic(&d));
    let l = r.get("layers.toggle.regions").unwrap();
    assert_eq!(l.is_checked(&Ctx { layers_on: vec!["regions".into()], ..Default::default() }), Some(true));
    assert!(r.get("view.show.addon:counts").is_some());
    assert!(r.get("layout.saved.Mine").is_some());
    assert!(r.get("library.open.0").is_some());
}

#[test]
fn filter_commands_follow_the_state() {
    let d = DynamicInputs { filters: vec![("invert".into(), "Inverted".into()), ("local-contrast".into(), "Local contrast".into())], ..Default::default() };
    let mut r = reg();
    r.set_extra(dynamic(&d));
    assert!(r.conflicts().is_empty(), "{:?}", r.conflicts());
    let off = Ctx { page_open: true, filter_shown: crate::filters::ORIGINAL.into(), ..Default::default() };
    let on = Ctx { filters: true, ..off.clone() };
    for id in ["filter.next", "filter.prev", "filter.compare"] {
        let c = r.get(id).unwrap();
        assert!(!c.can_run(&off) && c.can_run(&on), "{id}");
        assert_eq!(c.group, Group::Filters);
    }
    assert!(!r.get("filter.original").unwrap().can_run(&on), "the original is already shown");
    let shown = Ctx { filter_shown: "invert".into(), ..on.clone() };
    assert!(r.get("filter.original").unwrap().can_run(&shown));
    assert_eq!(r.get("filter.show.invert").unwrap().is_checked(&shown), Some(true));
    assert_eq!(r.get(&format!("filter.show.{}", "local-contrast")).unwrap().is_checked(&shown), Some(false));
    assert!(!r.get("filter.show.invert").unwrap().applies(&off), "only with image layers on");
    let cmp = Ctx { comparing: true, ..shown };
    assert_eq!(r.get("filter.compare").unwrap().is_checked(&cmp), Some(true));
    assert!(r.get("filter.swap").unwrap().can_run(&cmp) && !r.get("filter.swap").unwrap().can_run(&on));
    assert_eq!(r.get("filter.next").unwrap().shortcuts, vec![Shortcut::key(Key::Period)]);
    assert_eq!(r.get("view.rotate_right").unwrap().shortcuts, vec![Shortcut::key(Key::CloseBracket)], "brackets rotate, as in the browser UI");
}

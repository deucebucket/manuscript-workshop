mod common;
use common::*;
use ws_addon::{AddonHost, Origin, Status};
use ws_addon_sdk::{Addon, Event, Host, Reply};

#[test]
fn builtin_counts_end_to_end() {
    let (_d, s) = store();
    let mut host = AddonHost::new(s.clone());
    host.add_builtin(counts_manifest(&["legs", "heads"]), addon_counts::new_addon()).unwrap();
    let l = host.list();
    assert_eq!((l[0].id.as_str(), l[0].origin, l[0].status.clone()), ("counts", Origin::Builtin, Status::Active));
    assert!(host.add_builtin(counts_manifest(&[]), addon_counts::new_addon()).is_err(), "duplicate id");
    counts_flow(&mut host, &s);
}

#[derive(Default)]
struct Panics;
impl Addon for Panics {
    fn handle(&mut self, e: Event, _h: &mut dyn Host) -> Reply {
        if matches!(e, Event::PageOpened { .. }) {
            panic!("boom");
        }
        Reply::default()
    }
}

#[test]
fn panic_disables_addon_not_host() {
    let (_d, s) = store();
    let mut host = AddonHost::new(s);
    host.add_builtin(counts_manifest(&[]), Box::new(Panics)).unwrap();
    assert!(host.dispatch("counts", opened(), ctx("reader")).is_err());
    assert!(matches!(host.list()[0].status, Status::Failed(ref m) if m.contains("boom")));
    assert!(matches!(host.dispatch("counts", opened(), ctx("reader")), Err(ws_addon::AddonError::Disabled { .. })));
    assert!(matches!(host.dispatch("zzz", opened(), ctx("reader")), Err(ws_addon::AddonError::Unknown(_))));
}

/// Offers commands in every reply.
#[derive(Default)]
struct Tools;
impl Addon for Tools {
    fn handle(&mut self, _e: Event, _h: &mut dyn Host) -> Reply {
        let cmd = |id: &str, label: &str| ws_addon_sdk::ToolCommand { id: id.into(), label: label.into(), shortcut: Some("Ctrl+Alt+M".into()), context: Some("page".into()) };
        Reply { commands: Some(vec![cmd("mark", "Mark"), cmd("mark", "Duplicate"), cmd("Bad Id", "x"), cmd("empty", "  ")]), ..Reply::default() }
    }
}

fn tools_manifest(ui: &str) -> ws_addon::Manifest {
    ws_addon::Manifest::parse(&format!("id = \"tools\"\nname = \"Tools\"\nversion = \"1\"\napi = 0\n[permissions]\nui = [{ui}]\n")).unwrap()
}

#[test]
fn commands_need_ui_tool_and_are_sanitised() {
    let (_d, s) = store();
    let mut host = AddonHost::new(s.clone());
    host.add_builtin(tools_manifest("\"tool\""), Box::new(Tools)).unwrap();
    let cmds = host.commands("tools");
    assert_eq!(cmds.len(), 1, "duplicates, bad ids and empty labels are dropped: {cmds:?}");
    assert_eq!((cmds[0].id.as_str(), cmds[0].label.as_str()), ("mark", "Mark"));
    let mut host = AddonHost::new(s);
    host.add_builtin(tools_manifest("\"panel\""), Box::new(Tools)).unwrap();
    assert!(host.commands("tools").is_empty(), "no ui:tool, no commands");
    assert!(host.commands("nope").is_empty());
}

/// Replies with a panel on every event.
#[derive(Default)]
struct Paneler;
impl Addon for Paneler {
    fn handle(&mut self, _e: Event, _h: &mut dyn Host) -> Reply {
        Reply { panel: Some(ws_addon_sdk::UiNode::Label { text: "hi".into() }), ..Reply::default() }
    }
}

#[test]
fn panel_needs_ui_panel() {
    let (_d, s) = store();
    let mut host = AddonHost::new(s.clone());
    host.add_builtin(tools_manifest("\"tool\""), Box::new(Paneler)).unwrap();
    host.dispatch("tools", opened(), ctx("reader")).unwrap();
    assert!(host.panel("tools").is_none(), "no ui:panel, no panel kept");
    let mut host = AddonHost::new(s);
    host.add_builtin(tools_manifest("\"panel\""), Box::new(Paneler)).unwrap();
    host.dispatch("tools", opened(), ctx("reader")).unwrap();
    assert!(host.panel("tools").is_some());
}

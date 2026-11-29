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

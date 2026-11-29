//! Only approved add-ons run; effective permissions are requested ∩ approved.
mod common;
use common::*;
use serde_json::json;
use ws_addon::{describe_permission, resolve, AddonError, AddonHost, Approvals, Candidate, Manifest, Status};
use ws_addon_sdk::Event;

/// `addons/<id>` with the real counts.wasm, fields legs and heads.
fn counts_dir(extra_perm: &str) -> Option<(tempfile::TempDir, Vec<u8>)> {
    let wasm = build_counts()?;
    let bytes = std::fs::read(wasm).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let toml = counts_toml("[\"legs\", \"heads\"]").replace("write = [\"counts\"]", &format!("write = [\"counts\"{extra_perm}]"));
    install(dir.path(), &toml, &bytes);
    Some((dir, bytes))
}

fn pending(host: &AddonHost) -> bool {
    matches!(host.list()[0].status, Status::PendingApproval { .. })
}

#[test]
fn unapproved_addon_is_listed_but_not_loaded() {
    let Some((dir, _)) = counts_dir("") else { return };
    let (_d, s) = store();
    let mut host = AddonHost::new(s.clone());
    host.add_wasm(dir.path(), &Approvals::default()).unwrap();
    let l = host.list();
    assert!(matches!(&l[0].status, Status::PendingApproval { requested } if requested.contains(&"write:counts".to_string())));
    assert!(l[0].granted.is_empty() && l[0].sha256.is_some());
    // No instance: events are refused and nothing is written.
    let err = host.dispatch("counts", opened(), ctx("reader")).unwrap_err();
    assert!(matches!(err, AddonError::Pending(_)), "{err}");
    assert!(host.panel("counts").is_none());
    assert!(s.events_since(0, 10).unwrap().is_empty());
}

#[test]
fn approving_loads_it_and_a_changed_hash_needs_reapproval() {
    let Some((dir, bytes)) = counts_dir("") else { return };
    let (_d, s) = store();
    let mut host = AddonHost::new(s.clone());
    host.add_wasm(dir.path(), &Approvals::default()).unwrap();
    // Approve through the same path the app and CLI use.
    let c = Candidate::read(dir.path()).unwrap();
    let mut ap = Approvals::default();
    ap.approve(&c.manifest, &c.sha256, None, 5).unwrap();
    assert_eq!(host.apply_approvals(&ap), vec!["counts"]);
    assert_eq!(host.list()[0].status, Status::Active);
    counts_flow(&mut host, &s);
    // Revoking unloads it again.
    ap.revoke("counts");
    assert_eq!(host.apply_approvals(&ap), vec!["counts"]);
    assert!(pending(&host));
    ap.approve(&c.manifest, &c.sha256, None, 6).unwrap();
    host.apply_approvals(&ap);
    assert_eq!(host.list()[0].status, Status::Active);
    // The wasm changes on disk: the old instance is shut down, the new hash is pending.
    let mut changed = bytes.clone();
    changed.extend_from_slice(&[0, 5, 4, b'x', b'x', b'x', b'x']);
    std::fs::write(dir.path().join("counts.wasm"), &changed).unwrap();
    assert_eq!(host.poll_reload(), vec!["counts"]);
    assert!(pending(&host));
    assert!(matches!(host.dispatch("counts", opened(), ctx("reader")), Err(AddonError::Pending(_))));
    assert!(host.poll_reload().is_empty(), "stays pending, nothing more to do");
    // Approving the new hash loads it.
    let c2 = Candidate::read(dir.path()).unwrap();
    assert_ne!(c.sha256, c2.sha256);
    ap.approve(&c2.manifest, &c2.sha256, None, 7).unwrap();
    assert_eq!(host.apply_approvals(&ap), vec!["counts"]);
    assert_eq!(host.list()[0].status, Status::Active);
}

#[test]
fn manifest_asking_for_more_than_approved_gets_only_the_approved_set() {
    // Approved for counts only; the manifest later asks for write:any-page too.
    let Some((dir, _)) = counts_dir(", \"any-page\"") else { return };
    let c = Candidate::read(dir.path()).unwrap();
    let mut ap = Approvals::default();
    let only: Vec<String> = ["read:pages", "read:counts", "write:counts", "ui:panel"].map(String::from).to_vec();
    ap.approve(&c.manifest, &c.sha256, Some(&only), 1).unwrap();
    let (_d, s) = store();
    let mut host = AddonHost::new(s.clone());
    host.add_wasm(dir.path(), &ap).unwrap();
    let st = &host.list()[0];
    assert_eq!(st.status, Status::Active);
    assert_eq!(st.missing, vec!["write:any-page"]);
    assert!(!st.granted.contains(&"write:any-page".to_string()));
    counts_flow(&mut host, &s);
}

#[test]
fn host_calls_outside_the_approved_set_are_denied() {
    let (_d, s) = store();
    let m = Manifest::parse(&counts_toml("[\"a\"]")).unwrap();
    let mut ap = Approvals::default();
    ap.approve(&m, "h", Some(&["read:counts".to_string()]), 1).unwrap();
    let r = resolve(&m, "h", &ap);
    assert_eq!(r.granted, vec!["read:counts"]);
    let mut api = ws_addon::HostApi::new(s, &m, r.granted, json!({"fields": ["a"]}));
    api.set_ctx(ctx("reader"));
    let args = json!({"manuscript": MS, "page": PG, "field": "a", "value": 1});
    assert_eq!(api.call("counts.set", args.clone()).unwrap_err(), "permission denied: write:counts");
    assert_eq!(api.call("page.get", args.clone()).unwrap_err(), "permission denied: read:pages");
    assert!(api.call("counts.get", args).is_ok());
    // A different hash is not the approved add-on at all.
    assert!(!resolve(&m, "other", &ap).approved);
    assert!(resolve(&m, "other", &ap).granted.is_empty());
}

#[test]
fn builtin_is_approved_implicitly_through_the_same_intersection() {
    let (_d, s) = store();
    let mut host = AddonHost::new(s);
    host.add_builtin(counts_manifest(&["legs"]), addon_counts::new_addon()).unwrap();
    let l = &host.list()[0];
    assert_eq!(l.status, Status::Active);
    assert_eq!(l.granted, l.requested);
    assert!(l.missing.is_empty() && l.sha256.is_none());
}

#[test]
fn approvals_file_round_trip_and_atomic_save() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("nested").join("approvals.toml");
    assert!(Approvals::load(&path).unwrap().entries().is_empty(), "missing file is empty");
    let m = counts_manifest(&[]);
    let mut a = Approvals::default();
    a.approve(&m, "abc", None, 1234).unwrap();
    a.save(&path).unwrap();
    let back = Approvals::load(&path).unwrap();
    assert_eq!(back, a);
    let e = back.get("counts").unwrap();
    assert_eq!((e.sha256.as_str(), e.approved_ms), ("abc", 1234));
    assert!(e.permissions.contains(&"write:counts".to_string()));
    // No temp files left behind.
    assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    // Re-approving replaces; only-subset is validated; revoke reports.
    assert!(a.approve(&m, "abc", Some(&["write:records:addon.counts".to_string()]), 1).is_err());
    a.approve(&m, "def", Some(&["ui:panel".to_string()]), 2).unwrap();
    assert_eq!(a.entries().len(), 1);
    assert!(a.revoke("counts") && !a.revoke("counts"));
    std::fs::write(&path, "not = [valid").unwrap();
    assert!(Approvals::load(&path).is_err(), "a corrupt file is an error, not an empty list");
}

#[test]
fn permissions_have_plain_words() {
    for p in ["read:pages", "read:counts", "read:overlays", "write:counts", "write:any-page", "ui:panel", "ui:layer", "ui:tool", "read:records:addon.x", "write:records:addon.x"] {
        assert!(!describe_permission(p).contains("unknown"), "{p}");
    }
    assert_eq!(describe_permission("write:counts"), "change the counts recorded on the page you are viewing");
    assert_eq!(describe_permission("write:any-page"), "change data on ANY page, not only the one you are viewing");
    assert!(describe_permission("x:y").contains("unknown"));
    let _ = Event::Shutdown;
}

#[cfg(unix)]
mod trust {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn sample() -> Approvals {
        let mut a = Approvals::default();
        a.approve(&counts_manifest(&[]), "abc", None, 1).unwrap();
        a
    }

    #[test]
    fn saved_file_is_0600_and_loads() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("approvals.toml");
        sample().save(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(Approvals::load(&path).unwrap(), sample());
        // Saving over an existing, wider file leaves 0600 too.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        sample().save(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn writable_by_others_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("approvals.toml");
        sample().save(&path).unwrap();
        for mode in [0o660, 0o606, 0o666] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let e = Approvals::load(&path).unwrap_err().to_string();
            assert!(e.contains("refusing") && e.contains("write"), "{mode:o}: {e}");
        }
        // Readable by others is fine.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Approvals::load(&path).is_ok());
    }

    #[test]
    fn symlink_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real.toml");
        sample().save(&real).unwrap();
        let link = d.path().join("approvals.toml");
        symlink(&real, &link).unwrap();
        let e = Approvals::load(&link).unwrap_err().to_string();
        assert!(e.contains("symlink") && e.contains("refusing"), "{e}");
    }

    #[test]
    fn writable_directory_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("open");
        std::fs::create_dir(&sub).unwrap();
        let path = sub.join("approvals.toml");
        sample().save(&path).unwrap();
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o777)).unwrap();
        let e = Approvals::load(&path).unwrap_err().to_string();
        assert!(e.contains("directory"), "{e}");
    }
}

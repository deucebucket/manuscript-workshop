mod common;
use common::*;
use std::time::Duration;
use ws_addon::{AddonHost, Limits, Origin, Status};

#[test]
fn wasm_counts_end_to_end_and_reload() {
    let Some(wasm) = build_counts() else { return };
    let bytes = std::fs::read(&wasm).unwrap();
    eprintln!("counts.wasm: {} bytes", bytes.len());
    let (_d, s) = store();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), &counts_toml("[\"legs\", \"heads\"]"), &bytes);
    let mut host = AddonHost::new(s.clone());
    host.add_wasm(dir.path(), &approved(dir.path())).unwrap();
    let l = host.list();
    assert_eq!((l[0].origin, l[0].status.clone()), (Origin::Wasm, Status::Active));
    counts_flow(&mut host, &s);
    // Hot reload: unchanged file reloads nothing; a changed one is a new hash,
    // so it stays pending until approved (covered in tests/approval.rs).
    assert!(host.poll_reload().is_empty());
}

const TOML: &str = "id = \"loop\"\nname = \"Loop\"\nversion = \"1\"\napi = 0\nentry = \"counts.wasm\"\n";

/// A module whose ws_handle answers `{}` to init and spins forever on anything else.
fn spinner(abi: u32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
  (memory (export "memory") 1)
  (data (i32.const 0) "{{}}")
  (func (export "ws_abi") (result i32) (i32.const {abi}))
  (func (export "ws_alloc") (param i32) (result i32) (i32.const 1024))
  (func (export "ws_free") (param i32 i32))
  (func (export "ws_handle") (param i32 i32) (result i64)
    ;; event JSON is {{"type":"init"...}}: byte 9 is 'i' only for init
    (if (i32.ne (i32.load8_u (i32.add (local.get 0) (i32.const 9))) (i32.const 105))
      (then (loop $l (br $l))))
    (i64.const 2)))"#
    ))
    .unwrap()
}

#[test]
fn runaway_module_fails_cleanly_by_fuel_and_by_deadline() {
    for limits in [
        Limits::default(),
        Limits { fuel: u64::MAX / 2, deadline: Duration::from_millis(200), ..Limits::default() },
    ] {
        let (_d, s) = store();
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), TOML, &spinner(0));
        let mut host = AddonHost::with_limits(s, limits);
        host.add_wasm(dir.path(), &approved(dir.path())).unwrap();
        assert_eq!(host.list()[0].status, Status::Active, "init answers");
        let err = host.dispatch("loop", opened(), ctx("reader")).unwrap_err();
        assert!(matches!(err, ws_addon::AddonError::Failed { .. }), "{err}");
        assert!(matches!(host.list()[0].status, Status::Failed(_)));
        assert!(matches!(host.dispatch("loop", opened(), ctx("reader")), Err(ws_addon::AddonError::Disabled { .. })));
    }
}

#[test]
fn wrong_abi_is_refused() {
    let (_d, s) = store();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), TOML, &spinner(1));
    let mut host = AddonHost::new(s);
    let err = host.add_wasm(dir.path(), &approved(dir.path())).unwrap_err();
    assert!(err.to_string().contains("ABI"), "{err}");
    assert!(host.list().is_empty());
}

/// A guest whose `ws_handle` runs `body` (WAT) for every non-init event.
fn guest(body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
  (import "ws" "call" (func $call (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (table 1 funcref)
  (data (i32.const 0) "{{}}")
  (func (export "ws_abi") (result i32) (i32.const 0))
  (func (export "ws_alloc") (param i32) (result i32) (i32.const 1024))
  (func (export "ws_free") (param i32 i32))
  (func (export "ws_handle") (param i32 i32) (result i64)
    (if (i32.eq (i32.load8_u (i32.add (local.get 0) (i32.const 9))) (i32.const 105))
      (then (return (i64.const 2))))
    {body}))"#
    ))
    .unwrap()
}

/// Load `guest(body)`, fire a page_opened at it and expect the add-on to be disabled.
fn expect_failed(body: &str) -> String {
    let (_d, s) = store();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), TOML, &guest(body));
    let mut host = AddonHost::new(s);
    host.add_wasm(dir.path(), &approved(dir.path())).unwrap();
    assert_eq!(host.list()[0].status, Status::Active);
    let err = host.dispatch("loop", opened(), ctx("reader")).unwrap_err().to_string();
    assert!(matches!(host.list()[0].status, Status::Failed(_)));
    err
}

#[test]
fn host_call_with_bad_length_or_pointer_disables_the_guest() {
    // len far above the message cap (and above the memory).
    assert!(expect_failed("(drop (call $call (i32.const 0) (i32.const 0x7fffffff))) (i64.const 2)").contains("limit"));
    // within the cap but past the end of memory (1 page = 65536).
    assert!(expect_failed("(drop (call $call (i32.const 65500) (i32.const 100))) (i64.const 2)").contains("outside guest memory"));
    // ptr + len overflowing u32 arithmetic.
    assert!(expect_failed("(drop (call $call (i32.const 0xfffffff0) (i32.const 0x100))) (i64.const 2)").contains("outside guest memory"));
}

#[test]
fn reply_pointer_out_of_bounds_or_oversized_is_refused() {
    // packed = (ptr << 32) | len
    assert!(expect_failed("(i64.const 0xffffff0000000010)").contains("outside guest memory"));
    assert!(expect_failed("(i64.const 0x000000107fffffff)").contains("limit"));
}

#[test]
fn table_growth_beyond_the_limit_is_denied() {
    // table.grow returns -1 when denied; the guest answers `{}` only then, and traps otherwise.
    let body = "(if (i32.eq (table.grow (ref.null func) (i32.const 20000)) (i32.const -1)) (then (return (i64.const 2)))) (unreachable)";
    let (_d, s) = store();
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), TOML, &guest(body));
    let mut host = AddonHost::new(s);
    host.add_wasm(dir.path(), &approved(dir.path())).unwrap();
    host.dispatch("loop", opened(), ctx("reader")).unwrap();
    assert_eq!(host.list()[0].status, Status::Active);
}

#[test]
fn guest_cannot_declare_a_second_memory_or_table() {
    let (_d, s) = store();
    let dir = tempfile::tempdir().unwrap();
    let two_tables = wat::parse_str(
        r#"(module (memory (export "memory") 1) (table 1 funcref) (table 1 funcref)
  (func (export "ws_abi") (result i32) (i32.const 0))
  (func (export "ws_alloc") (param i32) (result i32) (i32.const 0))
  (func (export "ws_free") (param i32 i32))
  (func (export "ws_handle") (param i32 i32) (result i64) (i64.const 0)))"#,
    )
    .unwrap();
    install(dir.path(), TOML, &two_tables);
    assert!(AddonHost::new(s).add_wasm(dir.path(), &approved(dir.path())).is_err());
}

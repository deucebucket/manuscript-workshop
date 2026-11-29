# The add-on SDK

`crates/ws-addon-sdk` is the guest side of the add-on API (version 0). An
add-on is one Rust type that implements `ws_addon_sdk::Addon`, exported with
`export_addon!`. The same crate compiles

- natively, linked into a test binary (the macro expands to nothing), so you
  can unit-test an add-on with `cargo test` and no host; and
- to `wasm32-unknown-unknown`, which the host (`crates/ws-addon`, on wasmtime
  47) loads into a sandbox with no files, no network and no clock of its own (host functions are its only
  contact with the outside; see [permissions.md](permissions.md) for the two that
  make the host fetch from the internet).

## The contract

- **Events in** (`Event`): `Init` (merged settings and the granted
  permissions), `PageOpened { manuscript, page }`, `UiEvent { id, value }` from
  your panel, `RecordChanged { collection, key }`, `Shutdown`.
- **Replies out** (`Reply`): an optional panel (a small declarative UI of
  labels, buttons, fields and lists), optional commands for the palette and
  toolbars (`ui:tool`), and log lines.
- **Host calls** (`ws.call`): read pages, counts and records; write counts and
  the add-on's own records; each call is checked against the approved
  permissions and answers `{"err": "permission denied: <perm>"}` otherwise.
  Writes are limited to the page in view unless `write:any-page` was approved,
  and are recorded under the add-on's own identity together with the user.

Under the hood (ABI v0): the guest exports `memory`, `ws_abi()`, `ws_alloc`,
`ws_free` and `ws_handle`, and imports `ws.call`; messages are JSON in linear
memory. You never write this by hand: the SDK does it.

## Build, install, approve

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
mkdir -p <data_dir>/addons/<id>
cp addon.toml <data_dir>/addons/<id>/
cp target/wasm32-unknown-unknown/release/<crate>.wasm <data_dir>/addons/<id>/<entry from addon.toml>
ws addon list
ws addon approve <id>          # or --only read:pages,ui:panel
```

The approval is tied to the wasm file's sha256: after a rebuild the add-on is
pending again until you approve it. `ws addon revoke <id>` withdraws it.

See also: [writing add-ons](README.md), [manifest](manifest.md),
[permissions](permissions.md), [host API](api.md), and the
[template](../../addon-template/) and `addons/counts` for complete examples.

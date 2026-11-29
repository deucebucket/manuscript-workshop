# Writing add-ons

Add-ons add your own tools to the workshop without changing or rebuilding it:
a panel of controls beside the page, counters, checklists, small analyses that
read pages and save their results. They are WebAssembly modules that run in a
sandbox and can do only what you approve.

Today add-on panels are shown by the native viewer (`ws-native`); the web app
shows the data they write (counts, records) like any other data.

## Five-minute tour

The [template](../../addon-template/) is a complete add-on: a per-page
checklist whose ticks are saved in the add-on's own records.

```sh
rustup target add wasm32-unknown-unknown          # once
cd addon-template
cargo test                                         # the add-on's own unit tests (native)
cargo build --release --target wasm32-unknown-unknown
```

Install it (`ws paths` shows your data directory):

```sh
mkdir -p <data_dir>/addons/checklist
cp addon.toml <data_dir>/addons/checklist/
cp target/wasm32-unknown-unknown/release/addon_checklist.wasm <data_dir>/addons/checklist/checklist.wasm
ws addon list                 # shows "checklist ... pending approval" and what it asks for
ws addon approve checklist    # or approve a subset: --only read:pages,ui:panel
ws-native                     # the panel appears beside the page
```

Edit, rebuild and copy the `.wasm` again: the viewer notices the change, stops
the old version and lists the new one as pending until you approve it again
(the approval is tied to the file's sha256).

## How an add-on works

An add-on is one Rust type implementing `ws_addon_sdk::Addon`:

```rust
use ws_addon_sdk::{export_addon, Addon, Event, Host, Reply, UiNode};

#[derive(Default)]
struct Hello;

impl Addon for Hello {
    fn handle(&mut self, event: Event, host: &mut dyn Host) -> Reply {
        let text = match event {
            Event::PageOpened { page, .. } => format!("Viewing {page}"),
            _ => "Open a page".into(),
        };
        let _ = host.call("log", serde_json::json!({"msg": "hello"}));
        Reply { panel: Some(UiNode::Label { text }), ..Reply::default() }
    }
}

export_addon!(Hello);
```

- The host sends **events** (`init`, `page_opened`, `ui_event`,
  `record_changed`, `shutdown`) and the add-on answers with a **reply**: an
  optional panel and log lines.
- A **panel** is a small declarative tree (columns, rows, labels, headings,
  buttons, toggles, steppers, text inputs, badges) that the host draws. When
  the person clicks or types, the add-on gets a `ui_event` with the control's
  `id` and new `value`.
- To read or write data the add-on calls **host functions** with
  `host.call(name, args)`; each needs a permission from the manifest that you
  approved.

The same crate compiles natively too (`export_addon!` expands to nothing
there), which is how you unit-test an add-on with a fake `Host` (see the
template's tests) and how first-party add-ons are linked into the app.

## Reference

- [Manifest (`addon.toml`)](manifest.md)
- [Permissions](permissions.md)
- [Events, panels, host functions and the binary interface](api.md)
- [Sandbox and approval threat model](../../SECURITY.md#add-on-sandbox-threat-model)
- A second, first-party example: [`addons/counts`](../../addons/counts/)

## Rules for add-ons in this repository

Add-ons contributed here must be manuscript-agnostic, request the fewest
permissions that work, keep their state in their own records, and come with
native unit tests. See [CONTRIBUTING.md](../../CONTRIBUTING.md#add-ons).

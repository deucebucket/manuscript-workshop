# Add-on API, version 0

The Rust SDK (`crates/ws-addon-sdk`) wraps everything below; you need this page
only to write an add-on in another language or to understand the wire format.

## Events (host to add-on)

JSON objects tagged by `type`. Unknown fields must be ignored.

| `type` | Fields | When |
|---|---|---|
| `init` | `api`, `addon` (its id), `settings` (from the manifest), `permissions` (effective, as `group:name`) | once after loading |
| `page_opened` | `manuscript`, `page` | the person opened a page |
| `ui_event` | `id` (the control), `value` (number, bool or string) | the person used a control in the panel |
| `record_changed` | `collection`, `key` | reserved: a record changed (not sent by the current hosts) |
| `shutdown` | | before unloading or reloading |

## Replies (add-on to host)

```json
{"panel": {"kind": "column", "children": [ ... ]}, "log": ["optional lines"]}
```

Both fields are optional. A reply without `panel` keeps the current panel.

### Panel nodes

Tagged by `kind`:

| `kind` | Fields |
|---|---|
| `column`, `row` | `children` |
| `heading`, `label` | `text` |
| `badge` | `text`, `tone` (`neutral`, `good`, `warn`, `bad`) |
| `button` | `id`, `label` |
| `toggle` | `id`, `label`, `value` (bool) |
| `stepper` | `id`, `label`, `value`, `min`, `max` (integers) |
| `text_input` | `id`, `label`, `value` (string) |

## Host functions

Called with a request `{"fn": "<name>", "args": {...}}`; the answer is
`{"ok": <value>}` or `{"err": "<message>"}`. `manuscript` and `page` default to
the page in view.

| Function | Arguments | Answer |
|---|---|---|
| `host.info` | | `{api, addon, permissions}` |
| `log` | `msg` | `null`; the line goes to the add-on's log |
| `pages.list` | `manuscript?` | array of pages |
| `page.get` | `manuscript?`, `page?` | one page: `{manuscript, page, label, order, width, height}` |
| `counts.get` | `manuscript?`, `page?` | object: field -> integer or null, for the configured fields |
| `counts.set` | `field`, `value` (integer or null), `manuscript?`, `page?` | `{changed}` |
| `overlay.meta` | `manuscript?`, `page?` | the page's overlay layers (metadata only) |
| `records.get` | `collection` (`addon.<id>`), `key`, `manuscript?` | the latest record `{key, version, body, ...}` or null |
| `records.put` | `collection`, `key`, `body` (any JSON), `manuscript?`, `page?` | `{version, changed}`; writing the same body again changes nothing |
| `discover.search` | `q`, `source?`, `page?` | per-source search results, errors included. Needs `read:discover` |
| `import.preview` | `input` (a link; never a local path) | `{plan_id, plan}`. Needs `write:import` |
| `import.start` | `plan_id`, `edits?` | `{job}`; only the add-on that previewed a plan can start it. Needs `write:import` |

`log` lines are capped at 200 per event (each at 1,000 characters); further
lines are dropped after one "log truncated" note.

The three import and discovery functions are served by an importer the
embedding app hands to the host (`AddonHost::set_importer`). No shipped host
does that today, so they answer `{"err": "import not available"}` after the
permission check. If a host wires one, `write:import` and `read:discover` let
an add-on make the host fetch public URLs and query catalogues, which is a
network egress channel: treat them as network permissions when approving (see
[permissions.md](permissions.md)).

Records are versioned: every changed write is a new version in the history.
Writes are authored `agent:addon-<id>`; when caused by a person's action the
event and the record body carry `on_behalf_of`.

## Binary interface (ABI v0)

Core WebAssembly for `wasm32-unknown-unknown`, JSON messages in linear memory,
no WASI.

Exports the module must provide:

| Export | Signature | Meaning |
|---|---|---|
| `memory` | memory | the add-on's linear memory |
| `ws_abi` | `() -> u32` | must return `0` |
| `ws_alloc` | `(len: u32) -> u32` | allocate `len` bytes, return the pointer |
| `ws_free` | `(ptr: u32, len: u32)` | free a block from `ws_alloc` or a reply |
| `ws_handle` | `(ptr: u32, len: u32) -> u64` | handle the event JSON at `(ptr, len)`; return the reply JSON packed as `(ptr << 32) \| len` |

Import the module may use:

| Import | Signature | Meaning |
|---|---|---|
| `ws.call` | `(ptr: u32, len: u32) -> u64` | run the host function request at `(ptr, len)`; the host writes the answer into memory it got from `ws_alloc` and returns it packed the same way; the add-on frees it with `ws_free` |

The host frees each reply with `ws_free` after reading it. Messages over 4 MiB,
pointers outside memory, traps, running out of fuel and exceeding the time
limit disable the add-on for the session (see the
[threat model](../../SECURITY.md#resource-limits-per-instance)).

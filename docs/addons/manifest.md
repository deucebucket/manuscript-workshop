# Add-on manifest: `addon.toml`

Every add-on directory holds an `addon.toml` and the compiled `.wasm` it names.

```toml
id = "checklist"
name = "Page checklist"
version = "0.1.0"
api = 0
entry = "checklist.wasm"
description = "Tick off what you have done on each page."

[permissions]
read = ["pages", "records:addon.checklist"]
write = ["records:addon.checklist"]
ui = ["panel"]

[settings]
items = ["transcribed", "checked", "annotated"]
```

## Keys

| Key | Required | Rules |
|---|---|---|
| `id` | yes | 1 to 40 characters of `a-z`, `0-9`, `-`. Unique per installation; also the name of the add-on's record collection (`addon.<id>`) and of its author (`agent:addon-<id>`). Use it as the directory name. |
| `name` | yes | Shown to people. Not empty. |
| `version` | yes | The add-on's own version string. Not empty. |
| `api` | yes | The add-on API major version the add-on was built for. This host speaks `0`; anything else is refused. |
| `entry` | for WASM add-ons | A plain file name (no `/`, `\`, leading `.`) of the module next to the manifest. Absent only for first-party add-ons linked into the app. |
| `description` | no | One sentence shown in listings and approval prompts. |
| `[permissions]` | no | Three lists, `read`, `write` and `ui`, of the permission names in [permissions.md](permissions.md). An unknown name makes the manifest invalid. |
| `[settings]` | no | Any TOML table. Passed to the add-on as JSON in its `init` event. |

## Validation

A manifest is rejected (and the add-on not loaded) when a required key is
missing or empty, the `id` or `entry` breaks the rules above, `api` is not a
version this host supports, or a permission name is unknown. `ws addon list`
shows the reason.

Requesting a permission grants nothing: see
[approval](../../SECURITY.md#permissions).

## Compatibility

`api` is a major version. Within one major version the host may add new
optional event fields, reply fields and host functions; add-ons must ignore
fields they do not know, and a call to a host function the host does not have
answers `{"err": "unknown fn"}`.

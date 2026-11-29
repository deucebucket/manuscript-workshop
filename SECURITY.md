# Security policy

## Reporting a vulnerability

Please report security problems **privately**, not in a public issue:

1. Open this repository on GitHub, go to the **Security** tab and choose
   **Report a vulnerability** (GitHub private vulnerability reporting).
2. Describe the problem, the affected version or commit, and how to reproduce
   it. A proof of concept helps but is not required.

We aim to acknowledge a report within 7 days and to agree on a fix and a
disclosure date with you. Please do not publish details before a fix is
released or 90 days have passed, whichever comes first. We will credit you in
the release notes unless you prefer otherwise.

In scope: the `ws` server and CLI, the web app, the native viewer, the add-on
host and SDK, the MCP server, and the tools in `tools/`. Out of scope: problems
that need an attacker who can already run code as your user or write to your
config or data directories (see the [security model](docs/security-model.md)).

## Supported versions

Only the latest release and the `main` branch receive fixes while the project
is at version 0.x.

## Add-on sandbox threat model

Add-ons are code you did not write. The design assumes an add-on may be
malicious and limits what it can do to what you approved.

### What an add-on is

A WebAssembly module (`wasm32-unknown-unknown`) run by the host with
[wasmtime](https://wasmtime.dev). It gets **no WASI**: no files, no network,
no clock, no environment variables, no randomness source from the host. Its
only contact with the outside is the host function table of the add-on API
(see [docs/addons/api.md](docs/addons/api.md)). First-party add-ons compiled
into the app use the same API and the same checks.

### Resource limits (per instance)

- memory: 64 MiB, a single memory and a single table of at most 10,000
  elements;
- execution: 50 million fuel units per event and a wall-clock deadline of about
  2 seconds;
- messages in either direction: at most 4 MiB; every pointer and length is
  checked against the add-on's memory before anything is read or written;
- the multi-memory, memory64, SIMD and GC WebAssembly proposals are disabled.

A trap, timeout, exhausted fuel or bad pointer disables that add-on for the
session; the host keeps running.

### Permissions

Every host function needs a permission ([list](docs/addons/permissions.md)).
A manifest only **requests** permissions; it never grants them.

- An add-on found in the add-ons directory is **not run** until you approve it
  with `ws addon approve <id>` or in the native viewer's approval card.
  The approval records the add-on's id, the sha256 of its `.wasm` and the
  permissions you allowed, in `approvals.toml` next to your config.
- Effective permissions are always *requested ∩ approved*. A new version that
  asks for more gets only what was approved before; the rest waits for you.
- A changed `.wasm` is a different add-on: it stops running and waits for
  approval again.
- `ws addon revoke <id>` withdraws an approval.

### Writes and authorship

- Writes go to the page in view when the event arrived; other pages are
  refused unless the add-on holds `write:any-page`. An existing record on
  another page cannot be overwritten (checked in the same database transaction
  as the write).
- An add-on writes only its own record collection (`addon.<id>`) and the
  counts, never notes or other add-ons' data.
- Every add-on write is authored `agent:addon-<id>`, never as you; when it was
  triggered by your action it is marked `on_behalf_of` you. Writes land in the
  append-only history and can be inspected and reverted.

### What the web app and HTTP API cannot do

They cannot install, approve, revoke or run add-ons: no route touches
`approvals.toml` or the add-ons directory.

### Not protected against

- Anyone who can write to the add-ons directory or `approvals.toml` (treat
  them like your config file).
- An approved add-on misusing what it was approved for: `read:pages` is read
  access to every page.
- Side channels such as timing: the sandbox bounds resources, not information
  an add-on is allowed to read.

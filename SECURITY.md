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

## Safe defaults

A fresh install (`ws init`, or the native app's first run) is local-first:

- both listeners bind loopback addresses only, and `Config::load` refuses any
  other bind address;
- *local mode*: a browser on this computer, reaching a loopback name with no
  proxy headers, is the single local user, with no login; a request that came
  through a proxy (`Forwarded`, `Via`, `X-Forwarded-*`, `X-Real-IP`) is refused;
- every request's `Host` must be one of `browser_hosts` and every write's
  `Origin` must match (DNS-rebinding and cross-site defence);
- the agent API (bearer tokens for scripts, MCP and AI agents) is off;
- no external program runs until a config section names one (the assistant,
  an image-filter renderer, a PDF renderer); the built-in image filters run
  in-process and fetch nothing;
- no account, default password, telemetry or update check exists;
- every response carries `X-Frame-Options: DENY`, `X-Content-Type-Options:
  nosniff`, `Referrer-Policy: no-referrer` and a content security policy
  (`script-src 'self'`, `frame-ancestors 'none'`, same-origin connections;
  images may also come from `https:` for the libraries' search thumbnails), so
  another site cannot frame the app or inject script into it.

Proxy mode (`local_mode = false`) is for reaching the workshop from other
devices through an authenticating reverse proxy. It needs
`proxy_login_header`, the header your proxy sets, and trusts only the logins
listed in `[allow_logins]`. The proxy must strip any copy of that header a
client sends. Never expose the listener, or a proxy without authentication, to
a network you do not control.

## Configuration trust

A config file can name programs to run, so the workshop only reads one that is
yours:

- the current directory is never searched for a config. `--dev` is the one
  developer exception: inside a source checkout it reads that checkout's
  `config/workshop.toml`, ignores every key in it except `[counts]` and uses
  built-in defaults for the rest;
- on Linux and macOS a config is refused when it is a symlink, is owned by
  another user, is writable by group or others, or sits in a directory others
  can write to;
- programs (`[assistant]`, `[layers] command`, `[import] pdf_renderer`) are
  argument lists run without a shell, with a timeout and a working directory
  you choose;
- `ws init` writes the config owner-only (mode 600);
- `approvals.toml` (add-on approvals) lives next to the config file that was
  actually loaded and gets the same checks: it is opened without following a
  symlink and refused when owned by another user, writable by group or others,
  or in a directory others can write to. A refused file approves nothing and
  the reason is reported (`ws addon list`, the native app's notice, `GET
  /api/addons`). It is written atomically with mode 600.

Treat the config directory, the data directory and the add-ons directory like
your shell profile: anyone who can write to them can make the workshop run code
as you.

## Add-on sandbox threat model

Add-ons are code you did not write. The design assumes an add-on may be
malicious and limits what it can do to what you approved.

### What an add-on is

A WebAssembly module (`wasm32-unknown-unknown`) run by the host with
[wasmtime](https://wasmtime.dev) (48.0.10 or newer, see "Known advisories"). It
gets **no WASI**: no files, no network,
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
  with `ws addon approve <id>` or on its approval card in the native app, which
  lists every permission it asks for; you can approve a subset
  (`--only read:pages,ui:panel`).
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
- Commands an add-on offers (`ui:tool`) appear in the palette and toolbars
  labelled as add-on commands; running one only sends that add-on an event.
  Without `ui:tool` its commands are dropped, and without `ui:panel` its panel
  is never drawn.
- `read:discover` and `write:import` are network permissions in effect. The
  add-on has no socket, but a host that wires an importer would query
  catalogues and fetch public URLs on its behalf, which can carry out what the
  add-on can read. No shipped host wires one today (the calls answer "import
  not available"); approve them as you would network access.
- Log lines are capped (200 per event, 1,000 characters each).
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

## Known advisories

`cargo audit` (RustSec database of 2026-11-29) reports **no vulnerability**
with the add-on sandbox on wasmtime 48.0.10 and url 2.5.9. CI runs it on every
push ("Dependency audit"). It reports five *unmaintained* warnings, none of
them a known flaw; each comes in through a dependency with no maintained
replacement yet:

| Crate | Advisory | Comes from | Why it stays |
|---|---|---|---|
| `chrono` 0.4 | RUSTSEC-2026-0543 | `rmcp`, `schemars` (MCP server only) | date types for the MCP schema; no network or parsing of untrusted dates |
| `paste` 1.0 | RUSTSEC-2024-0436 | `egui_dock` (native app) | a compile-time macro; nothing of it runs |
| `zbus_names`, `zvariant`, `zvariant_derive` 5 / 4 | RUSTSEC-2026-0370, -0371, -0372 | `accesskit` through `egui-winit` (native app, Linux) | the screen-reader bridge over the session D-Bus |

`npm audit` in `web/` reports 0 vulnerabilities.

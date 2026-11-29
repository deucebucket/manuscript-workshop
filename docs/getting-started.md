# Getting started

## What you need

- [rustup](https://rustup.rs). The checkout pins Rust 1.95.0 in `rust-toolchain.toml`;
  rustup installs it on the first `cargo` command, next to your default toolchain.
- [Node.js](https://nodejs.org) 20 or newer with npm, to build the web app.
- Optional: the `wasm32-unknown-unknown` Rust target to build add-ons
  (`rustup target add wasm32-unknown-unknown`).
- Optional: [rclone](https://rclone.org) for `ws backup`.

Nothing else: the database (SQLite) is compiled in, and image decoding and
tiling are pure Rust.

## Build

From a clone of this repository:

```sh
cargo build --release -p ws-cli -p ws-mcp     # the `ws` command and the MCP server
(cd web && npm ci && npm run build)           # the web app, into web/dist
cargo build --release -p ws-native            # optional: the native desktop viewer
```

### Linux

The commands above work as they are. `ws-native` needs the usual desktop
libraries for a wgpu/winit window (on Debian or Ubuntu:
`sudo apt install libxkbcommon-dev libwayland-dev libx11-dev libvulkan-dev`;
package names differ on other distributions).

### macOS

Install the Xcode command line tools (`xcode-select --install`), then build as
above. `ws-native` uses Metal through wgpu; no extra libraries are needed.

### Windows

Install Rust with the MSVC toolchain (rustup offers it) and Node.js, then run
the same commands in PowerShell. Binaries are `target\release\ws.exe` and
`target\release\ws-native.exe`. Use `;` instead of `&&` in older shells, for
example `cd web; npm ci; npm run build; cd ..`.

## Run

```sh
target/release/ws init     # once
target/release/ws serve
```

`ws init` writes a starter config into your platform's config directory: local
mode (a browser on this computer is you, no login), the agent API off, and two
free loopback ports from 8470 up. `ws serve` prints the address to open in a
browser **on the same computer**. Stop it with Ctrl+C. Without a config `ws`
stops and tells you to run `ws init`; the native app writes the same starter
config itself on its first run.

`ws paths` shows the config file, data, library and cache directories in use.

The web app is found next to the binary: for a source build that is
`web/dist`. Set `web_dist` in the config to serve it from somewhere else.

## Add something to look at

See [importing](importing/README.md). The quickest test uses the synthetic
sample shipped in this repository:

```sh
target/release/ws import samples/sample-codex --slug sample --title "Sample codex"
target/release/ws import-text sample samples/sample-codex.txt --layer transcription
```

Then build the page tiles the viewer zooms through (once per import; later runs
only rebuild pages whose image changed):

```sh
target/release/ws tiles --slug sample
```

## The native viewer

```sh
target/release/ws-native
```

It reads the same config and database as `ws serve` (both can run at once) and
shows approved add-on panels. See [the native app](native.md) for the workspace,
layouts, scripting and screenshots; options: `ws-native --help`.

## Developing the web app

Run `ws serve`, then in `web/`: `npm run dev` and open the address Vite prints.
Vite forwards API and tile requests to `http://127.0.0.1:8460`. See
[web/README.md](../web/README.md).

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
(cd web && npm test && npm run check)
python3 -m unittest discover -s tools/tests
```

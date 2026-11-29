# Manuscript Workshop

A local-first workbench for reading and studying manuscripts page by page, as a native desktop app and a browser UI that share one core.

![The native app in the Reading layout: library, page and inspector panels around a page of the sample codex](docs/screenshots/native-reading.png)


## Contents

1. [What it is and who it is for](#what-it-is-and-who-it-is-for)
2. [Quick start: add your first manuscript in 60 seconds](#quick-start-add-your-first-manuscript-in-60-seconds)
3. [Features](#features)
   - [Importing](#importing)
   - [Library and page navigation](#library-and-page-navigation)
   - [Deep zoom, caching and offline use](#deep-zoom-caching-and-offline-use)
   - [Overlays and layers](#overlays-and-layers)
   - [Transcriptions and alignment](#transcriptions-and-alignment)
   - [Notes and findings](#notes-and-findings)
   - [Docking workspace and layouts](#docking-workspace-and-layouts)
   - [Command palette and toolbars](#command-palette-and-toolbars)
   - [Light and dark themes](#light-and-dark-themes)
   - [The browser UI](#the-browser-ui)
   - [Add-ons](#add-ons)
   - [Backup and export](#backup-and-export)
4. [Keyboard shortcuts](#keyboard-shortcuts)
5. [Install and build](#install-and-build)
6. [Configuration and file locations](#configuration-and-file-locations)
7. [Add-on development](#add-on-development)
8. [Security model](#security-model)
9. [Architecture](#architecture)
10. [Contributing, licence and acknowledgements](#contributing-licence-and-acknowledgements)

## What it is and who it is for

Manuscript Workshop is for anyone who works closely with handwritten books:
palaeographers, editors, students, cataloguers, and readers who want to look at
a manuscript properly rather than through a slow web viewer.

- **Any manuscript, any library.** Import anything a library publishes as IIIF
  (a manifest, a collection, or just the item's web page), a folder or zip of
  photos, or a PDF. Search open aggregators from inside the app.
- **Local-first.** Your library, notes and settings live in ordinary folders on
  your computer. Pages are downloaded once and then work offline. Nothing is
  sent anywhere except the downloads you ask for; there is no account, no
  telemetry and no built-in AI.
- **Two front ends, one core.** The native desktop app (Rust, egui) and the
  browser UI (served by `ws serve`, usable on a phone) read and write the same
  database through the same Rust crates, so you can switch between them freely.
- **Yours to extend.** Sandboxed WebAssembly add-ons add panels, commands and
  analyses, and run only with the permissions you approve.

## Quick start: add your first manuscript in 60 seconds

Build once (see [Install and build](#install-and-build) for prerequisites):

```sh
cargo build --release -p ws-cli -p ws-native
(cd web && npm ci && npm run build)
target/release/ws init          # writes a local-mode starter config; prints its ports
```

Then either open the **native app** (`target/release/ws-native`) or start the
**browser UI** (`target/release/ws serve`, then open the address it prints).

1. **Press Add** (the plus button at the top of the library, or Ctrl+O). The Add
   window opens with three ways in: **Add**, **Search** and **Catalogue**.

   ![The Add window with a folder of page images previewed before import](docs/screenshots/native-add-dialog.png)

2. **Give it something.** Paste a IIIF manifest link, a collection, or the
   ordinary web page of a library item, and press **Preview** (**Look** in the
   browser UI). Or drag a folder, a
   zip, a PDF or some page images onto the window: the same Add window opens
   with the dropped item. Try it with `samples/sample-codex`.

   ![Page images dragged onto the window open the Add window with the dropped files](docs/screenshots/native-drop.png)

3. **Check the form and press Start.** Title, shelfmark, institution and date
   come from the source and can be edited. Licence and attribution are shown as
   the source gave them and are always kept. If the manuscript is already in the
   library you are told so.
4. **Read while it loads.** The manuscript appears as soon as its first pages
   exist; zoom images are prepared in the background.
5. **Add a transcription** (optional): *Add text to manuscript…* (Ctrl+Shift+T),
   drop `samples/sample-codex.txt`, check the matched pages and press Add.

Prefer the command line? The same in a few commands:

```sh
target/release/ws import samples/sample-codex --slug sample --title "Sample codex"
target/release/ws tiles --slug sample        # usually already done by the import; only redoes what is missing
target/release/ws import-text sample samples/sample-codex.txt --layer transcription
target/release/ws serve
```

A step-by-step version with troubleshooting is in
[docs/add-your-first-manuscript.md](docs/add-your-first-manuscript.md).

## Features

### Importing

![The Add dialog of the browser UI with drag and drop](docs/screenshots/web-add-dialog.png)

| Source | What happens |
|---|---|
| IIIF manifest (v2 or v3), URL or file | Pages, labels, metadata and rights are read; images are downloaded once |
| IIIF collection | Its manuscripts are listed and you pick one or several |
| A library's item or viewer web page | The page is read for its IIIF manifest link |
| Folder or zip of images (JPEG, PNG, TIFF) | Pages in natural order (`p2` before `p10`), named after their files |
| PDF | Each page that is a scanned image becomes a page; a renderer can be configured for the rest |
| CSV/TSV catalogue | One row per manuscript with a manifest column; tick rows and import |
| Search | Open aggregators queried through their official APIs, with robots.txt and rate limits honoured |

Texts come in seven formats: plain text (with `--- page <label> ---` markers),
TEI, PAGE-XML, ALTO, IVTFF-style transliteration, hOCR, and CSV/TSV of page,
line and text. Each is matched to the pages by label, image name or order, and
the preview shows how many pages matched before anything is written.

**How to use:** Add (Ctrl+O) or drag and drop; *Add text to manuscript…*
(Ctrl+Shift+T) for texts. On the command line, `ws import <folder|zip|pdf|link>`,
`ws import --catalogue FILE`, `ws search WORDS` and `ws import-text`. Every
import is safe to repeat and can be resumed. Details:
[docs/importing](docs/importing/README.md).

### Library and page navigation

The library panel lists your manuscripts, with progress bars for running
imports, and the pages of the open manuscript as thumbnails.

![The library panel with the pages of the open manuscript](docs/screenshots/native-reading.png)

**How to use:** pick a manuscript, then a thumbnail; turn pages with the arrow
keys or Page Up/Down, jump with *Go to page…* (Ctrl+G), and copy a stable page
reference with Ctrl+Shift+C. *Remove* lists exactly what will be deleted and
what is kept before it asks you to confirm.

### Deep zoom, caching and offline use

![Deep zoom on a sample page](docs/screenshots/native-deep-zoom.png)

Every page is cut into a tile pyramid once (in the background after an
import). The viewer loads only the tiles in view, from local disk, so zooming
from the whole page to the pen strokes is instant and works offline. The
browser UI keeps tiles in its own cache as well and shows clearly when it is
offline.

**How to use:** scroll or `+`/`-` to zoom, drag to pan, Home to fit the page,
Ctrl+0 for actual pixels, M to mirror. `ws tiles --slug S` rebuilds tiles by
hand; only changed pages are redone.

### Overlays and layers

![An overlay layer drawn over the page, with its legend and the inspector](docs/screenshots/native-overlays.png)

Overlay layers are vector drawings in the page's pixel frame (lines, outlines,
boxes), written by you, by scripts through the API, or by add-ons. Each layer
has a legend and per-class colours; the inspector shows the details of the
item under the pointer or selected.

**How to use:** O shows or hides all overlays; each layer has its own switch
and opacity in the layers list; click an item to select it (Escape clears).
Scripts write layers with `PUT /api/manuscripts/{m}/pages/{p}/overlays/{layer}`
(see [the HTTP API](docs/http-api.md)).

### Transcriptions and alignment

![The Transcribing layout: page image beside its transcription](docs/screenshots/native-transcribing.png)

Text layers are shown beside the page, line by line. Lines with boxes can be
highlighted on the image; alignment options control how a text is matched to
the pages (by label, image name or order) when it is imported.

**How to use:** switch to the Transcribing layout (Ctrl+Alt+2), choose the text
layer in the transcription panel, and click a line to find it on the page.

### Notes and findings

Notes are pinned to a page or to a region of it, with tags and replies; every
change is kept in an append-only history and shows who made it. Findings are
longer write-ups about a manuscript with a status, tags and sources, and can be
searched and exported.

![Notes and findings beside the page in the Transcribing layout](docs/screenshots/native-transcribing.png)

**How to use:** the Notes and findings panel lists what is attached to the
page in view. In the browser UI press N, then click the page, to pin a note to
that spot (on a phone, press and hold); the research view lists findings. Export notes per manuscript
with `GET /api/manuscripts/{m}/notes/export`.

### Docking workspace and layouts

![The Comparing layout: page, transcription and notes side by side, with import jobs and the log below](docs/screenshots/native-comparing.png)

Every panel (library, viewer, layers, transcription, notes, inspector, search,
import jobs, log, settings, add-on panels) is a tab you can dock, split, stack or float
in its own window. Three named layouts are built in, and you can save your own.

| Layout | For |
|---|---|
| Reading (Ctrl+Alt+1) | Library, page, inspector |
| Transcribing (Ctrl+Alt+2) | Page beside its text |
| Comparing (Ctrl+Alt+3) | Page, text and notes side by side, with jobs and the log |

**How to use:** drag a tab by its title to move it; Ctrl+Shift+F floats the
focused panel; Ctrl+W closes it. The workspace is remembered between runs.

### Command palette and toolbars

![The command palette (Ctrl+K) filtering commands as you type](docs/screenshots/native-palette.png)

Everything the app can do is a command with a name, an icon and optional
shortcuts, available from the palette, the menus and the toolbars. Add-ons can
add their own commands.

**How to use:** Ctrl+K (or Ctrl+Shift+P) and type a few letters. Toolbars are
customizable: add, remove and reorder buttons in the toolbar editor; on narrow
windows extra buttons move into an overflow menu. F1 lists every shortcut.

### Light and dark themes

![The Reading layout in the dark theme](docs/screenshots/native-dark.png)

Both front ends follow the system theme by default and share one set of design
tokens, checked for contrast.

**How to use:** Ctrl+Shift+L switches, or pick System, Light or Dark in the
settings (`--theme` on the command line).

### The browser UI

![The browser UI on a desktop: library, page viewer and side panel](docs/screenshots/web-desktop.png)

`ws serve` serves the same library to a browser: a one-row top bar, a docked
viewer toolbar, resizable panels, the command palette, and the Add dialog with
drag and drop. It installs as an app on phones and tablets.

<p align="center"><img src="docs/screenshots/web-phone.png" alt="The browser UI on a phone-sized screen" width="300"></p>

![The browser UI in the dark theme](docs/screenshots/web-dark.png)

**How to use:** `ws serve` and open the address it prints on the same computer.
For other devices, put an authenticating reverse proxy in front and switch to
proxy mode (see [security model](docs/security-model.md#proxy-mode)).

### Add-ons

![An installed add-on waiting for approval, with the permissions it asks for](docs/screenshots/native-addon-approval.png)

Add-ons are WebAssembly modules with a manifest (`addon.toml`) that lists the
permissions they want: reading pages or records, writing their own records,
showing a panel, offering commands. Nothing runs until you approve that add-on
at that exact file hash; a rebuilt add-on asks again.

**How to use:** copy the add-on into `<data_dir>/addons/<id>/`, then approve it
on its card in the native app or with `ws addon approve <id>`
(`--only read:pages,ui:panel` approves a subset). `ws addon list` shows what
each one asks for and has. See [docs/addons](docs/addons/README.md).

### Backup and export

`ws backup` takes a consistent snapshot of the database and copies it to an
[rclone](https://rclone.org) remote (any rclone destination, local folders
included); `ws restore` brings a snapshot back into an empty directory.
Notes, findings and counts can be exported as files at any time, and nothing is
ever stored in a format only the app can read: the library is plain folders of
images, manifests and provenance records.

```sh
ws backup --remote myremote:workshop-backups
ws restore --from myremote:workshop-backups --to restored-data
```

Details: [docs/backup.md](docs/backup.md).

## Keyboard shortcuts

Native app (the browser UI uses the same keys where the browser allows).
Press F1 for the full list, including add-on commands.

| Keys | Action |
|---|---|
| Ctrl+K, Ctrl+Shift+P | Command palette |
| Ctrl+O | Add manuscript… |
| Ctrl+Shift+T | Add text to manuscript… |
| Left, Page Up / Right, Page Down | Previous / next page |
| Ctrl+Home / Ctrl+End | First / last page |
| Ctrl+G | Go to page… |
| Ctrl+Shift+C | Copy page reference |
| Home | Fit page |
| `+`, Ctrl+= / `-`, Ctrl+- | Zoom in / out |
| Ctrl+0 | Actual pixels |
| M | Mirror page |
| O | Show or hide overlays |
| Escape | Clear selection |
| Ctrl+Alt+1 / 2 / 3 | Reading / Transcribing / Comparing layout |
| Ctrl+Shift+F | Float the focused panel in its own window |
| Ctrl+W | Close the focused panel |
| Ctrl+Shift+L | Switch light and dark |
| F5 | Reload page data |
| F1, ? | Keyboard shortcuts |
| Ctrl+Q | Quit |

## Install and build

You need [Rust](https://rustup.rs) 1.94 or newer and, for the browser UI,
[Node.js](https://nodejs.org) 20 or newer. The native app uses egui/eframe 0.35
on wgpu; add-ons run on wasmtime 47. The database (SQLite) is compiled in.

```sh
cargo build --release -p ws-cli -p ws-native -p ws-mcp
(cd web && npm ci && npm run build)
```

| OS | Extra steps | Binaries |
|---|---|---|
| Linux | Desktop libraries for the native window, e.g. Debian/Ubuntu: `sudo apt install libxkbcommon-dev libwayland-dev libx11-dev libvulkan-dev` | `target/release/ws`, `target/release/ws-native` |
| macOS | `xcode-select --install` (Metal is used, nothing else needed) | same |
| Windows | Rust with the MSVC toolchain, Node.js; run the commands in PowerShell | `target\release\ws.exe`, `target\release\ws-native.exe` |

Optional: `rustup target add wasm32-unknown-unknown` to build add-ons,
[rclone](https://rclone.org) for remote backups. Run everything with:

```sh
target/release/ws init        # once: a local-mode config in your platform's config directory
target/release/ws-native      # the desktop app
target/release/ws serve       # the browser UI, at the address it prints
```

The native app can also be driven for automation: `--script FILE` runs UI
actions (add, open-page, command, key, layout, theme, screenshot, ...) and
`--screenshot FILE` writes a PNG once the view has loaded.
`tools/make_screenshots` regenerates every picture in this README that way.
More: [docs/getting-started.md](docs/getting-started.md) and
[docs/native.md](docs/native.md).

## Configuration and file locations

The workshop is local-first out of the box: both listeners bind loopback only,
a browser on the same computer needs no login (*local mode*), the agent API is
off, and the assistant, image filters and knowledge-base panels stay hidden
until you configure them.

| | Linux and BSD | macOS | Windows |
|---|---|---|---|
| Config `workshop.toml` | `~/.config/manuscript-workshop/` | `~/Library/Application Support/manuscript-workshop/` | `%APPDATA%\manuscript-workshop\config\` |
| Database, library, add-ons | `~/.local/share/manuscript-workshop/` | `~/Library/Application Support/manuscript-workshop/` | `%APPDATA%\manuscript-workshop\data\` |
| Rebuildable caches | `~/.cache/manuscript-workshop/` | `~/Library/Caches/manuscript-workshop/` | `%LOCALAPPDATA%\manuscript-workshop\cache\` |

`ws paths` prints the locations in use; `--config`, `--data-dir`,
`--cache-dir` and `WS_CONFIG` choose others. The current directory is never
searched for a config. Every key is described in
[`config/workshop.example.toml`](config/workshop.example.toml) and
[docs/configuration.md](docs/configuration.md).

## Add-on development

Start from the [add-on template](addon-template/) (a per-page checklist),
build it for `wasm32-unknown-unknown`, copy it into the add-ons directory and
approve it. The SDK (`crates/ws-addon-sdk`) gives you the event types, host
calls and the `export_addon!` macro; the same crate compiles natively so you
can unit-test an add-on without the host.

- [Writing add-ons](docs/addons/README.md) and [the SDK](docs/addons/sdk.md)
- [Manifest](docs/addons/manifest.md), [permissions](docs/addons/permissions.md), [host API](docs/addons/api.md)

## Security model

- Loopback only: both listeners refuse non-loopback addresses, and every
  request's `Host` and `Origin` are checked (DNS-rebinding and cross-site
  defence).
- Local mode trusts a browser on this computer and nobody else; proxy mode
  trusts only an authenticating reverse proxy you configure, and only the logins
  you list.
- Configs that can name programs must be owned by you and not writable by
  others; the current directory is never read.
- Add-ons are sandboxed (no files, network or clock) and need approval per file
  hash and per permission.
- Imports refuse requests to your own machine and local network.

Read [SECURITY.md](SECURITY.md) and [docs/security-model.md](docs/security-model.md)
before sharing a machine or putting a proxy in front.

## Architecture

```text
   ws-native (egui)        web/ (Svelte)       ws-mcp (MCP)     add-ons (wasm)
        |                       |  HTTP            |  HTTP           |  host calls
        |                       v                  v                 v
        |                  +-----------------------------+     +-----------+
        +----------------->|  ws-api  (axum, two         |<--->| ws-addon  |
        |  (in process)    |  loopback listeners)        |     | (wasmtime)|
        |                  +-----------------------------+     +-----------+
        v                      |        |          |
   ws-import  ws-discover  ws-texts  ws-store   ws-tiles  ws-overlay
   (folders, zip, PDF,     (7 text   (SQLite,   (tile     (WSOV binary
    IIIF, catalogues)       formats)  history)   pyramids) overlays)
        \__________________________ ws-core (types) _______________________/
                     ws-library (IIIF, network policy)   ws-backup
```

| Crate | Role |
|---|---|
| `ws-cli` | The `ws` command: init, import, search, tiles, serve, backup, add-ons, agent tokens |
| `ws-native` | The desktop app: docking workspace, command registry, Add window, add-on panels |
| `ws-api` | HTTP API and static web app; auth, config, features, import jobs |
| `ws-core` | Shared types: manuscripts, pages, regions, notes, overlays, authors |
| `ws-store` | SQLite store with append-only, versioned records |
| `ws-import`, `ws-discover`, `ws-library` | Importers, aggregator search, IIIF and the network policy |
| `ws-texts` | Transcription parsers and page alignment |
| `ws-tiles`, `ws-overlay` | Tile pyramids and the compact overlay format |
| `ws-addon`, `ws-addon-sdk` | Add-on host (wasmtime) and guest SDK |
| `ws-mcp` | Optional MCP server for AI agents ([docs/mcp.md](docs/mcp.md)) |
| `ws-backup` | Snapshots, backup and restore |

## Contributing, licence and acknowledgements

Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md) and the
[code of conduct](CODE_OF_CONDUCT.md). Run the checks before a pull request:

```sh
cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
(cd web && npm test && npm run check && npm run build)
```

Licensed under MIT, see [LICENSE](LICENSE). The sample pages in `samples/`
are synthetic and dedicated to the public domain (CC0 1.0). Manuscripts you
import keep their own licences: check each library's rights statement before
sharing images or derived work.

Built on [egui](https://github.com/emilk/egui), [wgpu](https://wgpu.rs),
[axum](https://github.com/tokio-rs/axum), [wasmtime](https://wasmtime.dev),
[SQLite](https://sqlite.org), [Svelte](https://svelte.dev),
[OpenSeadragon](https://openseadragon.github.io) and
[Phosphor icons](https://phosphoricons.com), and on the
[IIIF](https://iiif.io) community's open standards.

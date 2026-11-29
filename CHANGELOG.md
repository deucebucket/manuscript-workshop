# Changelog

## 0.1.0 (unreleased)

First public version.

### Second pre-release audit fixes

- Fonts are checked before they are stored or loaded, in both apps: header
  lengths, a table directory inside the file with no overlapping or repeated
  tables, at most 128 tables, 16 MB per table and 20 MB unpacked (WOFF is
  unpacked into a capped buffer), then a parse with a character map, sane
  metrics and glyph outlines that draw. Uploads that fail get `400` with the
  reason; the native app checks fonts off the UI thread, skips one that fails
  with the reason in the text pane, and skips at the next start a font that was
  being loaded when the app stopped. A font can be removed (`DELETE
  /api/manuscripts/{m}/font`, **Remove** in the text pane, `ws font remove`);
  `ws font list|check|add`.
- Filters: the two presets are rendered first and on their own; the layers
  cache has a size limit (`[layers] max_cache_mb`, default 20 GB, least
  recently viewed pages go first) and `ws layers usage|clear`. The browser's
  filter picker always offers the presets and its menu stays on screen.
- Smaller fixes: a line box needs a width and height; the native crop uses the
  bounded image decoder; `GET /api/addons` reports a refused `approvals.toml`
  instead of failing; findings show their free label as "batch" in both apps;
  in a short native window the view toolbar docks above the page until moved;
  the browser's Text and image panel no longer covers the transcription and
  Escape turns the cone off; documentation of the font API, the script verbs
  and the filter cache's disk use; picture credits corrected.

### Pre-release audit fixes

- Security: the add-on sandbox runs on wasmtime 48.0.10 (RustSec fixes; Rust
  1.95.0 pinned in `rust-toolchain.toml`), url 2.5.9; `cargo audit` and `npm
  audit` run in CI. `approvals.toml` gets the config file's trust checks and is
  written with mode 600. `ui:panel` is enforced; add-on log lines are capped.
  Every response carries anti-framing, `nosniff` and content-security-policy
  headers. Local mode also refuses `Via` and `X-Forwarded-Server`; the network
  policy refuses Teredo and the 6to4 relay range.
- IIIF imports fetch the full-resolution image from the image service (tiled
  for servers that cap request size, `[import] iiif_max_px`), with bounded
  memory; PDF loading is bounded (`pdf_max_mb`, `pdf_max_decoded_mb`). Imports
  record only the name of a local folder or file, never its full path.
- Built-in image filters (contrast, local contrast, sharpen, gamma, invert,
  grayscale, false colour, red-free, single channels) in both apps, with no
  external program; see `docs/filters.md`.
- Dark is the default theme in both apps.
- Symbol provenance uses a configurable date cutoff (`date_cutoff`; records
  answer `before_cutoff`), and `GET /api/addons` re-reads an add-on only when
  its files change.
- `EXPORT_MANIFEST.json` no longer names a source commit.
- A generic Findings view; project-specific views are not part of this tree.
  The assistant program's arguments come from the config (`args`,
  `grounded_args`).
- The browser UI no longer loops on its start address. Docs: browser keyboard
  table, one app per data directory, `RELEASE_CHECKLIST.md`,
  `THIRD_PARTY_NOTICES.md`.

### Second export

- Native app: docking workspace with Reading, Transcribing and Comparing
  layouts and saved layouts, floating panels, a command registry with the
  command palette (Ctrl+K), customizable toolbars, light and dark themes on
  shared design tokens, an Add window with drag and drop, search, catalogue,
  texts and remove, add-on commands, scripted input (`--script`) and
  screenshots (`--screenshot`), one app per data directory (a lock with a
  notice; a second start does not hand its request to the first window).
- Importer (`ws import`, Add in both front ends): folders, zips, PDFs, IIIF
  manifests and collections, library item pages, CSV/TSV catalogues, search of
  open aggregators; dedupe, journal and resume, hardened zip and PDF handling,
  remote data never read as a local path.
- Text import options for alignment; binary files refused.
- Web UI rework: one-row top bar, docked viewer toolbar, resizable panels,
  command palette, feature gating (`GET /api/features`), offline states,
  Phosphor icons.
- Server: local mode by default with an HTML explanation page for refused
  browsers; proxy mode needs `proxy_login_header`; agent API off unless
  configured; `ws init` and `ws paths`; live library events; page bundles;
  SIGHUP reload of `[counts]`, `[views]` and labels; `GET /api/addons`.
- Docs: README rewritten with screenshots of every feature; native app and
  add-on SDK guides; all import formats; `tools/make_screenshots`.

- `ws`: import from IIIF manifests, image folders and transcription files
  (plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV, hOCR); tiles; serve; backup
  and restore; add-on approval; agent tokens.
- Web app: deep-zoom viewer, notes on regions, text layers, counts, image
  filters, overlays, saved crops and side-by-side comparison, reference symbols.
- Native viewer (`ws-native`) with add-on panels.
- Add-on API v0: sandboxed WebAssembly, permissions approved per add-on and
  per build; SDK, template and the counts add-on.
- MCP server for AI agents (agent API off by default).
- Local mode by default: loopback only, no login, no default credentials.

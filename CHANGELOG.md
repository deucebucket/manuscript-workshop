# Changelog

## 0.1.0 (unreleased)

First public version.

### Second export

- Native app: docking workspace with Reading, Transcribing and Comparing
  layouts and saved layouts, floating panels, a command registry with the
  command palette (Ctrl+K), customizable toolbars, light and dark themes on
  shared design tokens, an Add window with drag and drop, search, catalogue,
  texts and remove, add-on commands, scripted input (`--script`) and
  screenshots (`--screenshot`), single instance.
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

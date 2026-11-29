# Changelog

## 0.1.0 (unreleased)

First public version.

- `ws`: import from IIIF manifests, image folders and transcription files
  (plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV, hOCR); tiles; serve; backup
  and restore; add-on approval; agent tokens.
- Web app: deep-zoom viewer, notes on regions, text layers, counts, image
  filters, overlays, saved crops and side-by-side comparison, symbol lab.
- Native viewer (`ws-native`) with add-on panels.
- Add-on API v0: sandboxed WebAssembly, permissions approved per add-on and
  per build; SDK, template and the counts add-on.
- MCP server for AI agents (agent API off by default).
- Local mode by default: loopback only, no login, no default credentials.

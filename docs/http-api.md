# HTTP API

The web app, the native viewer's sibling processes and agents all use one JSON
API. It is the same on both listeners; only how the caller is identified
differs (see the [security model](security-model.md)). Use the agent listener
with `Authorization: Bearer <token>` for scripts.

```sh
curl -s -H "Authorization: Bearer $WS_AGENT_TOKEN" http://127.0.0.1:8461/api/manuscripts
```

Writes from a browser must come from the app's own origin. Errors are JSON
`{"error": "<message>"}` with a fitting status (`401`, `403` for a foreign
origin, `404`, `409` with `"error": "stale_image"` and the current image hash,
`421` for an unknown host).

## Main routes

| Route | Methods | What |
|---|---|---|
| `/api/me` | GET | who the caller is |
| `/api/manuscripts` | GET | the library |
| `/api/manuscripts/{m}/pages` | GET | pages in order |
| `/api/manuscripts/{m}/pages/{p}` | GET | one page: image size, sha256, tile URLs |
| `/api/manuscripts/{m}/pages/{p}/annotations` | GET, POST | notes on a page |
| `/api/annotations/{id}` | PATCH | edit a note (body, status, tags) |
| `/api/manuscripts/{m}/pages/{p}/counts` | GET, PUT | per-page counts; `.../counts/history` |
| `/api/manuscripts/{m}/counts/export` | GET | every page's counts, JSON or `?format=csv` |
| `/api/manuscripts/{m}/pages/{p}/text` | GET | the page's text layers |
| `/api/manuscripts/{m}/pages/{p}/text/{layer}` | PUT | write one text layer of a page |
| `/api/manuscripts/{m}/findings`, `.../findings/{key}` | GET, PUT, DELETE | findings (versioned) |
| `/api/manuscripts/{m}/pages/{p}/overlays`, `.../overlays/{layer}` | GET, PUT, DELETE | vector overlay layers |
| `/api/manuscripts/{m}/font`, `.../font/info`, `.../font/variants` | GET, PUT, DELETE | the manuscript's fonts, see [below](#manuscript-fonts) |
| `/api/manuscripts/{m}/items`, `/links` | GET, PUT, DELETE | saved crops and links between them |
| `/api/manuscripts/{m}/symbols`, `/compositions`, `/equations` | GET, PUT | symbol sets and compositions |
| `/api/manuscripts/{m}/notes/export` | GET | all notes of a manuscript |
| `/api/events?since=N&limit=M` | GET | the event log (every change), oldest first |
| `/api/stream` | GET | the same as server-sent events, resumable with `Last-Event-ID` |
| `/api/focus` | POST | ask open viewers to fly to a page or region |
| `/tiles/{m}/{p}/{version}/...` | GET | IIIF Image API tiles, cacheable forever |

Regions are normalized (`0..1`) shapes plus the sha256 of the image they were
drawn on. Every write is recorded in the append-only event log with its author.

The authoritative list is the router in `crates/ws-api/src/lib.rs`; the MCP
tools in [mcp.md](mcp.md) wrap the most useful ones.

## Manuscript fonts

A manuscript's fonts (the default and named variants) are files under the library, one record each.

| Request | What |
|---|---|
| `PUT /api/manuscripts/{m}/font?variant=&label=&family=&hand=&borrowed=` | upload a font (the request body is the file, at most 4 MB) |
| `GET /api/manuscripts/{m}/font?variant=` | the font file (`?v=<sha256 prefix>` makes it cacheable for good) |
| `GET /api/manuscripts/{m}/font/info?variant=` | its record, or 404 |
| `GET /api/manuscripts/{m}/font/variants` | every font, without the files, the default first |
| `DELETE /api/manuscripts/{m}/font?variant=` | remove a font (204; 404 when there is none) |

Query values: `variant` is 1-40 of `A-Z a-z 0-9 _ -` (left out or `default`: the default font; a
variant named `alpha_<id>` belongs to the alternative alphabet `alpha_<id>`); `label` (up to 120
bytes) is the name people see; `family` (up to 80) the font's family name; `hand` (up to 20) the
scribe the font was made for, which lets the browser's text pane offer **Read as one scribe**;
`borrowed` (up to 2,000) the characters that font has only as shapes taken from another hand,
which the text pane tints, with a note, so they are not mistaken for that scribe's own.

Every upload is checked before it is stored (`ws font check FILE` runs the same check), and
never inside the server process: `ws` starts itself as a font-check worker (`ws font-check-worker`,
an internal command) with an empty environment and hard limits (512 MiB of address space, 6 s of
CPU, 8 s of wall-clock time, no core dumps, no file writes) and reads back one verdict line. At most
two checks run at once (a third waits up to 20 s, then gets `503`), and when the client goes away
its worker is killed. A worker that crashes or runs out of its limits means the font is refused;
the server is not affected. Verdicts are cached by the file's SHA-256 under the cache directory
(`font-verdicts/`), so a file is checked once.

The worker checks, each on a budget:

- the format by its first bytes (TTF, OTF, WOFF or WOFF2), a table directory inside the file with
  no overlapping or repeated tables (at most 128), every table at most 16 MB and the unpacked font
  at most 20 MB (a WOFF is unpacked into a buffer whose size is fixed before anything is inflated);
- the parse egui does, with a character map, units per em from 16 to 16,384, and ascent, descent
  and line gap within 4 em;
- composite glyphs, walked before anything is drawn: at most 8 levels deep, 1,024 components and
  20,000 points per glyph with every component expanded, no cycles;
- `GSUB` and `GPOS`: at most 4,096 lookups, 32,768 subtables and 4,096 features, then a shaping
  trial over the mapped characters;
- every glyph id, including those only a substitution reaches: drawn with a pen that stops the draw
  the moment the glyph passes 20,000 path commands (or the font 8 million), its box within 16 em of
  its origin and its advance within 16 em, then rasterised with the same rasteriser egui uses at a
  text size, and the largest glyph once at 1,024 pixels across;
- a total time budget of 4 s, tested while drawing.

A file that fails is refused with `400` and the reason. WOFF2 is checked at its header only; the
browser's own font check does the rest, and the native app does not load WOFF2. Fonts stored before
these checks existed are checked again when they are loaded, and one that fails is skipped with a
message, never installed. Removing a font also deletes its file when no other font of the
manuscript uses it.

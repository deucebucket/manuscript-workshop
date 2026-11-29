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
| `/api/manuscripts/{m}/tests`, `.../tests/{key}` | GET, PUT, DELETE | test definitions and results |
| `/api/manuscripts/{m}/pages/{p}/overlays`, `.../overlays/{layer}` | GET, PUT, DELETE | vector overlay layers |
| `/api/manuscripts/{m}/items`, `/links` | GET, PUT, DELETE | saved crops and links between them |
| `/api/manuscripts/{m}/symbols`, `/compositions`, `/equations` | GET, PUT | symbol sets and compositions |
| `/api/manuscripts/{m}/explore/{kind}` | GET, PUT, DELETE | tasks, concept cards, ideas |
| `/api/manuscripts/{m}/notes/export` | GET | all notes of a manuscript |
| `/api/events?since=N&limit=M` | GET | the event log (every change), oldest first |
| `/api/stream` | GET | the same as server-sent events, resumable with `Last-Event-ID` |
| `/api/focus` | POST | ask open viewers to fly to a page or region |
| `/tiles/{m}/{p}/{version}/...` | GET | IIIF Image API tiles, cacheable forever |

Regions are normalized (`0..1`) shapes plus the sha256 of the image they were
drawn on. Every write is recorded in the append-only event log with its author.

The authoritative list is the router in `crates/ws-api/src/lib.rs`; the MCP
tools in [mcp.md](mcp.md) wrap the most useful ones.

# workshop-web

The browser front end of the manuscript workshop: a responsive deep-zoom page
viewer (OpenSeadragon over the server's static IIIF tiles) with notes and live
updates. Svelte 5, Vite, TypeScript, vitest. No UI framework.

## Layout and commands

- **One row of chrome on every screen.** The top bar holds the library button, page turns, the
  page name ("12 of 120") and the page's panels; what does not fit folds into **More** (which
  also lists the other views, the manuscript actions, the theme and help). The viewer has its
  own docked toolbar (above the page; at the bottom on phones). It takes its own row, so the page
  is fitted into the space left and no control covers it.
- **Resizable panels.** Library, side panel (notes, findings, saved items, counts), assistant and
  the text beside the page have drag handles (also arrow keys, Home/End, Enter or double click for
  the default). Sizes are kept per device. Under 900 px the app is one column: the library is a
  drawer and panels are bottom sheets. A full dock layout (dockview) was left out: its panels
  re-parent DOM nodes, which breaks OpenSeadragon's canvas sizing and touch handling, and it would
  add a large dependency for little gain over the splits.
- **Commands.** Every action is registered once in `src/lib/appcommands.ts` (ids shared with the
  native app: `page.next`, `view.fit`, `view.mirror`, `theme.toggle`, …). The toolbars, menus
  and the **command palette** (Ctrl+K or Ctrl+Shift+P; fuzzy match on label, keywords and id,
  recently used first) are generated from it. Shortcuts: ← → / PageUp PageDown turn pages,
  N adds a note, T text and layers, M mirror, I invert, L magnifier, F filter layers, - = 0 zoom
  and fit, [ ] rotate, Ctrl+B library, Ctrl+Shift+L light or dark.
- **Themes.** Light and dark follow the system; More > Appearance (or Ctrl+Shift+L) chooses one.
  Colours, spacing, type and motion come from `src/tokens.css`, generated from
  `../design/tokens.json` (shared with the native app; never edit it by hand). Icons are Phosphor
  (MIT), vendored in `src/lib/icons.ts`.
- **What is shown follows the server.** `GET /api/features` says which views and tools are on;
  the rest are hidden and never requested. The assistant button uses `chat_label`. Without that
  route (an older server) only the generic tools are shown.
- **Optional extras.** Views and page tools that are not part of the generic app live in
  `src/extras/<name>/index.ts`; `src/lib/extras.ts` finds them with `import.meta.glob` and the
  rest of the app only asks it (views, page tools, an in-place repair dialog, extra search
  results, extra Explore task kinds, symbol-set grouping). A build without `src/extras/` offers
  none of them and needs no other change.
- **Offline.** The image on screen always belongs to the page in the title; a page never opened
  on this device shows an offline card and opens by itself when the connection returns. The
  service worker keeps the library lists from the first visit.

## Use

- Hash routes: `#/m/<manuscript>/p/<page>` (the server has no SPA fallback).
- Long-press (500 ms, under 8 px drift) on the page to add a point note there.
  **Add a note** (the pin button, or N) arms placing: the next tap or click pins it there.
- Tap a marker to read its thread; reply and edit tags in the note sheet
  (bottom sheet under 900 px wide, side panel above).
- Marker colour and shape show who wrote it: human (circle), agent (diamond),
  model (square). Every finding shows a `controls: none` or `controls:
  self-reported` badge; `self-reported` is read from the tag
  `controls:self-reported`.
- A `focus` event ("look here") flies to the region and pulses it. With
  `prefers-reduced-motion` the fly is instant and the pulse is static.
- Filters view: `#/m/<m>/p/<page>/filters[?l=<layer>&c=<layer>]`, opened from the
  viewer toolbar ("Compare filter layers", or F). One viewer shows the page through each image filter the
  server renders (`/api/.../pages/<p>/layers`, tiles under `/iiif-layers/`), with
  the original as the first layer. `l` is the shown layer, `c` the compare layer.
  - Flip: swipe left/right with one finger **only at the fitted zoom** (a
    zoomed-in drag always pans), the `‹ ›` buttons, the arrow keys, or tap a
    thumbnail in the grouped strip (below the image on a phone, a column beside
    it from 700 px wide). `i` shows the layer's info text (source and credit
    lines for extra imaging bands).
  - Compare: `Compare` shows layer A left and layer B right of a divider. Drag
    the round handle (48 px) or use the arrow keys on it; Home/End jump to the
    ends. Tap the A or B chip, then a thumbnail, to choose that side. Swipe
    flipping is off while comparing.
  - Pan and zoom (pinch, wheel, double-tap, drag) are one transform shared by
    every layer, the divider and the strokes.
  - `Strokes` draws the `inktrace` overlay above the image (opacity slider);
    tapping a stroke opens the same item popup as the page view.
  - The first request for a page starts a render that takes minutes; the screen
    shows the original and a progress card and re-asks every 5 s while open.

- Add a manuscript: the **+ Add** button in the library list opens a dialog (drop
  a folder, zip, PDF or images, paste a link, search open collections, or import
  rows of a CSV catalogue). Progress bars in the list follow the server's
  `import.*` events. **Add transcription** and **Remove** act on the open
  manuscript. See [Add your first manuscript](../docs/add-your-first-manuscript.md).

## Build and test

```
npm ci            # or npm install
npm test          # vitest: gestures, coordinates, stream reconnect, routes, commands, panels, offline
npm run check     # svelte-check
npm run build     # writes dist/, which `ws serve` serves (web_dist in the config)
```

## Develop

Run the server (`ws serve --config ../config/workshop.toml`), then
`npm run dev` and open http://localhost:5173/. Vite proxies `/api`, `/iiif` and `/tiles`
to `http://127.0.0.1:8460` (`WS_DEV_TARGET=http://127.0.0.1:<port>` for another server) with `changeOrigin` and rewrites `Origin` to that
address, because the server refuses writes with a foreign `Origin` and any
unknown `Host`. A server in local mode (what `ws init` writes) needs nothing else.
Against a server in proxy mode, stand in for the identity header your proxy adds:
`WS_DEV_LOGIN_HEADER=<the config's proxy_login_header> WS_DEV_LOGIN=<allowlisted login> npm run dev`.
Or build (`npm run build`) and let `ws serve` serve `dist/`.

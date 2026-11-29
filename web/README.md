# workshop-web

The browser front end of the manuscript workshop: a responsive deep-zoom page
viewer (OpenSeadragon over the server's IIIF tiles) with notes, counts, image
filters and overlays, saved items and side-by-side comparison, research findings
and tests, a text pane, a symbol lab, an explore mode, and an optional assistant
chat. Svelte 5, Vite, TypeScript, vitest. No UI framework.

## Build and test

```
npm ci            # or npm install
npm test          # vitest: gestures, coordinates, routes, stream reconnect, ...
npm run check     # svelte-check
npm run build     # writes dist/, which the server serves
```

## Develop

Start the server locally (`ws serve`), then run `npm run dev` and open
http://localhost:5173/. Vite proxies `/api`, `/iiif`, `/iiif-layers` and `/tiles`
to `http://127.0.0.1:8460` and rewrites the `Origin` header to that address,
because the server refuses writes with a foreign `Origin`. In local mode the
server accepts a browser on the same machine without any identity header.

## Hash routes

The server has no single-page-app fallback, so views live in the URL hash:

- `#/m/<manuscript>` and `#/m/<manuscript>/p/<page>`: the page viewer
- `#/m/<manuscript>/p/<page>/filters[?l=<layer>&c=<layer>]`: one page through each
  image filter, with an optional compare layer
- `#/m/<manuscript>/compare[?a=<target>&b=<target>]`: two pages or saved items side by side
- `#/m/<manuscript>/research`, `/tests[/<key>]`, `/lab[/<key>]`, `/explore[/<section>[/<key>]]`
- `#/chat`: the assistant chat in its own window

`#/lab`, `#/research`, `#/tests` and `#/explore` without a manuscript open the one
used last, else the first in the list.

## Gestures

- Long-press (500 ms, under 8 px drift) on the page to add a point note there.
  The `+` button adds one at the centre of the view, for keyboards and mice.
- Tap a marker to read its thread; reply and edit tags in the note sheet (a
  bottom sheet under 900 px wide, a side panel above).
- Pinch, wheel, double-tap and drag zoom and pan. In the filters view, swipe
  left or right with one finger to flip layers, only at the fitted zoom.
- Marker colour and shape show who wrote a note: human (circle), agent (diamond),
  model (square).
- A `focus` event ("look here") flies to the region and pulses it. With
  `prefers-reduced-motion` the fly is instant and the pulse is static.

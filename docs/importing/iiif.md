# Importing from IIIF

[IIIF](https://iiif.io) is the standard many libraries, archives and museums
use to publish digitised manuscripts. Each digitised item has a *manifest*: a
JSON document listing its pages and where their images are.

```sh
ws import-iiif --slug my-codex --manifest https://example.org/iiif/item/manifest.json
ws import-iiif --slug my-codex --manifest saved-manifest.json --title "A better title"
```

- `--slug`: your short id for the manuscript (letters, digits, `-`).
- `--manifest`: an `http(s)` URL or the path of a manifest file you saved.
- `--title`: optional; by default the manifest's label is used.

Then build the page tiles the viewer uses: `ws tiles --slug my-codex`.

IIIF Presentation API 2 and 3 manifests are supported. Each page (canvas) is
downloaded once at full resolution from the library's image service and kept in
your library directory with the manifest and a provenance record (source URL,
licence or rights statement as declared, and checksums).

The image a manifest names is often only a preview (for example
`.../full/768,1024/0/default.jpg`). When the manifest names an IIIF Image API
service (2 or 3) for the page, the importer asks that service for the whole
image (`.../full/max/0/default.jpg`, or `.../full/full/0/default.jpg` for
version 2), honouring the `maxWidth`, `maxHeight` and `maxArea` the service
declares. The provenance record holds the URL that was really fetched and the
pixel size of the stored file.

- `[import] iiif_max_px` in the config (default 12000, `0` for no limit) is the
  longest side that will be requested. A larger image is requested scaled to
  that size (`!w,h`), and the import preview says so.
- If a server will not serve the whole image in one request (its limit is below
  the image size), the importer reads the service's tiles and stitches them
  (stored as a JPEG, noted in the provenance record) when the full size is
  within the limit; otherwise it requests the largest size the server allows.
- If the service does not work, the manifest's own image URL is used, and the
  provenance record says so.

## Finding a manifest URL

Look on the item's page in the library's online viewer for a IIIF logo, a
"IIIF manifest" link, or a "share" or "download" menu that offers one. Dragging
the IIIF logo usually gives the manifest URL. The URL often ends in
`manifest.json` or `/manifest`.

## Re-running and resuming

Running the same command again downloads only pages that are missing or that
failed, so an interrupted import is resumed, not restarted. The exit status is
non-zero while any page has failed.

## Network safety

Manifests come from outside, so the importer refuses to connect to your own
machine, your local network, link-local or other private addresses, at every
step: the manifest URL, every image URL inside it, every redirect, and every
address a host name resolves to. Proxy settings from the environment are
ignored. This keeps a malicious manifest from making the workshop reach
services on your network.

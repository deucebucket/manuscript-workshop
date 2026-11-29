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

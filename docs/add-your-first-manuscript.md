# Add your first manuscript in 60 seconds

You need the workshop running and its web page open. Nothing else.

1. **Start the app.** The first time, run `ws init` (it writes a starter config
   in local mode on two free ports). Then run `ws serve` (or open the native app)
   and open the address it prints (`ws paths` shows it again). The library list is on the left; on a phone, tap the menu button.
2. **Press Add.** It is the button at the top of the library list. A window
   opens with three ways in: **Add**, **Search** and **Catalogue**.
3. **Give it something.** Any one of these works:
   - **Paste a link** and press Look. A IIIF manifest
     (`https://example.org/iiif/manifest.json`), a collection
     (`https://example.org/iiif/collection/top`), or the ordinary web page of an
     item in a library catalogue or viewer; the workshop finds the manifest on
     the page. A collection or a catalogue lists its manuscripts so you can pick one.
   - **Drop a folder, a zip, a PDF or page images** onto the dashed box, or use
     **Choose files** or **Choose a folder**. Pages are put in natural order
     (`p2` before `p10`) and named after their files.
   - **Search.** Open the Search tab, type a few words, and press Add next to a
     result. Every source answers by itself; one that is down says so and the
     others still show.
   - **Catalogue.** Open the Catalogue tab and choose a CSV or TSV with one row
     per manuscript and a column of IIIF manifest links. Tick the rows and press
     **Import selected**.
4. **Check the form.** Edit the title, shelfmark, institution and date if the
   source got them wrong. **Licence and attribution are shown as the source gave
   them and are always kept**; if the source gave none, the form says so. You
   also see the page count and the first pages. If the same manuscript is already
   in the library you are warned and can **Open existing** or **Import anyway**.
   Press **Start**.
5. **Browse while it loads.** The manuscript appears in the list as soon as its
   first pages exist, with a progress bar in the library list. You can open it,
   read it and take notes at once; the zoom images are prepared in the
   background. **Cancel** on the bar stops the import (pages already added stay
   until you remove the manuscript).
6. **Add a transcription.** Open the manuscript and press **Add transcription**.
   Drop or choose the file (plain text, TEI, PAGE-XML, ALTO, IVTFF-style
   transliteration, hOCR, or a CSV/TSV of page, line, text). You see the format
   found, how many pages matched the manuscript's pages, and sample lines.
   Name the layer and press **Add transcription**. Adding the same text again
   changes nothing.
7. **Remove it again.** Open the manuscript and press **Remove**. The window
   lists what will be deleted (the pages, the originals, the tiles) and what
   stays behind (notes, findings and other records that point at it are kept in
   the database, not deleted), and asks you to confirm.

## If something goes wrong

- *"That is larger than this server accepts"*: the upload limit is set in the
  config (`[import] max_upload_mb`, `max_upload_files`, `max_inbox_mb`). Add it
  by link instead, or split it.
- *A PDF page is listed as not importable*: the page is not a single scanned
  image. Set `[import] pdf_renderer` in the config to a program that renders
  pages, or export the pages as images first.
- *A search source says it is unavailable*: it refused or limited the request
  (the workshop obeys robots.txt, rate limits and never works around a refusal).
  Try again later, or paste the link of the item instead.
- *"Already in the library"*: the manifest, or the very same images, were
  imported before.

## For scripts and agents

The same steps are available over the HTTP API (`POST /api/import/preview`, then
`POST /api/import`), as MCP tools (`import_preview`, `import_start`,
`import_status`, `texts_preview`, `texts_import`, `discover_search`), and to
add-ons. Uploading files and removing a manuscript are for people at the browser
only. See [the MCP server](mcp.md) and [SECURITY.md](../SECURITY.md).

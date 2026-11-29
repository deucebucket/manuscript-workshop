# Importing manuscripts and texts

A manuscript in the workshop is a *slug* (a short id you choose, like
`my-codex`), a title, and an ordered list of pages, each with one image. Texts
are *layers* of lines attached to those pages.

In the native app and the browser UI everything below is one button: **Add**
(Ctrl+O), or drag and drop onto the window. On the command line, `ws import`
takes any of these sources and works out what it is:

| You have | Command | Details |
|---|---|---|
| A IIIF manifest (v2 or v3): URL or saved file | `ws import URL` (or `ws import-iiif --slug S --manifest URL`) | [IIIF](iiif.md) |
| A IIIF collection | `ws import URL` lists it; `--pick N\|URL\|LABEL\|all` imports | [IIIF](iiif.md) |
| The web page of an item in a library catalogue or viewer | `ws import URL` (the manifest link is read from the page) | [IIIF](iiif.md) |
| A folder of page images (JPEG, PNG, TIFF) | `ws import DIR` (or `ws import-folder --slug S --title T --dir DIR`) | [Image folders](folder.md) |
| A zip of page images | `ws import FILE.zip` | [Image folders](folder.md) |
| A PDF of scanned pages | `ws import FILE.pdf` | [PDF](#pdf) |
| A CSV/TSV catalogue with a manifest column | `ws import --catalogue FILE --rows all` | [Catalogues](#catalogues) |
| Nothing yet: find manuscripts | `ws search WORDS` | [Search](#search) |
| A transcription: plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV, hOCR | `ws import-text S FILE` | [Transcriptions](texts.md) |

Useful options of `ws import`: `--title`, `--slug`, `--dry-run` (show what
would be imported), `--allow-duplicate` (import although it is already in the library),
`--progress`, and `--resume [SLUG]` to list or continue an import that was
interrupted. `ws remove SLUG` (with `--yes`) removes an imported manuscript and
lists what it keeps.

Page tiles for deep zoom are prepared after the import; `ws tiles --slug S`
builds any that are missing. Every import is safe to run again: pages already
present and unchanged are skipped, and a failed download can be retried.

## PDF

Each page of a PDF that is a single embedded scan becomes a page with that
image, losslessly. Pages that are not a single image (text, vector drawings)
are listed as not importable unless `[import] pdf_renderer` in the config names
a program that renders pages to images (for example a `pdftoppm` command line).
A PDF is read whole into memory, so `[import] pdf_max_mb` (default 512) caps the
file size and `pdf_max_decoded_mb` (default 256) caps what one compressed stream
may inflate to; a PDF past either limit is refused.

## Where an import was read from

A folder, zip, PDF or image import records only the name of what was imported
(`sample-codex`, `pages.zip`), never the directories above it. The library, its
backups and the API therefore do not carry the importing account's paths; older
records that hold a full path are shown by name only.

## Catalogues

A CSV or TSV with one row per manuscript and a column of IIIF manifest links
(and optionally an id, title, shelfmark or date). The preview lists the rows;
choose some (`--rows id1,id2`) or all of them.

## Search

`ws search` and the Search tab query open aggregators through their official
APIs (for example Digital Scriptorium, Europeana, the Library of Congress and
the Wellcome Collection). Requests follow each source's robots.txt and rate
limits; a source that refuses or is down says so and the others still answer.
Sources can be switched off in the `[discover]` section of the config.

## Safety

Remote data is only ever fetched, never read as a local path, and requests to
this machine or the local network are refused. Zip and PDF imports are checked
for path tricks, oversized members and decompression bombs; uploads from the
browser are limited by `[import] max_upload_mb` and `max_upload_files`.

Imported images are kept in the library directory (`ws paths` shows it)
together with the manifest and a provenance record, so the workshop never
needs the source again and can work offline.

## Rights

Images and texts keep the licence their holder gave them. The workshop records
the licence or rights statement a IIIF manifest declares and shows it with the
manuscript; check it before you publish images or anything derived from them.

## Samples

`samples/sample-codex/` holds three synthetic pages (made by
`samples/make_sample.py`, CC0) and `samples/sample-codex.txt` a matching
plain-text transcription, for trying things out without a download.

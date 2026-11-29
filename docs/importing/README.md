# Importing manuscripts and texts

A manuscript in the workshop is a *slug* (a short id you choose, like
`my-codex`), a title, and an ordered list of pages, each with one image. Texts
are *layers* of lines attached to those pages.

| You have | Use | Details |
|---|---|---|
| A IIIF manifest URL from a library, or a saved manifest file | `ws import-iiif --slug S --manifest URL` | [IIIF](iiif.md) |
| A folder of page images (JPEG, PNG) | `ws import-folder --slug S --title T --dir DIR` | [Image folders](folder.md) |
| A transcription: plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV, hOCR | `ws import-text S FILE` | [Transcriptions](texts.md) |

After importing images, run `ws tiles --slug S` to build the zoomable page
tiles the viewer needs. Every import is safe to run again: pages already present and unchanged are
skipped, and a failed download can be retried by running the same command.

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

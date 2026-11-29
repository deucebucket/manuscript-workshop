# Importing transcriptions and other texts

```sh
ws import-text SLUG FILE [--layer NAME] [--format FORMAT] [--dry-run]
```

The text becomes a *layer* (default name `imported`) shown beside each page and
selectable in the text pane. Importing again with the same layer name replaces
it page by page; pages whose text did not change are left alone. Use
`--dry-run` first to see what would be matched, without writing anything.

## Formats

The format is detected from the content (the file extension only breaks ties).
Force one with `--format`.

| Format | `--format` | Pages | Lines | Boxes |
|---|---|---|---|---|
| Plain text | `plain` | split at form feeds or at lines `--- page <label> ---`; otherwise one page | one per line; blank lines dropped | no |
| CSV / TSV with a header row | `csv`, `tsv` | column `page` (or `folio`, `page_id`, `leaf`) | columns `line` and `text` (or `transcription`, `content`) | `x y w h` or `x0 y0 x1 y1`, optional `page_width page_height` |
| TEI | `tei` | `<pb n="..."/>` page breaks | `<lb/>` line breaks | no |
| PAGE-XML | `page-xml` | one `<Page>` per page, with its image file name | `TextLine` | yes |
| ALTO | `alto` | one `<Page>` per page | `TextLine` | yes |
| hOCR | `hocr` | `ocr_page` | `ocr_line` | yes |
| IVTFF (locus-tagged transliteration) | `ivtff` | `<page>` headers | `<page.line>` locators; `#` lines are comments | no |

Limits: XML with a document type definition (DTD) is refused, and very large
inputs are rejected rather than loaded into memory.

IVTFF is kept as one of the generic formats on purpose: it is a published,
documented interchange format for locus-tagged transliterations (page headers
and `<page.line>` locators), used for more than one manuscript and read by other
tools, so the importer treats it like TEI or PAGE-XML rather than as
project-specific code.

## How pages are matched

Each page of the text is matched to a page of the manuscript, trying in order:

1. **Label**: the text's page label against the manuscript page's label or id,
   ignoring case, spaces, dots, leading zeros and common prefixes, so
   `Fol. 001r`, `f1r` and `1r` all match.
2. **Image name**: for formats that name the page image (PAGE-XML, ALTO, hOCR),
   that file name against the page's image file name.
3. **Order**: if nothing matched by name and the counts are equal, the first
   text page goes with the first manuscript page, and so on.

The summary says which method was used and lists anything left unmatched.

## Example

```sh
ws import-text sample samples/sample-codex.txt --dry-run
ws import-text sample samples/sample-codex.txt --layer transcription
```

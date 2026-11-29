# Search-source fixtures

Each file is a trimmed copy (a few records, unused fields removed, about 16 kB in
all) of one answer from the public search API that the matching source in
`src/` calls, saved in November 2026 so the parsers can be tested offline:

| File | Service |
|---|---|
| `wellcome.json` | Wellcome Collection catalogue API (`api.wellcomecollection.org/catalogue/v2/works`) |
| `loc.json` | Library of Congress JSON API (`www.loc.gov/manuscripts/?fo=json`) |
| `europeana.json` | Europeana Search API (`api.europeana.eu/record/v2/search.json`) |
| `digital_scriptorium.json` | Digital Scriptorium catalogue SPARQL service (`catalog.digital-scriptorium.org/query/sparql`) |

They hold catalogue metadata only (titles, dates, identifiers, thumbnail and
manifest links), no images. The providers publish this metadata for reuse:
Wellcome, Europeana and Digital Scriptorium release their catalogue data under
CC0, and the Library of Congress states no known restrictions on its API data.
If a provider asks, replace its file with an invented record of the same shape.

# Add-on permissions

A manifest lists the permissions an add-on asks for; you decide which it gets
(`ws addon approve <id> [--only a,b]`). The add-on can use only
*requested ∩ approved*. Calling a host function without its permission returns
an error to the add-on; nothing else happens.

| Permission | Allows | Host functions |
|---|---|---|
| `read:pages` | list the manuscript's pages and read one page's metadata (id, label, order, image size) | `pages.list`, `page.get` |
| `read:counts` | read the per-page counts | `counts.get` |
| `read:overlays` | list the overlay layers of a page (names and metadata, not the drawings) | `overlay.meta` |
| `read:records:addon.<id>` | read the add-on's own records | `records.get` |
| `write:records:addon.<id>` | save the add-on's own records on the page in view | `records.put` |
| `write:counts` | change a configured count on the page in view | `counts.set` |
| `write:any-page` | widen the two write permissions above to pages other than the one in view | (modifier) |
| `ui:panel` | show a panel | (replies) |
| `ui:layer`, `ui:tool` | reserved for drawing over the page and adding a toolbar button; accepted in manifests, not yet drawn by any host | |

`<id>` must be the add-on's own id: an add-on can never name another add-on's
collection. `host.info` and `log` need no permission.

## Choosing permissions

- Ask for the least you need. People see each permission in plain words before
  approving, and an add-on that asks for less is easier to trust.
- Keep state in your own records rather than in counts or settings.
- Avoid `write:any-page` unless the add-on's whole purpose is to work across
  pages; without it, a bug or a malicious update can only touch the page the
  person is looking at.

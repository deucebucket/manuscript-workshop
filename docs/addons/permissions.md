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
| `read:discover` | search open manuscript catalogues on the internet. **Network permission**: the host makes the request. See the note below | `discover.search` |
| `write:import` | add new manuscripts to the library; the host fetches public URLs and downloads images. **Network permission**: see the note below | `import.preview`, `import.start` |
| `ui:panel` | show a panel; without it a reply's panel is dropped and never drawn | (replies) |
| `ui:tool` | add commands to the palette, menus and toolbars; the native app draws them, and without it commands in a reply are dropped | (replies) |
| `ui:layer` | reserved for drawing over the page; accepted in manifests, not yet drawn by any host | |

`<id>` must be the add-on's own id: an add-on can never name another add-on's
collection. `host.info` and `log` need no permission.

## Import and discovery are network permissions

`read:discover` and `write:import` are the only permissions that make the host
reach the internet for an add-on. An add-on never gets a socket of its own, but
if a host wires an importer, an add-on holding `write:import` can make the host
fetch public URLs it names, and `read:discover` makes the host query catalogue
servers with text it chooses. That is a network egress channel, whatever the
sandbox says about the add-on itself, so treat both as network permissions when
you approve: grant them only to an add-on you would trust to call out. The host
still applies its network policy (no private, loopback or tailnet addresses).

No shipped host wires an importer today (`AddonHost::set_importer` is not
called by the CLI, the native app or the HTTP server). Until one does, these
functions answer `{"err": "import not available"}` even for an approved add-on.

## Choosing permissions

- Ask for the least you need. People see each permission in plain words before
  approving, and an add-on that asks for less is easier to trust.
- Keep state in your own records rather than in counts or settings.
- Avoid `write:any-page` unless the add-on's whole purpose is to work across
  pages; without it, a bug or a malicious update can only touch the page the
  person is looking at.

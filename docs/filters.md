# Image filters

An image filter shows a page through another rendering of its image: stretched contrast, one
colour channel, inverted, false colour and so on. Faded ink, erased text and retouching are
often easier to see in one of them than in the original. Filters are image layers: each is a
full-resolution rendering, cut into tiles like the page itself, so you can zoom into a filtered
page as far as into the original.

Both apps offer them out of the box. The built-in set is rendered by the workshop itself, in
pure Rust, with no external program and no network access. A filter set of your own can be
plugged in instead (see [An external renderer](#an-external-renderer)).

## The built-in filters

| Id | Name | What it does |
|---|---|---|
| `manuscript-ink` | Manuscript ink (recommended) | The preset for reading ink on parchment or paper, listed first: CLAHE with clip limit 2.5 on an 8 x 8 grid, then gamma 1.3 (faint strokes darker), then a light unsharp mask (radius 1.5 px, amount 0.6). Strokes get darker and crisper while the ground stays even. |
| `clahe-2-5` | CLAHE 2.5 | CLAHE of the lightness with clip limit 2.5 on an 8 x 8 grid, the common default of image tools. |
| `contrast` | Auto contrast | Auto levels: the darkest 0.5% of values become black and the brightest 0.5% white, linear in between; one curve for all channels, so colours keep their balance. |
| `local-contrast` | Local contrast | CLAHE (contrast-limited adaptive histogram equalisation) of the lightness: a grid of tiles (about 12 along the longer side), each with its own equalisation curve, bins clipped at 2.5 times the mean so flat areas are not turned into noise, curves blended bilinearly between tile centres. The colour channels move with the lightness. |
| `sharpen` | Sharpen | Unsharp mask of the lightness: Gaussian blur of radius 2 px, the difference added once. |
| `gamma` | Gamma 0.6 (lighter) | Midtones brightened, black and white unchanged. |
| `gamma-dark` | Gamma 1.8 (darker) | Midtones darkened, so faint marks on a light ground get darker. |
| `invert` | Inverted | The negative image. |
| `grayscale` | Grayscale | Lightness only (Rec. 709 weights). |
| `false-colour` | False colour (decorrelation stretch) | The RGB values are rotated onto their principal components, each component stretched to the same spread and rotated back, centred on mid-gray. Small colour differences that the strong correlation of the channels hides become strong colour differences. The colours are not the real ones. |
| `red-free` | Red-free | The green channel alone with a 0.5% contrast stretch: red and brown tones turn dark against a light ground. |
| `channel-red`, `channel-green`, `channel-blue` | Red, Green, Blue channel | One channel alone, as gray. |

The two presets come first in every filter picker, under "Presets", with Manuscript ink marked as
the recommended one. Their names and order come from `design/viewer-toolbar.json`, which both apps
read. A reader who wants every page to open through Manuscript ink sets it in the native app's
Settings ("Open pages with"); the default stays the original image.

The set has a version (`builtin-2`), part of every cache key: when an algorithm or a parameter
changes, the version changes and pages are rendered again on their next view.

### Rendering, caching and cost

A page is rendered the first time someone asks for its filters, then served from the cache
(`<data_dir>/layers/<manuscript>/<page>/<version>-<sha>/`, or `[layers] cache_dir`). A changed page
image gets a new cache key, so a filter never shows an older image. The browser UI and the
native app share the cache: what one renders, the other shows at once.

The filters are rendered one at a time on the tile builder's few threads (three by default), so
a render does not take the whole machine. Memory stays bounded whatever the number of filters:
the decoded page and one filter output (3 bytes per pixel each) plus the tile builder's working
levels. Measured on a synthetic 6000 x 8000 page (48 megapixels) on a busy 16-core machine
(`cargo run --release -p ws-api --example filters_bench -- 6000 8000`): the filters themselves
take 0.03 to 1.5 s each (sharpen and false colour are the slowest), the whole render with the
tiles of all 14 layers about two minutes, almost all of it building tile pyramids, at a peak of
750 MB resident. Memory grows with the page size, roughly 16 bytes per pixel.

The two presets are rendered first and on their own: picking Manuscript ink or CLAHE 2.5 on a page
not yet rendered makes just those two (a quick partial rendering); the other twelve are rendered
when one of them is asked for (in the Filters screen, **More filters**, or by picking
one). `[layers] prerender` names a different first set.

**Disk.** The cache holds the tile pyramid of every filter: roughly as many bytes as the page has
pixels per filter, about 600 MB for a 50-megapixel page through all 14 filters (measured: 578 MB
for 6160 x 8272 pixels), and about 85 MB for the two presets alone. A 300-page manuscript of that
size looked at through every filter would need about 170 GB, so the cache has a limit:
`[layers] max_cache_mb` (default 20480, that is 20 GB; 0 turns the limit off). After each render
the renderings of the pages looked at longest ago are removed until the cache fits; they are
made again when next looked at. `ws layers usage` shows the cache per manuscript and its limit,
`ws layers clear --manuscript <m> [--page <p>]` (or `--all`) empties it.

`ws layers prerender` renders the first set (the presets, or `[layers] prerender`) for every page
ahead of time; the rest are rendered on request.

## In the browser UI

![The Filters screen: the original and the false-colour filter split by a divider, with the filter strip](screenshots/web-filters.png)

*Image: Beinecke Rare Book and Manuscript Library, Yale University, MS 408 (public domain; Yale open access).*

Open a page and press F (or pick **Compare filter layers** in the palette). The first view of a page starts the render and shows the original
meanwhile; the strip fills in when it is done.

- Click a thumbnail, or use Left and Right, to flip through the filters; swipe on a touch screen.
- **Compare** splits the view: drag the divider to wipe between two layers. With compare on, the
  A and B switches choose which side a thumbnail sets.
- **i** shows what the layer does. Pin favourites with the star.
- The link of the screen holds the layers shown (`#/m/<m>/p/<p>/filters?l=<layer>&c=<layer>`).

## In the native app

![The native viewer in a split view: the original left, the false-colour filter right](screenshots/native-filters.png)

*Image: Beinecke Rare Book and Manuscript Library, Yale University, MS 408 (public domain; Yale open access).*

The filter picker on the view toolbar (floating over the page) chooses the layer the page is shown through
(**Original** is the page itself). **Compare** splits the view into two layers; drag the
divider to wipe between them and pick the right-hand layer in the second list. The status bar
says which layer is shown, and while a page is being rendered.

| Keys | Command |
|---|---|
| `.` / `,` | Next / previous filter (the brackets rotate the page, as in the browser UI) |
| `0` | Show original |
| C | Compare filters (split view) |
| | Swap compared filters (palette) |

Every filter is also a command (`filter.show.<id>`, "Filter: ..." in the palette and the
**Filters** menu), and the choice stays while you turn pages. With the built-in set the app
renders a missing page itself, off the UI thread; with an external renderer it shows what the
server has rendered (open the page's Filters screen in the browser once to render it).

Scripts (`--script`, see [the native app](native.md#scripting-and-screenshots)) can show a
filter or a split view:

```text
open-page sample/p1
wait-settled
filter local-contrast            # the page through one filter (`original`: none)
compare original false-colour 0.4   # split view, divider at 40% of the width
wait-settled                     # also waits for the page's render
assert-filter original           # side A
screenshot out.png
```

## Configuration

Without a `[layers]` table the built-in set is on. All keys are optional:

```toml
[layers]
# builtin = false          # turn the built-in filters off (without a command, image layers are then off)
# command = [...]          # an external renderer instead of the built-in set (see below)
# cache_dir = "/path"      # default: <data_dir>/layers
# max_concurrent = 1       # pages rendered at once (1-8)
# timeout_s = 900          # a render running longer is given up
# prerender = ["local-contrast", "invert"]   # rendered first and by `ws layers prerender`; the browser's filter list
# max_cache_mb = 20480     # cache size limit (0: none); least recently viewed pages go first
```

`[views] filters = false` hides the Filters screen of the browser UI while leaving the layers
route on. Details of every key: [configuration](configuration.md#image-layers-layers).

## An external renderer

With `[layers] command` set, that program renders the layers instead of the built-in set (the
command wins; `builtin` is then ignored). It is run without a shell as
`<command...> render --image <page image> --out <dir> [--only a,b]` and `<command...> version`,
and writes one `<id>.jpg` or `<id>.png` per layer (the page's size) and, last, `layers.json`:

```json
{"version": "<what version printed>", "width": 6000, "height": 8000,
 "layers": [{"id": "my-filter", "label": "My filter", "group": "contrast", "info": "What it shows.", "file": "my-filter.png"}]}
```

Everything in it is checked (plain ids, files inside the output directory, the page's size, at
most 64 layers) before the workshop tiles the images and serves them exactly like the built-in
ones. `workdir`, `env` and `nice` apply to the program; the built-in set ignores them.

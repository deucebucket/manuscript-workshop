# The native app

`ws-native` is the desktop client: a docking workspace around a GPU page
viewer (egui/eframe 0.35 on wgpu), with the same library, notes and records as
the browser UI. It works directly on the data files, so it needs no server, and
both can run at the same time.

```sh
cargo build --release -p ws-native
target/release/ws-native
```

On its first run it writes the same local-mode starter config as `ws init` (in
the platform config directory, see [configuration](configuration.md)).

## Workspace

- **Panels:** library (with page thumbnails), viewer, layers, transcription,
  notes, inspector, search, import jobs, log, settings, and one panel per
  approved add-on. Each is a
  tab: drag it by its title to dock it elsewhere, split or stack it, or float it
  in its own window (Ctrl+Shift+F). Ctrl+W closes the focused panel.
- **Layouts:** Reading (Ctrl+Alt+1), Transcribing (Ctrl+Alt+2) and Comparing
  (Ctrl+Alt+3) are built in; arrange your own and save it under a name. The
  workspace, toolbars and theme are remembered in the platform data directory
  (`--ui-state DIR` chooses another).
- **Commands:** every action is a command with an icon and shortcuts, reachable
  from the palette (Ctrl+K), the menus and the toolbars. The toolbar editor adds,
  removes and reorders buttons; on narrow windows extra buttons go into an
  overflow menu. F1 lists all shortcuts.
- **Viewer:** tiles are read from the local tile cache (pulled once, then
  offline), with a GPU texture budget (`--gpu-budget-mb` or `[native]
  gpu_budget_mb`). Overlays come in the compact WSOV binary form shared with the
  browser UI.
- **Image filters:** the picker at the top-left of the viewer shows the page
  through a filter layer, or two layers in a split view with a divider to drag
  (`]`/`[` next and previous filter, `0` the original, C compare; the Filters
  menu lists every filter). See [image filters](filters.md).
- **One app per data directory:** a second app started on the same data
  directory finds the first one's lock (`native.lock`) and shows a notice: quit,
  or carry on anyway. It does not hand its request (for
  example `--page`) to the running window.

## Options

| Option | Meaning |
|---|---|
| `--config FILE`, `--data-dir DIR`, `--cache-dir DIR` | Other locations (as for `ws`) |
| `--page M/P` | Open this page first |
| `--layout NAME` | `reading`, `transcribing`, `comparing` or a saved layout |
| `--theme system\|light\|dark` | Theme (remembered like the menu choice) |
| `--size WxH` | Window size (default 1600x1000) |
| `--overlays a,b` | Overlay layers switched on at start |
| `--add LINK_OR_PATH [--add-start]` | Open the Add window on it (and start the import) |
| `--palette [TEXT]` | Open the command palette at start |
| `--float PANEL` | Float a panel at start (e.g. `inspector`) |
| `--reduced-motion` | No animations |
| `--screenshot FILE` | Write a PNG once the view has loaded, then quit |
| `--script FILE [--script-check]` | Run UI actions from a file (or only check it), then quit |
| `--tour N` | Benchmark: step through N pages and print load timings |

## Scripting and screenshots

A script is one action per line, run through the same command registry as the
keyboard and mouse:

```text
# comments and blank lines are ignored
theme light
layout transcribing
add /path/to/folder        # open the Add window on it, start when ready
wait-jobs                  # until no import runs
open-page sample/p1
command view.zoom_in       # any palette command id
key Ctrl+K
palette zoom               # open the palette with this text typed in
drop /path/a /path/b       # as if dropped on the window
resize 1440x900
wait-settled               # pages, overlays and panels have loaded
wait 500
screenshot out.png
assert-tab inspector
assert-page p1
filter local-contrast      # show the page through an image filter (`original`: none)
compare original false-colour 0.5   # split view: A left, B right, divider at 50%
assert-filter original
quit
```

Automation runs never write the remembered workspace. A script needs a
display; on a Linux machine without one, run it inside a headless Wayland
compositor such as `cage` with `WLR_BACKENDS=headless`. `tools/make_screenshots`
uses exactly this to regenerate the README pictures from the bundled sample.

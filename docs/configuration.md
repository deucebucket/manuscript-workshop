# Configuration

`ws init` writes a starter config (the native app writes the same one on its
first run) and the workshop uses your platform's standard directories. Every key is optional and explained in
[`config/workshop.example.toml`](../config/workshop.example.toml).

## Where files live

| | Linux and BSD | macOS | Windows |
|---|---|---|---|
| Config file `workshop.toml` | `$XDG_CONFIG_HOME/manuscript-workshop/` (usually `~/.config/manuscript-workshop/`) | `~/Library/Application Support/manuscript-workshop/` | `%APPDATA%\manuscript-workshop\config\` |
| Data: database, snapshots, library | `$XDG_DATA_HOME/manuscript-workshop/` (usually `~/.local/share/manuscript-workshop/`) | `~/Library/Application Support/manuscript-workshop/` | `%APPDATA%\manuscript-workshop\data\` |
| Rebuildable caches | `$XDG_CACHE_HOME/manuscript-workshop/` | `~/Library/Caches/manuscript-workshop/` | `%LOCALAPPDATA%\manuscript-workshop\cache\` |

`ws paths` prints the exact locations in use. Nothing is ever written next to
the binary or into the directory you run `ws` from.

### Choosing other locations

In order of precedence (first wins):

1. Command-line options: `--config FILE`, `--data-dir DIR`, `--cache-dir DIR`.
2. The `WS_CONFIG` environment variable (the config file to use).
3. Keys in the config file: `data_dir`, `library_dir`, `cache_dir`,
   `web_dist`. Relative paths are resolved against the config file's own
   directory, never against the current directory.
4. The platform defaults above.

The current directory is never searched for a config, because a config can
name programs to run. `--dev` is the one exception, for developers: inside a
source checkout of this repository it uses the checkout's
`config/workshop.toml`, but ignores every key in it except `[counts]` and keeps
its data in a separate `dev` folder.

### The config file must be yours

On Linux and macOS `ws` refuses a config file that is a symlink, is owned by
another user, can be written by group or others, or sits in a directory that
others can write to. Fix it with `chmod go-w` on the file and its directory.

## Keys

| Key | Default | Meaning |
|---|---|---|
| `data_dir` | platform data directory | Database, snapshots, add-ons, layers |
| `library_dir` | `<data_dir>/library` | Imported manuscripts (originals, tiles, provenance) |
| `cache_dir` | `<data_dir>/cache` | Rebuildable caches |
| `web_dist` | next to the `ws` binary, or `web/dist` in a source checkout | The built web app |
| `browser_bind` | `127.0.0.1:8460` | The browser listener; loopback addresses only |
| `local_mode` | `true` | A browser on this computer is the local user, no login; `false` is proxy mode, which needs `proxy_login_header` |
| `local_user` | `"me"` | The name written on notes made in local mode |
| `date_cutoff` | unset | A year symbol records may be dated against: the symbol details show "Before <year>: yes / no / unknown" from the record's `before_cutoff` (records that name their own `date_cutoff`, or older ones with a `pre<year>` key, use that year) |
| `proxy_login_header`, `allow_logins`, `browser_hosts` | unset | Proxy mode, see [security model](security-model.md#proxy-mode) |
| `agent_api` | `false` | Turn on the agent listener (tokens, MCP, scripts) |
| `agent_bind` | `127.0.0.1:8461` | The agent listener; loopback addresses only |
| `[counts]` | three example fields | Per-page counts shown in the Counts panel |
| `[backup]` | unset | `ws backup` to an rclone remote, see [backup](backup.md) |
| `[assistant]` | unset (off) | A chat panel backed by a program you provide |
| `[layers]` | unset (built-in filters on) | Image filters: the built-in set, or rendered by a program you provide; see [below](#image-layers-layers) |
| `[views]` | unset | Per-view switches, see [views](#views) |
| `[native]` | unset | Native viewer: `author`, `gpu_budget_mb`, `addons_dir` |

Unknown keys are reported as warnings, not errors, so a config written for a
newer version still starts an older one.

## Image layers (`[layers]`)

Image filters (see [image filters](filters.md)) are on without any configuration: the built-in
set renders them in-process, with no program and no network. The table changes that:

| Key | Default | Meaning |
|---|---|---|
| `builtin` | `true` | Offer the built-in filter set when no `command` is given; `false` with no `command` turns image layers off (the layers route answers `"status": "disabled"` and the Filters screen is hidden) |
| `command` | unset | An external renderer, as an argument list, used instead of the built-in set (the command wins over `builtin`) |
| `workdir`, `env`, `nice` | unset, none, `10` | Working directory, extra environment and niceness of the external renderer (not used by the built-in set) |
| `cache_dir` | `<data_dir>/layers` | Where renderings and their tiles are cached (shared with the native app) |
| `max_concurrent` | `1` | Pages rendered at once (1-8) |
| `timeout_s` | `900` | An external render running longer is killed; a built-in one is given up between two filters |
| `prerender` | `[]` | Layer ids rendered first (a quick partial rendering) and by `ws layers prerender`; also the browser's filter list. Empty: the two presets are rendered first with the built-in set. Re-read on SIGHUP |
| `max_cache_mb` | `20480` | Size limit of the layers cache in MB (0: no limit). After each render the renderings of the pages looked at longest ago are removed until the cache fits; `ws layers usage` and `ws layers clear` show and empty it |

`[views] filters = false` hides the browser's Filters screen without turning the layers off.

## Optional programs

`[assistant]` and `[layers] command` each run a program you name as an argument
list (never through a shell), with a timeout, from a working directory you
choose. The workshop sends nothing anywhere by itself: what such a program does
with its input, including whether it calls an online service, is up to the
program. Leave these tables out and the features stay hidden (image filters then use the
built-in set, which runs no program).

### The assistant program

`[assistant]` turns on the chat panel. For every question the workshop writes
the conversation to a temporary JSON file (`[{"role": "user"|"assistant",
"content": "..."}, ...]`; the last turn carries the page or source context) and
runs `command` followed by `args`:

| Key | Default | Meaning |
|---|---|---|
| `command` | required | The program and its leading arguments |
| `args` | `["{messages}"]` | Arguments after `command`. `{messages}`, alone or inside an argument (`--in={messages}`), is replaced by the path of the conversation file and must appear. An argument that is exactly `{grounded}` is replaced by `grounded_args` when the question carries page or source context, and dropped otherwise |
| `grounded_args` | `[]` | Arguments for a question with context; placed where `args` has `{grounded}`, else at the end |
| `root` | `"../.."` | Directory the allowlisted `sources` are read from (relative to the config file) |
| `workdir` | `root` | The program's working directory |
| `sources` | `[]` | Files a question may be grounded in: patterns under `root`, `*` within one path component |
| `label` | `"Assistant"` | What the web app calls the assistant |
| `author` | `"assistant"` | Model name written on answers (`model:<author>`) |

The program prints one JSON object per line on standard output:
`{"delta": "text"}` for each piece of the answer as it arrives, then
`{"done": true, "looped": false}`. `{"refused": "reason"}` (or a line starting
with `refused:` on standard error and a non-zero exit) means it cannot answer
now; any other non-zero exit is a failure. Example:

```toml
[assistant]
command = ["my-assistant"]
args = ["chat", "--messages", "{messages}", "{grounded}", "--max-tokens", "1500"]
grounded_args = ["--grounded"]
sources = ["README.md", "notes/*.md"]
```

### Views

`[views]` switches views of the web app: `<view> = true` shows it even before
it has data, `false` hides it. The views are `lab` (symbol library),
`findings`, `chat`, `filters`, `counts` and `addons`. A view the config cannot
serve (no `[assistant]` for `chat`; `filters` with `[layers] builtin = false` and no command) stays off
whatever is written here.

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
| `proxy_login_header`, `allow_logins`, `browser_hosts` | unset | Proxy mode, see [security model](security-model.md#proxy-mode) |
| `agent_api` | `false` | Turn on the agent listener (tokens, MCP, scripts) |
| `agent_bind` | `127.0.0.1:8461` | The agent listener; loopback addresses only |
| `[counts]` | three example fields | Per-page counts shown in the Counts panel |
| `[backup]` | unset | `ws backup` to an rclone remote, see [backup](backup.md) |
| `[assistant]` | unset (off) | A chat panel backed by a program you provide |
| `[layers]` | unset (off) | Image filters rendered by a program you provide |
| `[kb]` | unset (off) | Knowledge-base drawers backed by a program you provide |
| `[native]` | unset | Native viewer: `author`, `gpu_budget_mb`, `addons_dir` |

Unknown keys are reported as warnings, not errors, so a config written for a
newer version still starts an older one.

## Optional programs

`[assistant]`, `[layers]` and `[kb]` each run a program you name as an argument
list (never through a shell), with a timeout, from a working directory you
choose. The workshop sends nothing anywhere by itself: what such a program does
with its input, including whether it calls an online service, is up to the
program. Leave these tables out and the features stay hidden.

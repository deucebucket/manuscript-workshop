# Security model

The workshop is a single-user, local application. This page says who it
trusts, what it defends against, and what it does not.

## Listeners

`ws serve` opens up to two HTTP listeners, both on loopback addresses only
(`127.0.0.1`, `::1`); the config is refused if either names any other address.

- **Browser listener** (`browser_bind`, default `127.0.0.1:8460`): the web
  app and its API.
- **Agent listener** (`agent_bind`, default `127.0.0.1:8461`): the same API for
  scripts and AI agents, authenticated with bearer tokens made by
  `ws agent add <name>`. **Off unless `agent_api = true`.** Tokens are stored
  only as hashes; a token is shown once, when it is made. The browser listener
  never accepts tokens and the agent listener never accepts browser identity.

## Who the browser user is

### Local mode (default)

A request whose `Host` is a loopback name is the local user (`local_user`,
default `me`). There is no login and no password: **every account and every
program on this computer can reach `127.0.0.1` and act as you.** That is the
right trade-off for a personal computer and the wrong one for a shared machine.

Local mode refuses requests that carry proxy headers (`Forwarded`,
`X-Forwarded-For`, `X-Forwarded-Host`, `X-Real-IP`), so putting a reverse proxy
in front by mistake does not hand your identity to whoever reaches the proxy.

### Proxy mode

For a shared or remote setup, put an *authenticating* reverse proxy in front
and set:

```toml
local_mode = false
proxy_login_header = "X-Workshop-Login"   # the header your proxy sets
browser_hosts = ["127.0.0.1:8460", "localhost:8460", "workshop.example.org"]
[allow_logins]
"someone@example.org" = "someone"
```

The header is trusted only because the listener is on loopback and the proxy
is the only thing meant to connect to it. The proxy **must** authenticate every
request, remove any copy of that header sent by the client, and set its own.
Local processes can still connect directly and claim any allowed login.

## Browser attacks

- **DNS rebinding.** Each listener answers only to its own host names (the
  browser listener to `browser_hosts`, by default the loopback names; the agent
  listener to loopback names) and refuses others with 421.
- **Cross-site writes.** A state-changing request (POST, PUT, PATCH, DELETE)
  whose `Origin` is not the app's own is refused with 403. Requests without an
  `Origin` (command-line tools) are allowed after the host check.
- Uploaded or stored SVG is only ever drawn as an image, where scripts do not
  run.

## Imports

Manifest and image URLs come from outside. The downloader refuses loopback,
private, link-local, shared-address, multicast and reserved destinations for
the manifest, every image, every redirect and every resolved address, and
ignores proxy environment variables. Text imports refuse XML with a DTD and
bound input sizes.

## Configuration and programs

A config can name programs to run (`[assistant]`, `[layers] command`), so it is
treated like code: on Linux and macOS it must be your own regular file, not
writable by others, in a directory others cannot write to. The current
directory is never searched for one. Programs are run with an argument list,
never through a shell, with timeouts. The workshop itself contacts no service
other than the libraries you import from.

## Add-ons

See [SECURITY.md](../SECURITY.md#add-on-sandbox-threat-model) for the sandbox,
the permissions and the approval rules.

## Not protected against

- Anyone who can run programs as you, or who can write to your config file,
  your add-ons directory, `approvals.toml` or your data directory.
- Other local users in local mode (use proxy mode or a single-user machine).
- What an optional program you configured does with the data it is given.

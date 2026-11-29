# Contributing

Thank you for helping. Bug reports, documentation fixes, new import formats,
add-ons and code are all welcome.

## Ground rules

- **Manuscript-agnostic.** The workshop must work the same for any manuscript.
  Do not add code, names, sample data or wording tied to one particular
  manuscript, collection or theory, and nothing that claims to read, decode or
  interpret a manuscript.
- **Local-first and private by default.** No telemetry, no default
  credentials, no network calls except to sources the user asked for, nothing
  bound to non-loopback addresses by default. New optional integrations stay
  off until configured.
- **No machine-specific paths.** Locations come from the config, environment
  variables or the platform's standard directories (see
  `crates/ws-api/src/paths.rs`), never from a home directory or an absolute
  path written in code, tests, configs or docs. CI fails on them.
- **Respect licences.** Only add images or texts that are in the public domain
  or under a licence that allows redistribution, and say which. Strip all image
  metadata (`python3 tools/imgmeta.py strip FILE`).
- Be kind: see the [code of conduct](CODE_OF_CONDUCT.md).

## Setting up

See [docs/getting-started.md](docs/getting-started.md). Before you open a pull
request, run:

```sh
cargo fmt --all --check            # if you changed Rust (formatting is advisory for now)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd web && npm test && npm run check && npm run build)
python3 -m unittest discover -s tools/tests
python3 tools/privacy_scan.py --generic-only
```

If you have a list of words that must never appear in your contributions
(your name, your machine's name), put them in a git-ignored `.private-terms`
file and run `python3 tools/privacy_scan.py` without `--generic-only`.

## Pull requests

- One topic per pull request, with tests for behaviour changes.
- Describe what changed and why, and how you tested it.
- Keep commits focused; we squash when merging.
- By contributing you agree that your contribution is licensed under the MIT
  licence of this project.

The code here is exported from the maintainers' working repository (see
[docs/maintainers/exporting.md](docs/maintainers/exporting.md)). That does not
change anything for you: open pull requests here as usual; maintainers carry
accepted changes back to the source.

## Add-ons

Writing an add-on for yourself needs nothing from this repository but the SDK:
start from [addon-template/](addon-template/) and read
[docs/addons/README.md](docs/addons/README.md).

To contribute an add-on to this repository (under `addons/`):

- It must be generally useful and manuscript-agnostic.
- Request the fewest permissions that work, and explain each one in the
  manifest's `description` or the pull request.
- Keep state in the add-on's own records; never rely on settings changing at
  run time.
- Include native unit tests with a fake `Host` (see the template), and make
  sure it builds for `wasm32-unknown-unknown`.
- Handle every event without panicking: a trap disables the add-on.

## Extension points

The tree has two optional hooks for modules that are not part of this
repository; a build without them needs no change:

- `web/src/lib/extras.ts` looks for extra views and page tools in
  `web/src/extras/<name>/index.ts` with `import.meta.glob`. There is no such
  folder here, so it finds nothing and the app offers only the generic tools.
- The Rust crates declare no optional features. Keep it that way in pull
  requests: a feature that only part of the code knows about cannot be tested
  here.

## Reporting bugs and security issues

Use the issue templates for bugs and feature ideas. Report security problems
privately as described in [SECURITY.md](SECURITY.md).

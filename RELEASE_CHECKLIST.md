# Release checklist

Steps a maintainer does by hand around a release or a visibility change. They
are settings on GitHub or decisions, not code, so CI cannot do them.

## Before the repository becomes public

- [ ] **Private vulnerability reporting:** enable it in the same step as the
      visibility change (Settings → Code security → Private vulnerability
      reporting). It cannot be enabled while the repository is private, and
      `SECURITY.md` tells reporters to use it.
- [ ] **Actions budget:** make sure GitHub Actions can run (Settings → Billing /
      spending limit, or the repository is public and uses the free minutes).
      Then re-run the latest CI run on `main` and wait for it to pass; until it
      has, CI has never run on GitHub.
- [ ] **Branch protection on `main`:** require a pull request and the CI checks
      (Rust, Web, Privacy and portability scan, Dependency audit).
- [ ] **Unused features:** turn off Projects (and the Wiki) if they stay empty.
- [ ] **Dependabot alerts and security updates:** on.

## Every release

- [ ] `cargo audit` (or the CI "Dependency audit" job) reports no vulnerability;
      every remaining warning is listed with a reason in `SECURITY.md`
      ("Known advisories").
- [ ] `npm audit` in `web/` reports no vulnerability.
- [ ] `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets
      --locked -- -D warnings`, and the same with `--all-features`.
- [ ] `npm test`, `npm run check`, `npm run build` in `web/`.
- [ ] `python3 tools/privacy_scan.py --generic-only .` and
      `python3 tools/imgmeta.py check` are clean.
- [ ] A fresh clone builds and runs with the README quick start.
- [ ] Screenshots are current (`tools/make_screenshots`) when the UI changed.
- [ ] `CHANGELOG.md` has the release section; the version in `Cargo.toml` and
      `web/package.json` matches the tag.
- [ ] Commits use the project identity and UTC dates (`TZ=UTC git commit …`).
- [ ] Tag `vX.Y.Z`, push the tag, write the GitHub release notes from the
      changelog. Ship `THIRD_PARTY_NOTICES.md` with any binaries.

## What and why

<!-- What does this change, and why? Link the issue if there is one. -->

## How it was tested

<!-- Commands you ran, manual checks. -->

## Checklist

- [ ] `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass
- [ ] `npm test`, `npm run check` and `npm run build` pass in `web/` (if the web app changed)
- [ ] `python3 tools/privacy_scan.py --generic-only` reports no findings
- [ ] No machine-specific paths, credentials, personal data or image metadata added
- [ ] Manuscript-agnostic: nothing tied to one particular manuscript
- [ ] Docs updated if behaviour or configuration changed

# How this repository is exported

The workshop is developed in a separate working repository and published here
by an exporter, so that each update arrives cleanly, with nothing private and
with a record of what was shipped. Contributions made here are welcome and are
carried back by the maintainers.

## The pieces

| File | Role |
|---|---|
| `tools/export_from_private.py` | The exporter. Generic: it knows nothing about the source beyond its arguments. |
| `tools/privacy_scan.py` | The scanner the exporter (and CI) runs. |
| `tools/imgmeta.py` | Finds and strips image metadata. |
| `tools/export/public_paths.txt` | Paths owned by this repository that an export may never write or delete. |
| `tools/privacy_allowlist.tsv` | Reviewed lines that a *soft* scanner rule flags (for example IP addresses used as test vectors). |
| `EXPORT_MANIFEST.json` | Written by each export: every shipped file with its sha256 and whether it is identical to the source or adapted, and how many files were excluded per category. Never the source commit id or the excluded paths. |

The export *policy* (which source files to publish, which to leave out and
why, text rewrites and patches) is a rules file the maintainer keeps with the
source, not here, because it necessarily names what is left out.

`README.md`, `docs/` (except this folder) and `tools/make_screenshots` come
from the source too, so the published documentation always describes the
published code; edit them in the source, not here. The screenshots in
`docs/screenshots/` are regenerated with `tools/make_screenshots` from a build
of this repository (in its demo mode for the README pictures; see the script's
help and the README's picture credits), checked by eye, and carried back to the
source with the next export.

## Running an export

```sh
python3 tools/export_from_private.py \
    --source <path-to-source-checkout> --ref <commit> \
    --rules <path-to-rules.json> --terms-file <path-to-private-terms>
```

Add `--dry-run` to do everything except writing, and `--keep-staging DIR` to
keep the staged tree (useful when refreshing patches). The source checkout is
read with `git archive`; its working tree and branch are never changed.

The export stops, before this repository is touched, when:

- a source file matches neither an include nor an exclude rule (new files are
  never published by accident);
- a text rewrite matches fewer or more times than its rule expects, or a patch
  does not apply (the source changed and the rule needs review);
- an image's content does not match its extension, or metadata remains after
  stripping;
- the privacy scan of the staged tree finds anything;
- no private terms were given.

After writing, it scans the whole repository again. Review `git diff`, run the
tests, then commit.

`python3 tools/export_from_private.py --verify` checks that the exported files
still match `EXPORT_MANIFEST.json` (it reports files changed here since the
last export, which then need carrying back to the source).

## Rules file format

```json
{
  "format": 1,
  "source_root": "path/inside/the/source/",
  "include": ["Cargo.toml", "crates/**", "web/**"],
  "exclude": [{"glob": "deploy/", "category": "deployment"}],
  "replace": [{"files": ["crates/**/*.rs"], "pattern": "regex", "repl": "text",
               "flags": "m", "min": 1, "max": 1, "note": "why"}],
  "patches": ["patches/0001-example.patch"]
}
```

- Globs: `**` spans directories, `*` stays within one, a trailing `/` means
  everything below. Exclude wins over include.
- Categories are short generic labels; only their counts are published.
- Replacements run before patches; patches are applied with `git apply` in
  order, relative to the rules file.

## Private terms

The scanner needs the words that must never appear (names, handles, host
names, ...). They are given at run time and never stored in this repository,
not even hashed: `--terms-file FILE`, or the `MW_PRIVATE_TERMS_FILE` or
`MW_PRIVATE_TERMS` environment variables, or a git-ignored `.private-terms`
file at the repository root. One term per line. Without terms the exporter
refuses to run and the scanner refuses to report a clean result, unless it is
explicitly run with `--generic-only` (as CI does, because CI holds no secrets).

The scanner checks each term in plain, separator-free, case-varied, UTF-16,
URL-encoded, base64, hex and hashed (MD5, SHA-1, SHA-256, SHA-512 prefixes)
forms, in file names, text, binary files, image metadata and archive members
(reported as `archive!member`). Its generic rules cover e-mail addresses,
access tokens and private keys, secret assignments, credential-type files,
home-directory and other absolute paths, agent scratch and session ids,
IPv4/IPv6/MAC addresses, private host names, GPS tags, image metadata, file
type mismatches and high-entropy strings.

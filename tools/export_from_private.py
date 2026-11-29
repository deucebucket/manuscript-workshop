#!/usr/bin/env python3
"""Re-export the workshop from a private source checkout into this repository.

Python standard library and `git` only. This script holds no project-specific
knowledge: what to keep, drop, rewrite or patch comes from a rules file that
the maintainer keeps outside this repository (see docs/maintainers/exporting.md).

    python3 tools/export_from_private.py --source CHECKOUT --ref COMMIT --rules RULES.json \
        [--out PUBLIC_CHECKOUT] [--terms-file FILE] [--dry-run] [--keep-staging DIR]
    python3 tools/export_from_private.py --verify [--out PUBLIC_CHECKOUT]

Steps (any failure stops the export before this repository is touched):

1. Read the source tree at `--ref` with `git archive` (the source checkout's
   working tree and branch are never changed).
2. Classify every file: `exclude` rules (with a category) win; then `include`
   globs; a file that matches neither stops the export, so new private files
   are never published by accident.
3. Apply the text `replace` rules, then the `patches` (with `git apply`).
   A replace rule that matches fewer times than its `min` stops the export
   (the source has drifted and the rule needs review).
4. Strip all metadata from every image; an image whose content does not match
   its extension stops the export.
5. Run tools/privacy_scan.py over the staged tree with your private terms
   (required: no terms, no export) and the generic rules. Any finding stops it.
6. Replace the previously exported files in `--out` with the new set (public
   files such as docs, tools and CI are never written or deleted) and write
   EXPORT_MANIFEST.json: every shipped file with its sha256 and whether it is
   identical to the source or adapted, and the number of excluded files per
   category. Excluded paths are never written anywhere.
7. Scan the whole of `--out` again.

Nothing private is embedded here: the source location, the rules, and the
private terms are all arguments.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import imgmeta  # noqa: E402
import privacy_scan  # noqa: E402

MANIFEST = "EXPORT_MANIFEST.json"
PUBLIC_PATHS_FILE = HERE / "export" / "public_paths.txt"
FORMAT = 1


class ExportError(Exception):
    pass


# ---------------------------------------------------------------- globs

def glob_to_regex(glob: str) -> re.Pattern:
    """`**` spans directories, `*` and `?` stay within one path component. A trailing `/` means 'everything under'."""
    if glob.endswith("/"):
        glob += "**"
    i, out = 0, []
    while i < len(glob):
        c = glob[i]
        if glob.startswith("**/", i):
            out.append(r"(?:.*/)?")
            i += 3
        elif glob.startswith("**", i):
            out.append(r".*")
            i += 2
        elif c == "*":
            out.append(r"[^/]*")
            i += 1
        elif c == "?":
            out.append(r"[^/]")
            i += 1
        elif c == "[":
            j = glob.find("]", i)
            if j < 0:
                out.append(re.escape(c))
                i += 1
            else:
                out.append(glob[i:j + 1])
                i = j + 1
        else:
            out.append(re.escape(c))
            i += 1
    return re.compile("^" + "".join(out) + "$")


def matches_any(path: str, patterns: list[re.Pattern]) -> bool:
    return any(p.match(path) for p in patterns)


# ---------------------------------------------------------------- helpers

def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(cmd: list[str], cwd: Path | None = None, data: bytes | None = None) -> bytes:
    p = subprocess.run(cmd, cwd=cwd, input=data, capture_output=True)
    if p.returncode != 0:
        raise ExportError(f"{' '.join(cmd[:3])}... failed: {p.stderr.decode('utf-8', 'replace').strip()[:2000]}")
    return p.stdout


def load_public_paths() -> list[re.Pattern]:
    if not PUBLIC_PATHS_FILE.is_file():
        raise ExportError(f"missing {PUBLIC_PATHS_FILE.relative_to(HERE.parent)}")
    globs = [ln.strip() for ln in PUBLIC_PATHS_FILE.read_text(encoding="utf-8").splitlines()
             if ln.strip() and not ln.startswith("#")]
    return [glob_to_regex(g) for g in globs]


def load_rules(path: Path) -> dict:
    rules = json.loads(path.read_text(encoding="utf-8"))
    if rules.get("format") != FORMAT:
        raise ExportError(f"rules format must be {FORMAT}")
    for key in ("source_root", "include", "exclude"):
        if key not in rules:
            raise ExportError(f"rules: missing {key!r}")
    for e in rules["exclude"]:
        if not isinstance(e, dict) or "glob" not in e or "category" not in e:
            raise ExportError("rules: every exclude entry needs 'glob' and 'category'")
        if not re.fullmatch(r"[a-z0-9][a-z0-9 -]{0,40}", e["category"]):
            raise ExportError(f"rules: category {e['category']!r} must be a short generic label")
    return rules


# ---------------------------------------------------------------- stages

def read_source(source: Path, ref: str, root: str) -> tuple[str, dict[str, bytes]]:
    commit = run(["git", "-C", str(source), "rev-parse", "--verify", f"{ref}^{{commit}}"]).decode().strip()
    root = root.strip("/")
    tar_bytes = run(["git", "-C", str(source), "archive", "--format=tar", commit, root] if root
                    else ["git", "-C", str(source), "archive", "--format=tar", commit])
    files: dict[str, bytes] = {}
    with tarfile.open(fileobj=io.BytesIO(tar_bytes)) as t:
        for m in t.getmembers():
            name = m.name
            if name.startswith("/") or ".." in Path(name).parts:
                raise ExportError(f"unsafe path in source archive: {name!r}")
            if m.isdir() or m.type == tarfile.XGLTYPE or name == "pax_global_header":
                continue
            rel = name[len(root) + 1:] if root else name
            if m.issym() or m.islnk():
                raise ExportError(f"symlinks are not exported: {rel}")
            if not m.isfile():
                continue
            f = t.extractfile(m)
            files[rel] = f.read() if f else b""
    if not files:
        raise ExportError(f"nothing under {root!r} at {commit[:12]}")
    return commit, files


def classify(files: dict[str, bytes], rules: dict) -> tuple[dict[str, bytes], dict[str, int]]:
    excl = [(glob_to_regex(e["glob"]), e["category"]) for e in rules["exclude"]]
    incl = [glob_to_regex(g) for g in rules["include"]]
    kept, counts, unclassified = {}, {}, []
    for path in sorted(files):
        cat = next((c for p, c in excl if p.match(path)), None)
        if cat is not None:
            counts[cat] = counts.get(cat, 0) + 1
        elif matches_any(path, incl):
            kept[path] = files[path]
        else:
            unclassified.append(path)
    if unclassified:
        shown = "\n  ".join(unclassified[:40])
        raise ExportError(f"{len(unclassified)} source files match no include or exclude rule (classify them in the "
                          f"rules file):\n  {shown}")
    return kept, counts


def apply_replacements(files: dict[str, bytes], rules: dict) -> None:
    for n, r in enumerate(rules.get("replace", []), 1):
        globs = [glob_to_regex(g) for g in (r["files"] if isinstance(r["files"], list) else [r["files"]])]
        flags = 0
        for ch in r.get("flags", ""):
            flags |= {"i": re.I, "m": re.M, "s": re.S}[ch]
        pat = re.compile(r["pattern"], flags)
        total = 0
        for path in sorted(files):
            if not matches_any(path, globs):
                continue
            try:
                text = files[path].decode("utf-8")
            except UnicodeDecodeError:
                continue
            new, k = pat.subn(r["repl"], text)
            if k:
                files[path] = new.encode("utf-8")
                total += k
        lo, hi = r.get("min", 1), r.get("max")
        if total < lo or (hi is not None and total > hi):
            raise ExportError(f"replace rule {n} ({r.get('note', 'no note')}) matched {total} times, expected "
                              f"{lo}..{hi if hi is not None else 'any'}; the source has changed, review the rule")


def apply_patches(files: dict[str, bytes], rules: dict, rules_dir: Path, staging: Path) -> None:
    write_tree(files, staging)
    # Make the staging directory its own repository: `git apply` run inside some other
    # repository's work tree resolves paths against that repository and silently skips them.
    run(["git", "init", "-q", str(staging)])
    for rel in rules.get("patches", []):
        patch = (rules_dir / rel).resolve()
        if not patch.is_file():
            raise ExportError(f"patch not found: {rel}")
        try:
            log = run(["git", "apply", "--verbose", "--whitespace=nowarn", "--recount", str(patch)], cwd=staging)
        except ExportError as e:
            raise ExportError(f"patch {rel} does not apply to this source; refresh it.\n{e}") from None
        if b"Skipped patch" in log:
            raise ExportError(f"patch {rel}: git skipped some files:\n{log.decode('utf-8', 'replace')[:2000]}")
    shutil.rmtree(staging / ".git")
    files.clear()
    files.update(read_tree(staging))


def strip_images(files: dict[str, bytes]) -> int:
    changed = 0
    for path, data in files.items():
        exp, kind = imgmeta.expected_kind(path), imgmeta.sniff(data)
        if not exp and not kind:
            continue
        if exp != kind:
            raise ExportError(f"{path}: content is {kind or 'not an image'} but the extension says {exp or 'not an image'}")
        new = imgmeta.strip(data)
        left = imgmeta.findings(new, exp)
        if left:
            raise ExportError(f"{path}: metadata left after stripping: {left}")
        if new != data:
            files[path] = new
            changed += 1
    return changed


def write_tree(files: dict[str, bytes], root: Path) -> None:
    for path, data in files.items():
        p = root / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)


def read_tree(root: Path) -> dict[str, bytes]:
    out = {}
    for dirpath, _, names in os.walk(root):
        for n in names:
            p = Path(dirpath) / n
            if p.is_symlink():
                raise ExportError(f"symlink produced in staging: {p.relative_to(root)}")
            out[p.relative_to(root).as_posix()] = p.read_bytes()
    return out


def scan(root: Path, terms: list[str]) -> list[privacy_scan.Finding]:
    return privacy_scan.scan_tree(root, terms).findings


def install(files: dict[str, bytes], out: Path, public: list[re.Pattern]) -> int:
    """Replace the previous export in `out` with `files`. Returns how many old files were removed."""
    clash = [p for p in files if matches_any(p, public) or p == MANIFEST]
    if clash:
        raise ExportError("the export would overwrite public files (see tools/export/public_paths.txt): "
                          + ", ".join(clash[:10]))
    old = []
    mf = out / MANIFEST
    if mf.is_file():
        old = [f["path"] for f in json.loads(mf.read_text(encoding="utf-8")).get("files", [])]
    removed = 0
    for rel in old:
        if rel in files or matches_any(rel, public):
            continue
        p = out / rel
        if p.is_file():
            p.unlink()
            removed += 1
            d = p.parent
            while d != out and d.is_dir() and not any(d.iterdir()):
                d.rmdir()
                d = d.parent
    write_tree(files, out)
    return removed


def manifest(files: dict[str, bytes], source: dict[str, bytes], excluded: dict[str, int]) -> dict:
    """The published manifest. It names no source commit or other private hash: only the shipped
    files, their sha256, and how many source files were left out per category."""
    rows = []
    for path in sorted(files):
        same = source.get(path) == files[path]
        rows.append({"path": path, "sha256": sha256(files[path]), "status": "identical" if same else "adapted"})
    return {
        "format": FORMAT,
        "shipped": len(rows),
        "identical": sum(r["status"] == "identical" for r in rows),
        "adapted": sum(r["status"] == "adapted" for r in rows),
        "excluded_by_category": dict(sorted(excluded.items())),
        "files": rows,
    }


def verify(out: Path) -> int:
    mf = out / MANIFEST
    if not mf.is_file():
        print(f"verify: no {MANIFEST} in {out}", file=sys.stderr)
        return 1
    data = json.loads(mf.read_text(encoding="utf-8"))
    bad = 0
    for row in data["files"]:
        p = out / row["path"]
        if not p.is_file():
            print(f"missing: {row['path']}")
            bad += 1
        elif sha256(p.read_bytes()) != row["sha256"]:
            print(f"changed since export: {row['path']}")
            bad += 1
    print(f"verify: {len(data['files'])} exported files, {bad} differ from {MANIFEST}", file=sys.stderr)
    return 1 if bad else 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Re-export the workshop from a private checkout (see the module docstring).")
    ap.add_argument("--source", type=Path, help="the private source checkout (any git checkout of it)")
    ap.add_argument("--ref", help="commit, tag or branch to export")
    ap.add_argument("--rules", type=Path, help="export rules JSON (kept outside this repository)")
    ap.add_argument("--out", type=Path, default=HERE.parent, help="public checkout to write (default: this repository)")
    ap.add_argument("--terms-file", help="private terms for the scanner (or MW_PRIVATE_TERMS_FILE / MW_PRIVATE_TERMS)")
    ap.add_argument("--dry-run", action="store_true", help="do everything except writing to --out")
    ap.add_argument("--keep-staging", type=Path, help="also write the staged tree here (for refreshing patches)")
    ap.add_argument("--verify", action="store_true", help="only check --out against its EXPORT_MANIFEST.json")
    args = ap.parse_args(argv)
    out = args.out.resolve()
    if args.verify:
        return verify(out)
    if not (args.source and args.ref and args.rules):
        ap.error("--source, --ref and --rules are required")
    try:
        terms = privacy_scan.load_terms(args.terms_file, out)
        if not terms:
            raise ExportError("no private terms (use --terms-file, MW_PRIVATE_TERMS_FILE or MW_PRIVATE_TERMS): "
                              "the export refuses to run without them")
        rules_path = args.rules.resolve()
        rules = load_rules(rules_path)
        public = load_public_paths()
        commit, source = read_source(args.source.resolve(), args.ref, rules["source_root"])
        files, excluded = classify(source, rules)
        apply_replacements(files, rules)
        with tempfile.TemporaryDirectory(prefix="mw-export-") as tmp:
            staging = Path(tmp) / "tree"
            staging.mkdir()
            if rules.get("patches"):
                apply_patches(files, rules, rules_path.parent, staging)
                shutil.rmtree(staging)
                staging.mkdir()
            stripped = strip_images(files)
            write_tree(files, staging)
            if args.keep_staging:
                dest = args.keep_staging.resolve()
                if dest.exists():
                    shutil.rmtree(dest)
                shutil.copytree(staging, dest)
            found = scan(staging, terms)
        if found:
            for f in found:
                print(f.as_text())
            raise ExportError(f"privacy scan of the staged export: {len(found)} findings; nothing was written")
        mf = manifest(files, {p: source[p] for p in files if p in source}, excluded)
        print(f"export: {mf['shipped']} files ({mf['identical']} identical, {mf['adapted']} adapted, "
              f"{stripped} images stripped); excluded {sum(excluded.values())}: "
              + ", ".join(f"{k} {v}" for k, v in mf["excluded_by_category"].items()))
        if args.dry_run:
            print("export: dry run, nothing written")
            return 0
        removed = install(files, out, public)
        (out / MANIFEST).write_text(json.dumps(mf, indent=1) + "\n", encoding="utf-8")
        print(f"export: written to {out.name}/ ({removed} files from the previous export removed)")
        found = scan(out, terms)
        if found:
            for f in found:
                print(f.as_text())
            raise ExportError(f"privacy scan of the whole repository: {len(found)} findings; fix them before committing")
        print("export: privacy scan clean")
        return 0
    except ExportError as e:
        print(f"export failed: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

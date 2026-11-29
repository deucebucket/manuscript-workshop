#!/usr/bin/env python3
"""Privacy and portability scanner. Python standard library only.

Scans every file under a directory (file names, text, binary bytes, image
metadata and archive members, reported as `outer!inner`) and fails if it finds
anything that should not be published:

* private terms (names, handles, host names, ...) that you supply at run time,
  in plain, separator-free, UTF-16, URL-encoded, base64, hex and hashed forms;
* generic rules: e-mail addresses, access tokens and private keys, secret
  assignments, credential files, home-directory and other absolute paths,
  agent scratchpad or session identifiers, IPv4/IPv6/MAC addresses, private
  network host names, GPS tags, image metadata (EXIF, XMP, PNG text, ...),
  files whose content does not match their extension, and high-entropy strings.

Private terms are never stored in the repository. They are read from, in order:
`--terms-file FILE`, the `MW_PRIVATE_TERMS_FILE` variable, the `MW_PRIVATE_TERMS`
variable (terms separated by newlines or commas), or `.private-terms` in the
scanned directory (git-ignored). One term per line; `#` starts a comment.

Fail-closed: without private terms the scan stops with exit code 2, unless you
pass `--generic-only` (as CI does, because CI holds no secrets). Exit code 1
means findings; 0 means clean.

    python3 tools/privacy_scan.py [DIR] [--terms-file FILE] [--generic-only] [--json]

Allowlist: `tools/privacy_allowlist.tsv` may suppress *review* findings
(rules marked soft below) for one exact line: `path<TAB>rule<TAB>line-sha256-prefix<TAB>reason`.
Hard rules can never be allowlisted.
"""
from __future__ import annotations

import argparse
import base64
import bz2
import gzip
import hashlib
import io
import json
import lzma
import math
import os
import re
import sys
import tarfile
import urllib.parse
import zipfile
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import imgmeta  # noqa: E402

SKIP_DIRS = {".git", "node_modules", "target", "dist", "__pycache__", ".svelte-kit", ".venv", "venv"}
MAX_FILE = 64 * 1024 * 1024
MAX_DEPTH = 4
ALLOWLIST = Path(__file__).resolve().parent / "privacy_allowlist.tsv"

# Rules that may be allowlisted line by line after review. Everything else is hard.
SOFT_RULES = {"high-entropy", "abs-path", "ipv4", "ipv6"}


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    rule: str
    detail: str
    line_hash: str

    def as_text(self) -> str:
        loc = f"{self.path}:{self.line}" if self.line else self.path
        return f"{loc}: [{self.rule}] {self.detail}"


# ---------------------------------------------------------------- generic rules

def _re(p: str, flags: int = 0) -> re.Pattern:
    return re.compile(p, flags)


EMAIL = _re(r"(?<![\w.+-])[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,24}\b")
# Domains reserved for documentation and testing (RFC 2606 / 6761).
EMAIL_OK_DOMAIN = _re(r"(?:^|\.)(?:example\.(?:com|org|net)|example|invalid|test|localhost)$", re.I)

TOKENS = [
    ("github-token", _re(r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})")),
    ("api-key", _re(r"\b(?:sk-(?:ant-|proj-)?[A-Za-z0-9_-]{20,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35}"
                    r"|xox[abposr]-[A-Za-z0-9-]{10,}|hf_[A-Za-z0-9]{30,}|ya29\.[A-Za-z0-9_-]{20,}"
                    r"|glpat-[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{36})")),
    ("private-key", _re(r"-----BEGIN (?:[A-Z]+ )?PRIVATE KEY-----")),
    ("bearer", _re(r"\b[Bb]earer\s+[A-Za-z0-9._~+/-]{24,}=*")),
    ("jwt", _re(r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}")),
    ("url-credentials", _re(r"\b[a-z][a-z0-9+.-]*://[^/\s:@\"']+:[^/\s@\"']+@[^\s\"']+", re.I)),
]
SECRET_ASSIGN = _re(r"""(?i)\b(?:password|passwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|token)\b["']?\s*[:=]\s*["']([^"'\s]{8,})["']""")
SECRET_PLACEHOLDER = _re(r"(?i)^(?:replace|your|example|changeme|placeholder|dummy|test|fake|xxx|<|\$\{|\{\{|%)|(?:-here|_here)$")

HOME_PATH = [
    _re(r"(?<![\w.])/var/hom[e]/"),
    _re(r"(?<![\w.$])/home/(?!runner\b|user\b|<)[A-Za-z0-9._-]+"),
    _re(r"(?<![\w.$])/Users/(?!Shared\b|<)[A-Za-z0-9._-]+"),
    _re(r"(?i)\b[A-Z]:\\{1,2}Users\\{1,2}(?!<|Public\b)[A-Za-z0-9._ -]+"),
    _re(r"(?<![\w.])/roo[t]/"),
    _re(r"(?<![\w])-var-hom[e]-[A-Za-z0-9]"),
    _re(r"(?<![\w])-home-[a-z][a-z0-9_]{1,31}-"),
    _re(r"(?<![\w.$])/run/user/\d+"),
]
# Other absolute locations that tie code to one machine. Soft: a reviewed line can be allowlisted.
ABS_PATH = _re(r"(?<![\w.:/~$-])/(?:tmp|mnt|media|srv|opt|var/(?:lib|tmp|cache|log)|etc)/[A-Za-z0-9._-]+")
ABS_PATH_OK = _re(r"^/(?:etc/(?:hosts|passwd|os-release|ssl|resolv\.conf))")

SESSION = [
    ("agent-session", _re(r"(?i)scratchpa[d]/|claude-sessio[n]|claude\.ai/code/session|\bsession_01[A-Za-z0-9]{6,}")),
    ("uuid-path", _re(r"[/\\-][0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}[/\\]", re.I)),
]

PRIVATE_HOST = _re(r"(?i)\b[a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:ts\.net|tailscale\.net|home\.arpa)\b"
                   r"|\b[a-z0-9-]{2,}(?:\.[a-z0-9-]+)*\.(?:local|lan|internal|corp)\b(?![.(\w])")
PRIVATE_HOST_OK = _re(r"(?i)^(?:your-|example|machine\.local$)")

IPV4 = _re(r"(?<![\d.])(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}(?![\d.])")
IPV6 = _re(r"(?i)(?<![0-9a-f:])(?:[0-9a-f]{1,4}:){2,7}[0-9a-f]{1,4}(?![0-9a-f:])|(?<![0-9a-f:])(?:[0-9a-f]{1,4}:){1,6}:[0-9a-f]{1,4}(?![0-9a-f:])")
MAC = _re(r"(?i)(?<![0-9a-f:-])(?:[0-9a-f]{2}[:-]){5}[0-9a-f]{2}(?![0-9a-f:-])")
GPS = _re(r"GPS(?:Latitude|Longitude|Altitude|Position|DateStamp|Info)|exif:GP[S]|geo:la[t]")
CLIENT_INFO = _re(r"(?i)sensitive client informatio[n]|your ip addres[s] is|client i[p]:")

HIGH_ENTROPY = _re(r"[A-Za-z0-9+/_=-]{32,}")
DIGEST_LABEL = _re(r"(?i)(?:\b|_)(?:sha(?:1|256|512)|checksum|digest|commit|integrity|uses)\b[\"']?\s*[:=]")
CRED_FILE = _re(r"(?i)(?:^|/)(?:\.env(?:\..*)?|.*\.token|id_(?:rsa|dsa|ecdsa|ed25519)|.*\.pem|.*\.p12|.*\.pfx|.*\.key"
                r"|credentials(?:\..*)?\.json|\.netrc|\.npmrc|\.pypirc|.*\.keystore|.*\.sqlite3?|.*\.db)$")
CRED_FILE_OK = _re(r"(?i)(?:^|/)\.env\.example$")

ARCHIVE_EXT = (".zip", ".npz", ".jar", ".whl", ".tar", ".tgz", ".tar.gz", ".gz", ".bz2", ".xz", ".tbz2", ".txz")


def entropy(s: str) -> float:
    counts: dict[str, int] = {}
    for ch in s:
        counts[ch] = counts.get(ch, 0) + 1
    n = len(s)
    return -sum(c / n * math.log2(c / n) for c in counts.values())


def ipv4_ok(ip: str) -> bool:
    a = [int(x) for x in ip.split(".")]
    return (a[0] == 127 or ip in ("0.0.0.0", "255.255.255.255")
            or a[:3] in ([192, 0, 2], [198, 51, 100], [203, 0, 113])  # documentation ranges
            or (a[0] == 255 and a[1] == 255))


def ipv6_ok(ip: str) -> bool:
    low = ip.lower()
    if low.startswith("2001:db8") or low in ("::1",):
        return True
    groups = [g for g in low.split(":") if g]
    # Looks like a time (12:30:45) or a version/ratio, not an address.
    if all(g.isdigit() and len(g) <= 2 for g in groups):
        return True
    first = groups[0] if groups else ""
    try:
        v = int(first, 16)
    except ValueError:
        return True
    is_global = 0x2000 <= v <= 0x3FFF and len(first) == 4
    is_ula = 0xFC00 <= v <= 0xFDFF and len(first) == 4
    is_link = 0xFE80 <= v <= 0xFEBF and len(first) == 4
    return not (is_global or is_ula or is_link)


def line_hash(line: str) -> str:
    return hashlib.sha256(line.strip().encode("utf-8", "replace")).hexdigest()[:16]


# ---------------------------------------------------------------- private terms

def load_terms(arg: str | None, root: Path) -> list[str] | None:
    """The private terms, or None if no source was given (the caller decides what that means)."""
    raw: str | None = None
    if arg:
        raw = Path(arg).read_text(encoding="utf-8")
    elif os.environ.get("MW_PRIVATE_TERMS_FILE"):
        raw = Path(os.environ["MW_PRIVATE_TERMS_FILE"]).read_text(encoding="utf-8")
    elif os.environ.get("MW_PRIVATE_TERMS"):
        raw = os.environ["MW_PRIVATE_TERMS"].replace(",", "\n")
    elif (root / ".private-terms").is_file():
        raw = (root / ".private-terms").read_text(encoding="utf-8")
    if raw is None:
        return None
    terms = []
    for line in raw.splitlines():
        t = line.split("#", 1)[0].strip() if not line.lstrip().startswith("#") else ""
        if len(t) >= 3:
            terms.append(t)
    return terms


class TermMatcher:
    """Matches private terms in many encodings without keeping them anywhere but memory."""

    def __init__(self, terms: list[str]):
        self.patterns: list[tuple[re.Pattern, int]] = []  # (pattern, term index)
        self.byte_needles: list[tuple[bytes, int, str]] = []  # (needle, term index, form)
        for i, term in enumerate(terms):
            words = re.split(r"[\s._-]+", term)
            # Separator-insensitive: "first last", "first.last", "first-last", "firstlast".
            sep = r"[\s._-]?".join(re.escape(w) for w in words if w)
            bound_l = r"(?<![A-Za-z0-9])" if term[0].isalnum() else ""
            bound_r = r"(?![A-Za-z0-9])" if term[-1].isalnum() else ""
            # Short single words get word boundaries; longer terms match anywhere (inside paths, URLs).
            if len(term) <= 6 and len(words) == 1:
                self.patterns.append((re.compile(bound_l + sep + bound_r, re.I), i))
            else:
                self.patterns.append((re.compile(sep, re.I), i))
            variants = {term, term.lower(), term.upper(), term.title(), term.capitalize()}
            for v in variants:
                b = v.encode("utf-8")
                self.byte_needles.append((v.encode("utf-16-le"), i, "utf-16le"))
                self.byte_needles.append((v.encode("utf-16-be"), i, "utf-16be"))
                quoted = urllib.parse.quote(v)
                if quoted != v:
                    self.byte_needles.append((quoted.encode(), i, "url-encoded"))
                for shift in range(3):  # base64 at every alignment, minus the edge characters
                    enc = base64.b64encode(b"\0" * shift + b)
                    core = enc[(4 * shift + 2) // 3 + (1 if shift else 0): -3] if len(enc) > 8 else b""
                    if len(core) >= 6:
                        self.byte_needles.append((core, i, "base64"))
                if len(b) >= 4:
                    self.byte_needles.append((b.hex().encode(), i, "hex"))
                for algo in ("md5", "sha1", "sha256", "sha512"):
                    h = hashlib.new(algo, b).hexdigest()
                    self.byte_needles.append((h[:12].encode(), i, f"{algo}-hash"))

    def scan_text(self, text: str):
        for pat, i in self.patterns:
            for m in pat.finditer(text):
                yield m.start(), f"private term #{i + 1}"

    def scan_bytes(self, data: bytes):
        low = data.lower()
        for needle, i, form in self.byte_needles:
            hay = low if form.endswith("-hash") or form == "hex" else data
            pos = hay.find(needle.lower() if hay is low else needle)
            if pos >= 0:
                yield pos, f"private term #{i + 1} ({form})"


# ---------------------------------------------------------------- scanning

class Scanner:
    def __init__(self, terms: list[str] | None, allowlist: set[tuple[str, str, str]]):
        self.terms = TermMatcher(terms) if terms else None
        self.allow = allowlist
        self.findings: list[Finding] = []
        self.files = 0

    def add(self, path: str, lineno: int, rule: str, detail: str, line: str = ""):
        h = line_hash(line) if line else ""
        if rule in SOFT_RULES and (path, rule, h) in self.allow:
            return
        self.findings.append(Finding(path, lineno, rule, detail, h))

    # -- text
    def scan_text(self, path: str, text: str, generated: bool = False):
        lines = text.splitlines()
        lockfile = path.endswith(("Cargo.lock", "package-lock.json", "pnpm-lock.yaml", "yarn.lock"))
        for n, line in enumerate(lines, 1):
            self.scan_line(path, n, line, lockfile=lockfile)

    def scan_line(self, path: str, n: int, line: str, lockfile: bool = False):
        if len(line) > 20000:
            # Minified or data lines: still check the hard rules, chunk by chunk.
            for k in range(0, len(line), 10000):
                self.scan_line(path, n, line[k:k + 10100], lockfile)
            return
        if self.terms:
            for _, d in self.terms.scan_text(line):
                self.add(path, n, "private-term", d, line)
        for m in EMAIL.finditer(line):
            domain = m.group(0).rsplit("@", 1)[1]
            if not EMAIL_OK_DOMAIN.search(domain) and not re.match(r"^\d", domain) and "." in domain:
                if not re.search(r"@\d+\.\d+", m.group(0)):  # npm-style name@1.2.3 is a version
                    self.add(path, n, "email", m.group(0), line)
        for name, pat in TOKENS:
            for m in pat.finditer(line):
                self.add(path, n, name, m.group(0)[:12] + "...", line)
        for m in SECRET_ASSIGN.finditer(line):
            val = m.group(1)
            if not SECRET_PLACEHOLDER.search(val) and entropy(val) > 3.0 and not val.isalpha():
                self.add(path, n, "secret-assignment", m.group(0)[:40], line)
        for pat in HOME_PATH:
            for m in pat.finditer(line):
                self.add(path, n, "home-path", m.group(0), line)
        for m in ABS_PATH.finditer(line):
            if not ABS_PATH_OK.match(m.group(0)):
                self.add(path, n, "abs-path", m.group(0), line)
        for name, pat in SESSION:
            for m in pat.finditer(line):
                self.add(path, n, name, m.group(0), line)
        for m in PRIVATE_HOST.finditer(line):
            if not PRIVATE_HOST_OK.search(m.group(0)):
                self.add(path, n, "private-host", m.group(0), line)
        if not lockfile:
            for m in IPV4.finditer(line):
                if not ipv4_ok(m.group(0)):
                    self.add(path, n, "ipv4", m.group(0), line)
            for m in IPV6.finditer(line):
                if not ipv6_ok(m.group(0)):
                    self.add(path, n, "ipv6", m.group(0), line)
            for m in MAC.finditer(line):
                if m.group(0).lower() not in ("00:00:00:00:00:00", "ff:ff:ff:ff:ff:ff"):
                    self.add(path, n, "mac-address", m.group(0), line)
        if GPS.search(line):
            self.add(path, n, "gps", "GPS tag", line)
        if CLIENT_INFO.search(line):
            self.add(path, n, "client-info", "server error page with client details", line)
        if not lockfile:
            digest_line = DIGEST_LABEL.search(line) is not None
            for m in HIGH_ENTROPY.finditer(line):
                s = m.group(0)
                if digest_line and re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}|[0-9a-f]{128}", s):
                    continue  # a labelled content digest or commit id, not a secret
                if self._high_entropy(s):
                    self.add(path, n, "high-entropy", s[:8] + "...", line)

    @staticmethod
    def _high_entropy(s: str) -> bool:
        if re.fullmatch(r"[a-z_]+|[A-Z_]+|[a-z0-9_/-]+", s) and not re.search(r"\d.*[a-z]|[a-z].*\d", s):
            return False  # identifiers, paths and words
        if "/" in s and s.count("/") >= 2 and not s.endswith("="):
            return False  # paths and URLs
        if re.fullmatch(r"[0-9a-f]+", s):
            return len(s) >= 40 and entropy(s) > 3.6  # long hex: digests or keys
        if not (re.search(r"\d", s) and re.search(r"[A-Za-z]", s)):
            return False  # words joined by separators
        return entropy(s) > 4.5

    # -- bytes
    def scan_bytes(self, path: str, data: bytes):
        """Hard rules over raw bytes: for binaries and for encoded forms in any file."""
        if self.terms:
            for _, d in self.terms.scan_bytes(data):
                self.add(path, 0, "private-term", d)
        text = data.decode("latin-1")
        for pat in HOME_PATH:
            m = pat.search(text)
            if m:
                self.add(path, 0, "home-path", f"in binary: {m.group(0)[:40]}")
        for name, pat in TOKENS:
            m = pat.search(text)
            if m:
                self.add(path, 0, name, "in binary")
        if GPS.search(text):
            self.add(path, 0, "gps", "GPS tag in binary")
        for name, pat in SESSION[:1]:
            m = pat.search(text)
            if m:
                self.add(path, 0, name, f"in binary: {m.group(0)}")
        m = EMAIL.search(text)
        while m:
            domain = m.group(0).rsplit("@", 1)[1]
            if len(m.group(0)) < 80 and not EMAIL_OK_DOMAIN.search(domain) and re.fullmatch(r"[\x21-\x7e]+", m.group(0)):
                if re.search(r"[a-z]{2,}", domain) and not re.search(r"@\d", m.group(0)):
                    self.add(path, 0, "email", f"in binary: {m.group(0)}")
                    break
            m = EMAIL.search(text, m.end())
        if self.terms is None:
            return

    # -- files
    def scan_file(self, path: str, data: bytes, depth: int = 0):
        self.files += 1
        name_rel = path.split("!")[-1]
        self.scan_line(path, 0, f"[file name] {name_rel}")
        if CRED_FILE.search(name_rel) and not CRED_FILE_OK.search(name_rel):
            self.add(path, 0, "credential-file", "file type that usually holds credentials or data")
        if len(data) > MAX_FILE:
            self.add(path, 0, "too-large", f"{len(data)} bytes, not scanned")
            return
        exp = imgmeta.expected_kind(name_rel)
        kind = imgmeta.sniff(data)
        if exp or kind:
            for f in imgmeta.findings(data, exp):
                self.add(path, 0, "image-metadata", f)
            for t in imgmeta.metadata_text(data):
                self.scan_text(path + "#metadata", t)
            self.scan_bytes(path, data)
            return
        if depth < MAX_DEPTH and self.scan_archive(path, data, depth):
            return
        if self._is_text(data):
            text = data.decode("utf-8", "replace")
            self.scan_text(path, text)
            if text.startswith("﻿") or b"\x00" in data[:2]:
                pass
            # Encoded forms (base64, hex, hashes, UTF-16) of private terms inside text files.
            if self.terms:
                for _, d in self.terms.scan_bytes(data):
                    self.add(path, 0, "private-term", d)
        else:
            self.scan_bytes(path, data)

    @staticmethod
    def _is_text(data: bytes) -> bool:
        if not data:
            return True
        if data.startswith((b"\xff\xfe", b"\xfe\xff")):
            return False
        head = data[:8192]
        if b"\x00" in head:
            return False
        try:
            head.decode("utf-8")
            return True
        except UnicodeDecodeError as e:
            return e.start > len(head) - 4  # cut in the middle of a character

    def scan_archive(self, path: str, data: bytes, depth: int) -> bool:
        low = path.lower()
        try:
            if data[:4] == b"PK\x03\x04" or low.endswith((".zip", ".npz", ".jar", ".whl")):
                with zipfile.ZipFile(io.BytesIO(data)) as z:
                    for info in z.infolist():
                        if info.is_dir():
                            continue
                        if info.file_size > MAX_FILE:
                            self.add(f"{path}!{info.filename}", 0, "too-large", "archive member not scanned")
                            continue
                        self.scan_file(f"{path}!{info.filename}", z.read(info), depth + 1)
                return True
            if data[:2] == b"\x1f\x8b" or data[:3] == b"BZh" or data[:6] == b"\xfd7zXZ\x00" or low.endswith(ARCHIVE_EXT) \
                    or (len(data) > 262 and data[257:262] == b"ustar"):
                try:
                    with tarfile.open(fileobj=io.BytesIO(data)) as t:
                        for m in t.getmembers():
                            if m.issym() or m.islnk():
                                self.add(f"{path}!{m.name}", 0, "archive-link", f"link to {m.linkname}")
                            if not m.isfile():
                                continue
                            f = t.extractfile(m)
                            if f is not None:
                                self.scan_file(f"{path}!{m.name}", f.read(MAX_FILE + 1), depth + 1)
                    return True
                except tarfile.TarError:
                    pass
                for opener in (gzip.decompress, bz2.decompress, lzma.decompress):
                    try:
                        inner = opener(data)
                    except Exception:  # noqa: BLE001 - not this format
                        continue
                    stem = Path(path.split("!")[-1]).stem
                    self.scan_file(f"{path}!{stem}", inner, depth + 1)
                    return True
        except (zipfile.BadZipFile, OSError, EOFError, ValueError) as e:
            self.add(path, 0, "unreadable-archive", str(e)[:80])
            return True
        return False


def walk(root: Path):
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
        for fn in sorted(filenames):
            p = Path(dirpath) / fn
            if p.is_symlink():
                yield p, None
            elif p.is_file():
                yield p, p.read_bytes()


def load_allowlist(path: Path) -> set[tuple[str, str, str]]:
    out = set()
    if not path.is_file():
        return out
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        parts = line.split("\t")
        if len(parts) >= 4 and parts[1] in SOFT_RULES:
            out.add((parts[0], parts[1], parts[2]))
    return out


def scan_tree(root: Path, terms: list[str] | None, allowlist: set | None = None) -> Scanner:
    sc = Scanner(terms, allowlist if allowlist is not None else load_allowlist(ALLOWLIST))
    for p, data in walk(root):
        rel = p.relative_to(root).as_posix()
        if data is None:
            target = os.readlink(p)
            sc.add(rel, 0, "symlink", f"symlink to {target}")
            sc.scan_line(rel, 0, f"[symlink target] {target}")
            continue
        sc.scan_file(rel, data)
    return sc


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("root", nargs="?", default=".", help="directory to scan (default: current directory)")
    ap.add_argument("--terms-file", help="file with private terms, one per line (never commit it)")
    ap.add_argument("--generic-only", action="store_true", help="run without private terms (CI); generic rules only")
    ap.add_argument("--json", action="store_true", help="print findings as JSON lines")
    ap.add_argument("--allowlist", default=str(ALLOWLIST), help="allowlist for soft rules")
    args = ap.parse_args(argv)
    root = Path(args.root).resolve()
    try:
        terms = load_terms(args.terms_file, root)
    except OSError as e:
        print(f"privacy_scan: cannot read private terms: {e}", file=sys.stderr)
        return 2
    if terms is None and not args.generic_only:
        print("privacy_scan: no private terms given (--terms-file, MW_PRIVATE_TERMS_FILE, MW_PRIVATE_TERMS or "
              ".private-terms). Refusing to report clean. Pass --generic-only to run the generic rules alone.",
              file=sys.stderr)
        return 2
    if terms is not None and not terms:
        print("privacy_scan: the private terms source is empty. Refusing to report clean.", file=sys.stderr)
        return 2
    sc = scan_tree(root, terms, load_allowlist(Path(args.allowlist)))
    for f in sc.findings:
        if args.json:
            print(json.dumps(f.__dict__))
        else:
            print(f.as_text())
    mode = "generic rules only" if terms is None else f"generic rules + {len(terms)} private terms"
    print(f"privacy_scan: {sc.files} files scanned ({mode}); {len(sc.findings)} findings", file=sys.stderr)
    return 1 if sc.findings else 0


if __name__ == "__main__":
    sys.exit(main())

"""Self-tests for tools/privacy_scan.py and tools/imgmeta.py.

Every sensitive-looking test vector is assembled at run time from harmless
pieces, so this file itself passes the scanner.
"""
import base64
import gzip
import hashlib
import io
import os
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile
import zlib
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(TOOLS))
import imgmeta  # noqa: E402
import privacy_scan as ps  # noqa: E402

J = "".join


def scan(files: dict[str, bytes], terms=None, allow=None):
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        for name, data in files.items():
            p = root / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(data)
        return ps.scan_tree(root, terms, allow if allow is not None else set()).findings


def rules(findings):
    return sorted({f.rule for f in findings})


def png_chunk(ctype: bytes, body: bytes) -> bytes:
    return struct.pack(">I", len(body)) + ctype + body + struct.pack(">I", zlib.crc32(ctype + body) & 0xFFFFFFFF)


def tiny_png(extra: list[bytes] = ()) -> bytes:
    ihdr = png_chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
    idat = png_chunk(b"IDAT", zlib.compress(b"\x00\xff\x00\x00"))
    return imgmeta.PNG_SIG + ihdr + b"".join(extra) + idat + png_chunk(b"IEND", b"")


def tiny_jpeg(segments: list[bytes] = ()) -> bytes:
    jfif = b"\xff\xe0" + struct.pack(">H", 16) + b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00"
    sos = b"\xff\xda" + struct.pack(">H", 8) + b"\x01\x01\x00\x00\x3f\x00"
    return b"\xff\xd8" + jfif + b"".join(segments) + sos + b"\x12\x34\xff\x00\x56" + b"\xff\xd9"


def app1(payload: bytes) -> bytes:
    return b"\xff\xe1" + struct.pack(">H", len(payload) + 2) + payload


class GenericRules(unittest.TestCase):
    def test_clean_file_has_no_findings(self):
        self.assertEqual(scan({"a.md": b"Open http://127.0.0.1:8460 in a browser.\n"}), [])

    def test_email_but_not_documentation_domains(self):
        addr = J(["someone", "@", "mail", "box", ".", "org"])
        self.assertEqual(rules(scan({"a.txt": f"write to {addr}\n".encode()})), ["email"])
        self.assertEqual(scan({"a.txt": b"someone@example.org and x@host.invalid\n"}), [])

    def test_tokens_and_private_keys(self):
        gh = J(["gh", "p_"]) + "A1b2" * 9
        key = J(["-----BEGIN ", "OPENSSH ", "PRIVATE KEY-----"])
        found = rules(scan({"a.txt": f"t = {gh}\n{key}\n".encode()}))
        self.assertIn("github-token", found)
        self.assertIn("private-key", found)

    def test_home_paths_in_every_style(self):
        for p in [J(["/ho", "me/someone/x"]), J(["/var/ho", "me/someone/"]), J(["/Us", "ers/someone/Library"]),
                  J(["C:\\", "Users\\someone\\AppData"]), J(["-var-ho", "me-someone-project"])]:
            self.assertIn("home-path", rules(scan({"a.txt": (p + "\n").encode()})), p)
        self.assertEqual(scan({"a.txt": b"~/.config and /home/<user>/x and /usr/bin/env\n"}), [])

    def test_ip_addresses(self):
        self.assertEqual(rules(scan({"a.txt": J(["10.", "1.2.3\n"]).encode()})), ["ipv4"])
        self.assertEqual(rules(scan({"a.txt": J(["2a01:", "4f8:1:2::5\n"]).encode()})), ["ipv6"])
        self.assertEqual(scan({"a.txt": b"127.0.0.1 ::1 2001:db8::1 192.0.2.4 12:30:45\n"}), [])

    def test_private_host_names_and_sessions(self):
        self.assertIn("private-host", rules(scan({"a.txt": J(["box.", "tail1234", ".ts", ".net\n"]).encode()})))
        self.assertIn("agent-session", rules(scan({"a.txt": J(["tmp/", "scratch", "pad/x\n"]).encode()})))

    def test_credential_files_by_name(self):
        self.assertIn("credential-file", rules(scan({"var/agent.token": b"x\n"})))
        self.assertIn("credential-file", rules(scan({"data/workshop.db": b"x\n"})))

    def test_soft_rules_can_be_allowlisted_by_exact_line_hard_rules_cannot(self):
        line = J(["10.", "0.0.1"])
        allow = {("a.txt", "ipv4", ps.line_hash(line))}
        self.assertEqual(scan({"a.txt": (line + "\n").encode()}, allow=allow), [])
        self.assertEqual(rules(scan({"a.txt": (line + " changed\n").encode()}, allow=allow)), ["ipv4"])
        home = J(["/ho", "me/someone"])
        self.assertEqual(rules(scan({"a.txt": (home + "\n").encode()}, allow={("a.txt", "home-path", ps.line_hash(home))})),
                         ["home-path"])

    def test_labelled_digests_are_not_secrets(self):
        digest = hashlib.sha256(b"x").hexdigest()
        self.assertEqual(scan({"m.json": f'{{"sha256": "{digest}"}}\n'.encode()}), [])
        self.assertEqual(rules(scan({"m.txt": f"value {digest}\n".encode()})), ["high-entropy"])


class PrivateTerms(unittest.TestCase):
    TERM = J(["Zor", "bulon"])

    def hits(self, data: bytes, name="a.txt"):
        return [f for f in scan({name: data}, terms=[self.TERM, J(["Zor", "bulon Quix"])]) if f.rule == "private-term"]

    def test_plain_case_and_separator_variants(self):
        for text in [self.TERM.lower(), self.TERM.upper(), J(["zor", "bulon-quix"]), J(["ZORBULON", "QUIX"])]:
            self.assertTrue(self.hits(f"x {text} y\n".encode()), text)

    def test_encoded_and_hashed_forms(self):
        t = self.TERM.encode()
        for data in [base64.b64encode(b"user=" + t), t.hex().encode(), hashlib.sha256(t).hexdigest().encode(),
                     hashlib.md5(t.lower()).hexdigest().encode(), self.TERM.encode("utf-16-le")]:
            self.assertTrue(self.hits(b"k: " + data + b"\n"), data[:20])

    def test_file_names_archives_and_image_metadata(self):
        self.assertTrue(self.hits(b"x", name=f"notes-{self.TERM.lower()}.txt"))
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            z.writestr("inner/readme.txt", f"by {self.TERM}")
        found = self.hits(buf.getvalue(), name="bundle.zip")
        self.assertTrue(found and found[0].path == "bundle.zip!inner/readme.txt", found)
        self.assertTrue(self.hits(gzip.compress(self.TERM.encode()), name="x.gz"))
        png = tiny_png([png_chunk(b"tEXt", b"Author\x00" + self.TERM.encode())])
        self.assertTrue(self.hits(png, name="p.png"))

    def test_terms_are_loaded_from_env_or_file_and_never_required_to_be_in_the_repo(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            env = {k: v for k, v in os.environ.items() if not k.startswith("MW_PRIVATE_TERMS")}
            old = dict(os.environ)
            try:
                os.environ.clear()
                os.environ.update(env)
                self.assertIsNone(ps.load_terms(None, root), "no source at all")
                (root / ".private-terms").write_text("# comment\nabcde\n\nxy\n")
                self.assertEqual(ps.load_terms(None, root), ["abcde"])  # too-short terms are ignored
                os.environ["MW_PRIVATE_TERMS"] = "one1,two22"
                self.assertEqual(ps.load_terms(None, root), ["one1", "two22"])
            finally:
                os.environ.clear()
                os.environ.update(old)


class FailClosed(unittest.TestCase):
    def run_cli(self, *args, env=None):
        e = {k: v for k, v in os.environ.items() if not k.startswith("MW_PRIVATE_TERMS")}
        e.update(env or {})
        return subprocess.run([sys.executable, str(TOOLS / "privacy_scan.py"), *args], capture_output=True, text=True, env=e)

    def test_refuses_to_report_clean_without_terms(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(self.run_cli(d).returncode, 2)
            self.assertEqual(self.run_cli(d, "--generic-only").returncode, 0)
            empty = Path(d) / "terms"
            empty.write_text("# nothing\n")
            self.assertEqual(self.run_cli(d, "--terms-file", str(empty)).returncode, 2)

    def test_findings_exit_one(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "a.txt").write_text(J(["/ho", "me/someone/x\n"]))
            self.assertEqual(self.run_cli(d, "--generic-only").returncode, 1)


class ImageMetadata(unittest.TestCase):
    def test_png_text_and_exif_are_found_and_stripped(self):
        gps = J(["GPS", "Latitude"]).encode()
        png = tiny_png([png_chunk(b"tEXt", b"Comment\x00hello"), png_chunk(b"eXIf", b"MM\x00*" + gps),
                        png_chunk(b"tIME", b"\x07\xea\x0b\x1c\x00\x00\x00")]) + b"trailing"
        self.assertEqual(len(imgmeta.findings(png, "png")), 4)
        clean = imgmeta.strip(png)
        self.assertEqual(imgmeta.findings(clean, "png"), [])
        self.assertIn("gps", rules(scan({"p.png": png})))
        self.assertEqual(scan({"p.png": clean}), [])

    def test_jpeg_exif_xmp_and_comments_are_stripped(self):
        exif = app1(b"Exif\x00\x00MM\x00*" + J(["GPS", "Info"]).encode())
        com = b"\xff\xfe" + struct.pack(">H", 7) + b"hello"
        jpg = tiny_jpeg([exif, com]) + b"after-eoi"
        self.assertEqual(len(imgmeta.findings(jpg, "jpeg")), 3)
        clean = imgmeta.strip(jpg)
        self.assertEqual(imgmeta.findings(clean, "jpeg"), [])
        self.assertTrue(clean.startswith(b"\xff\xd8\xff\xe0") and clean.endswith(b"\xff\xd9"))

    def test_wrong_magic_is_reported(self):
        page = b"<html>Error 429</html>"
        self.assertIn("image-metadata", rules(scan({"page.jpg": page})))
        self.assertTrue(imgmeta.findings(page, "jpeg"))


if __name__ == "__main__":
    unittest.main()

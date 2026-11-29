"""Tests for tools/export_from_private.py against a throwaway source repository."""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(TOOLS))
import export_from_private as ex  # noqa: E402

SECRET = "".join(["Quib", "lomex"])


def git(cwd, *args):
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *args], cwd=cwd, check=True,
                   capture_output=True)


class ExportTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.src, self.out, self.rules_dir = base / "src", base / "out", base / "rules"
        for d in (self.src, self.out, self.rules_dir):
            d.mkdir()
        files = {
            "app/Cargo.toml": "[workspace]\n",
            "app/crates/a/src/lib.rs": "// greeting\npub fn hi() -> &'static str { \"hello\" }\n",
            "app/crates/a/src/extra.rs": f"// made for {SECRET}\n",
            "app/deploy/run.sh": "echo deploy\n",
            "app/web/README.md": "web\n",
            "other/ignored.txt": "outside the root\n",
        }
        for rel, text in files.items():
            p = self.src / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text)
        git(self.src, "init", "-q")
        git(self.src, "add", "-A")
        git(self.src, "commit", "-qm", "init")
        (self.rules_dir / "patches").mkdir()
        (self.rules_dir / "patches" / "0001.patch").write_text(
            "--- a/web/README.md\n+++ b/web/README.md\n@@ -1 +1,2 @@\n web\n+patched\n")
        self.rules = {
            "format": 1, "source_root": "app/",
            "include": ["Cargo.toml", "crates/**", "web/**"],
            "exclude": [{"glob": "deploy/", "category": "deployment"},
                        {"glob": "crates/a/src/extra.rs", "category": "project-specific feature"}],
            "replace": [{"files": ["crates/**/*.rs"], "pattern": "greeting", "repl": "salutation", "min": 1, "max": 1}],
            "patches": ["patches/0001.patch"],
        }
        self.terms = Path(self.tmp.name) / "terms"
        self.terms.write_text(SECRET + "\n")
        (self.out / "LICENSE").write_text("public licence\n")

    def tearDown(self):
        self.tmp.cleanup()

    def run_export(self, *extra, rules=None):
        path = self.rules_dir / "rules.json"
        path.write_text(json.dumps(rules or self.rules))
        args = ["--source", str(self.src), "--ref", "HEAD", "--rules", str(path), "--out", str(self.out),
                "--terms-file", str(self.terms), *extra]
        env = {k: v for k, v in os.environ.items() if not k.startswith("MW_PRIVATE_TERMS")}
        return subprocess.run([sys.executable, str(TOOLS / "export_from_private.py"), *args], capture_output=True,
                              text=True, env=env)

    def test_export_writes_manifest_without_excluded_paths(self):
        r = self.run_export()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual((self.out / "crates/a/src/lib.rs").read_text().splitlines()[0], "// salutation")
        self.assertEqual((self.out / "web/README.md").read_text(), "web\npatched\n")
        self.assertFalse((self.out / "deploy").exists())
        self.assertEqual((self.out / "LICENSE").read_text(), "public licence\n", "public files are untouched")
        mf = json.loads((self.out / ex.MANIFEST).read_text())
        self.assertEqual(mf["excluded_by_category"], {"deployment": 1, "project-specific feature": 1})
        self.assertEqual({f["path"]: f["status"] for f in mf["files"]},
                         {"Cargo.toml": "identical", "crates/a/src/lib.rs": "adapted", "web/README.md": "adapted"})
        text = (self.out / ex.MANIFEST).read_text()
        self.assertNotIn("extra.rs", text)
        self.assertNotIn("deploy", text.replace('"deployment"', ""))
        # No source commit id (or any other private hash) is published.
        head = subprocess.run(["git", "-C", str(self.src), "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
        self.assertNotIn("source_commit", mf)
        self.assertNotIn(head, text)
        self.assertNotIn(head[:12], text)
        self.assertEqual(ex.verify(self.out), 0)

    def test_unclassified_files_stop_the_export(self):
        rules = dict(self.rules, include=["Cargo.toml", "crates/**"])
        r = self.run_export(rules=rules)
        self.assertEqual(r.returncode, 1)
        self.assertIn("match no include or exclude rule", r.stderr)
        self.assertFalse((self.out / ex.MANIFEST).exists())

    def test_a_private_term_stops_the_export_before_writing(self):
        rules = dict(self.rules, exclude=[{"glob": "deploy/", "category": "deployment"}])
        r = self.run_export(rules=rules)
        self.assertEqual(r.returncode, 1)
        self.assertIn("nothing was written", r.stderr)
        self.assertFalse((self.out / "crates").exists())

    def test_drifted_replace_rule_and_missing_terms_fail_closed(self):
        rules = dict(self.rules, replace=[{"files": ["crates/**"], "pattern": "no-such-text", "repl": "x"}])
        self.assertIn("matched 0 times", self.run_export(rules=rules).stderr)
        self.terms.write_text("# empty\n")
        self.assertIn("refuses to run", self.run_export().stderr)

    def test_reexport_removes_files_that_left_the_source(self):
        self.assertEqual(self.run_export().returncode, 0)
        (self.src / "app/web/README.md").unlink()
        git(self.src, "commit", "-qam", "drop web")
        rules = dict(self.rules, patches=[])
        self.assertEqual(self.run_export(rules=rules).returncode, 0)
        self.assertFalse((self.out / "web").exists())
        self.assertTrue((self.out / "LICENSE").exists())

    def test_globs(self):
        g = ex.glob_to_regex
        self.assertTrue(g("crates/**").match("crates/a/b.rs"))
        self.assertTrue(g("**/*.rs").match("a.rs") and g("**/*.rs").match("x/y/a.rs"))
        self.assertFalse(g("web/*.md").match("web/x/y.md"))
        self.assertTrue(g("deploy/").match("deploy/x/y"))


if __name__ == "__main__":
    unittest.main()

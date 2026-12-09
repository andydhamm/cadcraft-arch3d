"""Tests for build_guide.py; run with `python3 -m unittest discover tools/guide`."""
import json
import os
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "build_guide.py")

ONE = {
    "title": "Alpha <walls>",
    "summary": "Draw some walls in a made-up section for the tests.",
    "start": "An empty plan.",
    "steps": [
        {"run": "wall", "params": {}, "setup": True, "say": "hidden setup step"},
        {"inspect": True},
        {"label": "Wall", "say": "Click **Wall** & `go`."},
        {"expect": {"at": "/reply", "exists": True}},
        {"shot": "one", "caption": "A caption."},
        {"run": "door", "say": "Run the door command.", "gap": "The Door group has no way to do this."},
        {"plan": [1, 2]},
        {"plan": [3, 4], "say": "Click the plan."},
    ],
}
TWO = {
    "title": "Beta",
    "summary": "A second made-up section with one more gap in it.",
    "steps": [
        {"label": "Door", "say": "Click Door twice."},
        {"run": "x", "say": "Another", "gap": "Missing control for it."},
    ],
}


class BuildGuide(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.sections = os.path.join(self.tmp.name, "sections")
        for name, data in (("01-alpha", ONE), ("02-beta", TWO)):
            os.makedirs(os.path.join(self.sections, name))
            with open(os.path.join(self.sections, name, "section.json"), "w") as f:
                json.dump(data, f)
        self.out = os.path.join(self.tmp.name, "out")

    def tearDown(self):
        self.tmp.cleanup()

    def build(self, *extra):
        r = subprocess.run(
            [sys.executable, SCRIPT, "--out", self.out, "--sections", self.sections, "--no-render", *extra],
            capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)

    def read(self, name):
        with open(os.path.join(self.out, name), encoding="utf-8") as f:
            return f.read()

    def test_numbering_skips_setup_and_probes(self):
        self.build()
        md = self.read("01-alpha.md")
        self.assertIn("1. Click **Wall**", md)
        self.assertIn("2. Run the door command.", md)
        self.assertIn("3. Click the plan.", md)
        self.assertNotIn("hidden setup", md)
        self.assertNotIn("4.", md)

    def test_gap_note_and_gaps_file(self):
        self.build()
        self.assertIn("> Not in the interface yet: The Door group has no way to do this.", self.read("01-alpha.md"))
        gaps = self.read("GAPS.md")
        self.assertIn("- Run the door command. : The Door group has no way to do this.", gaps)
        self.assertEqual(len([l for l in gaps.splitlines() if l.startswith("- ")]), 2)

    def test_html_is_escaped(self):
        self.build()
        page = self.read("index.html")
        self.assertIn("Alpha &lt;walls&gt;", page)
        self.assertIn("<strong>Wall</strong> &amp; <code>go</code>", page)
        self.assertNotIn("<walls>", page)

    def test_only_limits_pages_not_gaps(self):
        self.build("--only", "01-alpha")
        self.assertTrue(os.path.exists(os.path.join(self.out, "01-alpha.md")))
        self.assertFalse(os.path.exists(os.path.join(self.out, "02-beta.md")))
        nav = self.read("index.html").split("<nav>")[1].split("</nav>")[0]
        self.assertNotIn("Beta", nav)
        self.assertIn("Missing control for it.", self.read("GAPS.md"))


if __name__ == "__main__":
    unittest.main()

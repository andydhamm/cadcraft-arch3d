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

    def test_no_gap_section_absent_from_gaps(self):
        name = "03-gamma"
        data = {
            "title": "Gamma",
            "summary": "A section with no gaps at all.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build()
        gaps = self.read("GAPS.md")
        self.assertNotIn("Gamma", gaps)
        self.assertIn("Total: 2 gaps", gaps)

    def test_non_dict_steps_ignored(self):
        name = "04-delta"
        data = {
            "title": "Delta",
            "summary": "A section with non-dict steps.",
            "steps": [
                "not a dict",
                {"label": "Wall", "say": "Click Wall."},
                42,
                None,
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click Wall.", md)
        self.assertNotIn("not a dict", md)

    def test_gap_text_is_escaped(self):
        name = "05-epsilon"
        data = {
            "title": "Epsilon",
            "summary": "A section with HTML in the gap.",
            "steps": [
                {"run": "x", "say": "Run it.", "gap": "Missing <control> for it."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("Missing &lt;control&gt; for it.", html_content)
        self.assertNotIn("Missing <control> for it.", html_content)

    def test_only_unknown_section_fails(self):
        r = subprocess.run(
            [sys.executable, SCRIPT, "--out", self.out, "--sections", self.sections, "--no-render", "--only", "nonexistent"],
            capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("unknown section", r.stderr)

    def test_empty_steps_list(self):
        name = "07-empty"
        data = {
            "title": "Empty",
            "summary": "A section with no steps at all.",
            "steps": [],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# Empty", md)
        self.assertIn("A section with no steps at all.", md)
        self.assertNotIn("1.", md)
        html_content = self.read("index.html")
        self.assertIn("Empty", html_content)

    def test_only_setup_steps(self):
        name = "08-setup-only"
        data = {
            "title": "Setup Only",
            "summary": "A section with only setup steps.",
            "start": "Pre-built drawing.",
            "steps": [
                {"run": "wall", "params": {}, "setup": True, "say": "Build wall."},
                {"run": "door", "params": {}, "setup": True, "say": "Add door."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("**Start:** Pre-built drawing.", md)
        self.assertNotIn("1.", md)
        self.assertNotIn("Build wall.", md)

    def test_zero_gaps_total(self):
        name = "09-nogaps"
        data = {
            "title": "No Gaps",
            "summary": "A section with steps but no gaps.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
                {"plan": [2, 2]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        gaps = self.read("GAPS.md")
        self.assertIn("Total: 2 gaps", gaps)
        self.assertNotIn("No Gaps", gaps)

    def test_unicode_in_text(self):
        name = "10-unicode"
        data = {
            "title": "Ünïcödé Tëst",
            "summary": "A section with Unicode: café, naïve, 日本語.",
            "steps": [
                {"label": "Wall", "say": "Click **Wall** and draw a 3 m wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f, ensure_ascii=False)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("Ünïcödé Tëst", md)
        self.assertIn("café", md)
        self.assertIn("日本語", md)
        html_content = self.read("index.html")
        self.assertIn("Ünïcödé Tëst", html_content)

    def test_bare_say_step(self):
        name = "11-bare-say"
        data = {
            "title": "Bare Say",
            "summary": "A section with a step that has only say.",
            "steps": [
                {"say": "This step has nothing but a say field."},
                {"label": "Wall", "say": "Now click Wall."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. This step has nothing but a say field.", md)
        self.assertIn("2. Now click Wall.", md)

    def test_gap_without_say(self):
        name = "12-gap-no-say"
        data = {
            "title": "Gap No Say",
            "summary": "A section with a gap step that has no say field.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"gap": "No control for this."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        gaps = self.read("GAPS.md")
        self.assertIn("- (no text) : No control for this.", gaps)

    def test_section_without_steps_key(self):
        name = "13-no-steps-key"
        data = {
            "title": "No Steps Key",
            "summary": "A section with no steps key at all.",
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# No Steps Key", md)
        self.assertNotIn("1.", md)
        html_content = self.read("index.html")
        self.assertIn("No Steps Key", html_content)

    def test_html_in_title_and_summary(self):
        name = "14-html-title"
        data = {
            "title": "A <B> Title",
            "summary": "A & B: the <and> sign.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("A &lt;B&gt; Title", html_content)
        self.assertIn("A &amp; B: the &lt;and&gt; sign.", html_content)
        self.assertNotIn("<B>", html_content)

    def test_multiple_gaps_in_one_section(self):
        name = "15-multi-gap"
        data = {
            "title": "Multi Gap",
            "summary": "A section with several gap steps.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"run": "x", "say": "First gap.", "gap": "First missing control."},
                {"run": "y", "say": "Second gap.", "gap": "Second missing control."},
                {"run": "z", "say": "Third gap.", "gap": "Third missing control."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("> Not in the interface yet: First missing control.", md)
        self.assertIn("> Not in the interface yet: Second missing control.", md)
        self.assertIn("> Not in the interface yet: Third missing control.", md)
        gaps = self.read("GAPS.md")
        self.assertIn("## Multi Gap", gaps)
        self.assertIn("- First gap. : First missing control.", gaps)
        self.assertIn("- Second gap. : Second missing control.", gaps)
        self.assertIn("- Third gap. : Third missing control.", gaps)

    def test_missing_summary(self):
        name = "17-no-summary"
        data = {
            "title": "No Summary",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# No Summary", md)
        html_content = self.read("index.html")
        self.assertIn("No Summary", html_content)

    def test_nested_formatting(self):
        name = "19-nested-format"
        data = {
            "title": "Nested Format",
            "summary": "A section with nested formatting.",
            "steps": [
                {"label": "Wall", "say": "Click **Wall** and then `go` to **start**."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("<strong>Wall</strong>", html_content)
        self.assertIn("<code>go</code>", html_content)
        self.assertIn("<strong>start</strong>", html_content)

    def test_empty_say_string(self):
        name = "21-empty-say"
        data = {
            "title": "Empty Say",
            "summary": "A section with a step that has an empty say string.",
            "steps": [
                {"label": "Wall", "say": ""},
                {"label": "Door", "say": "Click Door."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click Door.", md)
        self.assertNotIn("1. ", md.replace("1. Click Door.", ""))
        self.assertNotIn("2.", md)

    def test_non_string_title(self):
        name = "22-number-title"
        data = {
            "title": 42,
            "summary": "A section with a numeric title.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# 42", md)
        html_content = self.read("index.html")
        self.assertIn("42", html_content)

    def test_multiple_steps_same_say(self):
        name = "24-same-say"
        data = {
            "title": "Same Say",
            "summary": "A section with multiple steps that have the same say text.",
            "steps": [
                {"label": "Wall", "say": "Click the wall."},
                {"plan": [1, 1]},
                {"label": "Door", "say": "Click the wall."},
                {"plan": [2, 2]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click the wall.", md)
        self.assertIn("2. Click the wall.", md)
        # Both items should be present
        self.assertEqual(md.count("Click the wall."), 2)

    def test_empty_sections_directory(self):
        empty_sections = os.path.join(self.tmp.name, "empty_sections")
        os.makedirs(empty_sections)
        r = subprocess.run(
            [sys.executable, SCRIPT, "--out", self.out, "--sections", empty_sections, "--no-render"],
            capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        html_content = self.read("index.html")
        self.assertIn("<h1>The arch3d user guide</h1>", html_content)
        self.assertNotIn("<section", html_content)
        gaps = self.read("GAPS.md")
        self.assertIn("Total: 0 gaps", gaps)

    def test_non_list_steps(self):
        name = "25-nonlist-steps"
        data = {
            "title": "Non-list Steps",
            "summary": "A section with steps that is not a list.",
            "steps": "not a list",
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# Non-list Steps", md)
        self.assertNotIn("1.", md)

    def test_non_string_summary(self):
        name = "27-numeric-summary"
        data = {
            "title": "Numeric Summary",
            "summary": 123,
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("123", md)
        html_content = self.read("index.html")
        self.assertIn("123", html_content)

    def test_empty_only_renders_all(self):
        self.build("--only", "")
        self.assertTrue(os.path.exists(os.path.join(self.out, "01-alpha.md")))
        self.assertTrue(os.path.exists(os.path.join(self.out, "02-beta.md")))

    def test_steps_none(self):
        name = "28-steps-none"
        data = {
            "title": "Steps None",
            "summary": "A section with steps set to null.",
            "steps": None,
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# Steps None", md)
        self.assertIn("A section with steps set to null.", md)
        self.assertNotIn("1.", md)

    def test_setup_gap_in_gaps_md_only(self):
        name = "29-setup-gap"
        data = {
            "title": "Setup Gap",
            "summary": "A section with a gap in a setup step.",
            "steps": [
                {"run": "x", "setup": True, "say": "Setup with gap.", "gap": "A setup gap."},
                {"label": "Wall", "say": "Click Wall."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertNotIn("A setup gap.", md)
        self.assertIn("1. Click Wall.", md)
        gaps = self.read("GAPS.md")
        self.assertIn("A setup gap.", gaps)

    def test_multiple_expects_after_one_step(self):
        name = "31-multi-expect"
        data = {
            "title": "Multi Expect",
            "summary": "A section with multiple expect steps after one step.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"expect": {"at": "/reply", "exists": True}},
                {"expect": {"at": "/reply/walls", "len": 1}},
                {"expect": {"at": "/reply/walls/0", "exists": True}},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click Wall.", md)
        self.assertNotIn("2.", md)

    def test_start_without_setup_steps(self):
        name = "32-start-no-setup"
        data = {
            "title": "Start No Setup",
            "summary": "A section with a start line but no setup steps.",
            "start": "The sample house.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("**Start:** The sample house.", md)
        self.assertIn("1. Click Wall.", md)

    def test_non_string_say(self):
        name = "33-number-say"
        data = {
            "title": "Number Say",
            "summary": "A section with a numeric say field.",
            "steps": [
                {"label": "Wall", "say": 42},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. 42", md)

    def test_non_string_gap(self):
        name = "34-number-gap"
        data = {
            "title": "Number Gap",
            "summary": "A section with a numeric gap field.",
            "steps": [
                {"run": "x", "say": "Run it.", "gap": 42},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        gaps = self.read("GAPS.md")
        self.assertIn("- Run it. : 42", gaps)

    def test_section_with_only_expect_steps(self):
        name = "37-only-expect"
        data = {
            "title": "Only Expect",
            "summary": "A section with only expect steps.",
            "steps": [
                {"inspect": True},
                {"expect": {"at": "/reply", "exists": True}},
                {"expect": {"at": "/reply/walls", "len": 0}},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# Only Expect", md)
        self.assertNotIn("1.", md)

    def test_only_multiple_sections(self):
        self.build("--only", "01-alpha,02-beta")
        self.assertTrue(os.path.exists(os.path.join(self.out, "01-alpha.md")))
        self.assertTrue(os.path.exists(os.path.join(self.out, "02-beta.md")))

    def test_missing_title_key(self):
        name = "43-no-title"
        data = {
            "summary": "A section with no title key.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# " + name, md)
        html_content = self.read("index.html")
        self.assertIn(name, html_content)

    def test_non_string_start(self):
        name = "44-number-start"
        data = {
            "title": "Number Start",
            "summary": "A section with a numeric start field.",
            "start": 42,
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("42", md)

    def test_only_with_spaces(self):
        self.build("--only", "01-alpha, 02-beta")
        self.assertTrue(os.path.exists(os.path.join(self.out, "01-alpha.md")))
        self.assertTrue(os.path.exists(os.path.join(self.out, "02-beta.md")))

    def test_directory_section_skipped(self):
        name = "47-directory"
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        os.makedirs(os.path.join(path, "section.json"))
        self.build()
        html_content = self.read("index.html")
        self.assertNotIn(name, html_content)

    def test_nonexistent_sections_directory_fails(self):
        nonexistent = os.path.join(self.tmp.name, "nonexistent")
        r = subprocess.run(
            [sys.executable, SCRIPT, "--out", self.out, "--sections", nonexistent, "--no-render"],
            capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("nonexistent", r.stderr)

    def test_falsy_say_zero_no_item(self):
        name = "48-falsy-say"
        data = {
            "title": "Falsy Say",
            "summary": "A section with a falsy say value.",
            "steps": [
                {"label": "Wall", "say": 0},
                {"label": "Door", "say": "Click Door."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click Door.", md)
        self.assertNotIn("1. 0", md)
        self.assertNotIn("2.", md)

    def test_falsy_gap_zero_no_note(self):
        name = "49-falsy-gap"
        data = {
            "title": "Falsy Gap",
            "summary": "A section with a falsy gap value.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"gap": 0},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        gaps = self.read("GAPS.md")
        self.assertNotIn("Falsy Gap", gaps)

    def test_falsy_shot_zero_no_shot(self):
        name = "50-falsy-shot"
        data = {
            "title": "Falsy Shot",
            "summary": "A section with a falsy shot name.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"shot": 0, "caption": "A shot."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertNotIn("0.png", md)
        self.assertNotIn("A shot.", md)

    def test_no_fixed_section_count_is_assumed(self):
        """The builder assumes no section count: thirty more folders are all listed."""
        names = ["%02d-section-%02d" % (i, i) for i in range(3, 33)]
        for name in names:
            path = os.path.join(self.sections, name)
            os.makedirs(path)
            with open(os.path.join(path, "section.json"), "w") as f:
                json.dump(
                    {
                        "title": "Section " + name,
                        "summary": "A made-up section with one more gap in it.",
                        "steps": [{"run": "x", "say": "Run in " + name + ".", "gap": "Missing control in " + name + "."}],
                    },
                    f,
                )
        self.build()
        nav = self.read("index.html").split("<nav>")[1].split("</nav>")[0]
        for name in names:
            self.assertIn(name, nav)
        gaps = self.read("GAPS.md")
        for name in names:
            self.assertIn("- Run in %s. : Missing control in %s." % (name, name), gaps)
        # Two gaps from the built-in sections and one from each of the thirty.
        self.assertEqual(len([l for l in gaps.splitlines() if l.startswith("- ")]), 2 + len(names))

    def test_index_html_nav_folder_order(self):
        self.build()
        html_content = self.read("index.html")
        nav = html_content.split("<nav>")[1].split("</nav>")[0]
        alpha_pos = nav.find("01-alpha")
        beta_pos = nav.find("02-beta")
        self.assertGreater(alpha_pos, -1)
        self.assertGreater(beta_pos, -1)
        self.assertLess(alpha_pos, beta_pos)

    def test_gaps_md_folder_order(self):
        self.build()
        gaps = self.read("GAPS.md")
        alpha_pos = gaps.find("## Alpha <walls>")
        beta_pos = gaps.find("## Beta")
        self.assertGreater(alpha_pos, -1)
        self.assertGreater(beta_pos, -1)
        self.assertLess(alpha_pos, beta_pos)

    def test_single_step_section(self):
        name = "51-single-step"
        data = {
            "title": "Single Step",
            "summary": "A section with exactly one step.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click Wall.", md)
        self.assertNotIn("2.", md)

    def test_html_in_start_field(self):
        name = "53-html-start"
        data = {
            "title": "HTML Start",
            "summary": "A section with HTML in the start field.",
            "start": "The <sample> house & more.",
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("The &lt;sample&gt; house &amp; more.", html_content)
        self.assertNotIn("The <sample> house & more.", html_content)

    def test_boolean_say(self):
        name = "55-bool-say"
        data = {
            "title": "Bool Say",
            "summary": "A section with a boolean say value.",
            "steps": [
                {"label": "Wall", "say": True},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. True", md)

    def test_section_with_only_inspect_steps(self):
        name = "61-only-inspect"
        data = {
            "title": "Only Inspect",
            "summary": "A section with only inspect steps and no interface steps.",
            "steps": [
                {"inspect": True},
                {"expect": {"at": "/reply", "exists": True}},
                {"inspect": True},
                {"expect": {"at": "/reply", "exists": True}},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# Only Inspect", md)
        self.assertNotIn("1.", md)

    def test_section_with_only_run_steps_all_gaps(self):
        name = "62-only-run-gaps"
        data = {
            "title": "Only Run Gaps",
            "summary": "A section with only run steps, all of which are gaps.",
            "steps": [
                {"run": "x", "say": "Run x.", "gap": "No x tool."},
                {"run": "y", "say": "Run y.", "gap": "No y tool."},
                {"run": "z", "say": "Run z.", "gap": "No z tool."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Run x.", md)
        self.assertIn("> Not in the interface yet: No x tool.", md)
        self.assertIn("2. Run y.", md)
        self.assertIn("> Not in the interface yet: No y tool.", md)
        self.assertIn("3. Run z.", md)
        self.assertIn("> Not in the interface yet: No z tool.", md)
        gaps = self.read("GAPS.md")
        self.assertIn("## Only Run Gaps", gaps)
        self.assertIn("- Run x. : No x tool.", gaps)
        self.assertIn("- Run y. : No y tool.", gaps)
        self.assertIn("- Run z. : No z tool.", gaps)

    def test_html_quote_escaping(self):
        name = "63-quotes"
        data = {
            "title": "Quotes",
            "summary": "A section with quotes in the say text.",
            "steps": [
                {"label": "Wall", "say": 'Click the "Wall" tool.'},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn('Click the &quot;Wall&quot; tool.', html_content)
        self.assertNotIn('Click the "Wall" tool.', html_content)

    def test_multiple_bold_sections(self):
        name = "64-multi-bold"
        data = {
            "title": "Multi Bold",
            "summary": "A section with multiple bold sections in one say.",
            "steps": [
                {"label": "Wall", "say": "Click **Wall**, then **Door**, then **Window**."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("<strong>Wall</strong>", html_content)
        self.assertIn("<strong>Door</strong>", html_content)
        self.assertIn("<strong>Window</strong>", html_content)

    def test_unterminated_bold_and_code(self):
        name = "66-unterm"
        data = {
            "title": "Unterminated",
            "summary": "A section with unterminated bold and code markers.",
            "steps": [
                {"label": "Wall", "say": "Click **Wall and type `go."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("**Wall and type `go.", html_content)
        self.assertNotIn("<strong>", html_content)
        self.assertNotIn("<code>", html_content)

    def test_bold_containing_code(self):
        name = "67-bold-code"
        data = {
            "title": "Bold Code",
            "summary": "A section with bold containing a code span.",
            "steps": [
                {"label": "Wall", "say": "The **Wall `w` tool** draws walls."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        html_content = self.read("index.html")
        self.assertIn("<strong>Wall <code>w</code> tool</strong>", html_content)

    def test_say_null(self):
        name = "68-say-null"
        data = {
            "title": "Say Null",
            "summary": "A section with a step that has a null say field.",
            "steps": [
                {"label": "Wall", "say": None},
                {"label": "Door", "say": "Click Door."},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("1. Click Door.", md)
        self.assertNotIn("1. None", md)
        self.assertNotIn("2.", md)

    def test_long_title_and_summary(self):
        name = "71-long-text"
        long_title = "A very long title that goes on and on " * 5
        long_summary = "A very long summary that describes what the reader will accomplish " * 5
        data = {
            "title": long_title,
            "summary": long_summary,
            "steps": [
                {"label": "Wall", "say": "Click Wall."},
                {"plan": [1, 1]},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# " + long_title, md)
        self.assertIn(long_summary, md)
        html_content = self.read("index.html")
        self.assertIn(long_title, html_content)
        self.assertIn(long_summary, html_content)

    def test_all_setup_steps_no_visible_items(self):
        name = "72-all-setup"
        data = {
            "title": "All Setup",
            "summary": "A section where every step is a setup step.",
            "start": "Pre-built drawing with walls and doors.",
            "steps": [
                {"run": "wall", "params": {}, "setup": True, "say": "Build wall 1."},
                {"run": "wall", "params": {}, "setup": True, "say": "Build wall 2."},
                {"run": "door", "params": {}, "setup": True, "say": "Add door."},
                {"inspect": True, "setup": True},
            ],
        }
        path = os.path.join(self.sections, name)
        os.makedirs(path)
        with open(os.path.join(path, "section.json"), "w") as f:
            json.dump(data, f)
        self.build("--only", name)
        md = self.read(name + ".md")
        self.assertIn("# All Setup", md)
        self.assertIn("**Start:** Pre-built drawing with walls and doors.", md)
        self.assertNotIn("1.", md)
        self.assertNotIn("Build wall 1.", md)
        html_content = self.read("index.html")
        self.assertIn("All Setup", html_content)

if __name__ == "__main__":
    unittest.main()

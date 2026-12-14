"""Tests for the library package tool (package.py and licences.py).

Covers the licence-family split, the refusal list, the path checks (absolute,
leaves DIR, missing) and byte-identical zips.
"""

import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import licences
import package


class LicenceTests(unittest.TestCase):
    def test_family(self):
        self.assertEqual(licences.family("CC0-1.0"), "cc")
        self.assertEqual(licences.family("CC-BY-3.0"), "cc")
        self.assertEqual(licences.family("CC-BY-3.0-US"), "cc")
        self.assertEqual(licences.family("CC-BY-4.0"), "cc")
        self.assertEqual(licences.family("LAL-1.3"), "lal")
        self.assertEqual(licences.family("MIT"), "own")
        self.assertEqual(licences.family("Apache-2.0"), "own")
        self.assertEqual(licences.family("MIT OR Apache-2.0"), "own")
        self.assertIsNone(licences.family("GPL-3.0"))
        self.assertIsNone(licences.family(None))

    def test_sets(self):
        self.assertEqual(licences.REPOSITORY, licences.REDISTRIBUTABLE - {"LAL-1.3"})
        self.assertIn("CC-BY-4.0", licences.REDISTRIBUTABLE)
        self.assertNotIn("LAL-1.3", licences.REPOSITORY)

    def test_text_url(self):
        self.assertTrue(licences.text_url("CC-BY-4.0").startswith("https://"))
        self.assertTrue(licences.text_url("LAL-1.3").startswith("http"))
        self.assertIsNone(licences.text_url("GPL-3.0"))


class PackageToolTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.dir = self.tmp / "dir"
        self.dir.mkdir()
        self.out = self.tmp / "out"

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def write_catalog(self, items, **top):
        self.dir.joinpath("catalog.json").write_text(
            json.dumps({"items": items, **top}), encoding="utf-8"
        )

    def make_file(self, name, content=b"data"):
        path = self.dir / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        return name

    def run_tool(self, name="test", version=None):
        argv = ["--from", str(self.dir), "--name", name, "--out", str(self.out)]
        if version is not None:
            argv += ["--version", version]
        return package.main(argv)

    def read_json(self, path):
        return json.loads(Path(path).read_text(encoding="utf-8"))

    def test_split_by_family(self):
        self.make_file("a.glb")
        self.make_file("b.glb")
        self.make_file("c.glb")
        self.write_catalog(
            [
                {"id": "a", "name": "A", "file": "a.glb", "licence": "CC-BY-4.0", "author": "Ada"},
                {"id": "b", "name": "B", "file": "b.glb", "licence": "LAL-1.3", "author": "Bob"},
                {"id": "c", "name": "C", "file": "c.glb", "author": "Cara"},
            ],
            licence="MIT",
            source="https://example.com",
        )
        self.assertEqual(self.run_tool(), 0)

        cc = self.read_json(self.out / "test-cc" / "catalog.json")
        self.assertEqual(cc["name"], "test cc")
        self.assertEqual([i["id"] for i in cc["items"]], ["a"])
        self.assertEqual(cc["items"][0]["licence"], "CC-BY-4.0")
        self.assertEqual(cc["items"][0]["source"], "https://example.com")

        lal = self.read_json(self.out / "test-lal" / "catalog.json")
        self.assertEqual(lal["name"], "test lal")
        self.assertEqual([i["id"] for i in lal["items"]], ["b"])

        own = self.read_json(self.out / "test-own" / "catalog.json")
        self.assertEqual(own["name"], "test own")
        self.assertEqual([i["id"] for i in own["items"]], ["c"])
        # Item inherited the top-level licence and source.
        self.assertEqual(own["items"][0]["licence"], "MIT")
        self.assertEqual(own["items"][0]["source"], "https://example.com")

        # No family folder for a family with no items.
        for name in ("test-cc", "test-lal", "test-own"):
            self.assertTrue((self.out / name).is_dir())
        self.assertFalse((self.out / "test-unknown").is_dir())

    def test_version_and_top_level_name(self):
        self.make_file("a.glb")
        self.write_catalog(
            [{"id": "a", "file": "a.glb", "licence": "CC0-1.0"}],
            licence="CC0-1.0",
        )
        self.assertEqual(self.run_tool(version="1.2.3"), 0)
        cc = self.read_json(self.out / "test-cc" / "catalog.json")
        self.assertEqual(cc["version"], "1.2.3")

        # Without --version and without a top-level version, no version key.
        self.out.mkdir(parents=True, exist_ok=True)
        self.assertEqual(self.run_tool(version=None), 0)
        cc = self.read_json(self.out / "test-cc" / "catalog.json")
        self.assertNotIn("version", cc)

    def test_refusal_list(self):
        self.make_file("a.glb")
        self.write_catalog(
            [
                {"id": "a", "file": "a.glb", "licence": "CC-BY-4.0"},
                {"id": "b", "file": "a.glb"},  # missing licence
                {"id": "c", "file": "a.glb", "licence": "GPL-3.0"},  # not redistributable
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        refused = self.read_json(self.out / "refused.json")
        self.assertEqual(
            [(r["id"], r["reason"]) for r in refused],
            [("b", "missing licence"), ("c", "licence not redistributable: GPL-3.0")],
        )
        # Only the good item is packaged.
        cc = self.read_json(self.out / "test-cc" / "catalog.json")
        self.assertEqual([i["id"] for i in cc["items"]], ["a"])

    def test_refused_items_not_packaged(self):
        self.make_file("a.glb")
        self.write_catalog(
            [
                {"id": "a", "file": "a.glb", "licence": "GPL-3.0"},
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        self.assertEqual(self.read_json(self.out / "refused.json")[0]["id"], "a")
        # No package folder at all for the single family with nothing good.
        self.assertFalse((self.out / "test-cc").is_dir())
        self.assertFalse((self.out / "test-own").is_dir())
        self.assertFalse((self.out / "test-lal").is_dir())

    def test_path_absolute_refused(self):
        self.write_catalog(
            [
                {"id": "a", "file": "/etc/passwd", "licence": "CC-BY-4.0"},
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        refused = self.read_json(self.out / "refused.json")
        self.assertEqual(refused[0]["reason"], "file is an absolute path")
        self.assertFalse((self.out / "test-cc").is_dir())

    def test_path_leaves_dir_refused(self):
        self.write_catalog(
            [
                {"id": "a", "file": "../evil.glb", "licence": "CC-BY-4.0"},
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        refused = self.read_json(self.out / "refused.json")
        self.assertEqual(refused[0]["reason"], "file leaves the catalog directory")
        self.assertFalse((self.out / "test-cc").is_dir())

    def test_path_missing_refused(self):
        self.write_catalog(
            [
                {"id": "a", "file": "nope.glb", "licence": "CC-BY-4.0"},
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        refused = self.read_json(self.out / "refused.json")
        self.assertEqual(refused[0]["reason"], "file is missing")

    def test_file_and_normalmap_copied(self):
        self.make_file("a.glb", b"glb-bytes")
        self.make_file("maps/a.png", b"png-bytes")
        self.write_catalog(
            [
                {"id": "a", "file": "a.glb", "normalMap": "maps/a.png", "licence": "CC-BY-4.0"},
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        self.assertEqual((self.out / "test-cc" / "a.glb").read_bytes(), b"glb-bytes")
        self.assertEqual((self.out / "test-cc" / "maps" / "a.png").read_bytes(), b"png-bytes")

    def test_zip_byte_identical(self):
        self.make_file("a.glb", b"glb-bytes")
        self.make_file("b.glb", b"other")
        self.write_catalog(
            [
                {"id": "a", "file": "a.glb", "licence": "CC-BY-4.0"},
                {"id": "b", "file": "b.glb", "licence": "CC-BY-4.0"},
            ]
        )
        self.assertEqual(self.run_tool(name="first"), 0)
        first_zip = self.tmp / "first.zip"
        first_zip.write_bytes((self.out / "first-cc.zip").read_bytes())

        self.out = self.tmp / "out2"
        self.assertEqual(self.run_tool(name="first"), 0)
        self.assertEqual(
            (self.out / "first-cc.zip").read_bytes(),
            first_zip.read_bytes(),
            "zip is not byte-identical across runs",
        )

    def test_bad_dir(self):
        # Missing catalog.json.
        self.assertEqual(package.main(["--from", str(self.dir), "--name", "t", "--out", str(self.out)]), 1)
        # Nonexistent DIR.
        self.assertEqual(
            package.main(["--from", str(self.tmp / "nope"), "--name", "t", "--out", str(self.out)]),
            1,
        )
        # Invalid JSON.
        self.dir.joinpath("catalog.json").write_text("{not json", encoding="utf-8")
        self.assertEqual(
            package.main(["--from", str(self.dir), "--name", "t", "--out", str(self.out)]), 1
        )

    def test_attribution_rows(self):
        self.make_file("a.glb")
        self.write_catalog(
            [
                {"id": "a", "name": "A", "author": "Ada", "file": "a.glb", "licence": "CC-BY-4.0"},
                {"id": "b", "name": "B", "file": "a.glb"},
            ],
            licence="CC-BY-4.0",
        )
        self.assertEqual(self.run_tool(), 0)
        text = (self.out / "ATTRIBUTION-rows.md").read_text(encoding="utf-8")
        self.assertIn("| A | Ada |", text)
        self.assertIn("| B |", text)
        self.assertIn("https://creativecommons.org/licenses/by/4.0/", text)

    def test_licences_md(self):
        self.make_file("a.glb")
        self.write_catalog(
            [
                {"id": "a", "name": "A", "author": "Ada", "file": "a.glb", "licence": "CC-BY-4.0",
                 "source": "https://example.com"},
            ]
        )
        self.assertEqual(self.run_tool(), 0)
        text = (self.out / "test-cc" / "LICENCES.md").read_text(encoding="utf-8")
        self.assertIn("| A | Ada | https://example.com | CC-BY-4.0 |", text)


if __name__ == "__main__":
    unittest.main()

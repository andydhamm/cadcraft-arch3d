"""Tests for attribution.py (standard library only)."""

import contextlib
import io
import json
import os
import tempfile
import unittest

import attribution as A

HEAD = "# Attribution\n\n## Library sample set\n\nrows\n\n"
TAIL = "## Showcase renders\n\nkeep me\n"


def item(ident, source, licence="CC0-1.0", symbol="chair"):
    return {"id": ident, "source": source, "licence": licence, "symbolType": symbol}


def make_tree(items, text=HEAD + TAIL, extra=()):
    root = tempfile.mkdtemp()
    d = os.path.join(root, "assets", "library", "sample")
    os.makedirs(d)
    with open(os.path.join(d, "catalog.json"), "w") as f:
        json.dump({"version": 1, "items": items}, f)
    with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
        f.write(text)
    for rel in extra:
        p = os.path.join(root, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").close()
    return root


def bare_tree(text=HEAD + TAIL):
    """A temp tree with no ``assets/library`` at all."""
    root = tempfile.mkdtemp()
    with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
        f.write(text)
    return root


def read(root):
    with open(os.path.join(root, "ATTRIBUTION.md")) as f:
        return f.read()


def run(root, *args):
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
        code = A.main(["--root", root, *args])
    return code, out.getvalue()


GOOD = [
    item("a", "Dodecagon bathroom (https://www.dodecagon.nl/x), entry #1"),
    item("b", "Scopia (https://sourceforge.net/projects/sweethome3d/x)", "CC-BY-3.0"),
    item("material-x", "BlendSwap-CC-0 (sweethome3d)", symbol="material"),
    item("simready-chair", "NVIDIA SimReady", "CC-BY-4.0"),
    item("polyhaven:sky", "https://polyhaven.com/a/sky", symbol="backdrop"),
    item("own:range", "arch3d tools/library/own.py"),
]


class Attribution(unittest.TestCase):
    def test_source_assignment(self):
        want = [A.MODELS, A.MODELS, A.TEXTURES, A.SIMREADY, A.POLYHAVEN, A.OWN]
        self.assertEqual([A.source_of(i) for i in GOOD], want)
        self.assertEqual(A.source_of(item("x", "Hand Made Co", "MIT OR Apache-2.0")), A.OWN)
        self.assertEqual(A.source_of(item("x", "somewhere")), A.OTHER)

    def test_table_columns_and_order(self):
        text = A.render([("p", i) for i in GOOD], {A.OWN: 4})
        rows = [l for l in text.splitlines() if l.startswith("|")]
        self.assertEqual(rows[0], "| Source | Licence | In the repository | In the packages | Notes |")
        self.assertEqual([r.split("|")[1].strip() for r in rows[2:]], A.ROWS)
        cells = {r.split("|")[1].strip(): [c.strip() for c in r.split("|")[2:-1]] for r in rows[2:]}
        self.assertEqual(cells[A.MODELS][:3], ["CC-BY-3.0, CC0-1.0", "2", "not built yet"])
        self.assertEqual(cells[A.OWN][:3], ["CC0-1.0", "1", "4"])
        self.assertEqual(cells[A.SIMHOME], ["non-commercial research only", "0", "0", "never redistributed: a local catalog on the operator's storage only"])

    def test_known_licence_when_nothing_committed(self):
        text = A.render([])
        self.assertIn("| NVIDIA SimReady | CC-BY-4.0 | 0 |", text)
        self.assertIn("| Sweet Home 3D textures | CC-BY-4.0 | 0 |", text)

    def test_rewrite_is_idempotent_and_keeps_the_rest(self):
        root = make_tree(GOOD)
        self.assertEqual(run(root)[0], 0)
        path = os.path.join(root, "ATTRIBUTION.md")
        first = open(path).read()
        self.assertTrue(first.startswith(HEAD + A.HEADING))
        self.assertTrue(first.endswith("\n\n" + TAIL))
        self.assertEqual(run(root)[0], 0)
        self.assertEqual(open(path).read(), first)
        self.assertEqual(run(root, "--check")[0], 0)

    def test_check_fails_with_a_diff_when_stale(self):
        root = make_tree(GOOD)
        run(root)
        path = os.path.join(root, "ATTRIBUTION.md")
        text = open(path).read().replace("| Poly Haven | CC0-1.0 | 1 |", "| Poly Haven | CC0-1.0 | 7 |")
        open(path, "w").write(text)
        code, out = run(root, "--check")
        self.assertEqual(code, 1)
        self.assertIn("-| Poly Haven | CC0-1.0 | 7 |", out)
        self.assertEqual(open(path).read(), text)

    def test_check_fails_on_other_licence_and_unknown_source(self):
        for bad in (item("z", "Dodecagon x", "GPL-3.0"), item("z", "nowhere")):
            root = make_tree(GOOD + [bad])
            run(root)
            code, out = run(root, "--check")
            self.assertEqual(code, 1, out)
            self.assertIn("'z'", out)

    def test_check_fails_on_simhome(self):
        root = make_tree(GOOD + [item("z", "Dodecagon x", "CC0-1.0") | {"name": "From SimHome"}])
        run(root)
        self.assertEqual(run(root, "--check")[0], 1)
        root = make_tree(GOOD, extra=["assets/library/Sunvage/a.glb"])
        run(root)
        code, out = run(root, "--check")
        self.assertEqual(code, 1)
        self.assertIn("Sunvage", out)

    def test_packages_manifest(self):
        root = make_tree(GOOD)
        pk = os.path.join(root, "packages.json")
        json.dump({A.MODELS: 40}, open(pk, "w"))
        self.assertEqual(run(root, "--packages", pk)[0], 0)
        self.assertIn("| 2 | 40 |", open(os.path.join(root, "ATTRIBUTION.md")).read())
        self.assertEqual(run(root, "--check")[0], 1)
        self.assertEqual(run(root, "--check", "--packages", pk)[0], 0)


class HostileCatalog(unittest.TestCase):
    """Catalog JSON is written by hand and by converters: every field can be the wrong type."""

    def test_non_string_licences_are_reported_not_crashed(self):
        bad = [
            item("ok", "Dodecagon x"),
            item("listlic", "Dodecagon x") | {"licence": ["CC0-1.0"]},
            item("objlic", "Dodecagon x") | {"licence": {"name": "CC0-1.0"}},
            item("nulllic", "Dodecagon x") | {"licence": None},
        ]
        root = make_tree(bad)
        self.assertEqual(run(root)[0], 0)
        code, out = run(root, "--check")
        self.assertEqual(code, 1, out)
        for i in ("listlic", "objlic", "nulllic"):
            self.assertIn(i, out)
        self.assertIn("licence", out)

    def test_non_string_ids_and_sources_do_not_crash(self):
        bad = [
            {"id": {"nested": 1}, "source": None, "licence": "CC0-1.0"},
            {"id": "", "source": 0, "licence": 0},
            {"id": "own:ok", "source": "tools/library/own.py", "licence": "CC0-1.0"},
        ]
        root = make_tree(bad)
        self.assertEqual(run(root)[0], 0)
        code, out = run(root, "--check")
        self.assertEqual(code, 1, out)
        self.assertIn("belongs to no known source", out)

    def test_items_that_are_not_objects_are_ignored(self):
        root = tempfile.mkdtemp()
        d = os.path.join(root, "assets", "library", "sample")
        os.makedirs(d)
        with open(os.path.join(d, "catalog.json"), "w") as f:
            json.dump({"version": 1, "items": [None, 3, "x", [], {"id": "own:ok", "licence": "CC0-1.0"}]}, f)
        with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
            f.write(HEAD + TAIL)
        self.assertEqual(run(root)[0], 0)
        text = read(root)
        self.assertIn("| Own work | CC0-1.0 | 1 |", text)
        self.assertIn("| Sweet Home 3D models | CC-BY-3.0 | 0 |", text)
        self.assertEqual(run(root, "--check")[0], 0)


class DegenerateTree(unittest.TestCase):
    def test_no_catalog_at_all_counts_every_row_zero(self):
        root = bare_tree()
        self.assertEqual(run(root)[0], 0)
        text = read(root)
        for name in A.ROWS:
            self.assertIn(f"| {name} |", text)
            self.assertIn("| 0 | 0 |" if name == A.SIMHOME else "| 0 | not built yet |", text)
        self.assertIn("| NVIDIA SimReady | CC-BY-4.0 | 0 |", text)
        self.assertEqual(run(root, "--check")[0], 0)

    def test_a_catalog_that_is_not_json_is_skipped(self):
        root = tempfile.mkdtemp()
        d = os.path.join(root, "assets", "library", "sample")
        os.makedirs(d)
        with open(os.path.join(d, "catalog.json"), "w") as f:
            f.write("{not json")
        with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
            f.write(HEAD + TAIL)
        self.assertEqual(run(root)[0], 0)
        self.assertIn("| Own work | MIT OR Apache-2.0 | 0 |", read(root))
        self.assertEqual(run(root, "--check")[0], 0)


class SectionPlacement(unittest.TestCase):
    def test_the_section_lands_before_the_next_heading(self):
        root = bare_tree("# Attribution\n\nrows\n\n" + TAIL)
        self.assertEqual(run(root, "--check")[0], 1)
        run(root)
        text = read(root)
        self.assertTrue(text.startswith("# Attribution\n\nrows\n\n" + A.HEADING))
        self.assertTrue(text.endswith("\n\n" + TAIL))
        self.assertLess(text.index(A.HEADING), text.index("## Showcase renders"))
        self.assertEqual(run(root, "--check")[0], 0)

    def test_a_heading_with_trailing_whitespace_is_still_found(self):
        root = bare_tree("# Attribution\n\n## Library catalogs\t\nold row\n\n## Showcase renders\nkeep me\n")
        self.assertEqual(run(root)[0], 0)
        text = read(root)
        self.assertNotIn("old row", text)
        self.assertNotIn("## Library catalogs\t\n", text)
        self.assertEqual(text.count(A.HEADING), 1)
        self.assertTrue(text.endswith("## Showcase renders\nkeep me\n"))
        self.assertEqual(run(root)[0], 0)
        self.assertEqual(read(root), text)

    def test_a_file_with_no_trailing_newline_is_rewritten_idempotently(self):
        root = bare_tree("# Attribution\n\nrows\n\n## Showcase renders\n\nkeep me")
        self.assertEqual(run(root)[0], 0)
        first = read(root)
        self.assertTrue(first.endswith("## Showcase renders\n\nkeep me"))
        self.assertIn(A.HEADING, first)
        self.assertEqual(run(root)[0], 0)
        self.assertEqual(read(root), first)
        self.assertEqual(run(root, "--check")[0], 0)


class CatalogFoldersAndRules(unittest.TestCase):
    """Every catalog below `assets/library` counts, and the `Own work` rule holds whatever the source says."""

    def test_catalogs_in_other_folders_are_all_counted(self):
        root = tempfile.mkdtemp()
        folders = {
            "sample": [item("a", "Dodecagon x")],
            "installed:other": [item("simready-chair", "NVIDIA SimReady", "CC-BY-4.0"),
                                item("own:c", "tools/library/own.py"),
                                item("own:d", "tools/library/own.py")],
        }
        for folder, items in folders.items():
            d = os.path.join(root, "assets", "library", folder)
            os.makedirs(d)
            with open(os.path.join(d, "catalog.json"), "w") as f:
                json.dump({"version": 1, "items": items}, f)
        with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
            f.write(HEAD + TAIL)
        self.assertEqual(run(root)[0], 0)
        text = read(root)
        self.assertIn("| Sweet Home 3D models | CC0-1.0 | 1 |", text)
        self.assertIn("| NVIDIA SimReady | CC-BY-4.0 | 1 |", text)
        self.assertIn("| Own work | CC0-1.0 | 2 |", text)
        self.assertEqual(run(root, "--check")[0], 0)

    def test_an_empty_or_keyless_catalog_counts_every_row_zero(self):
        root = tempfile.mkdtemp()
        d = os.path.join(root, "assets", "library", "sample")
        os.makedirs(d)
        path = os.path.join(d, "catalog.json")
        with open(path, "w") as f:
            f.write('{"version":1,"items":[]}')
        with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
            f.write(HEAD + TAIL)
        self.assertEqual(run(root)[0], 0)
        text = read(root)
        for name in A.ROWS:
            self.assertIn(f"| {name} |", text)
        self.assertIn("| Sweet Home 3D models | CC-BY-3.0 | 0 | not built yet |", text)
        with open(path, "w") as f:
            f.write('{"version":1}')
        self.assertEqual(run(root)[0], 0)
        self.assertIn("| Sweet Home 3D models | CC-BY-3.0 | 0 |", read(root))
        self.assertEqual(run(root, "--check")[0], 0)

    def test_an_mit_licence_makes_an_unknown_source_own_work(self):
        root = make_tree(GOOD + [item("z", "Hand Made Co", "MIT OR Apache-2.0")])
        self.assertEqual(run(root)[0], 0)
        rows = {r.split("|")[1].strip(): r for r in read(root).splitlines() if r.startswith("|")}
        self.assertIn("| Own work | CC0-1.0, MIT OR Apache-2.0 | 2 |", rows[A.OWN])
        self.assertEqual(run(root, "--check")[0], 0)


class PackageManifest(unittest.TestCase):
    def test_a_manifest_that_is_not_an_object_is_refused(self):
        root = make_tree(GOOD)
        pk = os.path.join(root, "packages.json")
        json.dump([1, 2], open(pk, "w"))
        code, out = run(root, "--packages", pk)
        self.assertEqual(code, 2)
        self.assertIn("not a JSON object", out)

    def test_a_missing_manifest_file_is_refused(self):
        root = make_tree(GOOD)
        self.assertEqual(run(root, "--packages", os.path.join(root, "nope.json"))[0], 2)

    def test_a_count_that_is_not_an_integer_reads_not_built_yet(self):
        root = make_tree(GOOD)
        pk = os.path.join(root, "packages.json")
        json.dump({A.MODELS: "40", A.OWN: True, A.POLYHAVEN: 3.0, A.OTHER: 9}, open(pk, "w"))
        self.assertEqual(run(root, "--packages", pk)[0], 0)
        rows = {r.split("|")[1].strip(): r for r in read(root).splitlines() if r.startswith("|")}
        self.assertEqual(rows[A.MODELS].split("|")[4].strip(), "not built yet")
        self.assertEqual(rows[A.OWN].split("|")[4].strip(), "not built yet")
        self.assertEqual(rows[A.POLYHAVEN].split("|")[4].strip(), "not built yet")
        self.assertNotIn("| Other |", read(root))


class SpliceWithoutAHeading(unittest.TestCase):
    """The insert rule must not leave the file moving when there is no heading after it."""

    def test_a_file_with_no_following_heading_is_rewritten_idempotently(self):
        root = bare_tree("# Attribution\n\nrows\n")
        self.assertEqual(run(root)[0], 0)
        first = read(root)
        self.assertTrue(first.startswith("# Attribution\n\nrows\n\n"), first)
        self.assertEqual(first.count(A.HEADING), 1)
        self.assertEqual(run(root)[0], 0)
        self.assertEqual(read(root), first)
        self.assertEqual(run(root, "--check")[0], 0)


class NonFiniteNumbers(unittest.TestCase):
    """``json`` reads NaN and Infinity, so a catalog can carry them."""

    CATALOG = (
        '{"version":1,"items":[{"id":"nan-licence","source":"Dodecagon x",'
        '"licence":NaN,"size":[Infinity,-Infinity,1e400]}]}'
    )

    def tree(self):
        root = tempfile.mkdtemp()
        d = os.path.join(root, "assets", "library", "sample")
        os.makedirs(d)
        with open(os.path.join(d, "catalog.json"), "w") as f:
            f.write(self.CATALOG)
        with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
            f.write(HEAD + TAIL)
        return root

    def test_the_table_counts_them_and_the_rewrite_is_stable(self):
        root = self.tree()
        self.assertEqual(run(root)[0], 0)
        first = read(root)
        rows = {r.split("|")[1].strip(): r for r in first.splitlines() if r.startswith("|")}
        self.assertEqual(rows[A.MODELS].split("|")[3].strip(), "1")
        self.assertEqual(run(root)[0], 0)
        self.assertEqual(read(root), first)

    def test_check_refuses_a_nan_licence_and_names_the_item(self):
        root = self.tree()
        run(root)
        code, out = run(root, "--check")
        self.assertEqual(code, 1, out)
        self.assertIn("nan-licence", out)
        self.assertIn("licence", out)


class CatalogThatIsNotAnObject(unittest.TestCase):
    def test_valid_json_that_is_not_an_object_counts_nothing(self):
        root = tempfile.mkdtemp()
        d = os.path.join(root, "assets", "library", "sample")
        os.makedirs(d)
        with open(os.path.join(d, "catalog.json"), "w") as f:
            f.write("[1, 2, 3]")
        with open(os.path.join(root, "ATTRIBUTION.md"), "w") as f:
            f.write(HEAD + TAIL)
        self.assertEqual(run(root)[0], 0)
        text = read(root)
        for name in A.ROWS:
            self.assertIn(f"| {name} |", text)
            self.assertIn("| 0 | not built yet |", text)
        self.assertNotIn("| Other |", text)
        self.assertEqual(run(root, "--check")[0], 0)


if __name__ == "__main__":
    unittest.main()

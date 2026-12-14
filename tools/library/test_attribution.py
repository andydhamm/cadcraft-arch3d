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


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""Tests for simready.py and simhome.py (Python 3, standard library only).

The converter is a fake: a small Python script that writes a fixed valid
.glb (a glTF 2.0 binary with an empty JSON chunk).
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SIMREADY = os.path.join(HERE, "simready.py")
SIMHOME = os.path.join(HERE, "simhome.py")

FAKE_CONVERTER = r'''
import json
import os
import struct
import sys


def main():
    src, dst = sys.argv[1], sys.argv[2]
    open(src, "rb").read()  # the converter only cares that src exists
    js = json.dumps({
        "asset": {"version": "2.0"},
        "scenes": [], "nodes": [], "buffers": [], "meshes": [],
        "materials": [], "images": [],
    }).encode("utf-8")
    chunk = struct.pack("<II", len(js), 0xFEFFFE) + js
    glb = b"glTF" + struct.pack("<II", 2, len(chunk)) + chunk
    with open(dst, "wb") as f:
        f.write(glb)
    log = os.environ.get("FAKE_CONVERTER_LOG")
    if log:
        with open(log, "a") as f:
            f.write(dst + "\n")


main()
'''


class Converter:
    """A fake converter script that writes a fixed valid .glb to {dst}."""

    def __init__(self, root):
        self.root = root
        self.path = os.path.join(root, "fake_converter.py")
        self.log = os.path.join(root, "converter.log")
        with open(self.path, "w", encoding="utf-8") as f:
            f.write(FAKE_CONVERTER)

    @property
    def cmd(self):
        return "%s %s {src} {dst}" % (sys.executable, self.path)

    @property
    def env(self):
        return dict(os.environ, FAKE_CONVERTER_LOG=self.log)

    def calls(self):
        if not os.path.isfile(self.log):
            return 0
        with open(self.log, "r", encoding="utf-8") as f:
            return len(f.read().splitlines())

    def failing(self):
        """A converter that always exits 1."""
        path = os.path.join(self.root, "failing_converter.py")
        with open(path, "w", encoding="utf-8") as f:
            f.write("import sys\nsys.exit(1)\n")
        return "%s %s {src} {dst}" % (sys.executable, path)


def run(script, *args, env=None):
    return subprocess.run(
        [sys.executable, script] + list(args),
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env,
    )


def write_json(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
    return path


class TestSimready(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="simready_test_")
        self.converter = Converter(self.root)

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def index_item(self, i, label, licence="CC-BY-4.0"):
        return {
            "id": "sr-%s-%d" % (label.lower(), i),
            "name": "name %d" % i,
            "usd": "model-%d.usd" % i,
            "labels": [label],
            "licence": licence,
        }

    def run_simready(self, index, converter=None, out=None, limit=None):
        index_path = write_json(
            os.path.join(self.root, "index.json"), index)
        assets = os.path.join(self.root, "assets")
        os.makedirs(assets, exist_ok=True)
        for item in index:
            with open(os.path.join(assets, item["usd"]), "w") as f:
                f.write("usd")
        out = out or os.path.join(self.root, "out")
        args = [
            "--index", index_path,
            "--assets", assets,
            "--out", out,
            "--converter", converter or self.converter.cmd,
        ]
        if limit is not None:
            args += ["--limit", str(limit)]
        return run(SIMREADY, *args, env=self.converter.env)

    def test_label_filter(self):
        index = [
            self.index_item(1, "Sink"),
            self.index_item(2, "Chair"),
            self.index_item(3, "Lamp"),
            self.index_item(4, "Outlet"),
            self.index_item(5, "Blinds"),
            self.index_item(6, "Cloud"),
            self.index_item(7, "Refrigerator"),
        ]
        proc = self.run_simready(index)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        kept = [i["id"] for i in report["kept"]]
        self.assertEqual(kept, [
            "simready-sr-sink-1",
            "simready-sr-chair-2",
            "simready-sr-lamp-3",
            "simready-sr-outlet-4",
            "simready-sr-blinds-5",
            "simready-sr-refrigerator-7",
        ])
        skipped = {i["id"]: i["reason"] for i in report["skipped"]}
        self.assertEqual(skipped, {"sr-cloud-6": "no home label"})
        self.assertEqual(report["failed"], [])
        self.assertEqual(self.converter.calls(), 6)
        # the kept assets were converted
        for i in report["kept"]:
            self.assertTrue(
                os.path.isfile(os.path.join(self.root, "out", i["file"])))
        # the catalog
        with open(os.path.join(self.root, "out", "catalog.json"), encoding="utf-8") as f:
            catalog = json.load(f)
        self.assertEqual(catalog["name"], "NVIDIA SimReady")
        self.assertEqual(catalog["licence"], "CC-BY-4.0")
        self.assertEqual(catalog["source"], os.path.join(self.root, "index.json"))
        self.assertEqual([i["id"] for i in catalog["items"]], kept)
        for item in catalog["items"]:
            self.assertEqual(item["author"], "NVIDIA")
            self.assertEqual(item["attribution"], "CC-BY-4.0")
            self.assertEqual(item["file"], item["id"][len("simready-"):] + ".glb")

    def test_failing_converter(self):
        index = [self.index_item(1, "Sink"), self.index_item(2, "Chair")]
        proc = self.run_simready(index, converter=self.converter.failing())
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["kept"], [])
        self.assertEqual(len(report["failed"]), 2)
        self.assertTrue(all("exited 1" in i["reason"] for i in report["failed"]))
        self.assertEqual(report["skipped"], [])
        with open(os.path.join(self.root, "out", "catalog.json"), encoding="utf-8") as f:
            catalog = json.load(f)
        self.assertEqual(catalog["items"], [])

    def test_limit(self):
        index = [self.index_item(i, "Chair") for i in (1, 2, 3)]
        proc = self.run_simready(index, limit=2)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual([i["id"] for i in report["kept"]],
                         ["simready-sr-chair-1", "simready-sr-chair-2"])
        self.assertEqual(self.converter.calls(), 2)

    def test_missing_source(self):
        index = [self.index_item(1, "Sink")]
        assets = os.path.join(self.root, "assets")
        os.makedirs(assets, exist_ok=True)
        index_path = write_json(os.path.join(self.root, "index.json"), index)
        proc = run(SIMREADY,
                   "--index", index_path, "--assets", assets,
                   "--out", os.path.join(self.root, "out"),
                   "--converter", self.converter.cmd, env=self.converter.env)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["kept"], [])
        self.assertEqual([i["reason"] for i in report["skipped"]],
                         ["missing source file"])

    def test_bad_index(self):
        index_path = write_json(os.path.join(self.root, "index.json"), {"a": 1})
        proc = run(SIMREADY, "--index", index_path,
                   "--assets", self.root, "--out", self.root,
                   "--converter", self.converter.cmd, env=self.converter.env)
        self.assertEqual(proc.returncode, 2)


class TestSimhome(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="simhome_test_")
        self.converter = Converter(self.root)
        self.src = os.path.join(self.root, "simhome")
        os.makedirs(self.src)
        # a SimHome-like tree
        os.makedirs(os.path.join(self.src, "furniture", "chair"))
        with open(os.path.join(self.src, "furniture", "chair", "chair-dining-2.scm"), "w") as f:
            f.write("a")
        os.makedirs(os.path.join(self.src, "appliances", "refrigerator"))
        with open(os.path.join(self.src, "appliances", "refrigerator", "fridge.scm"), "w") as f:
            f.write("b")
        os.makedirs(os.path.join(self.src, "lighting", "lamp"))
        with open(os.path.join(self.src, "lighting", "lamp", "pendant.scm"), "w") as f:
            f.write("c")
        os.makedirs(os.path.join(self.src, "other", "stuff"))
        with open(os.path.join(self.src, "other", "stuff", "mystery.scm"), "w") as f:
            f.write("d")

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def run_simhome(self, out=None):
        out = out or os.path.join(self.root, "out")
        return run(SIMHOME, "--from", self.src, "--out", out,
                   "--converter", self.converter.cmd, env=self.converter.env)

    def test_convert_and_dedupe(self):
        proc = self.run_simhome()
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["summary"]["converted"], 3)
        self.assertEqual(report["summary"]["failed"], 0)
        self.assertEqual([i["reason"] for i in report["skipped"]], ["no home label"])
        self.assertEqual(self.converter.calls(), 3)
        for path in (
            "Furniture/chair/chair-dining-2.glb",
            "Appliances/refrigerator/fridge.glb",
            "Lighting and electrical/lamp/pendant.glb",
        ):
            self.assertTrue(
                os.path.isfile(os.path.join(self.root, "out", path)), path)
        # no catalog.json, no licence file
        self.assertFalse(os.path.isfile(os.path.join(self.root, "out", "catalog.json")))
        self.assertFalse(os.path.exists(os.path.join(self.root, "out", "licences")))
        # the rerun is incremental: nothing is converted again
        proc = self.run_simhome()
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["summary"]["converted"], 0)
        self.assertEqual([i["reason"] for i in report["skipped"]],
                         ["already converted"] * 3 + ["no home label"])
        self.assertEqual(self.converter.calls(), 3)
        # the same content under another path is deduped by the SHA-256
        os.makedirs(os.path.join(self.src, "furniture", "sofa"))
        with open(os.path.join(self.src, "furniture", "sofa", "copy.scm"), "w") as f:
            f.write("b")
        proc = self.run_simhome()
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertEqual(report["summary"]["converted"], 0)
        self.assertEqual(self.converter.calls(), 3)

    def test_refuses_inside_git_worktree(self):
        out = os.path.join(HERE, "_simhome_reject_out")
        try:
            proc = run(SIMHOME, "--from", self.src, "--out", out,
                       "--converter", self.converter.cmd, env=self.converter.env)
        finally:
            shutil.rmtree(out, ignore_errors=True)
        self.assertEqual(proc.returncode, 1)
        self.assertIn("SimHome is never committed", proc.stderr)
        self.assertFalse(os.path.exists(out))


if __name__ == "__main__":
    unittest.main(verbosity=2)

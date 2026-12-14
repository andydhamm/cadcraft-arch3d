#!/usr/bin/env python3
"""Count each library catalog source into ATTRIBUTION.md and check what the repository holds.

    tools/library/attribution.py [--check] [--packages MANIFEST.json] [--root DIR]

Reads every ``assets/library/**/catalog.json``, assigns each item to one source and renders the
``## Library catalogs`` section of ATTRIBUTION.md. Without ``--check`` the section is rewritten in
place and the rest of the file is left byte-identical. With ``--check`` nothing is written; the
exit status is 1, with a diff or a list of problems, when

* the section in the file is not what would be written,
* a committed item has a licence outside ``REPOSITORY``,
* an item's JSON or a path from ``git ls-files assets crates`` names the SimHome catalog, or
* an item belongs to no known source.

``MANIFEST.json`` is ``{"Source name": count}``, written by the operator after building packages.
Standard library only.
"""

import argparse
import difflib
import json
import os
import re
import subprocess
import sys

try:  # the shared list, when the licences tool exists
    from licences import REPOSITORY  # type: ignore
except ImportError:
    REPOSITORY = {"CC0-1.0", "CC-BY-3.0", "CC-BY-3.0-US", "CC-BY-4.0", "MIT", "Apache-2.0", "MIT OR Apache-2.0"}

HEADING = "## Library catalogs"

MODELS = "Sweet Home 3D models"
TEXTURES = "Sweet Home 3D textures"
SIMREADY = "NVIDIA SimReady"
SIMHOME = "sunvage SimHome"
POLYHAVEN = "Poly Haven"
OWN = "Own work"
OTHER = "Other"

#: Table rows in order.
ROWS = [MODELS, TEXTURES, SIMREADY, SIMHOME, POLYHAVEN, OWN]

#: The licence shown when a source has no committed item.
KNOWN_LICENCE = {
    MODELS: "CC-BY-3.0",
    TEXTURES: "CC-BY-4.0",
    SIMREADY: "CC-BY-4.0",
    SIMHOME: "non-commercial research only",
    POLYHAVEN: "CC0-1.0",
    OWN: "MIT OR Apache-2.0",
}

NOTES = {
    MODELS: "converted to glTF binary by `tools/library/curate.py`",
    TEXTURES: "texture images copied unmodified",
    SIMREADY: "fetched on demand, not committed",
    SIMHOME: "never redistributed: a local catalog on the operator's storage only",
    POLYHAVEN: "HDR images, unmodified",
    OWN: "made for the sample set by `tools/library/own.py`",
}

INTRO = (
    "Counts of the library catalog items, by source, in the repository and in the built packages. "
    "Regenerate with `tools/library/attribution.py`; `--check` fails when this section is stale or "
    "the repository holds an item it may not. The per-file rows are in the library sample set above."
)

_SH3D = ("sweethome3d", "sweet home 3d", "dodecagon", "3dmodels-", "scopia", "katorlegaz", "blendswap")


def source_of(item):
    """The table source of one catalog item, or ``Other``."""
    ident = str(item.get("id") or "")
    src = str(item.get("source") or "").lower()
    lic = str(item.get("licence") or "")
    if item.get("symbolType") == "material" and (any(k in src for k in _SH3D) or "texture" in src):
        return TEXTURES
    if any(k in src for k in _SH3D):
        return MODELS
    if ident.startswith("simready-") or "simready" in src:
        return SIMREADY
    if "polyhaven" in src or "polyhaven" in ident.lower():
        return POLYHAVEN
    if ident.startswith("own:") or lic == "MIT OR Apache-2.0" or "tools/library/own.py" in src:
        return OWN
    return OTHER


def load_items(root):
    """Every committed catalog item as ``(catalog path, item)``, in path order."""
    out = []
    base = os.path.join(root, "assets", "library")
    for dirpath, dirnames, filenames in os.walk(base):
        dirnames.sort()
        if "catalog.json" in filenames:
            path = os.path.join(dirpath, "catalog.json")
            try:
                with open(path, encoding="utf-8") as f:
                    data = json.load(f)
            except (OSError, ValueError):
                continue
            items = data.get("items") if isinstance(data, dict) else None
            for item in items if isinstance(items, list) else []:
                if isinstance(item, dict):
                    out.append((path, item))
    return out


def render(items, packages=None):
    """The ``## Library catalogs`` section, ending in a newline after the last row."""
    by = {name: [] for name in ROWS}
    for _, item in items:
        by.setdefault(source_of(item), []).append(item)
    lines = [HEADING, "", INTRO, "", "| Source | Licence | In the repository | In the packages | Notes |", "|---|---|---|---|---|"]
    for name in ROWS:
        got = by.get(name, [])
        if name == SIMHOME:
            count, pack = "0", "0"
        else:
            count = str(len(got))
            n = (packages or {}).get(name)
            pack = str(n) if isinstance(n, int) and not isinstance(n, bool) else "not built yet"
        lics = sorted({str(i.get("licence") or "") for i in got} - {""})
        lic = ", ".join(lics) if lics and name != SIMHOME else KNOWN_LICENCE[name]
        lines.append(f"| {name} | {lic} | {count} | {pack} | {NOTES[name]} |")
    return "\n".join(lines) + "\n"


def splice(text, section):
    """``text`` with the library catalogs section replaced, or inserted when absent."""
    m = re.search(r"^## Library catalogs[ \t]*$", text, re.M)
    if m:
        nxt = re.compile(r"^## ", re.M).search(text, m.end())
        end = nxt.start() if nxt else len(text)
        tail = "\n" if nxt else ""
        return text[: m.start()] + section + tail + text[end:]
    end_marker = text.rfind("<!-- library-sample:end -->")
    lib = re.search(r"^## Library sample set[ \t]*$", text, re.M)
    after = end_marker if end_marker >= 0 else (lib.end() if lib else 0)
    nxt = re.compile(r"^## ", re.M).search(text, after)
    if nxt:
        return text[: nxt.start()] + section + "\n" + text[nxt.start():]
    if text and not text.endswith("\n"):
        text += "\n"
    if text and not text.endswith("\n\n"):
        text += "\n"
    return text + section


def tracked_paths(root):
    """Paths under ``assets`` and ``crates``: ``git ls-files``, else a directory walk."""
    try:
        out = subprocess.run(
            ["git", "ls-files", "assets", "crates"], cwd=root, capture_output=True, text=True, check=True
        ).stdout
        return [p for p in out.splitlines() if p]
    except (OSError, subprocess.CalledProcessError):
        found = []
        for top in ("assets", "crates"):
            for dirpath, _, files in os.walk(os.path.join(root, top)):
                for fn in files:
                    found.append(os.path.relpath(os.path.join(dirpath, fn), root))
        return sorted(found)


def problems(root, items):
    """Reasons the repository holds something it may not."""
    out = []
    for path, item in items:
        label = f"{os.path.relpath(path, root)}: {item.get('id')!r}"
        if source_of(item) == OTHER:
            out.append(f"{label} belongs to no known source")
        lic = item.get("licence")
        # A non-string licence (a list, an object, null) is not in the set and would raise on `in`.
        if not isinstance(lic, str) or lic not in REPOSITORY:
            out.append(f"{label} has licence {lic!r}, not allowed in the repository")
        blob = json.dumps(item).lower()
        if "simhome" in blob or "sunvage" in blob:
            out.append(f"{label} names the SimHome catalog, which is never redistributed")
    for p in tracked_paths(root):
        low = p.lower()
        if "simhome" in low or "sunvage" in low:
            out.append(f"path {p} names the SimHome catalog, which is never redistributed")
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--check", action="store_true", help="exit 1 when ATTRIBUTION.md is stale or the repository holds what it may not")
    ap.add_argument("--packages", help="JSON {source: n} of the built packages")
    ap.add_argument("--root", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
    args = ap.parse_args(argv)
    root = os.path.abspath(args.root)
    packages = None
    if args.packages:
        try:
            with open(args.packages, encoding="utf-8") as f:
                packages = json.load(f)
        except (OSError, ValueError) as e:
            print(f"cannot read {args.packages}: {e}", file=sys.stderr)
            return 2
        if not isinstance(packages, dict):
            print(f"{args.packages} is not a JSON object", file=sys.stderr)
            return 2
    items = load_items(root)
    section = render(items, packages)
    path = os.path.join(root, "ATTRIBUTION.md")
    try:
        with open(path, encoding="utf-8", newline="") as f:
            text = f.read()
    except OSError as e:
        print(f"cannot read {path}: {e}", file=sys.stderr)
        return 2
    want = splice(text, section)
    if args.check:
        bad = False
        if want != text:
            bad = True
            sys.stdout.writelines(difflib.unified_diff(text.splitlines(True), want.splitlines(True), "ATTRIBUTION.md", "ATTRIBUTION.md (expected)"))
        for p in problems(root, items):
            bad = True
            print(p)
        return 1 if bad else 0
    if want != text:
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(want)
    return 0


if __name__ == "__main__":
    sys.exit(main())

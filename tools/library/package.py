"""Split a converted library catalog into installable packages by licence.

Usage:
    python3 tools/library/package.py --from DIR --name NAME --out OUT [--version V]

``DIR`` holds a converted catalog: a ``catalog.json`` with an optional top-level
``name``, ``version``, ``source``, ``licence`` and an ``items`` list, plus the files
the items reference. Each item's licence and source are resolved from the item
itself or, failing that, from the top level.

For every licence family that has items, the tool writes ``OUT/NAME-<family>/``
with a ``catalog.json`` (top-level name ``NAME <family>`` and the items, each with
its resolved licence and source written on it), the item ``file`` (and ``normalMap``
when named) and a ``LICENCES.md`` table, plus ``OUT/NAME-<family>.zip`` of that
folder with fixed timestamps and sorted names so two runs are byte-identical.
Items whose licence is missing or not redistributable, or whose ``file`` is absolute
or leaves ``DIR``, go to ``OUT/refused.json`` and into no package.
``OUT/ATTRIBUTION-rows.md`` carries one table row per item in the catalog.
Exit status is 0 on success and 1 with a message for a bad ``DIR``.

    python3 tools/library/package.py --entry PACKAGE.zip --address URL [--release TEXT]

prints the entry of a finished package for the list a drawing keeps of its catalogs: name, address,
size, SHA-256 and licences, as JSON. It is what the commands ``library.pack`` and (with ``path``)
``library.install`` take. ``URL`` is where the zip will be downloaded, ``TEXT`` the version people
are shown.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import zipfile
from pathlib import Path

import licences

#: Keys of an item that are copied into the package folder.
_FILE_KEYS = ("file", "normalMap")
# The files of a scanned material, inside the item's ``maps``.
_MAP_KEYS = ("normalMap", "roughnessMap", "metalnessMap", "occlusionMap", "heightMap")


def file_keys(item):
    """Every place of an item that may name a file: the dict and its key."""
    maps = item.get("maps")
    maps = maps if isinstance(maps, dict) else {}
    return [(item, key) for key in _FILE_KEYS] + [(maps, key) for key in _MAP_KEYS]


def parse_args(argv=None):
    """Parse the command-line arguments."""
    parser = argparse.ArgumentParser(
        description="Split a converted library catalog into installable packages by licence."
    )
    parser.add_argument("--from", dest="src", help="directory holding catalog.json")
    parser.add_argument("--name", help="package name")
    parser.add_argument("--out", help="output directory")
    parser.add_argument("--version", default=None, help="package version (else the catalog's)")
    parser.add_argument("--entry", metavar="PACKAGE.zip", help="print the list entry of a finished package")
    parser.add_argument("--address", help="with --entry: the https address of the zip")
    parser.add_argument("--release", default="", help="with --entry: the version people are shown")
    args = parser.parse_args(argv)
    needed = ("address",) if args.entry else ("src", "name", "out")
    missing = [n for n in needed if getattr(args, n) is None]
    if missing:
        names = ", ".join("--from" if n == "src" else f"--{n}" for n in missing)
        parser.error(f"the following arguments are required: {names}")
    return args


def installed_name(name):
    """The name a catalog called ``name`` is installed under, as the program makes it."""
    return re.sub(r"[^A-Za-z0-9._-]", "-", name).lstrip(".")


def entry(package, address, release=""):
    """The entry of the finished zip ``package`` in a drawing's list of catalogs.

    Raises :class:`ValueError` when the zip has no usable catalog or ``address`` is not https.
    """
    package = Path(package)
    if not re.fullmatch(r"https://[A-Za-z0-9.-]+/[!-~]*", address):
        raise ValueError("the address must be a plain https address")
    try:
        with zipfile.ZipFile(package) as zf:
            catalog = json.loads(zf.read("catalog.json"))
    except (OSError, KeyError, ValueError, zipfile.BadZipFile) as e:
        raise ValueError(f"cannot read the catalog in {package}: {e}")
    name = installed_name(catalog.get("name") or "")
    if not name or len(name) > 64:
        raise ValueError("the catalog needs a name of at most 64 characters")
    if catalog.get("version", 1) != 1:
        raise ValueError("catalog.json must have \"version\": 1, the version of its format; give the package's own with --release")
    top = catalog.get("licence")
    found = sorted({item.get("licence") or top or "" for item in catalog.get("items", []) if isinstance(item, dict)} - {""})
    digest = hashlib.sha256()
    with open(package, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    out = {"name": name, "version": release, "address": address, "bytes": package.stat().st_size,
           "sha256": digest.hexdigest(), "license": ", ".join(found)}
    return {k: v for k, v in out.items() if v != ""}


def load_catalog(src):
    """Load and validate the catalog in ``src``.

    Returns the catalog dict. Raises :class:`ValueError` if ``DIR`` is bad.
    """
    if not src.is_dir():
        raise ValueError(f"{src} is not a directory")
    catalog_file = src / "catalog.json"
    if not catalog_file.is_file():
        raise ValueError(f"missing {catalog_file}")
    try:
        data = json.loads(catalog_file.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as e:
        raise ValueError(f"cannot read {catalog_file}: {e}")
    if not isinstance(data, dict):
        raise ValueError("catalog.json must be a JSON object")
    items = data.get("items", [])
    if not isinstance(items, list):
        raise ValueError("catalog.json 'items' must be a list")
    return data


def check_file(src, item, key):
    """Validate ``item[key]`` as a file inside ``src``.

    Returns ``(resolved path, None)`` when valid or ``(None, reason)`` when the
    path is absolute, leaves ``DIR`` or is missing.
    """
    value = item.get(key)
    if value is None:
        return None, None
    if not isinstance(value, str) or not value:
        return None, f"{key} is not a relative path"
    if os.path.isabs(value):
        return None, f"{key} is an absolute path"
    src_real = src.resolve()
    path = (src / value).resolve()
    try:
        path.relative_to(src_real)
    except ValueError:
        return None, f"{key} leaves the catalog directory"
    if not path.is_file():
        return None, f"{key} is missing"
    return path, None


def _md_table(header, rows):
    """Render a markdown table with the given header and rows."""
    lines = [
        "| " + " | ".join(header) + " |",
        "| " + " | ".join("---" for _ in header) + " |",
    ]
    for row in rows:
        lines.append("| " + " | ".join(str(cell) for cell in row) + " |")
    return "\n".join(lines) + "\n"


def write_zip(folder, zip_path):
    """Write ``folder`` to ``zip_path`` with fixed timestamps and sorted names.

    The output is byte-identical across runs: every entry uses a fixed date and
    external attribute and files are added in sorted order.
    """
    files = sorted(p for p in folder.rglob("*") if p.is_file())
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as zf:
        for path in files:
            rel = path.relative_to(folder)
            info = zipfile.ZipInfo(str(rel), date_time=(1980, 1, 1, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            zf.writestr(info, path.read_bytes())


def run(src, name, out, version):
    """Split the catalog in ``src`` into packages under ``out``.

    Raises :class:`ValueError` if the catalog or output location is invalid.
    """
    src = Path(src)
    out = Path(out)
    if out.exists() and not out.is_dir():
        raise ValueError(f"{out} exists and is not a directory")
    catalog = load_catalog(src)

    items = catalog.get("items", [])
    top_licence = catalog.get("licence")
    top_source = catalog.get("source")

    by_family = {}
    refused = []
    attribution = []

    for item in items:
        if not isinstance(item, dict):
            refused.append({"id": "", "licence": None, "reason": "item is not an object"})
            attribution.append({"name": "", "author": "", "source": top_source or "", "licence": "", "url": ""})
            continue
        item_id = item.get("id", "")
        licence = item.get("licence") if item.get("licence") is not None else top_licence
        source = item.get("source") if item.get("source") is not None else top_source
        attribution.append(
            {
                "name": item.get("name") or item_id,
                "author": item.get("author", ""),
                "source": source or "",
                "licence": licence or "",
                "url": licences.text_url(licence) or "",
            }
        )
        family = licences.family(licence)
        if family is None:
            reason = "missing licence" if licence is None else f"licence not redistributable: {licence}"
            refused.append({"id": item_id, "licence": licence, "reason": reason})
            continue
        for holder, key in file_keys(item):
            _, reason = check_file(src, holder, key)
            if reason is not None:
                refused.append({"id": item_id, "licence": licence, "reason": reason})
                break
        else:
            by_family.setdefault(family, []).append({**item, "licence": licence, "source": source})

    out.mkdir(parents=True, exist_ok=True)

    for family in sorted(by_family):
        pkg_dir = out / f"{name}-{family}"
        pkg_dir.mkdir(parents=True, exist_ok=True)
        pkg_items = by_family[family]
        catalog_out = {"name": f"{name} {family}", "items": pkg_items}
        version = version if version is not None else catalog.get("version")
        if version is not None:
            catalog_out["version"] = version
        (pkg_dir / "catalog.json").write_text(
            json.dumps(catalog_out, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
        for item in pkg_items:
            for holder, key in file_keys(item):
                path = holder.get(key)
                if path is None:
                    continue
                src_path = (src / path).resolve()
                dest = pkg_dir / path
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(src_path, dest)
        rows = [
            [
                item.get("name") or item.get("id", ""),
                item.get("author", ""),
                item.get("source", ""),
                item.get("licence", ""),
                licences.text_url(item.get("licence")) or "",
            ]
            for item in pkg_items
        ]
        (pkg_dir / "LICENCES.md").write_text(
            _md_table(["item", "author", "source", "licence", "link"], rows), encoding="utf-8"
        )
        write_zip(pkg_dir, out / f"{name}-{family}.zip")

    (out / "refused.json").write_text(
        json.dumps(refused, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    rows = [
        [a["name"], a["author"], a["source"], a["licence"], a["url"]] for a in attribution
    ]
    (out / "ATTRIBUTION-rows.md").write_text(
        _md_table(["item", "author", "source", "licence", "url"], rows), encoding="utf-8"
    )


def main(argv=None):
    """Run the tool, returning the process exit code."""
    args = parse_args(argv)
    try:
        if args.entry:
            print(json.dumps(entry(args.entry, args.address, args.release), indent=2))
            return 0
        run(Path(args.src), args.name, Path(args.out), args.version)
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())

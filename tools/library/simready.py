#!/usr/bin/env python3
"""Convert the NVIDIA SimReady catalog into CADCraft library items.

This tool does not parse USD. Each kept asset is handed to an external
converter (a Blender batch script or usd2gltf, for example) through the
``--converter`` command, which must contain the placeholders ``{src}`` and
``{dst}``.

Usage:
    simready.py --index INDEX.json --assets DIR --out OUT --converter CMD [--limit N]

INDEX.json is a list of ``{"id", "name", "usd", "labels", "licence"}``
records exported from the SimReady catalog; ``usd`` is a path under ``DIR``.

An asset is kept when one of its labels (lower-cased) is in the HOME table
below; the kept assets are converted to ``OUT/<slug>.glb`` and listed in
``OUT/catalog.json``. A failed conversion skips the item and the run goes on.
"""

import argparse
import json
import os
import shlex
import subprocess
import sys

# label -> (category, symbolType, placement)
HOME = {
    "faucet": ("Appliances and plumbing fixtures", None, None),
    "sink": ("Appliances and plumbing fixtures", None, None),
    "toilet": ("Appliances and plumbing fixtures", None, None),
    "bathtub": ("Appliances and plumbing fixtures", None, None),
    "shower": ("Appliances and plumbing fixtures", None, None),
    "socket": ("Lighting and electrical", "device", "wall"),
    "outlet": ("Lighting and electrical", "device", "wall"),
    "switch": ("Lighting and electrical", "device", "wall"),
    "lamp": ("Lighting and electrical", "light", None),
    "light": ("Lighting and electrical", "light", None),
    "refrigerator": ("Appliances", None, None),
    "oven": ("Appliances", None, None),
    "microwave": ("Appliances", None, None),
    "washer": ("Appliances", None, None),
    "dryer": ("Appliances", None, None),
    "dishwasher": ("Appliances", None, None),
    "blinds": ("Furniture", "décor", "wall"),
    "curtain": ("Furniture", "décor", "wall"),
    "chair": ("Furniture", None, None),
    "sofa": ("Furniture", None, None),
    "bed": ("Furniture", None, None),
    "table": ("Furniture", None, None),
    "desk": ("Furniture", None, None),
    "cabinet": ("Furniture", None, None),
    "shelf": ("Furniture", None, None),
}


def slugify(text):
    """A file-name slug: lower-cased, non-alphanumeric runs (except ``-``) become one ``_``."""
    out = []
    for ch in text.lower():
        if ch.isalnum() or ch == "-":
            out.append(ch)
        elif out and out[-1] != "_":
            out.append("_")
    while out and out[-1] == "_":
        out.pop()
    return "".join(out)


def home_entry(labels):
    """The first matching HOME entry, as ``(label, (category, symbolType, placement))``."""
    for label in labels:
        entry = HOME.get(str(label).strip().lower())
        if entry is not None:
            return label, entry
    return None


def convert(converter, src, dst):
    """Run the converter for ``src`` -> ``dst``.

    Returns ``None`` on success, or an error message when the conversion fails.
    """
    args = []
    for token in shlex.split(converter):
        args.append(token.replace("{src}", str(src)).replace("{dst}", str(dst)))
    try:
        proc = subprocess.run(
            args, stdout=subprocess.PIPE, stderr=subprocess.PIPE
        )
    except OSError as exc:
        return "converter not found: %s" % exc
    if proc.returncode != 0:
        err = proc.stderr.decode("utf-8", "replace").strip()
        return "converter exited %d: %s" % (proc.returncode, err[:200])
    if not os.path.isfile(dst):
        return "converter wrote no file"
    return None


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Convert the NVIDIA SimReady catalog into library items."
    )
    parser.add_argument("--index", required=True,
                        help="INDEX.json: a list of {id, name, usd, labels, licence}")
    parser.add_argument("--assets", required=True,
                        help="directory the usd paths are relative to")
    parser.add_argument("--out", required=True,
                        help="output directory (gets the .glb files and catalog.json)")
    parser.add_argument("--converter", required=True,
                        help="converter command with {src} and {dst} placeholders")
    parser.add_argument("--limit", type=int, default=None,
                        help="convert at most N assets")
    args = parser.parse_args(argv)

    try:
        with open(args.index, "r", encoding="utf-8") as f:
            index = json.load(f)
    except (OSError, ValueError) as exc:
        print("simready: cannot read index: %s" % exc, file=sys.stderr)
        return 2
    if not isinstance(index, list):
        print("simready: index must be a list of items", file=sys.stderr)
        return 2

    os.makedirs(args.out, exist_ok=True)
    kept, skipped, failed = [], [], []

    for i, item in enumerate(index):
        if args.limit is not None and i >= args.limit:
            break
        if not isinstance(item, dict):
            skipped.append({"id": None, "reason": "not an object"})
            continue
        item_id = item.get("id")
        name = item.get("name")
        usd = item.get("usd")
        labels = item.get("labels") or []
        licence = item.get("licence")

        entry = home_entry(labels)
        if entry is None:
            skipped.append({
                "id": item_id, "name": name,
                "reason": "no home label", "labels": labels,
            })
            continue
        label, (category, symbol_type, placement) = entry

        slug = slugify(item_id or name or usd or "")
        if not slug:
            skipped.append({"id": item_id, "name": name, "reason": "no slug"})
            continue
        src = os.path.join(args.assets, usd) if usd else ""
        dst = os.path.join(args.out, slug + ".glb")
        if not os.path.isfile(src):
            skipped.append({
                "id": item_id, "name": name,
                "reason": "missing source file", "usd": usd,
            })
            continue
        err = convert(args.converter, src, dst)
        if err is not None:
            failed.append({"id": item_id, "name": name, "reason": err})
            continue
        kept.append({
            "id": "simready-" + slug,
            "name": name,
            "author": "NVIDIA",
            "attribution": licence,
            "file": slug + ".glb",
            "category": category,
            "symbolType": symbol_type,
            "placement": placement,
            "licence": licence,
        })

    catalog = {
        "name": "NVIDIA SimReady",
        "licence": "CC-BY-4.0",
        "source": args.index,
        "items": kept,
    }
    with open(os.path.join(args.out, "catalog.json"), "w", encoding="utf-8") as f:
        json.dump(catalog, f, indent=2, ensure_ascii=False)
        f.write("\n")

    report = {
        "kept": kept,
        "skipped": skipped,
        "failed": failed,
        "summary": {
            "kept": len(kept),
            "skipped": len(skipped),
            "failed": len(failed),
        },
    }
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

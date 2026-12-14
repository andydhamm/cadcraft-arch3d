#!/usr/bin/env python3
"""Convert a SimHome catalog copy into CADCraft library items.

This tool does not parse the model files. Each distinct model (distinct by
the SHA-256 of the source file) is handed once to an external converter
(``--converter``, with ``{src}`` and ``{dst}`` placeholders). The output is
for ``library.local {path: OUT, licence: 'research only',
noRedistribution: true, dedupe: true}``: no catalog.json and no licence file
are written.

Usage:
    simhome.py --from DIR --out OUT --converter CMD

SimHome is never committed: the tool refuses to write inside a git work tree.
"""

import argparse
import hashlib
import json
import os
import shlex
import subprocess
import sys

# label -> (category, symbolType, placement) — the same table as simready.py.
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

# SimHome model files.
MODEL_SUFFIX = ".scm"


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


def in_git_worktree(path):
    """Whether ``path`` is inside a git work tree (a ``.git`` on an ancestor)."""
    cur = os.path.abspath(path)
    while True:
        if os.path.exists(os.path.join(cur, ".git")):
            return True
        parent = os.path.dirname(cur)
        if parent == cur:
            return False
        cur = parent


def find_models(root):
    """All model files under ``root``, sorted for deterministic runs."""
    models = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames.sort()
        for filename in sorted(filenames):
            if filename.lower().endswith(MODEL_SUFFIX):
                models.append(os.path.join(dirpath, filename))
    return sorted(models)


def sha256_of(path):
    """The SHA-256 hex digest of the file's bytes."""
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def classify(path):
    """The HOME entry for a model, from its folder names and file name.

    The innermost folder wins, then the file name (whole stem, then its
    ``-``/``_``/space-separated parts); returns ``(label, (category, symbolType,
    placement))`` or ``None``.
    """
    base = os.path.basename(path)
    stem = os.path.splitext(base)[0]
    candidates = [os.path.basename(p) for p in os.path.normpath(path).split(os.sep)]
    candidates = [p for p in candidates if p and p != "." and p != ".."]
    # innermost folder first
    candidates = list(reversed(candidates))
    candidates.append(stem)
    candidates.extend(stem.replace("-", " ").replace("_", " ").split())
    for cand in candidates:
        entry = HOME.get(cand.lower())
        if entry is not None:
            return cand, entry
    return None


def convert(converter, src, dst):
    """Run the converter for ``src`` -> ``dst``; ``None`` on success, else an error."""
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


def load_seen(out_dir):
    """The ``seen.json`` map (sha256 -> record), empty when absent or unreadable."""
    path = os.path.join(out_dir, "seen.json")
    if not os.path.isfile(path):
        return {}
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, dict):
            return data
    except ValueError:
        pass
    return {}


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Convert a SimHome catalog copy into library items."
    )
    parser.add_argument("--from", dest="src_dir", required=True,
                        help="the SimHome catalog copy to walk")
    parser.add_argument("--out", required=True,
                        help="output directory (the converted .glb files and seen.json)")
    parser.add_argument("--converter", required=True,
                        help="converter command with {src} and {dst} placeholders")
    args = parser.parse_args(argv)

    out_dir = os.path.abspath(args.out)
    if in_git_worktree(out_dir):
        print(
            "simhome: SimHome is never committed; refusing to write inside a git work tree",
            file=sys.stderr,
        )
        return 1

    models = find_models(args.src_dir)
    seen = load_seen(out_dir)
    converted, skipped, failed = [], [], []

    for src in models:
        try:
            sha = sha256_of(src)
        except OSError as exc:
            skipped.append({"source": src, "reason": "cannot read: %s" % exc})
            continue
        if sha in seen:
            skipped.append({"source": src, "sha256": sha, "reason": "already converted"})
            continue
        cls = classify(src)
        if cls is None:
            skipped.append({"source": src, "sha256": sha, "reason": "no home label"})
            continue
        label, (category, symbol_type, placement) = cls
        stem = os.path.splitext(os.path.basename(src))[0]
        slug = slugify(stem)
        if not slug:
            skipped.append({"source": src, "sha256": sha, "reason": "no slug"})
            continue
        dst = os.path.join(out_dir, category, label, slug + ".glb")
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        err = convert(args.converter, src, dst)
        if err is not None:
            failed.append({"source": src, "sha256": sha, "reason": err})
            continue
        seen[sha] = {
            "dst": os.path.relpath(dst, out_dir),
            "source": src,
            "category": category,
            "symbolType": symbol_type,
            "placement": placement,
        }
        converted.append({
            "source": src,
            "sha256": sha,
            "dst": os.path.relpath(dst, out_dir),
            "category": category,
            "symbolType": symbol_type,
            "placement": placement,
        })

    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, "seen.json"), "w", encoding="utf-8") as f:
        json.dump(seen, f, indent=2, ensure_ascii=False)
        f.write("\n")

    report = {
        "converted": converted,
        "skipped": skipped,
        "failed": failed,
        "summary": {
            "converted": len(converted),
            "skipped": len(skipped),
            "failed": len(failed),
        },
    }
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

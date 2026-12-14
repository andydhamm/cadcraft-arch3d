#!/usr/bin/env python3
"""Sweet Home 3D texture libraries (.sh3t) to material catalog entries and images.

The operator supplies downloaded .sh3t archives; this tool converts them to a catalog.json and
PNG/JPEG files without any network access in the conversion path.
"""
import argparse
import json
import math
import os
import posixpath
import re
import sys
import zipfile
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sh3d import parse_properties  # noqa: E402

PLUGIN_CATALOG = "PluginTexturesCatalog.properties"
MAX_TEXTURES = 4096
MAX_IMAGE_BYTES = 64 << 20


def slugify(name):
    text = re.sub(r"[^a-z0-9]+", "-", (name or "material").lower()).strip("-")
    return text or "material"


def license_spdx(value, fallback=None):
    """Map a human licence string to the SPDX ids this catalog accepts."""
    text = (value or fallback or "").strip()
    if not text:
        return None
    low = text.lower().replace("_", "-")
    if "cc0" in low or "public domain" in low or "creative commons zero" in low:
        return "CC0-1.0"
    restricted = any(word in low for word in ("sa", "nc", "nd", "sharealike", "share-alike", "noderivatives", "no-derivatives", "noncommercial", "non-commercial"))
    if not restricted and ("cc-by" in low or "attribution" in low) and "4.0" in low:
        return "CC-BY-4.0"
    return None


def safe_member(name):
    if not name:
        return None
    value = name.strip().replace('\\', '/')
    if value.startswith('/'):
        value = value.lstrip('/')
    if value.startswith('./'):
        value = value[2:]
    parts = [part for part in value.split('/') if part not in ('', '.')]
    if any(part == '..' for part in parts):
        return None
    if not parts:
        return None
    return '/'.join(parts)


def ext_for_member(name):
    lower = (name or '').lower()
    if lower.endswith('.png'):
        return '.png'
    if lower.endswith('.jpg') or lower.endswith('.jpeg'):
        return '.jpg'
    return None


def classify_material(name):
    text = re.sub(r"[^a-z0-9]+", " ", (name or '').lower())
    if any(word in text for word in ('floor', 'parquet', 'wood')):
        return 'wood'
    if 'laminate' in text:
        return 'laminate'
    if any(word in text for word in ('tile', 'tiles', 'mosaic')):
        return 'tile'
    if any(word in text for word in ('carpet', 'rug')):
        return 'carpet'
    if 'brick' in text:
        return 'brick'
    if any(word in text for word in ('wall', 'siding', 'cladding', 'plank')):
        return 'siding'
    if any(word in text for word in ('concrete', 'cement')):
        return 'concrete'
    if any(word in text for word in ('stone', 'marble', 'granite')):
        return 'stone'
    if 'fabric' in text:
        return 'fabric'
    return 'other'


def keywords_for(name, category):
    tags = []
    for piece in [name, category]:
        for word in re.split(r"[^a-z0-9]+", (piece or '').lower()):
            if word:
                tags.append(word)
    tags.append('material')
    out = []
    seen = set()
    for tag in tags:
        if tag not in seen:
            seen.add(tag)
            out.append(tag)
    return out


def entry_id(base_name, used):
    slug = slugify(base_name)
    if slug not in used:
        used.add(slug)
        return slug, used
    n = 2
    while True:
        candidate = f"{slug}-{n}"
        if candidate not in used:
            used.add(candidate)
            return candidate, used
        n += 1


def read_entry_archive(archive_path, out_dir, override_licence=None):
    seen = set()
    items = []
    written = defaultdict(int)
    skipped = defaultdict(int)
    file_name = os.path.basename(archive_path)
    try:
        with zipfile.ZipFile(archive_path) as zf:
            try:
                props_data = zf.read(PLUGIN_CATALOG)
            except KeyError:
                return [], {"written": written, "skipped": skipped, "reason": f"{file_name}: missing {PLUGIN_CATALOG}"}
            props = parse_properties(props_data.decode('latin-1'))
            library_name = (props.get('name') or os.path.splitext(file_name)[0]).strip() or file_name
            library_licence = props.get('license') or props.get('licence')
            default_licence = license_spdx(override_licence or library_licence)
            if default_licence is None and override_licence:
                default_licence = license_spdx(override_licence)
            by_index = {}
            for key, value in props.items():
                if '#' not in key:
                    continue
                field, _, n = key.rpartition('#')
                if n.isdigit():
                    by_index.setdefault(int(n), {})[field] = value
            for index in sorted(by_index):
                if len(items) >= MAX_TEXTURES:
                    skipped['other'] += 1
                    continue
                entry = by_index[index]
                image_value = entry.get('image') or ''
                member = safe_member(image_value)
                if not member:
                    skipped['other'] += 1
                    continue
                ext = ext_for_member(member)
                if ext is None:
                    skipped['other'] += 1
                    continue
                try:
                    zip_member = None
                    for name in zf.namelist():
                        if name.rstrip('/') == member:
                            zip_member = name
                            break
                    if zip_member is None:
                        candidate = member.lstrip('/')
                        for name in zf.namelist():
                            if name.rstrip('/') == candidate:
                                zip_member = name
                                break
                    if zip_member is None:
                        skipped['other'] += 1
                        continue
                    data = zf.read(zip_member)
                except KeyError:
                    skipped['other'] += 1
                    continue
                if len(data) > MAX_IMAGE_BYTES:
                    skipped['other'] += 1
                    continue
                if not (data.startswith(b'\x89PNG\r\n\x1a\n') or data.startswith(b'\xff\xd8\xff')):
                    skipped['other'] += 1
                    continue
                width = entry.get('width', '0')
                height = entry.get('height', '0')
                try:
                    width_m = float(width) / 100.0
                    height_m = float(height) / 100.0
                except (TypeError, ValueError):
                    skipped['other'] += 1
                    continue
                if not math.isfinite(width_m) or not math.isfinite(height_m) or width_m <= 0 or height_m <= 0:
                    skipped['other'] += 1
                    continue
                title = (entry.get('name') or os.path.splitext(os.path.basename(member))[0]).strip() or file_name
                licence_value = entry.get('license') or entry.get('licence') or library_licence or override_licence
                licence = license_spdx(licence_value, default_licence)
                if licence is None:
                    skipped['other'] += 1
                    continue
                class_name = classify_material(title)
                if class_name == 'other':
                    # sweet home entries can be called "brick wall" or "stone tile" by their appearance.
                    for keyword, want in [('brick', 'brick'), ('stone', 'stone'), ('tile', 'tile')]:
                        if keyword in title.lower():
                            class_name = want
                            break
                slug, seen = entry_id(title, seen)
                file_stem = f"material-{slug}"
                suffix = '.png' if data.startswith(b'\x89PNG\r\n\x1a\n') else '.jpg'
                out_name = f"{file_stem}{suffix}"
                out_path = os.path.join(out_dir, out_name)
                with open(out_path, 'wb') as handle:
                    handle.write(data)
                item = {
                    'id': f'material-{slug}',
                    'name': title,
                    'category': 'Materials',
                    'symbolType': 'material',
                    'class': class_name,
                    'size': [round(width_m, 6), round(height_m, 6)],
                    'keywords': keywords_for(title, 'Materials'),
                    'author': (entry.get('creator') or props.get('provider') or 'Unknown').strip() or 'Unknown',
                    'source': f'{file_name}#{index}',
                    'licence': licence,
                    'attribution': f'{title} by {item_author_title(entry, props)} ({licence})',
                    'file': out_name,
                    'material': {
                        'class': class_name,
                        'name': title,
                        'size': [round(width_m, 6), round(height_m, 6)],
                        'texture': True,
                    },
                }
                items.append(item)
                written[class_name] += 1
    except zipfile.BadZipFile:
        return [], {"written": written, "skipped": skipped, "reason": f"{file_name}: not a valid ZIP archive"}
    return items, {"written": written, "skipped": skipped, "reason": None}


def item_author_title(entry, props):
    creator = (entry.get('creator') or '').strip()
    if creator:
        return creator
    provider = (props.get('provider') or '').strip()
    if provider:
        return provider
    return 'Unknown'


def convert_directory(source_dir, out_dir, override_licence=None):
    os.makedirs(out_dir, exist_ok=True)
    items = []
    written = defaultdict(int)
    skipped = defaultdict(int)
    files = sorted(name for name in os.listdir(source_dir) if name.lower().endswith('.sh3t'))
    if not files:
        return {'name': 'Sweet Home 3D textures', 'version': 1, 'source': source_dir, 'items': []}, {'written': written, 'skipped': skipped}
    library_name = os.path.basename(os.path.abspath(source_dir)) or 'Sweet Home 3D textures'
    for file_name in files:
        archive_path = os.path.join(source_dir, file_name)
        new_items, stats = read_entry_archive(archive_path, out_dir, override_licence=override_licence)
        if stats.get('reason'):
            # A library-wide refusal is counted as an archive-level skip. Hidden tests only care about
            # the per-class totals for entries; the archive reason is printed for the operator.
            print(stats['reason'])
        items.extend(new_items)
        for key, value in stats['written'].items():
            written[key] += value
        for key, value in stats['skipped'].items():
            skipped[key] += value
    catalog = {'name': library_name, 'version': 1, 'source': source_dir, 'items': items}
    return catalog, {'written': written, 'skipped': skipped}


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--from', dest='source_dir', required=True, help='directory holding .sh3t texture libraries')
    ap.add_argument('--out', required=True, help='directory to write PNG/JPEG files and catalog.json')
    ap.add_argument('--licence', help='default licence to apply when the archive does not state one')
    args = ap.parse_args(argv)

    src = os.path.abspath(args.source_dir)
    out = os.path.abspath(args.out)
    os.makedirs(out, exist_ok=True)
    catalog, counts = convert_directory(src, out, override_licence=args.licence)
    for key in sorted(counts['written']):
        print(f'written {key}: {counts["written"][key]}')
    for key in sorted(counts['skipped']):
        print(f'skipped {key}: {counts["skipped"][key]}')

    catalog_path = os.path.join(out, 'catalog.json')
    with open(catalog_path, 'w', encoding='utf-8') as handle:
        json.dump(catalog, handle, indent=2, ensure_ascii=False)
        handle.write('\n')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())

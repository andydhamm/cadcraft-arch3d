#!/usr/bin/env python3
"""Tests for tools/library/textures.py."""
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from textures import classify_material, license_spdx  # noqa: E402


PNG_MAGIC = b'\x89PNG\r\n\x1a\n'
JPEG_MAGIC = b'\xff\xd8\xff'


def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)


def png_1x1(rgb):
    raw = b'\x00' + bytes(rgb)
    return PNG_MAGIC + chunk(b'IHDR', struct.pack('>IIBBBBB', 1, 1, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')


def jpeg_bytes():
    return b'\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00'


def make_sh3t(path, entries, library_name='Test library', library_license='CC0', provider='Example Studio'):
    props = [f'name={library_name}', f'license={library_license}', f'provider={provider}']
    for i, entry in enumerate(entries, 1):
        props.append(f'name#{i}={entry["name"]}')
        props.append(f'category#{i}={entry["category"]}')
        props.append(f'creator#{i}={entry["creator"]}')
        props.append(f'width#{i}={entry["width"]}')
        props.append(f'height#{i}={entry["height"]}')
        props.append(f'image#{i}={entry["image"]}')
    with zipfile.ZipFile(path, 'w') as zf:
        zf.writestr('PluginTexturesCatalog.properties', '\n'.join(props) + '\n')
        for entry in entries:
            for file_name, data in entry.get('files', []):
                zf.writestr(file_name, data)


class TextureCatalogTests(unittest.TestCase):
    def test_texture_catalog_builds_and_maps_materials(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            wood_png = png_1x1((0, 128, 0))
            brick_jpg = jpeg_bytes()
            bad_png = png_1x1((255, 0, 0))
            make_sh3t(
                os.path.join(library_dir, 'test.sh3t'),
                [
                    {
                        'name': 'Wood floor', 'category': 'Materials', 'creator': 'Alice', 'width': '250', 'height': '200',
                        'image': '/textures/wood.png', 'files': [('textures/wood.png', wood_png)],
                    },
                    {
                        'name': 'Brick wall', 'category': 'Materials', 'creator': 'Bob', 'width': '100', 'height': '200',
                        'image': '/textures/brick.jpg', 'files': [('textures/brick.jpg', brick_jpg)],
                    },
                    {
                        'name': 'Bad path', 'category': 'Materials', 'creator': 'Eve', 'width': '10', 'height': '10',
                        'image': '/../bad.png', 'files': [('textures/bad.png', bad_png)],
                    },
                ],
                library_name='Test library', library_license='CC0', provider='Example Studio',
            )
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir, '--licence', 'CC-BY-4.0'], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            catalog_path = os.path.join(out_dir, 'catalog.json')
            self.assertTrue(os.path.exists(catalog_path), run.stdout)
            with open(catalog_path, encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual(catalog['version'], 1)
            self.assertEqual(catalog['name'], 'library')
            self.assertIn('items', catalog)
            self.assertEqual(len(catalog['items']), 2)
            item_by_name = {item['name']: item for item in catalog['items']}
            wood = item_by_name['Wood floor']
            brick = item_by_name['Brick wall']
            self.assertEqual(wood['class'], 'wood')
            self.assertEqual(brick['class'], 'brick')
            self.assertEqual(wood['size'], [2.5, 2.0])
            self.assertEqual(brick['size'], [1.0, 2.0])
            self.assertEqual(wood['licence'], 'CC0-1.0')
            self.assertEqual(brick['licence'], 'CC0-1.0')
            self.assertEqual(wood['material']['class'], 'wood')
            self.assertTrue(wood['material']['texture'])
            self.assertEqual(wood['material']['size'], [2.5, 2.0])
            self.assertTrue(os.path.exists(os.path.join(out_dir, wood['file'])))
            self.assertTrue(os.path.exists(os.path.join(out_dir, brick['file'])))
            self.assertNotIn('Bad path', [item['name'] for item in catalog['items']])
            self.assertIn('written', run.stdout)
            self.assertIn('skipped', run.stdout)

    def test_license_mapping_and_classify_material(self):
        self.assertEqual(license_spdx('CC0', None), 'CC0-1.0')
        self.assertEqual(license_spdx('CC-BY 4.0', None), 'CC-BY-4.0')
        self.assertEqual(classify_material('Parquet floor'), 'wood')
        self.assertEqual(classify_material('Brick wall'), 'brick')
        self.assertEqual(classify_material('Stone tile'), 'tile')
        self.assertEqual(classify_material('Fabric panel'), 'fabric')

    def test_non_finite_sizes_are_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            make_sh3t(
                os.path.join(library_dir, 'test.sh3t'),
                [
                    {
                        'name': 'Valid tile', 'category': 'Materials', 'creator': 'Alice', 'width': '100', 'height': '200',
                        'image': '/textures/tile.png', 'files': [('textures/tile.png', png_1x1((20, 80, 160)))],
                    },
                    {
                        'name': 'NaN width', 'category': 'Materials', 'creator': 'Alice', 'width': 'nan', 'height': '200',
                        'image': '/textures/nan.png', 'files': [('textures/nan.png', png_1x1((10, 20, 30)))],
                    },
                    {
                        'name': 'Overflow height', 'category': 'Materials', 'creator': 'Alice', 'width': '100', 'height': '1e400',
                        'image': '/textures/overflow.jpg', 'files': [('textures/overflow.jpg', jpeg_bytes())],
                    },
                    {
                        'name': 'Zero width', 'category': 'Materials', 'creator': 'Alice', 'width': '0', 'height': '200',
                        'image': '/textures/zero.png', 'files': [('textures/zero.png', png_1x1((40, 50, 60)))],
                    },
                ],
            )
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir, '--licence', 'CC0'], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            catalog_path = os.path.join(out_dir, 'catalog.json')
            with open(catalog_path, encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual([item['name'] for item in catalog['items']], ['Valid tile'])
            self.assertEqual(catalog['items'][0]['size'], [1.0, 2.0])
            with open(catalog_path, encoding='utf-8') as handle:
                text = handle.read()
            self.assertNotIn('NaN', text)
            self.assertNotIn('Infinity', text)
            self.assertIn('written tile: 1', run.stdout)
            self.assertIn('skipped other: 3', run.stdout)

    def test_derivative_licenses_are_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            make_sh3t(
                os.path.join(library_dir, 'derivative.sh3t'),
                [
                    {
                        'name': 'Derivative tile', 'category': 'Materials', 'creator': 'Alice', 'width': '100', 'height': '200',
                        'image': '/textures/derivative.png', 'files': [('textures/derivative.png', png_1x1((200, 100, 50)))],
                    },
                ],
                library_license='CC-BY-SA 4.0',
            )
            make_sh3t(
                os.path.join(library_dir, 'public.sh3t'),
                [
                    {
                        'name': 'Public tile', 'category': 'Materials', 'creator': 'Bob', 'width': '100', 'height': '200',
                        'image': '/textures/public.png', 'files': [('textures/public.png', png_1x1((50, 100, 200)))],
                    },
                ],
                library_license='CC0',
            )
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            with open(os.path.join(out_dir, 'catalog.json'), encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual([item['name'] for item in catalog['items']], ['Public tile'])
            self.assertIn('skipped other: 1', run.stdout)
            self.assertIsNone(license_spdx('CC-BY-SA 4.0', None))
            self.assertEqual(license_spdx('Creative Commons Attribution 4.0', None), 'CC-BY-4.0')

    def test_duplicate_names_get_unique_ids_and_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            make_sh3t(
                os.path.join(library_dir, 'test.sh3t'),
                [
                    {
                        'name': 'Wood floor', 'category': 'Materials', 'creator': 'Alice', 'width': '250', 'height': '200',
                        'image': '/textures/wood-one.png', 'files': [('textures/wood-one.png', png_1x1((120, 80, 40)))],
                    },
                    {
                        'name': 'Wood floor', 'category': 'Materials', 'creator': 'Bob', 'width': '250', 'height': '200',
                        'image': '/textures/wood-two.jpg', 'files': [('textures/wood-two.jpg', jpeg_bytes())],
                    },
                ],
            )
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir, '--licence', 'CC0'], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            with open(os.path.join(out_dir, 'catalog.json'), encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual([item['id'] for item in catalog['items']], ['material-wood-floor', 'material-wood-floor-2'])
            self.assertEqual([item['file'] for item in catalog['items']], ['material-wood-floor.png', 'material-wood-floor-2.jpg'])
            self.assertEqual([item['author'] for item in catalog['items']], ['Alice', 'Bob'])

    def test_path_traversal_unsupported_and_missing_members_are_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            bad_png = png_1x1((255, 0, 0))
            make_sh3t(
                os.path.join(library_dir, 'test.sh3t'),
                [
                    {
                        'name': 'Bad traversal', 'category': 'Materials', 'creator': 'Eve', 'width': '10', 'height': '10',
                        'image': '/../bad.png', 'files': [('textures/bad.png', bad_png)],
                    },
                    {
                        'name': 'Unsupported type', 'category': 'Materials', 'creator': 'Eve', 'width': '10', 'height': '10',
                        'image': '/textures/thing.gif', 'files': [('textures/thing.gif', bad_png)],
                    },
                    {
                        'name': 'Missing image', 'category': 'Materials', 'creator': 'Eve', 'width': '10', 'height': '10',
                        'image': '/textures/missing.png', 'files': [],
                    },
                    {
                        'name': 'Valid wood', 'category': 'Materials', 'creator': 'Alice', 'width': '100', 'height': '50',
                        'image': '/textures/wood.png', 'files': [('textures/wood.png', png_1x1((120, 80, 40)))],
                    },
                ],
            )
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir, '--licence', 'CC0'], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            with open(os.path.join(out_dir, 'catalog.json'), encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual([item['name'] for item in catalog['items']], ['Valid wood'])
            self.assertIn('skipped other: 3', run.stdout)

    def test_empty_library_directory_writes_empty_catalog(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            with open(os.path.join(out_dir, 'catalog.json'), encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual(catalog['items'], [])
            self.assertEqual(catalog['version'], 1)
            self.assertEqual(catalog['source'], os.path.abspath(library_dir))

    def test_bad_zip_and_missing_catalog_are_reported_without_crash(self):
        with tempfile.TemporaryDirectory() as tmp:
            library_dir = os.path.join(tmp, 'library')
            out_dir = os.path.join(tmp, 'out')
            os.makedirs(library_dir)
            with open(os.path.join(library_dir, 'bad.sh3t'), 'wb') as handle:
                handle.write(b'not a zip archive')
            with zipfile.ZipFile(os.path.join(library_dir, 'missing.sh3t'), 'w') as _:
                pass
            script = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'textures.py')
            run = subprocess.run([sys.executable, script, '--from', library_dir, '--out', out_dir], capture_output=True, text=True, timeout=300)
            self.assertEqual(run.returncode, 0, run.stderr)
            with open(os.path.join(out_dir, 'catalog.json'), encoding='utf-8') as handle:
                catalog = json.load(handle)
            self.assertEqual(catalog['items'], [])
            self.assertIn('not a valid ZIP archive', run.stdout)
            self.assertIn('missing PluginTexturesCatalog.properties', run.stdout)


if __name__ == '__main__':
    unittest.main()

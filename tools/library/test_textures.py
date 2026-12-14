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


if __name__ == '__main__':
    unittest.main()

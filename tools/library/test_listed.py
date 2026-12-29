"""Tests for the tool that brings a list of catalog items up to date (listed.py)."""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import listed

ENTRY = {
    'name': 'garden-set', 'version': '1', 'address': 'https://packs.example.com/a.zip', 'bytes': 9, 'sha256': 'ab' * 32,
    'items': {
        'g:bench': {'kind': 'symbol', 'color': '#ffffff'},
        'g:boards': {'kind': 'symbol', 'color': '#ffffff', 'standIn': 'walls'},
        'g:slate': {'kind': 'material', 'color': '#5a646e'},
    },
}


class ListedTests(unittest.TestCase):
    def test_every_model_is_placed_and_nothing_else(self):
        steps = listed.steps(ENTRY, Path('/x'))
        self.assertEqual([s['params'].get('item') for s in steps], [None, 'g:bench', 'g:boards', None])
        self.assertEqual(steps[0]['params']['sha256'], 'ab' * 32)

    def test_the_program_decides_the_colour_and_a_person_the_stand_in(self):
        told = {'g:bench': {'kind': 'symbol', 'color': '#805020'}, 'g:boards': {'kind': 'symbol', 'color': '#604020'}}
        out = listed.merged(ENTRY['items'], told)
        self.assertEqual(out['g:bench']['color'], '#805020')
        self.assertEqual((out['g:boards']['color'], out['g:boards']['standIn']), ('#604020', 'walls'))
        self.assertEqual(out['g:slate'], ENTRY['items']['g:slate'])

    def test_the_list_reads_back_as_one_step(self):
        steps = json.loads(listed.written(ENTRY))
        self.assertEqual(steps, [{'cmd': 'library.pack', 'params': ENTRY}])

    def test_the_list_of_the_samples_is_one_step(self):
        page = Path(__file__).parents[2] / 'docs/arch3d/samples/pack.json'
        steps = json.loads(page.read_text(encoding='utf-8'))
        self.assertEqual(listed.written(steps[0]['params']), page.read_text(encoding='utf-8'))


if __name__ == '__main__':
    unittest.main()

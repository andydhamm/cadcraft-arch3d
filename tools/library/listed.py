"""Bring a list of catalog items (a file with one `library.pack` step) up to date with the program.

Usage:
    python3 tools/library/listed.py --cli PROGRAM --catalog DIR LIST.json

A plan lists the items it takes from a catalog, each with what stands for it while the catalog is missing: size, outline
and colour. The program finds these out when an item is used (`library.packs` shows them), and this tool asks it: it
installs DIR in an empty library, places every model of LIST.json once and writes back what the program says. So the
colours of docs/arch3d/samples/pack.json are the ones any drawing gets. `standIn` is a person's choice and stays.
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def steps(entry, catalog):
    """The commands that make the program list every model of `entry`."""
    source = {k: entry[k] for k in ('address', 'bytes', 'sha256', 'version', 'license') if k in entry}
    out = [{'cmd': 'library.install', 'params': {'path': str(catalog), **source}}]
    models = [k for k, v in entry['items'].items() if v['kind'] == 'symbol']
    out += [{'cmd': 'library.place', 'params': {'item': k, 'at': [i % 20 * 20, i // 20 * 20]}} for i, k in enumerate(models)]
    return out + [{'cmd': 'library.packs', 'params': {}}]


def merged(old, new):
    """`old` items with what the program says in `new`; a stand-in that was chosen stays."""
    out = {}
    for key, item in old.items():
        told = dict(new.get(key, item))
        if 'standIn' in item:
            told['standIn'] = item['standIn']
        out[key] = told
    return out


def written(entry):
    """`entry` as a list of one step, an item to a line."""
    def text(v):
        return json.dumps(v, ensure_ascii=False)
    head = ''.join(f' {text(k)}: {text(v)},\n' for k, v in entry.items() if k != 'items')
    items = ',\n'.join(f'  {text(k)}: {text(v)}' for k, v in entry['items'].items())
    return f'[{{"cmd": "library.pack", "params": {{\n{head} "items": {{\n{items}\n }}\n}}}}]\n'


def told_by(cli, entry, catalog):
    """The items as the program lists them."""
    with tempfile.TemporaryDirectory() as home:
        file = Path(home, 'steps.json')
        file.write_text(json.dumps(steps(entry, catalog)), encoding='utf-8')
        env = {**os.environ, 'CADCRAFT_LIBRARY_USER_DIR': str(Path(home, 'library'))}
        run = subprocess.run([cli, 'run', '--metric', '--compact', '--cmd-file', str(file)], env=env, capture_output=True, text=True)
    replies = [json.loads(line) for line in run.stdout.splitlines() if line.startswith('{')]
    for reply in reversed(replies):
        for pack in (reply.get('result') or reply).get('packs', []):
            if pack['pack']['name'] == entry['name']:
                return pack['pack']['items']
    raise SystemExit(f'the program listed nothing:\n{run.stderr[-2000:]}')


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    p.add_argument('--cli', required=True, help='the program cadcraft-cli')
    p.add_argument('--catalog', required=True, type=Path, help='the unpacked catalog')
    p.add_argument('list', type=Path)
    a = p.parse_args(argv)
    entry = json.loads(a.list.read_text(encoding='utf-8'))[0]['params']
    items = merged(entry['items'], told_by(a.cli, entry, a.catalog.resolve()))
    for key, item in items.items():
        before = entry['items'][key]
        changed = [k for k in {**before, **item} if before.get(k) != item.get(k)]
        if changed:
            print(key, *(f'{k}: {before.get(k)} -> {item.get(k)}' for k in changed if k != 'outline'))
    a.list.write_text(written({**entry, 'items': items}), encoding='utf-8')


if __name__ == '__main__':
    sys.exit(main())

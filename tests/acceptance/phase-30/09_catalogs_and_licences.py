#!/usr/bin/env python3
# G. Catalog packages install and keep each licence; the packaging tool splits by licence and refuses what may not be
# redistributed; ATTRIBUTION.md lists each source's count and licence; every committed asset may be redistributed;
# nothing from SimHome is in the repository.
# needs: p30-catalog-packages, p30-library-local-filing, p30-tools-package, p30-tools-textures, p30-tools-simready, p30-tools-attribution
import os, re
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p30lib.inc')).read())
fresh_user_dir()
by_id = {s['id']: s for s in SAMPLE}


def entry(src, new_id, licence, drop=()):
    e = dict(by_id[src])
    e['id'], e['name'] = new_id, 'Pack ' + by_id[src]['name']
    if licence is None:
        e.pop('licence', None)
    else:
        e['licence'] = licence
    for k in drop:
        e.pop(k, None)
    return e


conv = tempfile.mkdtemp(prefix='cc-conv-')
for s in ('armchair', 'bookcase', 'desk'):
    shutil.copy(os.path.join(SAMPLE_DIR, by_id[s]['file']), os.path.join(conv, by_id[s]['file']))
cat = {'name': 'Test pack', 'version': '1', 'source': 'https://example.invalid/pack', 'licence': 'CC-BY-4.0',
       'items': [entry('armchair', 'pack-armchair', None, drop=('source',)), entry('bookcase', 'pack-bookcase', 'LAL-1.3'), entry('desk', 'pack-desk', 'CC-BY-NC-4.0')]}
json.dump(cat, open(os.path.join(conv, 'catalog.json'), 'w'))
# 1. the folder installs as a package: defaults from the top, each item keeps its licence
rr = go([cmd('library.install', {'from': conv}), 'library {}'], 'installing a package')
inst = [r for r in rr if isinstance(r, dict) and isinstance(r.get('licences'), dict)]
if not inst or inst[0].get('items') != 3 or inst[0]['licences'] != {'CC-BY-4.0': 1, 'LAL-1.3': 1, 'CC-BY-NC-4.0': 1}:
    fail('library.install answers items 3 and the count per licence: ' + json.dumps(inst)[:400])
it = lib_items(rr)
for i, lic, red in (('pack-armchair', 'CC-BY-4.0', True), ('pack-bookcase', 'LAL-1.3', True), ('pack-desk', 'CC-BY-NC-4.0', False)):
    r = it.get(i)
    if not r or r.get('licence') != lic or r.get('redistributable') is not red or not r.get('source'):
        fail(i + ': licence ' + lic + ', redistributable ' + str(red) + ', a source: ' + json.dumps(r)[:300])
cats = lib_reply(rr).get('catalogs')
if not isinstance(cats, list) or not any(isinstance(c, dict) and c.get('items') == 3 and isinstance(c.get('licences'), dict) for c in cats):
    fail('library {} lists its catalogs with their item and licence counts: ' + json.dumps(cats)[:400])
if it.get('armchair', {}).get('redistributable') is not True or it.get('door:hinged', {}).get('redistributable') is not True:
    fail('sample and built-in items are redistributable')
print('ok: a package installs; each item keeps its licence')
# 2. the packaging tool
out = tempfile.mkdtemp(prefix='cc-pack-')
p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'library', 'package.py'), '--from', conv, '--name', 'test', '--out', out], capture_output=True, text=True, timeout=300)
if p.returncode != 0:
    fail('tools/library/package.py --from DIR --name NAME --out OUT: ' + (p.stdout + p.stderr)[-800:])
cc, lal = os.path.join(out, 'test-cc'), os.path.join(out, 'test-lal')
ids = lambda d: sorted(i['id'] for i in json.load(open(os.path.join(d, 'catalog.json')))['items'])
if ids(cc) != ['pack-armchair'] or ids(lal) != ['pack-bookcase']:
    fail('the CC package holds the CC item and the Free Art License package the LAL item: ' + str(ids(cc)) + ' ' + str(ids(lal)))
ref = json.load(open(os.path.join(out, 'refused.json')))
if [r.get('id') for r in ref] != ['pack-desk']:
    fail('refused.json names the non-commercial item: ' + json.dumps(ref)[:300])
for d in (cc, lal):
    if not os.path.isfile(os.path.join(d, 'LICENCES.md')) or not all(os.path.isfile(os.path.join(d, i['file'])) for i in json.load(open(os.path.join(d, 'catalog.json')))['items']):
        fail(d + ' must hold LICENCES.md and its item files')
fresh_user_dir()
rr = go([cmd('library.install', {'from': cc}), cmd('library.install', {'from': lal}), 'library {}'], 'installing the built packages')
it = lib_items(rr)
if it.get('pack-armchair', {}).get('licence') != 'CC-BY-4.0' or it.get('pack-bookcase', {}).get('licence') != 'LAL-1.3' or 'pack-desk' in it:
    fail('the built packages install with their licences, without the refused item')
print('ok: package.py splits by licence and refuses what may not be redistributed')
p = subprocess.run([sys.executable, '-m', 'unittest', 'discover', '-s', os.path.join(ROOT, 'tools', 'library'), '-p', 'test_*.py'], capture_output=True, text=True, timeout=900, cwd=ROOT)
if p.returncode != 0:
    fail('the tools/library tests: ' + (p.stdout + p.stderr)[-1200:])
for t in ('textures.py', 'simready.py', 'package.py', 'attribution.py', 'test_textures.py', 'test_simready.py', 'test_package.py', 'test_attribution.py'):
    if not os.path.isfile(os.path.join(ROOT, 'tools', 'library', t)):
        fail('tools/library/' + t + ' is missing')
# 3. the repository
ALLOWED = {'CC0-1.0', 'CC-BY-3.0', 'CC-BY-3.0-US', 'CC-BY-4.0', 'MIT', 'Apache-2.0', 'MIT OR Apache-2.0'}
total = 0
for c in sorted(glob.glob(os.path.join(ROOT, 'assets', 'library', '**', 'catalog.json'), recursive=True)):
    for i in json.load(open(c, encoding='utf-8'))['items']:
        total += 1
        if i.get('licence') not in ALLOWED:
            fail(c + ': ' + str(i.get('id')) + ' has the licence ' + repr(i.get('licence')) + ', which the repository may not redistribute')
        blob = json.dumps(i).lower()
        if 'simhome' in blob or 'sunvage' in blob:
            fail(c + ': ' + str(i.get('id')) + ' comes from SimHome')
files = subprocess.run(['git', 'ls-files', 'assets', 'crates'], capture_output=True, text=True, cwd=ROOT).stdout.splitlines()
bad = [f for f in files if 'simhome' in f.lower() or 'sunvage' in f.lower()]
if bad:
    fail('files from SimHome in the repository: ' + str(bad[:5]))
p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'library', 'attribution.py'), '--check'], capture_output=True, text=True, timeout=300, cwd=ROOT)
if p.returncode != 0:
    fail('tools/library/attribution.py --check (the table in ATTRIBUTION.md matches the catalogs): ' + (p.stdout + p.stderr)[-800:])
lines = open(os.path.join(ROOT, 'ATTRIBUTION.md'), encoding='utf-8').read().splitlines()
try:
    k = next(n for n, l in enumerate(lines) if l.strip().lower() == '## library catalogs')
except StopIteration:
    fail('ATTRIBUTION.md has no section "## Library catalogs"')
table = []
for l in lines[k + 1:]:
    if l.startswith('## '):
        break
    if l.strip().startswith('|'):
        table.append([c.strip() for c in l.strip().strip('|').split('|')])
if len(table) < 3:
    fail('the Library catalogs section holds a table')
head = [c.lower() for c in table[0]]
for col in ('source', 'licence', 'in the repository', 'in the packages'):
    if col not in head:
        fail('the Library catalogs table needs the column ' + col + ': ' + str(table[0]))
rows = {r[head.index('source')]: r for r in table[2:] if len(r) == len(head)}
for name in ('Sweet Home 3D models', 'Sweet Home 3D textures', 'NVIDIA SimReady', 'sunvage SimHome'):
    if name not in rows:
        fail('the Library catalogs table has no row for ' + name + ': ' + str(sorted(rows)))
    if not rows[name][head.index('licence')]:
        fail(name + ': no licence in the table')
repo = head.index('in the repository')
count = lambda r: int(re.sub(r'[^0-9]', '', r[repo]) or '0')
if count(rows['sunvage SimHome']) != 0 or 'never' not in ' '.join(rows['sunvage SimHome']).lower():
    fail('the SimHome row says 0 in the repository and that it is never redistributed: ' + str(rows['sunvage SimHome']))
if sum(count(r) for r in rows.values()) != total:
    fail('the table counts %d items in the repository, the catalogs hold %d' % (sum(count(r) for r in rows.values()), total))
p = subprocess.run(['cargo', 'xtask', 'assets'], capture_output=True, text=True, timeout=1800, cwd=ROOT)
if p.returncode != 0:
    fail('cargo xtask assets: ' + (p.stdout + p.stderr)[-800:])
print('ok: %d committed items, all redistributable; none from SimHome; ATTRIBUTION.md counts them by source' % total)
print('PASS 09')

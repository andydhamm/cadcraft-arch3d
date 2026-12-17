#!/usr/bin/env python3
# No code decides what an opening is by searching its style name. Outside the one exact table
# (crates/doc/src/arch/opening_type.rs) and outside test modules (a file is read up to its first `#[cfg(test)]` line):
#  - nothing calls .contains / starts_with / ends_with / find / eq_ignore_ascii_case on an opening's style
#    (o.style, op.style, opening.style, item.style, spec.style, ...) or compares it with == / != to a string literal,
#    in any production crate that handles openings;
#  - in the files that build, draw, list, place or export openings, no string literal holding an opening word
#    (hinged, double, sliding, pocket, bifold, fixed, shower, french, glass, slider, casement, awning, hopper, picture,
#    bay, box, bow, hung, garage, sectional, one-piece, cased, dual-swing) is searched for, compared, matched in a
#    `match` arm or in matches!(). Operation, leaf and projection values are parsed by the doc enums in the table
#    module, never by a match on strings elsewhere.
# The table module exists and names every built-in style, the appended "… double" forms and the new names.
# A stub fails: today's word searches (min_width, min_segment, is_double, is_shower, symbols, 3D glass and leaves,
# swing lines, hardware, icons, catalog sizes) are listed with file:line.
# needs: p31-opening-types, p31-style-table, p31-arch-rules-from-type, p31-arch3d-rules-from-type, p31-elevation-from-type, p31-plan-symbols-from-type, p31-cmd-type-params, p31-icons-from-geometry, p31-library-types, p31-ui-types
import os, re, glob
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p31lib.inc')).read())

TABLE = os.path.join('crates', 'doc', 'src', 'arch', 'opening_type.rs')
WORDS = ('hinged|double|single-hung|sliding|slid|pocket|bifold|fixed|shower|french|glass|slider|casement|awning|hopper|'
         'picture|bay|box|bow|hung|garage|sectional|one-piece|cased|dual-swing')
WORD_OPS = [
    re.compile(r'\.(?:contains|starts_with|ends_with|find|rfind|matches|split|strip_prefix|strip_suffix|eq_ignore_ascii_case)\(\s*"(?:%s)' % WORDS),
    re.compile(r'[!=]=\s*"(?:%s)[a-z -]*"' % WORDS),
    re.compile(r'"(?:%s)[a-z -]*"\s*[!=]=' % WORDS),
    re.compile(r'matches!\([^)]*"(?:%s)' % WORDS),
    re.compile(r'^\s*"(?:%s)[a-z -]*"\s*(?:=>|\|)' % WORDS),
]
RECV = re.compile(r'\b(?:o|op|opening|item|it|spec|rec|record|r|s|self)\.style\b[\w\.\(\)&]*?\s*'
                  r'(?:\.(?:contains|starts_with|ends_with|find|eq_ignore_ascii_case)\(|[!=]=\s*"|\.as_str\(\)\s*\{)')
OPENING_FILES = [
    'crates/arch/src/opening.rs', 'crates/arch/src/symbol.rs', 'crates/arch/src/door_hardware.rs', 'crates/arch/src/schedule.rs',
    'crates/arch/src/area.rs', 'crates/arch/src/detect/**/*.rs', 'crates/arch/src/plan/**/*.rs', 'crates/arch/src/library/**/*.rs',
    'crates/arch3d/src/openings.rs', 'crates/arch3d/src/openings/**/*.rs', 'crates/arch3d/src/door_hardware.rs',
    'crates/arch3d/src/niche.rs', 'crates/arch3d/src/views/**/*.rs',
    'crates/engine/src/cmd/arch/opening*.rs', 'crates/engine/src/cmd/arch/opening*/**/*.rs', 'crates/engine/src/cmd/arch/defaults.rs',
    'crates/engine/src/cmd/arch/sample.rs', 'crates/engine/src/cmd/arch/archdetect.rs', 'crates/engine/src/cmd/arch/inspect*.rs',
    'crates/engine/src/cmd/arch/drag_opening.rs', 'crates/engine/src/cmd/arch/stretch.rs', 'crates/engine/src/cmd/arch/schedule.rs',
    'crates/engine/src/cmd/arch/furnish.rs', 'crates/engine/src/library/catalog.rs', 'crates/engine/src/library/search.rs',
    'crates/engine/src/library/preview/openings.rs', 'crates/io/src/ifc/openings.rs', 'crates/io/src/dxf_arch.rs',
    'crates/ui-egui/src/context_menu.rs', 'crates/ui-egui/src/palettes/arch_fields.rs', 'crates/ui-egui/src/palettes/architecture.rs']
CRATES = ['crates/%s/src/**/*.rs' % c for c in ('arch', 'arch3d', 'engine', 'io', 'ui-egui', 'render', 'render3d', 'mcp')]


def _files(globs):
    out = set()
    for g in globs:
        out.update(os.path.relpath(p, ROOT) for p in glob.glob(os.path.join(ROOT, g), recursive=True))
    return out


def _prod_lines(rel):
    try:
        text = open(os.path.join(ROOT, rel), encoding='utf-8').read()
    except (OSError, UnicodeDecodeError):
        return []
    out = []
    for i, line in enumerate(text.split('\n'), 1):
        if line.strip().startswith('#[cfg(test)]'):
            break
        out.append((i, re.sub(r'//.*$', '', line), line.strip()))
    return out


opening_files = _files(OPENING_FILES) - {TABLE}
if len(opening_files) < 15:
    fail(f"only {len(opening_files)} of the opening source files were found under {ROOT}: is this the repository root?")
hits = []
for rel in sorted(_files(CRATES) | opening_files):
    for i, code, raw in _prod_lines(rel):
        if RECV.search(code) or (rel in opening_files and any(p.search(code) for p in WORD_OPS)):
            hits.append(f"{rel}:{i}: {raw[:140]}")
if hits:
    fail(f"{len(hits)} place(s) still decide what an opening is from words in its style name (read the type fields "
         f"instead; style names are read only by the table in {TABLE}):\n  " + '\n  '.join(hits[:60]))

path = os.path.join(ROOT, TABLE)
if not os.path.isfile(path):
    fail(f"the exact style table {TABLE} does not exist")
src = open(path, encoding='utf-8').read()
names = list(TY_DOOR_TABLE) + list(TY_GARAGE_TABLE) + ['cased'] + list(TY_WINDOW_TABLE)
missing = [n for n in names if f'"{n}"' not in src]
if missing:
    fail(f"the table in {TABLE} does not name the built-in styles {missing}")
print(f"ok: no word matching on opening styles outside {TABLE}; the table names all {len(names)} built-in styles")
print("PASS 14")

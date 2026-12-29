"""Tests for render_all.py: the plan, names, manifest and arguments. No CLI, no GPU.

Run from the repository root: python3 -m unittest tools/showcase/test_render_all.py
"""
import json
import os
import re
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import render_all as ra  # noqa: E402

ROOT = ra.ROOT
SHOWCASE = os.path.join(ROOT, 'docs', 'arch3d', 'showcase')
LEVELS = [{'name': 'Lower', 'kind': 'floor'}, {'name': 'Main', 'kind': 'floor'}, {'name': 'Entry', 'kind': 'landing'}]
VIEWS = [{'name': n, 'id': f'v{i}', 'kind': 'elevation'} for i, n in enumerate(['South', 'North', 'East', 'West'])] + [
    {'name': 'Section A', 'id': 'v4', 'kind': 'section'}, {'name': 'Section B', 'id': 'v5', 'kind': 'section'},
    {'name': 'Kitchen West Interior', 'id': 'v6', 'kind': 'interior'},
    {'name': 'Main Bath East Interior', 'id': 'v7', 'kind': 'interior'}]
NUMBERS = ['A-000', 'A-001', 'A-101', 'E-101', 'A-102', 'A-111', 'E-111', 'A-112', 'A-121', 'A-201', 'A-301', 'A-302', 'A-401', 'A-501']
SHEETS = [{'number': n, 'layout': f'Sheet {n}'} for n in NUMBERS]

# Every file name today's tool (before phase 21) writes for these levels and views.
TODAY = ['plan-lower.png', 'plan-main.png', 'plan-entry.png', 'electrical-lower.png', 'electrical-main.png',
         'elevation-south.png', 'elevation-north.png', 'elevation-east.png', 'elevation-west.png',
         'section-a.png', 'section-b.png', 'camera-front.png', 'camera-back.png', 'camera-kitchen.png', 'camera-living.png',
         'night.png', 'path.png', 'clay.png', 'technical.png', 'showcase.glb', 'showcase.ifc', 'showcase.obj']
NEW = (['camera-dusk.png', 'camera-noon-hdri.png', 'camera-overview.png']
       + [f'style-{s}.png' for s in ('line-drawing', 'vector', 'watercolor', 'duotone')]
       + [f'planview-{l}-{k}.png' for l in ('lower', 'main', 'entry') for k in ('floor', 'rcp')]
       + ['planview-roof.png', 'planview-site.png', 'interior-kitchen-west-interior.png',
          'interior-main-bath-east-interior.png', 'drawing-set.pdf']
       + [f'sheet-{n.lower()}.png' for n in NUMBERS])


def files(rows):
    return [r[0] for r in rows]


class RenderAll(unittest.TestCase):
    def test_sheets_plot_through_the_gallery_device_at_screen_resolution(self):
        """12-06: the sheet images were 7746 x 5164 px (the built-in PNG device's 300 dpi on ARCH D)."""
        rows = [r for r in ra.plan(LEVELS, VIEWS, SHEETS, True) if r[1] == 'sheet']
        self.assertEqual(len(rows), len(NUMBERS))
        for _f, _k, _v, commands in rows:
            self.assertEqual([c[0] for c in commands], ['plot'])
            self.assertEqual(commands[0][1]['device'], ra.SHEET_DEVICE)
        self.assertLessEqual(ra.SHEET_DPI, 100)

    def test_the_drawing_set_is_plotted_in_the_run_that_replays_it(self):
        """12-06: a sheet's camera image lives in the session, not in the saved DXF, so sheets plotted from set.dxf
        showed an empty frame on the cover. One run replays the scripts, makes the device and plots everything."""
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True)
        args, commands = ra.set_plot_run(rows)
        replay = next(r[3] for r in rows if r[0] == 'set.dxf')
        self.assertEqual(args, replay[:replay.index('--save')], 'the same scripts, nothing saved')
        self.assertEqual(commands[0], ('plottermanager', {'action': 'new', 'name': ra.SHEET_DEVICE, 'from': 'CADCraft PNG',
                                                         'resolution': ra.SHEET_DPI}))
        paths = [c[1]['path'] for c in commands[1:]]
        self.assertEqual(paths, ['drawing-set.pdf'] + [f'sheet-{n.lower()}.png' for n in NUMBERS])
        self.assertEqual(ra.set_plot_run(ra.plan(LEVELS, VIEWS, SHEETS, False)), ([], []))

    def test_plan_lists_every_gallery_step(self):
        got = files(ra.plan(LEVELS, VIEWS, SHEETS, True))
        self.assertEqual(len(got), len(set(got)), 'each file once')
        for f in TODAY + NEW:
            self.assertIn(f, got)
        self.assertEqual(got, files(ra.plan(LEVELS, VIEWS, SHEETS, True)), 'a stable order')
        self.assertLess(got.index('showcase.obj'), got.index('camera-dusk.png'), 'the new steps follow the old')
        sheets = [f for f in got if f.startswith('sheet-')]
        self.assertEqual(sheets, [f'sheet-{n.lower()}.png' for n in NUMBERS], 'sheet order')
        for row in ra.plan(LEVELS, VIEWS, SHEETS, True):
            self.assertEqual(len(row), 4)
        look = {r[2]: r for r in ra.plan(LEVELS, VIEWS, SHEETS, True) if r[1] == 'look'}
        self.assertEqual(sorted(look), ['dusk', 'noon-hdri', 'overview'])
        self.assertEqual(look['noon-hdri'][3][0][1].get('spp'), 64)
        self.assertEqual(look['dusk'][3][0][1].get('spp'), 64)
        self.assertNotIn('spp', look['overview'][3][0][1])

    def test_drawing_set_steps_replay_three_scripts(self):
        rows = [r for r in ra.plan(LEVELS, VIEWS, SHEETS, True) if r[1] == 'replay']
        self.assertEqual(len(rows), 1)
        args = rows[0][3]
        names = [os.path.basename(a) for i, a in enumerate(args) if i and args[i - 1] == '--cmd-file']
        self.assertEqual(names, ['bilevel.json', 'phase-20-showcase.json', 'phase-21-showcase.json'])
        self.assertEqual(args[-2:], ['--save', 'set.dxf'])
        self.assertEqual(rows[0][0], 'set.dxf')

    def test_no_set_skips_sheets_and_pdf(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, False)
        banned = {'planview', 'rcp', 'roofplan', 'siteplan', 'interior', 'sheet', 'drawingset', 'replay'}
        self.assertFalse([r for r in rows if r[1] in banned])
        self.assertNotIn('drawing-set.pdf', files(rows))
        # A plain run is what phase-15 check 11 has always run: no look cameras either (they are part of --full).
        self.assertEqual([r[0] for r in rows if r[1] == 'look'], [])
        full = ra.plan(LEVELS, VIEWS, SHEETS, True)
        self.assertEqual([r[0] for r in full if r[1] == 'look'], ['camera-dusk.png', 'camera-noon-hdri.png', 'camera-overview.png'])
        a = ra.parse_args(['--out', 'x', '--full', '--no-set'])
        self.assertTrue(a.no_set and a.full)
        plain = ra.parse_args(['--out', 'x'])
        self.assertFalse(plain.no_set or plain.full)

    def test_manifest_kinds_and_script_hashes(self):
        images = [{'file': r[0], 'kind': r[1], 'view': r[2]} for r in ra.plan(LEVELS, VIEWS, SHEETS, True)
                  if r[1] not in ('replay', 'export', 'drawingset')]
        m = ra.manifest(images, {'glb': 'showcase.glb'}, False, 'a' * 64,
                        {n: 'b' * 64 for n in ra.SET_SCRIPT_NAMES}, 'drawing-set.pdf')
        self.assertEqual(m['scriptSha256'], 'a' * 64)
        self.assertEqual(sorted(m['setScripts']), ['phase-20-showcase.json', 'phase-21-showcase.json'])
        self.assertEqual(m['drawingSet'], 'drawing-set.pdf')
        self.assertEqual(m['contactSheet'], 'contact-sheet.png')
        for i in m['images']:
            self.assertTrue(i.get('file') and i.get('kind') and i.get('view'), i)
        kinds = {i['kind'] for i in m['images']}
        self.assertTrue({'plan', 'electrical', 'elevation', 'section', 'camera', 'night', 'path', 'clay', 'look',
                         'planview', 'rcp', 'roofplan', 'siteplan', 'interior', 'sheet'} <= kinds)
        none = ra.manifest(images, {}, False, 'a' * 64, {}, None)
        self.assertIsNone(none['drawingSet'])
        json.dumps(m)

    def test_slug_and_names_are_stable(self):
        self.assertEqual(ra.slug('A-101'), 'a-101')
        self.assertEqual(ra.slug('Main Bath east'), 'main-bath-east')
        hostile = '../../etc/' + 'x.' * 200 + '\\..\\y'
        for name in (hostile, '.' * 300, 'a' * 300, '/' * 5):
            s = ra.slug(name)
            f = ra.file_name('interior', name, '.png')
            for t in (s, f):
                self.assertNotIn('/', t)
                self.assertNotIn('\\', t)
                self.assertFalse(t.startswith('.'))
                self.assertLessEqual(len(t), 80)
        self.assertEqual(ra.file_name('sheet', 'A-101', '.png'), 'sheet-a-101.png')
        views = VIEWS + [{'name': hostile, 'id': 'v9', 'kind': 'interior'}]
        for f in files(ra.plan(LEVELS, views, SHEETS, True)):
            self.assertNotIn('/', f)
            self.assertLessEqual(len(f), 80)

    def test_slug_edge_cases(self):
        self.assertEqual(ra.slug(''), 'x')
        self.assertEqual(ra.slug(None), 'none')
        self.assertEqual(ra.slug('---'), 'x')
        self.assertEqual(ra.slug('a-b-c'), 'a-b-c')
        self.assertEqual(ra.slug('123'), '123')
        self.assertEqual(ra.slug('hello world'), 'hello-world')
        # Non-ASCII becomes a hyphen, then stripped
        self.assertEqual(ra.slug('café'), 'caf')
        # Huge string truncated to 80
        self.assertEqual(len(ra.slug('a' * 200)), 80)
        # Floats become their string form
        self.assertEqual(ra.slug(42.0), '42-0')

    def test_file_name_edge_cases(self):
        self.assertEqual(ra.file_name('plan', '', '.png'), 'plan-x.png')
        # Long prefix leaves little room for the name
        prefix = 'p' * 70
        f = ra.file_name(prefix, 'name', '.png')
        self.assertLessEqual(len(f), 80)
        # Name longer than allowed is truncated
        f = ra.file_name('plan', 'a' * 200, '.png')
        self.assertLessEqual(len(f), 80)
        # Leading dot in name does not leak into the file name
        f = ra.file_name('plan', '.hidden', '.png')
        self.assertFalse(f.startswith('.'))
        # Prefix and suffix consume most of the 80-char budget (75 left no room for the hyphen, one character and '.png')
        prefix = 'p' * 74
        f = ra.file_name(prefix, 'name', '.png')
        self.assertLessEqual(len(f), 80)

    def test_plan_with_empty_inputs(self):
        rows = ra.plan([], [], [], False)
        self.assertIsInstance(rows, list)
        for row in rows:
            self.assertEqual(len(row), 4)
        names = [r[0] for r in rows]
        self.assertEqual(len(names), len(set(names)), 'no duplicate file names')
        # Electrical, elevation, section, camera, night, path, clay, technical, exports are always present
        kinds = {r[1] for r in rows}
        self.assertTrue({'electrical', 'elevation', 'section', 'camera', 'night', 'path', 'clay', 'technical', 'export'} <= kinds)
        # No plan images with no levels
        self.assertNotIn('plan', kinds)

    def test_plan_duplicate_level_names(self):
        levels = [{'name': 'Main', 'kind': 'floor'}, {'name': 'Main', 'kind': 'floor'}]
        rows = ra.plan(levels, [], [], False)
        plan_rows = [r for r in rows if r[1] == 'plan']
        self.assertEqual(len(plan_rows), 2)
        self.assertNotEqual(plan_rows[0][0], plan_rows[1][0])
        self.assertEqual(plan_rows[0][0], 'plan-main.png')
        self.assertEqual(plan_rows[1][0], 'plan-main-2.png')

    def test_plan_full_with_empty_inputs(self):
        rows = ra.plan([], [], [], True)
        kinds = {r[1] for r in rows}
        # Set steps are present
        self.assertIn('replay', kinds)
        self.assertIn('roofplan', kinds)
        self.assertIn('siteplan', kinds)
        self.assertIn('drawingset', kinds)
        # Level-dependent steps are absent with no levels
        self.assertNotIn('planview', kinds)
        self.assertNotIn('rcp', kinds)
        # View-dependent steps are absent with no views
        self.assertNotIn('interior', kinds)
        # Sheet steps are absent with no sheets
        self.assertNotIn('sheet', kinds)

    def test_manifest_empty(self):
        m = ra.manifest([], {}, False, 'a' * 64, {}, None)
        self.assertEqual(m['images'], [])
        self.assertEqual(m['exports'], {})
        self.assertFalse(m['technicalSkipped'])
        self.assertEqual(m['scriptSha256'], 'a' * 64)
        self.assertEqual(m['setScripts'], {})
        self.assertIsNone(m['drawingSet'])
        self.assertTrue(m['sheetImages'])
        json.dumps(m)

    def test_parse_args_valid_inputs(self):
        a = ra.parse_args(['--out', 'x', '--size', '1920x1080', '--spp', '128'])
        self.assertEqual(a.size, '1920x1080')
        self.assertEqual(a.spp, 128)
        a = ra.parse_args(['--out', 'x', '--size', '1x1'])
        self.assertEqual(a.size, '1x1')
        a = ra.parse_args(['--out', 'x', '--spp', '1'])
        self.assertEqual(a.spp, 1)
        a = ra.parse_args(['--out', 'x', '--full', '--no-set', '--no-exports'])
        self.assertTrue(a.full and a.no_set and a.no_exports)

    def test_plan_filters_invalid_views(self):
        views = [
            {'name': 'Valid', 'id': 'v1', 'kind': 'interior'},
            {'name': 'No ID', 'kind': 'interior'},
            {'id': 'v2', 'kind': 'interior'},
            {'name': 123, 'id': 'v3', 'kind': 'interior'},
            None,
            'not a dict',
        ]
        rows = ra.plan([], views, [], True)
        interior_rows = [r for r in rows if r[1] == 'interior']
        self.assertEqual(len(interior_rows), 1)
        self.assertEqual(interior_rows[0][2], 'Valid')

    def test_plan_filters_invalid_sheets(self):
        sheets = [
            {'number': 'A-101', 'layout': 'Sheet A-101'},
            {'number': 'A-102'},
            {'layout': 'Sheet A-103'},
            {'number': 123, 'layout': 'Sheet 123'},
            None,
            'not a dict',
        ]
        rows = ra.plan([], [], sheets, True)
        sheet_rows = [r for r in rows if r[1] == 'sheet']
        self.assertEqual(len(sheet_rows), 1)
        self.assertEqual(sheet_rows[0][0], 'sheet-a-101.png')

    def test_plan_duplicate_view_names(self):
        views = [
            {'name': 'Main', 'id': 'v1', 'kind': 'interior'},
            {'name': 'Main', 'id': 'v2', 'kind': 'interior'},
        ]
        rows = ra.plan([], views, [], True)
        interior_rows = [r for r in rows if r[1] == 'interior']
        self.assertEqual(len(interior_rows), 2)
        self.assertNotEqual(interior_rows[0][0], interior_rows[1][0])
        self.assertEqual(interior_rows[0][0], 'interior-main.png')
        self.assertEqual(interior_rows[1][0], 'interior-main-2.png')

    def test_plan_mixed_level_kinds(self):
        levels = [
            {'name': 'Lower', 'kind': 'floor'},
            {'name': 'Main', 'kind': 'floor'},
            {'name': 'Entry', 'kind': 'landing'},
            {'name': 'Roof', 'kind': 'roof'},
        ]
        rows = ra.plan(levels, [], [], True)
        plan_rows = [r for r in rows if r[1] == 'plan']
        self.assertEqual(len(plan_rows), 4)
        planview_rows = [r for r in rows if r[1] == 'planview']
        self.assertEqual(len(planview_rows), 3)
        for r in planview_rows:
            self.assertNotEqual(r[2], 'Roof Floor Plan')

    def test_manifest_sheet_images_flag(self):
        m = ra.manifest([], {}, False, 'a' * 64, {}, None, sheet_images=False)
        self.assertFalse(m['sheetImages'])
        m2 = ra.manifest([], {}, False, 'a' * 64, {}, None)
        self.assertTrue(m2['sheetImages'])

    def test_plan_camera_count_and_names(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True)
        camera_rows = [r for r in rows if r[1] == 'camera']
        self.assertEqual(len(camera_rows), 4)
        self.assertEqual([r[2] for r in camera_rows], ['Front', 'Back', 'Kitchen', 'Living'])
        self.assertEqual([r[0] for r in camera_rows],
                         ['camera-front.png', 'camera-back.png', 'camera-kitchen.png', 'camera-living.png'])

    def test_plan_elevation_section_commands(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True)
        elev_rows = [r for r in rows if r[1] == 'elevation']
        self.assertEqual(len(elev_rows), 4)
        for r in elev_rows:
            self.assertEqual(len(r[3]), 1)
            name, params = r[3][0]
            self.assertEqual(name, 'export')
            self.assertIn('view', params)
        south = [r for r in elev_rows if r[2] == 'South'][0]
        self.assertEqual(south[3][0][1]['view'], 'v0')

    def test_planview_and_rcp_kinds_are_distinct(self):
        rows = ra.plan(LEVELS, [], [], True)
        planview_rows = [r for r in rows if r[1] == 'planview']
        rcp_rows = [r for r in rows if r[1] == 'rcp']
        # Three floor/landing levels, each gets one planview and one rcp
        self.assertEqual(len(planview_rows), 3)
        self.assertEqual(len(rcp_rows), 3)
        # No duplicate file names between the two kinds
        pv_files = {r[0] for r in planview_rows}
        rcp_files = {r[0] for r in rcp_rows}
        self.assertFalse(pv_files & rcp_files, 'planview and rcp must not share file names')
        # Each level has exactly one of each
        for level in ('lower', 'main', 'entry'):
            self.assertIn(f'planview-{level}-floor.png', pv_files)
            self.assertIn(f'planview-{level}-rcp.png', rcp_files)

    def test_plan_single_level(self):
        levels = [{'name': 'Ground', 'kind': 'floor'}]
        rows = ra.plan(levels, [], [], True)
        plan_rows = [r for r in rows if r[1] == 'plan']
        self.assertEqual(len(plan_rows), 1)
        self.assertEqual(plan_rows[0][0], 'plan-ground.png')
        planview_rows = [r for r in rows if r[1] == 'planview']
        rcp_rows = [r for r in rows if r[1] == 'rcp']
        self.assertEqual(len(planview_rows), 1)
        self.assertEqual(len(rcp_rows), 1)
        self.assertEqual(planview_rows[0][0], 'planview-ground-floor.png')
        self.assertEqual(rcp_rows[0][0], 'planview-ground-rcp.png')

    def test_plan_no_duplicate_file_names(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True)
        names = [r[0] for r in rows]
        self.assertEqual(len(names), len(set(names)), 'every file name in the plan is unique')
        # Specifically check that no -2 suffix appears (would indicate a collision); a sheet number ends in digits too
        for n in names:
            if not n.startswith('sheet-'):
                self.assertFalse(re.search(r'-\d+\.\w+$', n), f'unexpected dedup suffix in {n}')

    def test_plan_lists_ladders_and_photoreal_finals(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True, with_photo=True)
        ladders = [r for r in rows if r[1] == 'ladder']
        finals = [r for r in rows if r[1] == 'photoreal']
        self.assertEqual(len(ladders), 3, 'three ladder steps')
        self.assertEqual(len(finals), 3, 'three photoreal finals')
        self.assertEqual([r[0] for r in ladders], ['ladder-kitchen', 'ladder-living', 'ladder-dusk'])
        self.assertEqual([r[0] for r in finals], ['photoreal-kitchen.png', 'photoreal-living.png', 'photoreal-dusk.png'])
        self.assertEqual([r[2] for r in ladders], ra.PHOTO_CAMERA_NAMES)
        self.assertEqual([r[2] for r in finals], ra.PHOTO_CAMERA_NAMES)
        photo_replay = next((r for r in rows if r[0] == 'photo.dxf' and r[1] == 'replay'), None)
        self.assertIsNotNone(photo_replay)
        self.assertIn('photo.dxf', [r[0] for r in rows])

    def test_plan_without_photo_skips_them(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True, with_photo=False)
        self.assertEqual([r[1] for r in rows if r[1] in ra.PHOTO_KINDS], [])
        self.assertNotIn('photo.dxf', [r[0] for r in rows])

    def test_default_plan_is_unchanged(self):
        with_photo = ra.plan(LEVELS, VIEWS, SHEETS, True)
        no_photo = ra.plan(LEVELS, VIEWS, SHEETS, True, with_photo=False)
        self.assertEqual(with_photo, no_photo, 'default plan matches the with_photo=False plan')
        # The pre-existing steps are byte-for-byte the same set and order.
        self.assertEqual([r for r in with_photo], [r for r in no_photo])

    def test_manifest_names_the_photo_script(self):
        images = [{'file': 'photoreal-kitchen.png', 'kind': 'photoreal', 'view': 'Kitchen-photo'}]
        m = ra.manifest(images, {}, False, 'a' * 64, {'phase-20-showcase.json': 'b' * 64},
                        'drawing-set.pdf', 'c' * 64, ['ladder-kitchen', 'ladder-living', 'ladder-dusk'],
                        ['photoreal-kitchen.png', 'photoreal-living.png', 'photoreal-dusk.png'])
        self.assertEqual(m['photoScript'], 'c' * 64)
        self.assertEqual(m['ladders'], ['ladder-kitchen', 'ladder-living', 'ladder-dusk'])
        self.assertEqual(m['photoreal'], ['photoreal-kitchen.png', 'photoreal-living.png', 'photoreal-dusk.png'])
        # The pre-existing keys are intact.
        self.assertEqual(m['scriptSha256'], 'a' * 64)
        self.assertEqual(m['contactSheet'], 'contact-sheet.png')
        self.assertEqual(m['sheetImages'], True)
        # When omitted, the photo keys default to None (old call site still works).
        old = ra.manifest(images, {}, False, 'a' * 64, {}, None)
        self.assertIsNone(old['photoScript'])
        self.assertIsNone(old['ladders'])
        self.assertIsNone(old['photoreal'])

    def test_photo_steps_require_full(self):
        """Photo steps only appear when with_set=True (i.e. --full)."""
        plain = ra.plan(LEVELS, VIEWS, SHEETS, False, with_photo=True)
        self.assertEqual([r[1] for r in plain if r[1] in ra.PHOTO_KINDS], [])
        self.assertNotIn('photo.dxf', [r[0] for r in plain])
        full = ra.plan(LEVELS, VIEWS, SHEETS, True, with_photo=True)
        self.assertEqual([r[1] for r in full if r[1] in ra.PHOTO_KINDS],
                         ['ladder', 'ladder', 'ladder', 'photoreal', 'photoreal', 'photoreal'])

    def test_a_plan_is_pictured_without_the_views_drawn_beside_it(self):
        rows = {r[0]: r[3] for r in ra.plan(LEVELS, VIEWS, SHEETS, True, schedules=[{'id': 'sc0'}, {'kind': 'no id'}])}
        gone = lambda f: [c[1]['id'] for c in rows[f] if c[0] in ('view.delete', 'schedule.delete')]
        house, whole = [f'v{i}' for i in range(6)], [f'v{i}' for i in range(8)] + ['sc0']
        for f in ('plan-main.png', 'electrical-main.png'):
            self.assertEqual(gone(f), house, 'the house file has no interior elevations and no schedules')
        for f in ('planview-main-floor.png', 'planview-main-rcp.png', 'planview-roof.png', 'planview-site.png'):
            self.assertEqual(gone(f), whole)
        for f in ('elevation-south.png', 'section-a.png', 'interior-kitchen-west-interior.png'):
            self.assertEqual(gone(f), [])
        self.assertTrue(all(c[-1][0] == 'export' for f, c in rows.items() if f.startswith('plan')), 'the picture comes last')

    def test_the_north_arrow_stands_beside_the_entry_in_its_plan_views_alone(self):
        rows = ra.plan(LEVELS, VIEWS, SHEETS, True, with_photo=True)
        moved = {r[0]: r[3] for r in rows if any(c[0] == 'site' for c in r[3])}
        self.assertEqual(sorted(moved), ['planview-entry-floor.png', 'planview-entry-rcp.png'])
        for f, commands in moved.items():
            self.assertEqual(commands[-2], ('site', {'northArrowAt': ra.ENTRY_NORTH_ARROW}), f)
            self.assertEqual(commands[-1][0], 'export', f)
        # The sheets and the PDF are plotted in one run, and the saved drawings come from the scripts alone.
        args, plots = ra.set_plot_run(rows)
        self.assertFalse([c for c in plots if c[0] == 'site'])
        self.assertNotIn('--cmd', args)

    def test_rooms_are_drawn_by_their_lamps(self):
        rows = {r[2]: r[3][0][1] for r in ra.plan(LEVELS, VIEWS, SHEETS, False) if r[1] == 'camera'}
        for c in ('Kitchen', 'Living'):
            self.assertEqual((rows[c]['sun'], rows[c]['lightSet']), (False, 'Evening'))
        for c in ('Front', 'Back'):
            self.assertEqual(sorted(rows[c]), ['camera', 'path', 'size'])

    def test_the_full_gallery_path_traces_the_night(self):
        night = lambda full: next(r[3][0][1] for r in ra.plan(LEVELS, VIEWS, SHEETS, full, spp=9) if r[1] == 'night')
        self.assertNotIn('final', night(False))
        self.assertIs(night(False)['sun'], False)
        self.assertEqual((night(True)['final'], night(True)['spp'], night(True)['lightSet']), ('path', 9, 'Evening'))
        self.assertLess(night(True)['sun']['elevation'], -6)

    def test_one_picture_per_drawing_style(self):
        styles = [r for r in ra.plan(LEVELS, VIEWS, SHEETS, True) if r[1] == 'style']
        self.assertEqual([r[0] for r in styles], [f'style-{s}.png' for s in ('line-drawing', 'vector', 'watercolor', 'duotone')])
        self.assertEqual([r[3][0][1]['style'] for r in styles], ['line-drawing', 'vector', 'watercolor', 'duotone'])
        self.assertEqual({r[3][0][1]['camera'] for r in styles}, {ra.STYLE_CAMERA})
        self.assertFalse([r for r in ra.plan(LEVELS, VIEWS, SHEETS, False) if r[1] == 'style'], 'a plain run has none')

    def test_the_photoreal_pictures_take_a_time_budget(self):
        photo = lambda **k: [r[3][0][1] for r in ra.plan(LEVELS, VIEWS, SHEETS, True, with_photo=True, **k) if r[1] in ra.PHOTO_KINDS]
        self.assertEqual([p['timeBudget'] for p in photo(photo_budget=90)], [90] * 6)
        self.assertTrue(all('timeBudget' not in p for p in photo()))

    def test_scaled_rows_keep_thin_lines(self):
        w, h = 640, 40
        line = [bytearray(b'\xff' * w) for _ in range(h)]
        line[20] = bytearray(w)
        rows = ra.scale_rows(w, h, 1, line, 320)
        self.assertEqual((len(rows), {len(r) for r in rows}), (20, {960}))
        self.assertEqual((set(rows[10]), set(rows[9])), ({127}, {255}), 'half of the box is black')
        one = [bytearray([10, 20, 30, 255] * 2)]
        self.assertEqual([bytes(r) for r in ra.scale_rows(2, 1, 4, one, 4)], [bytes([10, 20, 30] * 4)] * 2, 'enlarged, no alpha')

    def test_level_missing_kind_defaults_to_floor(self):
        """A level dict with a missing or falsy kind is treated as a floor."""
        levels = [{'name': 'Main'}, {'name': 'Upper', 'kind': None}]
        rows = ra.plan(levels, [], [], True)
        plan_rows = [r for r in rows if r[1] == 'plan']
        self.assertEqual(len(plan_rows), 2)
        planview_rows = [r for r in rows if r[1] == 'planview']
        self.assertEqual(len(planview_rows), 2)
        for r in planview_rows:
            self.assertIn('Floor Plan', r[2])

    def test_level_empty_name(self):
        """A level with an empty name produces plan-x.png."""
        levels = [{'name': '', 'kind': 'floor'}]
        rows = ra.plan(levels, [], [], False)
        plan_rows = [r for r in rows if r[1] == 'plan']
        self.assertEqual(len(plan_rows), 1)
        self.assertEqual(plan_rows[0][0], 'plan-x.png')

    def test_electrical_levels_hardcoded(self):
        """Electrical steps are always added for Lower and Main, even if not in levels."""
        levels = [{'name': 'Ground', 'kind': 'floor'}]
        rows = ra.plan(levels, [], [], False)
        electrical_rows = [r for r in rows if r[1] == 'electrical']
        self.assertEqual(len(electrical_rows), 2)
        self.assertEqual([r[2] for r in electrical_rows], ['Lower', 'Main'])

    def test_duplicate_file_names_across_kinds(self):
        """File names from different kinds must not collide."""
        levels = [{'name': 'Camera', 'kind': 'floor'}, {'name': 'Night', 'kind': 'floor'}]
        rows = ra.plan(levels, VIEWS, SHEETS, True)
        names = [r[0] for r in rows]
        self.assertEqual(len(names), len(set(names)), 'no duplicate file names across kinds')

    def test_readme_gallery_matches_the_plan(self):
        with open(os.path.join(SHOWCASE, 'phase-21-showcase.json'), encoding='utf-8') as f:
            script = json.load(f)
        cmds = script if isinstance(script, list) else script.get('commands', [])
        numbers, interiors = [], []
        for c in cmds:
            p = c.get('params', {}) if isinstance(c, dict) else {}
            if c.get('cmd') == 'sheet' and 'number' in p:
                numbers.append(p['number'])
            if c.get('cmd') == 'elevation' and 'room' in p and 'side' in p:
                interiors.append(f"{p['room']} {p['side'].capitalize()} Interior")
        self.assertEqual(len(numbers), 14)
        views = VIEWS[:6] + [{'name': n, 'id': f'v{6 + i}', 'kind': 'interior'} for i, n in enumerate(interiors)]
        sheets = [{'number': n, 'layout': n} for n in numbers]
        names = set(files(ra.plan(LEVELS, views, sheets, True, with_photo=True))) | {'contact-sheet.png', 'drawing-set.pdf'}
        with open(os.path.join(SHOWCASE, 'README.md'), encoding='utf-8') as f:
            readme = f.read()
        linked = re.findall(r'renders/([A-Za-z0-9._-]+)', readme)
        self.assertTrue(linked)
        for l in linked:
            self.assertIn(l, names, f'README links renders/{l}, which the tool does not write')
        for l in sorted(names - {'set.dxf', 'photo.dxf'} - {n for n in names if n.startswith('showcase.')}):
            self.assertIn(l, linked, f'the tool writes {l}, which the README does not list')
        for s in ('phase-21-showcase.json', 'plot', 'showcase-set.pdf'):
            self.assertIn(s, readme)


if __name__ == '__main__':
    unittest.main()

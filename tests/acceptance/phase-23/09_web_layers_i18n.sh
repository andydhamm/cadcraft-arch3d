#!/usr/bin/env bash
# Both apps: the web build starts in Home Design with the same visible panels (the driver constructs the app the way
# apps/cadcraft-web does, host "web"), and it still compiles. Carried forward: layering, exhaustive literals, assets,
# translations for every new label, the user guide's section, no GPU code below L5, no unsafe outside gpu-optin.
# needs: p23-ui-script, p23-view3d-panel, p23-workspaces, p23-arch-toolset, p23-start-page, p23-web, p23-docs-user-guide
set -uo pipefail
cd "$(dirname "$0")/../../.." || { echo 'FAIL: no repository root'; exit 1; }
python3 - "$(dirname "$0")" <<'PY' || exit 1
import os, sys
__file__ = os.path.join(os.path.abspath(sys.argv[1]), '09_web_layers_i18n.sh')
exec(open(os.path.join(os.path.dirname(__file__), 'p23lib.inc')).read())
res, out, _ = ui_script([{"inspect": True}, {"run": "workspace", "params": {"name": "Drafting"}}, {"inspect": True}], host='web')
v = view(res, 0)
op = open_panels(v)
if v.get('name') != 'Home Design' or v.get('toolsetTab') != 'Architecture' or v.get('startPage') is not True:
    fail(f"the web app must start in Home Design on the Architecture tab with the start page: {v.get('name')!r}, {v.get('toolsetTab')!r}, startPage {v.get('startPage')}")
if set(op) != {'toolSets', 'canvas', 'view3d', 'library', 'properties'}:
    fail(f"the web app's Home Design panels must match the native ones, got {sorted(map(str, op))}")
ok(res, 1, 'workspace Drafting (web)')
if view(res, 2).get('name') != 'Drafting':
    fail("the web app switches workspace too")
print("ok: the web app starts in Home Design with the same panels")
PY
grep -q 'workspace' apps/cadcraft-web/src/panel_layout.rs || { echo 'FAIL: the web panel layout storage does not keep the workspace'; exit 1; }
cargo xtask layers   || { echo 'FAIL: layers'; exit 1; }
cargo xtask literals || { echo 'FAIL: exhaustive struct literals'; exit 1; }
cargo xtask wasm     || { echo 'FAIL: the web build broke'; exit 1; }
cargo xtask assets   || { echo 'FAIL: assets'; exit 1; }
log=$(mktemp); trap 'rm -f "$log"' EXIT
cargo test -p cadcraft-ui-egui --lib -- translations_cover_commands_menus_tools_and_snap_labels >"$log" 2>&1 || { echo 'FAIL: translations'; tail -20 "$log"; exit 1; }
for label in 'Home Design' 'New Home Plan' 'Sample House' '3D View' 'Architecture' 'Doors and Windows' 'Rooms and Levels' 'Stairs and Railings' 'Roof and Ceilings' 'Foundation and Deck' 'Kitchen and Bath' 'Electrical and Lighting' 'Site and Terrain' 'Dimensions and Schedules' 'Views and Sheets' 'Set as Default' 'Replace from Library'; do
  grep -qP "^\\t\\Q$label\\E\\t\\S" crates/ui-egui/src/i18n/uk.tsv || { echo "FAIL: uk.tsv has no row for '$label'"; exit 1; }
done
grep -q '^## Home Design workspace' docs/arch3d/USER-GUIDE.md || { echo 'FAIL: docs/arch3d/USER-GUIDE.md has no "## Home Design workspace" section'; exit 1; }
grep -q 'workspace {"name": "Drafting"}' docs/arch3d/USER-GUIDE.md || { echo 'FAIL: the user guide does not show how to switch workspace'; exit 1; }
if grep -rn 'use wgpu\|use egui\|wgpu::' crates/arch3d/src crates/arch/src crates/render/src crates/geom/src crates/doc/src/arch crates/engine/src crates/io/src >/dev/null 2>&1; then
  echo 'FAIL: wgpu/egui below L5'; exit 1; fi
unsafe_sites=$(grep -rn 'unsafe {\|unsafe fn\|unsafe impl' crates apps --include=*.rs | grep -v '^crates/gpu-optin/' | head -5)
[ -z "$unsafe_sites" ] || { echo "FAIL: unsafe code outside crates/gpu-optin: $unsafe_sites"; exit 1; }
echo 'ok: web starts in Home Design; layers, literals, wasm, assets, translations, user guide, no GPU code below L5, no unsafe'
echo 'PASS 09'

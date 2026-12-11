#!/usr/bin/env bash
# Carried forward: layering, exhaustive literals, the web build, assets, translations; the guide's README names the
# driver's new step forms; USER-GUIDE.md says what render_all.py --full writes; the showcase README has no stale
# "not committed" line; the phase-26 guide test files live in tests/it; no GPU or egui code below L5; no unsafe outside
# gpu-optin.
# needs: p27-driver-label-visible, p27-driver-in-and-scroll-to, p27-see-plan-form, p27-guide-shot-rules, p27-docs-full-render, p27-fold-guide-tests
set -uo pipefail
cd "$(dirname "$0")/../../.." || { echo 'FAIL: no repository root'; exit 1; }
cargo xtask layers   || { echo 'FAIL: layers'; exit 1; }
cargo xtask literals || { echo 'FAIL: exhaustive struct literals'; exit 1; }
cargo xtask wasm     || { echo 'FAIL: the web build broke'; exit 1; }
cargo xtask assets   || { echo 'FAIL: assets'; exit 1; }
log=$(mktemp); trap 'rm -f "$log"' EXIT
cargo test -p cadcraft-ui-egui --lib -- translations_cover_commands_menus_tools_and_snap_labels >"$log" 2>&1 || { echo 'FAIL: translations'; tail -20 "$log"; exit 1; }
grep -q '1 passed' "$log" || { echo 'FAIL: the translations test did not run'; tail -5 "$log"; exit 1; }
readme=docs/arch3d/guide/README.md
for word in '"in"' '"to"' '"menu"' '"double"' 'not visible' 'popup' '"click": true'; do
  grep -qF -- "$word" "$readme" || { echo "FAIL: $readme does not describe $word"; exit 1; }
done
guide=docs/arch3d/USER-GUIDE.md
grep -qF -- '--full' "$guide" || { echo "FAIL: $guide does not say what render_all.py --full writes"; exit 1; }
if grep -rniF 'not committed' docs/arch3d/showcase/README.md >/dev/null 2>&1; then
  echo 'FAIL: docs/arch3d/showcase/README.md still has a "not committed" line'; exit 1; fi
left=$(ls crates/ui-egui/tests/guide_p26_*.rs 2>/dev/null | head -3)
[ -z "$left" ] || { echo "FAIL: the phase-26 guide tests must live under crates/ui-egui/tests/it (AGENTS rule 30), still at: $left"; exit 1; }
for t in guide_p26_04_windows guide_p26_06_levels guide_p26_09_ceilings guide_p26_12_13_kitchen guide_p26_15_materials guide_p26_23_sun; do
  [ -f "crates/ui-egui/tests/it/$t.rs" ] || { echo "FAIL: crates/ui-egui/tests/it/$t.rs is missing"; exit 1; }
done
if grep -rn 'use wgpu\|use egui\|wgpu::' crates/arch3d/src crates/arch/src crates/render/src crates/geom/src crates/doc/src/arch crates/engine/src crates/io/src >/dev/null 2>&1; then
  echo 'FAIL: wgpu/egui below L5'; exit 1; fi
unsafe_sites=$(grep -rn 'unsafe {\|unsafe fn\|unsafe impl' crates apps --include=*.rs | grep -v '^crates/gpu-optin/' | head -5)
[ -z "$unsafe_sites" ] || { echo "FAIL: unsafe code outside crates/gpu-optin: $unsafe_sites"; exit 1; }
echo 'ok: layers, literals, wasm, assets, translations, the guide README, USER-GUIDE --full, showcase README, tests/it, no GPU code below L5, no unsafe'
echo 'PASS 06'

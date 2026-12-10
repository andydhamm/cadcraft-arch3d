#!/usr/bin/env bash
# Carried forward: layering, exhaustive literals, the web build, assets, translations; the guide's README names
# the new steps and the text rule; no GPU or egui code below L5; no unsafe outside gpu-optin.
# needs: p26-guide-text-rule, p26-plan-ends-above-command-line, p26-painter-library-and-3d, p26-refusal-sentence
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
for word in '"see"' '"keyword"' 'CADCRAFT_GUIDE_SECTIONS' 'types a value'; do
  grep -qF -- "$word" "$readme" || { echo "FAIL: $readme does not describe $word"; exit 1; }
done
if grep -rn 'use wgpu\|use egui\|wgpu::' crates/arch3d/src crates/arch/src crates/render/src crates/geom/src crates/doc/src/arch crates/engine/src crates/io/src >/dev/null 2>&1; then
  echo 'FAIL: wgpu/egui below L5'; exit 1; fi
unsafe_sites=$(grep -rn 'unsafe {\|unsafe fn\|unsafe impl' crates apps --include=*.rs | grep -v '^crates/gpu-optin/' | head -5)
[ -z "$unsafe_sites" ] || { echo "FAIL: unsafe code outside crates/gpu-optin: $unsafe_sites"; exit 1; }
echo 'ok: layers, literals, wasm, assets, translations, the guide README, no GPU code below L5, no unsafe'
echo 'PASS 08'

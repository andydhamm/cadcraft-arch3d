#!/usr/bin/env bash
# Carry-forward: layers, shared-struct literals, the web build, the translation table, the earlier library checks' own tests.
# needs: every phase-30 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
cargo xtask layers >/tmp/p30-layers.log 2>&1 || { tail -30 /tmp/p30-layers.log; fail 'cargo xtask layers'; }
cargo xtask literals >/tmp/p30-literals.log 2>&1 || { tail -30 /tmp/p30-literals.log; fail 'cargo xtask literals'; }
cargo xtask wasm >/tmp/p30-wasm.log 2>&1 || { tail -30 /tmp/p30-wasm.log; fail 'cargo xtask wasm'; }
cargo xtask assets >/tmp/p30-assets.log 2>&1 || { tail -30 /tmp/p30-assets.log; fail 'cargo xtask assets'; }
cargo test -q -p cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels >/tmp/p30-i18n.log 2>&1 || { tail -30 /tmp/p30-i18n.log; fail 'a command label, menu path or tool label has no uk.tsv row'; }
grep -q 'test result: ok. [1-9]' /tmp/p30-i18n.log || fail 'the translation test did not run'
cargo test -q -p cadcraft-engine scene_cache_equals_full >/tmp/p30-cache.log 2>&1 || { tail -40 /tmp/p30-cache.log; fail 'the scene cache is no longer the full build'; }
grep -q 'test result: ok. [1-9]' /tmp/p30-cache.log || fail 'no scene cache test ran'
cargo test -q -p cadcraft-engine --test ifc_step_grammar >/tmp/p30-ifc.log 2>&1 || { tail -40 /tmp/p30-ifc.log; fail 'the IFC grammar test'; }
grep -q 'test result: ok. [1-9]' /tmp/p30-ifc.log || fail 'no IFC grammar test ran'
cargo test -q -p cadcraft-arch library >/tmp/p30-arch.log 2>&1 || { tail -40 /tmp/p30-arch.log; fail 'the arch library tests'; }
grep -q 'test result: ok. [1-9]' /tmp/p30-arch.log || fail 'no arch library test ran'
python3 tests/acceptance/phase-14/01_catalog_and_icons.py >/tmp/p30-p14-01.log 2>&1 || { tail -20 /tmp/p30-p14-01.log; fail 'phase-14 check 01 (nine categories, nine finishes, sample set) no longer passes'; }
echo PASS

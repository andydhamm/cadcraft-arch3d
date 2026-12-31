#!/usr/bin/env bash
# The unit tests of the trusses and of the whole frame, then the carry-forward: the cached frame is the
# full one, layers, literals, the web build, assets, translations and the scene cache.
# A stub fails: a module without tests; any carry-forward step red.
# needs: every phase-34 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
L=$(mktemp -d); trap 'rm -rf "$L"' EXIT
has() { grep -q 'test result: ok. [1-9]' "$1" || fail "$2: no test ran"; }
cargo test -q -p cadcraft-doc --lib frame:: >$L/doc.log 2>&1 || { tail -30 $L/doc.log; fail 'the stored settings (cadcraft-doc frame::)'; }
has $L/doc.log 'cadcraft-doc frame::'
cargo test -q -p cadcraft-arch --lib frame:: >$L/arch.log 2>&1 || { tail -40 $L/arch.log; fail 'the frame and its trusses (cadcraft-arch frame::)'; }
has $L/arch.log 'cadcraft-arch frame::'
cargo test -q -p cadcraft-arch3d --test incremental_equals_full >$L/incr.log 2>&1 || { tail -40 $L/incr.log; fail 'the incremental 3D build is no longer the full build'; }
cargo xtask layers >$L/layers.log 2>&1 || { tail -30 $L/layers.log; fail 'cargo xtask layers'; }
cargo xtask literals >$L/literals.log 2>&1 || { tail -30 $L/literals.log; fail 'cargo xtask literals'; }
cargo xtask wasm >$L/wasm.log 2>&1 || { tail -30 $L/wasm.log; fail 'cargo xtask wasm'; }
cargo xtask assets >$L/assets.log 2>&1 || { tail -30 $L/assets.log; fail 'cargo xtask assets'; }
cargo test -q -p cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels >$L/i18n.log 2>&1 || { tail -30 $L/i18n.log; fail 'a command label, menu path or tool label has no uk.tsv row'; }
grep -q 'test result: ok. [1-9]' $L/i18n.log || fail 'the translation test did not run'
cargo test -q -p cadcraft-engine --test scene_cache_equals_full >$L/cache.log 2>&1 || { tail -40 $L/cache.log; fail 'the scene cache is no longer the full build'; }
echo PASS

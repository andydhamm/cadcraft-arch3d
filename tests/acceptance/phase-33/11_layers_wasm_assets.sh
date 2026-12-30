#!/usr/bin/env bash
# Phase 33's own unit tests (the stored changes, the count, the changes laid on the frame), then the carry-forward: the cached frame is the
# full one, layers, literals, the web build, assets, translations and the scene cache.
# A stub fails: a module without tests; any carry-forward step red.
# needs: every phase-33 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
L=$(mktemp -d); trap 'rm -rf "$L"' EXIT
has() { grep -q 'test result: ok. [1-9]' "$1" || fail "$2: no test ran"; }
cargo test -q -p cadcraft-doc --lib frame_edits >$L/doc.log 2>&1 || { tail -30 $L/doc.log; fail 'the stored changes (cadcraft-doc frame_edits)'; }
has $L/doc.log 'cadcraft-doc frame_edits'
cargo test -q -p cadcraft-arch --lib frame:: >$L/arch.log 2>&1 || { tail -40 $L/arch.log; fail 'the frame, its count and its changes (cadcraft-arch frame::)'; }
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

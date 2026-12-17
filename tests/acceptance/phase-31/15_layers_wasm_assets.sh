#!/usr/bin/env bash
# Phase 31's own unit tests (the exact style table and the mark codec in crates/doc/src/arch/opening_type.rs; the IFC
# operation values; the opening property tests with projecting windows; the 3D cache with typed openings), then the
# carry-forward: layers, shared-struct literals, the web build, assets (the phase-30 fixture drawings have their
# ATTRIBUTION.md rows), the translation table (new type fields and tool options) and the scene cache.
# A stub fails: no opening_type module tests; any carry-forward step red.
# needs: every phase-31 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
cargo test -q -p cadcraft-doc --lib opening_type >/tmp/p31-table.log 2>&1 || { tail -30 /tmp/p31-table.log; fail 'the opening type table and mark tests (cadcraft-doc opening_type)'; }
grep -q 'test result: ok. [1-9]' /tmp/p31-table.log || fail 'no test of the opening type table and marks ran (crates/doc/src/arch/opening_type.rs, module opening_type)'
cargo test -q -p cadcraft-io --lib ifc >/tmp/p31-ifc.log 2>&1 || { tail -40 /tmp/p31-ifc.log; fail 'the IFC tests (door operation and window partitioning)'; }
grep -q 'test result: ok. [1-9]' /tmp/p31-ifc.log || fail 'no IFC test ran'
cargo test -q -p cadcraft-arch --test property_openings >/tmp/p31-prop.log 2>&1 || { tail -40 /tmp/p31-prop.log; fail 'the opening property tests (plan symbols of every type)'; }
cargo test -q -p cadcraft-arch3d --test incremental_equals_full >/tmp/p31-incr.log 2>&1 || { tail -40 /tmp/p31-incr.log; fail 'the incremental 3D build is no longer the full build (typed and projecting openings)'; }
cargo xtask layers >/tmp/p31-layers.log 2>&1 || { tail -30 /tmp/p31-layers.log; fail 'cargo xtask layers'; }
cargo xtask literals >/tmp/p31-literals.log 2>&1 || { tail -30 /tmp/p31-literals.log; fail 'cargo xtask literals'; }
cargo xtask wasm >/tmp/p31-wasm.log 2>&1 || { tail -30 /tmp/p31-wasm.log; fail 'cargo xtask wasm'; }
cargo xtask assets >/tmp/p31-assets.log 2>&1 || { tail -30 /tmp/p31-assets.log; fail 'cargo xtask assets'; }
cargo test -q -p cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels >/tmp/p31-i18n.log 2>&1 || { tail -30 /tmp/p31-i18n.log; fail 'a command label, menu path or tool label has no uk.tsv row'; }
grep -q 'test result: ok. [1-9]' /tmp/p31-i18n.log || fail 'the translation test did not run'
cargo test -q -p cadcraft-engine --test scene_cache_equals_full >/tmp/p31-cache.log 2>&1 || { tail -40 /tmp/p31-cache.log; fail 'the scene cache is no longer the full build'; }
echo PASS

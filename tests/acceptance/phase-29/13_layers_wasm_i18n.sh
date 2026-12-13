#!/usr/bin/env bash
# Carry-forward: layers, shared-struct literals, the web build, the translation table, the older picture tests.
# needs: every phase-29 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
cargo xtask layers >/tmp/p29-layers.log 2>&1 || { tail -30 /tmp/p29-layers.log; fail 'cargo xtask layers'; }
cargo xtask literals >/tmp/p29-literals.log 2>&1 || { tail -30 /tmp/p29-literals.log; fail 'cargo xtask literals'; }
cargo xtask wasm >/tmp/p29-wasm.log 2>&1 || { tail -30 /tmp/p29-wasm.log; fail 'cargo xtask wasm'; }
cargo test -q -p cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels >/tmp/p29-i18n.log 2>&1 || { tail -30 /tmp/p29-i18n.log; fail 'a command label, menu path or tool label has no uk.tsv row'; }
grep -q 'test result: ok. [1-9]' /tmp/p29-i18n.log || fail 'the translation test did not run'
# Operator 12-13: the whole suite at full parallelism (950 tests, each with its own lavapipe device) took 25 GB and was
# OOM-killed on a 30 GB host; the path tracer's slow adaptive tests are not this phase's.
cargo test -q -p cadcraft-render3d -- --skip pathtrace --test-threads=4 >/tmp/p29-render3d.log 2>&1 || { tail -40 /tmp/p29-render3d.log; fail 'the render3d tests (shaders, light, shadow)'; }
cargo test -q -p cadcraft-arch join >/tmp/p29-join.log 2>&1 || { tail -40 /tmp/p29-join.log; fail 'the wall join tests'; }
grep -q 'test result: ok. [1-9]' /tmp/p29-join.log || fail 'no wall join test ran'
echo PASS

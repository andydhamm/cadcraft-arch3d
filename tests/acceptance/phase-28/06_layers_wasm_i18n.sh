#!/usr/bin/env bash
# Carry-forward: layers, shared-struct literals, the web build, the translation table and hostile drag input.
# needs: every phase-28 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
cargo xtask layers >/tmp/p28-layers.log 2>&1 || { tail -30 /tmp/p28-layers.log; fail 'cargo xtask layers'; }
cargo xtask literals >/tmp/p28-literals.log 2>&1 || { tail -30 /tmp/p28-literals.log; fail 'cargo xtask literals'; }
cargo xtask wasm >/tmp/p28-wasm.log 2>&1 || { tail -30 /tmp/p28-wasm.log; fail 'cargo xtask wasm'; }
cargo test -q -p cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels >/tmp/p28-i18n.log 2>&1 || { tail -30 /tmp/p28-i18n.log; fail 'a command label, menu path or tool label has no uk.tsv row'; }
grep -q 'test result: ok. [1-9]' /tmp/p28-i18n.log || fail 'the translation test did not run'
cargo test -q -p cadcraft-engine arch_drag >/tmp/p28-drag.log 2>&1 || { tail -40 /tmp/p28-drag.log; fail 'the engine arch_drag tests (hostile input included)'; }
grep -q 'test result: ok. [1-9]' /tmp/p28-drag.log || fail 'no engine arch_drag test ran'
echo PASS

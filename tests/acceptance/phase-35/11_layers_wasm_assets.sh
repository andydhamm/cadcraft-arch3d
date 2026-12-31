#!/usr/bin/env bash
# The unit tests of the table, the bar and the new commands, then the carry-forward: layers, literals, the web build, assets, the
# translations of every label, and the scene cache.
# A stub fails: a module without tests; any carry-forward step red.
# needs: every phase-35 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
L=$(mktemp -d); trap 'rm -rf "$L"' EXIT
has() { grep -q 'test result: ok. [1-9]' "$1" || fail "$2: no test ran"; }
cargo test -q -p cadcraft-ui-egui --lib edit_actions:: >$L/table.log 2>&1 || { tail -40 $L/table.log; fail 'the table of the edit toolbar (cadcraft-ui-egui edit_actions::)'; }
has $L/table.log 'cadcraft-ui-egui edit_actions::'
cargo test -q -p cadcraft-ui-egui --lib edit_bar:: >$L/bar.log 2>&1 || { tail -40 $L/bar.log; fail 'the bar (cadcraft-ui-egui edit_bar::)'; }
has $L/bar.log 'cadcraft-ui-egui edit_bar::'
for m in each like opening_center opening_join wall_length next; do
  cargo test -q -p cadcraft-engine --lib cmd::arch::$m:: >$L/$m.log 2>&1 || { tail -40 $L/$m.log; fail "the command's tests (cadcraft-engine cmd::arch::$m)"; }
  has $L/$m.log "cadcraft-engine cmd::arch::$m"
done
cargo xtask layers >$L/layers.log 2>&1 || { tail -30 $L/layers.log; fail 'cargo xtask layers'; }
cargo xtask literals >$L/literals.log 2>&1 || { tail -30 $L/literals.log; fail 'cargo xtask literals'; }
cargo xtask wasm >$L/wasm.log 2>&1 || { tail -30 $L/wasm.log; fail 'cargo xtask wasm'; }
cargo xtask assets >$L/assets.log 2>&1 || { tail -30 $L/assets.log; fail 'cargo xtask assets'; }
cargo test -q -p cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels >$L/i18n.log 2>&1 || { tail -30 $L/i18n.log; fail 'a command label, menu path or tool label has no uk.tsv row'; }
has $L/i18n.log 'the translation test'
cargo test -q -p cadcraft-ui-egui chinese_menus_and_commands_are_fully_translated >$L/zh.log 2>&1 || { tail -30 $L/zh.log; fail 'a command label or menu path has no zh.tsv row'; }
has $L/zh.log 'the Chinese translation test'
cargo test -q -p cadcraft-engine --test scene_cache_equals_full >$L/cache.log 2>&1 || { tail -40 $L/cache.log; fail 'the scene cache is no longer the full build'; }
echo PASS

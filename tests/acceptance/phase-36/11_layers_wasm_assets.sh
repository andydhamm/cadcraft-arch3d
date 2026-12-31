#!/usr/bin/env bash
# The unit tests of the list, its commands, the panel and the bars, then the carry-forward: layers, literals, the web build, assets, the
# translations of every label, and the scene cache.
# A stub fails: a module without tests; any carry-forward step red.
# needs: every phase-36 segment
set -u
fail() { echo "FAIL: $1"; exit 1; }
L=$(mktemp -d); trap 'rm -rf "$L"' EXIT
has() { grep -q 'test result: ok. [1-9]' "$1" || fail "$2: no test ran"; }
unit() {
  cargo test -q -p "$1" --lib "$2::" >"$L/unit.log" 2>&1 || { tail -40 "$L/unit.log"; fail "the unit tests of $1 $2"; }
  has "$L/unit.log" "$1 $2"
}
unit cadcraft-doc arch::project
unit cadcraft-engine cmd::arch::project
for m in project_browser project_pictures toolbars edit_actions; do unit cadcraft-ui-egui "$m"; done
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

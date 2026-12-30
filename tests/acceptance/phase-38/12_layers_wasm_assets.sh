#!/usr/bin/env bash
# Phase 38's own unit tests (the wall types of the model, the layers in plan, the moved walls, the commands, the clipboard, the
# IFC layers, the window), then the carry-forward: crate layers, shared-struct literals, the web build, assets, the
# translation table and the scene cache.
# A stub fails: no tests of its own; any carry-forward step red.
set -u
fail() { echo "FAIL: $1"; exit 1; }
own() { # crate, filter, what
  cargo test -q -p "$1" --lib "$2" >/tmp/p38-own.log 2>&1 || { tail -40 /tmp/p38-own.log; fail "$3"; }
  grep -q 'test result: ok. [1-9]' /tmp/p38-own.log || fail "no test ran: $3"
}
own cadcraft-doc wall_type 'the wall types of the model'
own cadcraft-arch wall_layers 'the layers in plan'
own cadcraft-arch wall_shift 'the walls that move with their type'
own cadcraft-arch3d wall_faces 'the outer layers in 3D'
own cadcraft-render arch_layers 'the layers as a plan draws them'
own cadcraft-engine walltype 'the commands'
own cadcraft-engine wall_clip 'walls on the clipboard'
own cadcraft-io ifc::materials 'the layers in IFC'
own cadcraft-ui-egui wall_types 'the window'
for step in layers literals wasm assets; do
  cargo xtask $step >/tmp/p38-$step.log 2>&1 || { tail -30 /tmp/p38-$step.log; fail "cargo xtask $step"; }
done
own cadcraft-ui-egui translations_cover_commands_menus_tools_and_snap_labels 'a command label, menu path or tool label has no uk.tsv row'
cargo test -q -p cadcraft-engine --test scene_cache_equals_full >/tmp/p38-cache.log 2>&1 || { tail -40 /tmp/p38-cache.log; fail 'the scene cache is no longer the full build'; }
echo PASS

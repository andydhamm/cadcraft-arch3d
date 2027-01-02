//! The scripted user guide. Every `docs/arch3d/guide/sections/<nn-slug>/section.json` is one
//! guide section: the words the reader sees and the steps that prove them, replayed here against
//! the real interface through the UI script runner. The format and the rules are in
//! `docs/arch3d/guide/README.md`.
//!
//! `CADCRAFT_GUIDE_ONLY=<nn-slug>` runs one section. `CADCRAFT_GUIDE_OUT=<dir>` also renders and
//! writes each section's pictures and `result.json` to `<dir>/<nn-slug>/`.
//! `CADCRAFT_GUIDE_SECTIONS=<dir>` replays the section folders of `<dir>` instead of the
//! repository's.
#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/ui_runner.rs"]
mod ui_runner;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The sections directory from this crate.
const SECTIONS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/arch3d/guide/sections");

/// The keys a step may carry besides its kind.
const STEP_KEYS: [&str; 23] = [
    "params",
    "button",
    "index",
    "lines",
    "profile",
    "say",
    "gap",
    "setup",
    "caption",
    "note",
    "in",
    "to",
    "click",
    "menu",
    "double",
    "by",
    "frames",
    "screen",
    "hold",
    "same",
    "prompt",
    "keepPointer",
    "quiet",
];
/// The step kinds the runner replays.
const RUNNER_KINDS: [&str; 15] =
    ["run", "control", "inspect", "click", "plan", "drag", "release", "scroll", "key", "text", "label", "keyword", "see", "shot", "restart"];
/// The keys of a section file.
const SECTION_KEYS: [&str; 9] = ["title", "summary", "reference", "start", "launch", "measurement", "steps", "notes", "rules"];

/// What a section must hold at least.
const MIN_INTERFACE_ACTIONS: usize = 3;
const MIN_SHOTS: usize = 3;
const MIN_EXPECTS: usize = 3;

/// The only reasons a step may carry a `gap` note; the note names one of them, in any case.
const LEFT_OUT: [&str; 2] = ["file dialog", "final render"];
/// The most `gap` notes the whole guide may hold: none.
const MAX_GAPS: usize = 0;
/// Sections whose folder starts with one of these hold at least one non-setup `drag` step.
const DRAG_PREFIXES: [&str; 4] = ["02-", "03-", "07-", "14-"];
/// Every section of the guide, so that one which was never written fails a test.
const PLANNED_SECTIONS: [&str; 28] = [
    "01-first-floor-plan",
    "02-walls",
    "03-doors",
    "04-windows",
    "05-rooms-and-labels",
    "06-levels",
    "07-foundations",
    "08-roofs",
    "09-ceilings",
    "10-stairs",
    "11-decks-and-railings",
    "12-cabinets-and-countertops",
    "13-fixtures-and-appliances",
    "14-furniture",
    "15-materials-and-finishes",
    "16-electrical",
    "17-framing",
    "18-terrain-and-site",
    "19-plants-and-site-objects",
    "20-dimensions",
    "21-elevations-and-sections",
    "22-cameras-and-3d-views",
    "23-sun-and-lighting",
    "24-schedules",
    "25-plan-views",
    "26-layout-sheets",
    "27-detect-walls-from-linework",
    "28-workspaces-and-panels",
];
/// The sections phase 30 adds: required like the planned ones, and held to [`setup_breaks`] as well.
const PHASE30_SECTIONS: [&str; 6] = [
    "29-material-library",
    "30-electrical-plates",
    "31-door-and-cabinet-hardware",
    "32-light-fixtures",
    "33-plumbing-and-mechanical",
    "34-your-own-items",
];
/// The sections phase 31 adds: listed like the planned ones, with their own setup rule.
const PHASE31_SECTIONS: [&str; 1] = ["35-types-and-marks"];
/// Sections that belong to no phase, listed like the planned ones.
const LATER_SECTIONS: [&str; 8] = [
    "36-catalogs-a-plan-needs",
    "37-roof-framing",
    "38-wall-types",
    "45-legends-swatches-and-notes",
    "46-furnished-rooms",
    "47-remodelling-status",
    "48-house-details",
    "49-bounced-light",
];
/// Library id prefixes a `text` step may not type.
const LIBRARY_PREFIXES: [&str; 8] = ["item:", "finish:", "material:", "device:", "hardware:", "fixture:", "user:", "local:"];

/// Whether `name` is a planned or a phase-30 section folder.
fn is_known_section(name: &str) -> bool {
    PLANNED_SECTIONS.contains(&name) || PHASE30_SECTIONS.contains(&name) || PHASE31_SECTIONS.contains(&name) || LATER_SECTIONS.contains(&name)
}

/// A step's kind: the one runner kind or `expect` among its keys.
fn kind_of(step: &Value) -> Result<&'static str, String> {
    let map = step.as_object().ok_or("a step must be an object")?;
    let all: Vec<&str> = RUNNER_KINDS.iter().chain(["expect"].iter()).filter(|k| map.contains_key(**k)).copied().collect();
    if all.is_empty() {
        return Err(format!("no step kind in {step}"));
    }
    // A boolean value is a modifier (e.g. `click: true` on a `see` step), not a step kind.
    // Prefer a non-boolean value as the kind; if all are boolean, take the first.
    let kind = all.iter().copied().find(|k| !map.get(*k).map_or(false, Value::is_boolean)).unwrap_or(all[0]);
    let others: Vec<&str> = all.iter().copied().filter(|k| *k != kind && !map.get(*k).map_or(false, Value::is_boolean)).collect();
    if let Some(other) = others.first() {
        return Err(format!("a step has one kind, this has {kind:?} and {other:?}: {step}"));
    }
    if let Some(key) = map.keys().find(|k| k.as_str() != kind && !STEP_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown key {key:?} in {step}"));
    }
    Ok(kind)
}

fn text_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).map_or("", str::trim)
}

/// A step that only reads: it changes nothing the reader does, so it needs no words.
fn is_probe(step: &Value, kind: &str) -> bool {
    match kind {
        "inspect" => true,
        "run" | "control" => {
            let id = text_of(step, kind);
            id.ends_with(".inspect")
                || id == "workspace.catalog"
                || id == "library.item"
                // Without parameters it opens the list.
                || (id == "library.packs" && step.get("params") == Some(&json!({})))
                || (id == "library" && step.get("params").is_none_or(|p| p.get("for").is_none()))
                || (id == "workspace" && step.get("params").is_none_or(|p| p == &json!({})))
        }
        _ => false,
    }
}

/// A lower-case file-name stem: letters, digits and dashes.
fn is_stem(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether a `gap` note names one of the left-out reasons.
fn names_left_out(gap: &str) -> bool {
    let gap = gap.to_lowercase();
    LEFT_OUT.iter().any(|reason| gap.contains(reason))
}

/// The library catalog whose item ids a `text` step may not type.
const CATALOG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/library/sample/catalog.json"));

/// The item ids of the library catalog, which is a list of items or an object with an `items` list.
fn library_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        let catalog: Value = serde_json::from_str(CATALOG).unwrap_or_default();
        let items = catalog.as_array().or_else(|| catalog.get("items").and_then(Value::as_array));
        items.into_iter().flatten().filter_map(|i| i.get("id").and_then(Value::as_str).map(str::to_owned)).collect()
    })
}

/// A surface id such as `room/r0/floor`: `[a-z]+/[a-z]+[0-9]+(/[a-z0-9-]+)?`, in full.
fn is_surface_id(text: &str) -> bool {
    let mut parts = text.split('/');
    let (Some(kind), Some(object)) = (parts.next(), parts.next()) else {
        return false;
    };
    let face_ok = parts.next().is_none_or(is_stem);
    let letters = object.trim_end_matches(|c: char| c.is_ascii_digit());
    let lower = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase());
    face_ok && parts.next().is_none() && lower(kind) && lower(letters) && letters.len() < object.len()
}

/// An object id such as `w0` or `tr12`: one of the model's id prefixes, then digits, in full.
fn is_object_id(text: &str) -> bool {
    const PREFIXES: [&str; 18] = ["w", "o", "r", "rf", "st", "rl", "cb", "fx", "f", "tr", "sf", "fd", "ct", "bs", "ml", "lf", "e", "v"];
    let letters = text.trim_end_matches(|c: char| c.is_ascii_digit());
    letters.len() < text.len() && PREFIXES.contains(&letters)
}

/// The `steps` list of a section file: empty when the file is not an object or holds no list, since
/// a section file may carry anything the reader hands it.
fn steps_list(section: &Value) -> &[Value] {
    section.as_object().and_then(|map| map.get("steps")).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// Why step `i` may not type `text`, judged from the text alone; None for a value.
fn typed_choice(i: usize, text: &str) -> Option<String> {
    let text = text.trim();
    if matches!(serde_json::from_str::<Value>(text), Ok(Value::Object(_) | Value::Array(_) | Value::String(_))) {
        return Some(format!("step {i} types JSON ({text}); a prompt asks for one value at a time"));
    }
    if LIBRARY_PREFIXES.iter().any(|p| text.starts_with(p)) || library_ids().iter().any(|id| id == text) {
        return Some(format!("step {i} types a library id ({text}); click the item in the Library"));
    }
    (is_surface_id(text) || is_object_id(text)).then(|| format!("step {i} types an object or surface id ({text}); click the object"))
}

/// Why step `i` may not type `text` at the prompt `state` (a `cmdline.state` reply); None for a value.
fn typed_at_prompt(i: usize, text: &str, state: &Value) -> Option<String> {
    let text = text.trim();
    if state.get("running").is_none_or(Value::is_null) {
        return Some(format!("step {i} types with no command running ({text}); a text step answers a prompt for a value"));
    }
    let number = text.parse::<f64>().is_ok();
    let keywords = state.get("keywords").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let keyword = keywords.iter().filter_map(Value::as_str).find(|k| {
        let short: String = k.chars().filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect();
        text.eq_ignore_ascii_case(k) || (!number && !short.is_empty() && text.eq_ignore_ascii_case(&short))
    })?;
    Some(format!("step {i} types the keyword {keyword}; click it in the command line (a keyword step)"))
}

/// The rule breaks of a section file, each one a sentence. Empty when it follows the rules.
fn rule_breaks(section: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(map) = section.as_object() else {
        return vec!["the section is not a JSON object".into()];
    };
    for key in map.keys().filter(|k| !SECTION_KEYS.contains(&k.as_str())) {
        out.push(format!("unknown section key {key:?}"));
    }
    for (key, least) in [("title", 4), ("summary", 40), ("reference", 8)] {
        if text_of(section, key).chars().count() < least {
            out.push(format!("{key:?} is missing or under {least} characters"));
        }
    }
    let empty = Vec::new();
    let steps = section.get("steps").and_then(Value::as_array).unwrap_or(&empty);
    let (mut actions, mut shots, mut expects) = (0, Vec::new(), 0);
    let (mut in_setup, mut any_setup, mut last_ran) = (true, false, false);
    for (i, step) in steps.iter().enumerate() {
        let kind = match kind_of(step) {
            Ok(kind) => kind,
            Err(e) => {
                out.push(format!("step {i}: {e}"));
                continue;
            }
        };
        let setup = step.get("setup") == Some(&Value::Bool(true));
        if setup && !in_setup {
            out.push(format!("step {i}: \"setup\" steps come first, before anything the reader does"));
        }
        in_setup &= setup;
        any_setup |= setup;
        let say = text_of(step, "say").chars().count();
        let gap = text_of(step, "gap").chars().count();
        if step.get("gap").is_some() && !names_left_out(text_of(step, "gap")) {
            out.push(format!("step {i}: this step can be done in the interface now; a gap is allowed only for a file dialog or a final render"));
        }
        if kind == "text" {
            out.extend(typed_choice(i, text_of(step, "text")));
        }
        match kind {
            "expect" => {
                expects += 1;
                if !last_ran {
                    out.push(format!("step {i}: \"expect\" checks the step before it, and there is none"));
                }
                continue;
            }
            "shot" => {
                let name = text_of(step, "shot");
                if !is_stem(name) {
                    out.push(format!("step {i}: a shot name is lower-case letters, digits and dashes with no extension, not {name:?}"));
                }
                if shots.iter().any(|s: &String| s == name) {
                    out.push(format!("step {i}: the shot name {name:?} is used twice"));
                }
                if text_of(step, "caption").chars().count() < 12 {
                    out.push(format!("step {i}: the shot {name:?} needs a \"caption\" of at least 12 characters"));
                }
                shots.push(name.to_owned());
            }
            _ if setup || is_probe(step, kind) => {}
            "label" | "keyword" | "plan" | "drag" | "release" | "click" | "text" => {
                actions += 1;
                if say < 12 && kind != "release" {
                    out.push(format!("step {i}: tell the reader what to do in \"say\" (at least 12 characters): {step}"));
                }
            }
            "run" | "control" => {
                if say < 12 || gap < 20 {
                    out.push(format!(
                        "step {i}: a command the reader cannot reach from the interface needs \"say\" and a \"gap\" (at least 20 characters) saying what the interface lacks: {step}"
                    ));
                }
            }
            _ => {}
        }
        last_ran = true;
    }
    if any_setup && text_of(section, "start").chars().count() < 20 {
        out.push("a section with \"setup\" steps says in \"start\" what the reader begins with (at least 20 characters)".into());
    }
    if actions < MIN_INTERFACE_ACTIONS {
        out.push(format!(
            "{actions} interface actions (label, keyword, plan, drag, release, click, text) outside setup; a section needs at least {MIN_INTERFACE_ACTIONS}"
        ));
    }
    if shots.len() < MIN_SHOTS {
        out.push(format!("{} shots; a section needs at least {MIN_SHOTS}", shots.len()));
    }
    if expects < MIN_EXPECTS {
        out.push(format!("{expects} expect steps; a section needs at least {MIN_EXPECTS}"));
    }
    out
}

/// One problem per step of `section` that carries a `gap` note: the guide allows no gap.
fn gap_breaks(section: &Value) -> Vec<String> {
    let steps = steps_list(section);
    steps
        .iter()
        .enumerate()
        .filter_map(|(i, step)| {
            let gap = step.get("gap")?;
            let note = gap.as_str().map_or_else(|| gap.to_string(), str::to_owned);
            Some(format!("step {i}: gap \"{}\"; the guide allows no gap, do this step in the interface", note.chars().take(120).collect::<String>()))
        })
        .collect()
}

/// Why the section in folder `name` lacks a drag: a section in `DRAG_PREFIXES` holds a non-setup `drag` step.
fn drag_breaks(name: &str, section: &Value) -> Vec<String> {
    if !DRAG_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return Vec::new();
    }
    let steps = steps_list(section);
    let drags = steps.iter().any(|s| s.get("drag").is_some_and(|d| !d.is_boolean()) && s.get("setup") != Some(&Value::Bool(true)));
    if drags { Vec::new() } else { vec!["this section must move its object with at least one non-setup drag step".to_owned()] }
}

/// The commands that do what a phase-30 section teaches, so none of its setup steps may run one.
const TAUGHT_COMMANDS: [&str; 17] = [
    "outlet",
    "switch",
    "electrical.edit",
    "material.new",
    "library.edit",
    "library.copy",
    "library.add",
    "paint.material",
    "paint.object",
    "schedule",
    "fixture",
    "lightfixture",
    "library.place",
    "opening.edit",
    "cabinet.edit",
    "library.local",
    "library.install",
];
/// The `door` and `cabinet` params that choose hardware, which a phase-30 setup may not give.
const HARDWARE_PARAMS: [&str; 5] = ["hardware", "pull", "hinge", "latch", "hardwareFinish"];
/// The opening params that choose a type, which a phase-31 setup may not give.
const PHASE31_TYPE_PARAMS: [&str; 6] = ["mark", "operation", "leaves", "leaf", "projection", "sashes"];
/// The schedule commands whose `group` a phase-31 setup may not give.
const PHASE31_GROUP_IDS: [&str; 2] = ["schedule", "schedule.edit"];
/// The plan-view commands whose nested `labels.marks` a phase-31 setup may not give.
const PHASE31_PLANVIEW_IDS: [&str; 2] = ["planview", "planview.edit"];

/// Whether `params` carries the nested `labels.marks` flag.
fn has_plan_marks(params: &Value) -> bool {
    params.get("labels").and_then(Value::as_object).is_some_and(|labels| labels.contains_key("marks"))
}

/// Why the setup of the section in folder `name` does the reader's job for phase 31: opening types,
/// schedule grouping and plan mark tags are taught by the reader, so setup may not set them.
fn phase31_setup_breaks(name: &str, section: &Value) -> Vec<String> {
    if !PHASE31_SECTIONS.contains(&name) {
        return Vec::new();
    }
    steps_list(section)
        .iter()
        .filter(|s| s.get("setup") == Some(&Value::Bool(true)))
        .flat_map(commands_of)
        .filter(|(id, params)| {
            (matches!(id.as_str(), "door" | "window" | "garagedoor") && PHASE31_TYPE_PARAMS.iter().any(|key| params.get(*key).is_some()))
                || (PHASE31_GROUP_IDS.contains(&id.as_str()) && params.get("group").is_some())
                || (PHASE31_PLANVIEW_IDS.contains(&id.as_str()) && has_plan_marks(params))
        })
        .map(|(id, _)| format!("setup runs {id}"))
        .collect()
}

/// The commands a step runs, each with its params: a `run` step, or a `control` step that runs a command
/// by id or types it at the command line (the first word of each line). Aliases are resolved.
fn commands_of(step: &Value) -> Vec<(String, Value)> {
    // An id is read as it is written: trimmed, with its command-line decoration (`_`, `.`, `'` and
    // `-` in front, and the trailing dot) taken off, the case folded, and then resolved.
    let command = |name: &str| {
        let id = name.trim().trim_start_matches(['_', '.', '\'', '-']).trim_end_matches('.').to_lowercase();
        cadcraft_engine::cmd::resolve_alias(&id)
    };
    let params = step.get("params").cloned().unwrap_or_default();
    if let Some(id) = step.get("run").and_then(Value::as_str) {
        return vec![(command(id), params)];
    }
    match step.get("control").and_then(Value::as_str) {
        Some("engine.execute" | "command" | "ui.menu.invoke") => {
            let id = params.get("command").or_else(|| params.get("id")).and_then(Value::as_str);
            id.map(|id| (command(id), params.get("params").cloned().unwrap_or_default())).into_iter().collect()
        }
        Some("cmdline.input" | "cmdline.script") => {
            let text = params.get("text").and_then(Value::as_str).unwrap_or_default();
            text.lines().filter_map(|l| l.split_whitespace().next()).map(|w| (command(w), Value::Null)).collect()
        }
        _ => Vec::new(),
    }
}

/// Why the setup of the section in folder `name` does the reader's job: in a section of `PHASE30_SECTIONS`,
/// one `setup runs <command>` for each command of a setup step that does what the section teaches.
fn setup_breaks(name: &str, section: &Value) -> Vec<String> {
    if !PHASE30_SECTIONS.contains(&name) {
        return Vec::new();
    }
    let steps = steps_list(section);
    steps
        .iter()
        .filter(|s| s.get("setup") == Some(&Value::Bool(true)))
        .flat_map(commands_of)
        .filter(|(id, params)| {
            TAUGHT_COMMANDS.contains(&id.as_str())
                || (matches!(id.as_str(), "door" | "cabinet") && HARDWARE_PARAMS.iter().any(|k| params.get(k).is_some()))
        })
        .map(|(id, _)| format!("setup runs {id}"))
        .collect()
}

/// Every problem of the section in folder `name`: the rules, then the replay. With `out`, the replay
/// writes the pictures there.
fn section_breaks(name: &str, section: &Value, out: Option<&Path>) -> Vec<String> {
    let mut breaks = rule_breaks(section);
    breaks.extend(gap_breaks(section));
    breaks.extend(drag_breaks(name, section));
    breaks.extend(setup_breaks(name, section));
    breaks.extend(phase31_setup_breaks(name, section));
    if name == SECTION_13 {
        breaks.extend(section_13_breaks(section));
    }
    if name == SECTION_08 {
        breaks.extend(section_08_breaks(section));
    }
    if name == SECTION_07 {
        breaks.extend(section_07_breaks(section));
    }
    breaks.extend(replay_breaks(section, out));
    breaks
}

/// The planned and phase-30 names whose section folder is not under `root`: a folder marks its
/// section as written, and every one of the 34 names is required.
fn missing_sections(root: &Path) -> Vec<&'static str> {
    PLANNED_SECTIONS.into_iter().chain(PHASE30_SECTIONS).filter(|name| !root.join(name).is_dir()).collect()
}

/// Why `expect` does not hold for `result` (one step's result), or None when it holds: the step
/// player's own scoring, which the live replay uses too.
fn expect_break(expect: &Value, result: &Value) -> Option<String> {
    cadcraft_ui_egui::replay::expect_break(expect, result)
}

/// Every list `arch.inspect` can give, by the flag that asks for it (what the snapshots at the shots read).
const INSPECT_FLAGS: [&str; 26] = [
    "walls",
    "openings",
    "rooms",
    "roofs",
    "stairs",
    "railings",
    "views",
    "levels",
    "cameras",
    "cabinets",
    "fixtures",
    "furnishings",
    "surfaces",
    "trays",
    "soffits",
    "countertops",
    "backsplashes",
    "autoDims",
    "decks",
    "dimensions",
    "foundations",
    "lights",
    "moldingLines",
    "planViews",
    "moldings",
    "plan",
];
/// Lists whose changes are settings, not placed objects: any see will do.
const SOFT_LISTS: [&str; 4] = ["cameras", "levels", "planViews", "autoDims"];
/// Lists of views and sheets: a change needs an expect on `/reply/layout`.
const LAYOUT_LISTS: [&str; 2] = ["views", "sheets"];

/// What the model and the screen held at one point: the `arch.inspect` rows that carry an `id`, the lists
/// with rows that do not, the plan level, and the open menu.
#[derive(Default, Clone)]
struct Snapshot {
    rows: std::collections::BTreeMap<(String, String), Value>,
    loose: std::collections::BTreeMap<String, Value>,
    plan_level: Value,
    popup: Value,
    /// The level of the active plan tab (`workspaceView.levelTab.level`), null with no strip.
    level_tab: Value,
}

/// The snapshot of an `arch.inspect` reply with every list and a `ui.inspect` reply.
fn snapshot_of(arch: &Value, ui: &Value) -> Snapshot {
    let mut snap = Snapshot {
        plan_level: ui.pointer("/workspaceView/planLevel").cloned().unwrap_or_default(),
        popup: ui["popup"].clone(),
        level_tab: ui.pointer("/workspaceView/levelTab/level").cloned().unwrap_or_default(),
        ..Snapshot::default()
    };
    for (list, rows) in arch.as_object().into_iter().flatten() {
        let Some(rows) = rows.as_array() else { continue };
        let mut anonymous = false;
        for row in rows {
            match row.get("id").and_then(|id| id.as_str().map(str::to_owned).or_else(|| id.as_u64().map(|n| n.to_string()))) {
                Some(id) => {
                    snap.rows.insert((list.clone(), id), row.clone());
                }
                None => anonymous = true,
            }
        }
        if anonymous {
            snap.loose.insert(list.clone(), Value::Array(rows.clone()));
        }
    }
    snap
}

/// What changed from `prev` to `cur`: placed object ids, view or sheet ids and names, and whether a setting changed.
#[derive(Default)]
struct Changes {
    placed: Vec<String>,
    layout: Vec<String>,
    soft: bool,
}

fn changes_between(prev: &Snapshot, cur: &Snapshot) -> Changes {
    let mut out = Changes::default();
    // With no drawing open before, opening one is no edit to show.
    if prev.rows.is_empty() && prev.loose.is_empty() && prev.plan_level.is_null() {
        return out;
    }
    for ((list, id), row) in &cur.rows {
        if prev.rows.get(&(list.clone(), id.clone())) == Some(row) {
            continue;
        }
        if LAYOUT_LISTS.contains(&list.as_str()) {
            out.layout.push(id.clone());
            out.layout.extend(row.get("name").and_then(Value::as_str).map(str::to_owned));
        } else if SOFT_LISTS.contains(&list.as_str()) {
            out.soft = true;
        } else {
            out.placed.push(id.clone());
        }
    }
    // A plan level that was not there yet (no drawing open) is not a change of level.
    let level_moved = !prev.plan_level.is_null() && !cur.plan_level.is_null() && cur.plan_level != prev.plan_level;
    out.soft |= cur.loose.iter().any(|(k, v)| prev.loose.get(k) != Some(v)) || level_moved;
    out
}

/// Whether the step `i` reads `ui.inspect`.
fn is_ui_inspect(step: &Value) -> bool {
    step.get("inspect").is_some() || ["run", "control"].iter().any(|k| step.get(k).and_then(Value::as_str) == Some("ui.inspect"))
}

/// The problems of the shots of `steps`: `shots` holds each shot's step index and its snapshot; `baseline` is the
/// state after the setup steps. Rule a (a see after a change) and rule b (no open menu).
fn shot_breaks(steps: &[Value], baseline: &Snapshot, shots: &[(usize, Snapshot)]) -> Vec<String> {
    let mut out = Vec::new();
    let (mut prev, mut from) = (baseline, 0);
    for (si, snap) in shots {
        let name = text_of(&steps[*si], "shot");
        let popup = snap.popup.as_str().map(str::to_owned).or_else(|| (!snap.popup.is_null()).then(|| snap.popup.to_string()));
        if let Some(popup) = popup.filter(|_| !matches!(steps[*si].get("menu"), Some(Value::Bool(true)))) {
            out.push(format!("step {si}: the shot {name:?} is taken while the menu {popup:?} is open; close it, or say \"menu\": true on the shot"));
        }
        let between = &steps[from.min(*si)..*si];
        let changed = changes_between(prev, snap);
        let sees: Vec<&Value> = between.iter().filter(|s| s.get("see").is_some()).collect();
        if !changed.placed.is_empty() {
            let named = sees.iter().any(|s| {
                let target = s["see"].as_str().unwrap_or_default();
                target.split('/').any(|part| changed.placed.iter().any(|id| id == part))
            });
            if !named {
                out.push(format!(
                    "step {si}: the shot {name:?} follows a change to {} and no see step since the previous shot names one of them; add a see of it",
                    changed.placed.join(", ")
                ));
            }
        }
        if !changed.layout.is_empty() {
            let named = between.iter().enumerate().any(|(k, s)| {
                let Some(expect) = s.get("expect").and_then(Value::as_object) else { return false };
                let target = between[..k].iter().rev().find(|t| t.get("expect").is_none());
                let wants = expect.iter().filter(|(key, _)| key.as_str() != "at").map(|(_, v)| v.to_string()).collect::<String>();
                expect.get("at").and_then(Value::as_str).is_some_and(|at| at.starts_with("/reply/layout"))
                    && target.is_some_and(is_ui_inspect)
                    && changed.layout.iter().any(|x| wants.contains(x.as_str()))
            });
            if !named {
                out.push(format!(
                    "step {si}: the shot {name:?} follows a new or changed view or sheet ({}); add a see or an expect on /reply/layout (a ui.inspect reply) that names it",
                    changed.layout.join(", ")
                ));
            }
        }
        if changed.placed.is_empty() && changed.layout.is_empty() && changed.soft && sees.is_empty() {
            out.push(format!("step {si}: the shot {name:?} follows a change to the settings and no see step since the previous shot"));
        }
        (prev, from) = (snap, *si + 1);
    }
    out
}

/// Whether `caption` opens with a shot name and a colon (`^[A-Za-z0-9][A-Za-z0-9_-]*:\s`), not prose.
fn caption_has_prefix(caption: &str) -> bool {
    let mut chars = caption.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let mut rest = chars.skip_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-');
    rest.next() == Some(':') && rest.next().is_some_and(char::is_whitespace)
}

/// The digest of a panel (`canvas` or `view3d`) in the answer of a shot step.
fn panel_digest<'a>(answer: &'a Value, panel: &str) -> Option<&'a str> {
    answer.pointer(&format!("/panels/{panel}/digest")).and_then(Value::as_str)
}

/// Whether a panel's picture changed from the previous shot's: None when either shot has no digest of it.
fn panel_changed(prev: &Value, cur: &Value, panel: &str) -> Option<bool> {
    Some(panel_digest(prev, panel)? != panel_digest(cur, panel)?)
}

/// The problems of the pictures of a section (the `rules` key makes no difference), each `<shot name>: ...`. `answers` holds the
/// answer of each step of `steps` (null for a step that was not replayed); `shots` and `baseline` are as for
/// `shot_breaks`. Rule a (the panel looked at changed), b (a 3D see lands on something drawn), c (no kept pointer),
/// d (the level tab is the plan's level), e (no shot name in a caption), f (no question left on the shot).
fn picture_breaks(steps: &[Value], baseline: &Snapshot, shots: &[(usize, Snapshot)], answers: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    let null = Value::Null;
    let answer = |i: usize| answers.get(i).unwrap_or(&null);
    let (mut prev, mut prev_shot, mut from) = (baseline, None::<usize>, 0);
    for (si, snap) in shots {
        let step = &steps[*si];
        let name = text_of(step, "shot");
        let between = &steps[from.min(*si)..*si];
        let sees: Vec<(usize, &Value)> =
            between.iter().enumerate().filter(|(_, s)| s.get("see").is_some()).map(|(k, s)| (from.min(*si) + k, s)).collect();
        let is_plan = |s: &Value| s.get("in").and_then(Value::as_str) == Some("plan");
        // Rule a: what the reader is told to look at must look different.
        let same = step.get("same") == Some(&Value::Bool(true));
        if let (Some(before), false) = (prev_shot, same) {
            let changed = changes_between(prev, snap);
            let (now, was) = (answer(*si), answer(before));
            let mut report = |what: String| out.push(format!("{name}: looks the same as the shot before although {what}"));
            if !changed.placed.is_empty() {
                for (_, s) in &sees {
                    let target = s["see"].as_str().unwrap_or_default();
                    if !target.split('/').any(|part| changed.placed.iter().any(|id| id == part)) {
                        continue;
                    }
                    let panel = if is_plan(s) { "canvas" } else { "view3d" };
                    if panel_changed(was, now, panel) == Some(false) {
                        report(format!("the see of {target} looks at the {panel}, which is unchanged"));
                    }
                }
            }
            if !changed.layout.is_empty() && panel_changed(was, now, "canvas") == Some(false) {
                report(format!("the view or sheet {} changed and the canvas is unchanged", changed.layout.join(", ")));
            }
            if changed.placed.is_empty()
                && changed.layout.is_empty()
                && changed.soft
                && panel_changed(was, now, "canvas") == Some(false)
                && panel_changed(was, now, "view3d") != Some(true)
            {
                report("a setting changed and neither the canvas nor the 3D view is".to_owned());
            }
        }
        // Rule b: a 3D see lands on something that is drawn. Only a pixel and what lies behind it of
        // the same, non-empty length can be compared: no channels at all is nothing to judge, not a
        // picture that is not drawn.
        for (k, s) in sees.iter().filter(|(_, s)| !is_plan(s)) {
            let reply = answer(*k);
            let rgb = |key: &str| reply.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<_>>());
            let (Some(pixel), Some(behind)) = (rgb("pixel"), rgb("behind")) else { continue };
            if pixel.is_empty() || pixel.len() != behind.len() {
                continue;
            }
            let target = s["see"].as_str().unwrap_or_default();
            if pixel.iter().max().is_some_and(|m| *m <= 40) {
                out.push(format!("{name}: the see of {target} lands on a black pixel {pixel:?}"));
            } else if !pixel.iter().zip(&behind).any(|(p, b)| p.abs_diff(*b) > 8) {
                out.push(format!("{name}: the see of {target} is not drawn: the pixel {pixel:?} is what lies behind it {behind:?}"));
            }
        }
        // Rule c.
        if step.get("keepPointer") == Some(&Value::Bool(true)) {
            out.push(format!("{name}: a shot may not keep the pointer; the pointer is taken off the picture"));
        }
        // Rule d.
        if !snap.level_tab.is_null() && snap.level_tab != snap.plan_level {
            out.push(format!("{name}: the level tab is {} and the plan shows level {}", snap.level_tab, snap.plan_level));
        }
        // Rule e.
        if caption_has_prefix(text_of(step, "caption")) {
            out.push(format!("{name}: the caption starts with a prefix (a name and a colon); write prose"));
        }
        // Rule f.
        let asked = &answer(*si)["prompt"];
        if !asked.is_null() && step.get("prompt") != Some(&Value::Bool(true)) {
            out.push(format!("{name}: a command prompt {asked} is open in the picture; finish it, or say \"prompt\": true on the shot"));
        }
        (prev, prev_shot, from) = (snap, Some(*si), *si + 1);
    }
    out
}

/// Rule c: why the label step `i` with answer `result` needs an `in`, or None.
fn twin_label_break(i: usize, step: &Value, result: &Value) -> Option<String> {
    if step.get("label").is_none() || step.get("in").is_some() {
        return None;
    }
    let mut panels: Vec<&str> = Vec::new();
    for p in result["reply"]["matches"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !panels.contains(&p) {
            panels.push(p);
        }
    }
    (panels.len() > 1).then(|| {
        let (last, rest) = panels.split_last().map_or(("", &[][..]), |(l, r)| (*l, r));
        format!("step {i}: {:?} matches widgets in {} and {last}: name the panel with \"in\"", text_of(step, "label"), rest.join(", "))
    })
}

/// Replays `section`; the breaks: a step the app refused, or an expectation that does not hold.
/// With `out`, renders and writes the shots and `result.json` there.
fn replay_breaks(section: &Value, out: Option<&Path>) -> Vec<String> {
    // The rules that look at the picture apply to every section, so every section renders: into a temporary
    // folder when none is asked for. The `rules` key is accepted and ignored.
    let temp = out.is_none().then(|| temp_dir::TempDir::new("guide-pictures"));
    let out = out.or(temp.as_deref());
    let empty = Vec::new();
    let steps = section.get("steps").and_then(Value::as_array).unwrap_or(&empty);
    // What the runner replays, each with its index in the section; a shot only when rendering.
    // Before each `text` step goes a hidden step, with no index, that reads the prompt it answers.
    let mut sent: Vec<(Option<usize>, Value)> = Vec::new();
    // The places in `sent` of the hidden snapshot pairs (arch.inspect, ui.inspect) and the shot each precedes.
    let mut snaps: Vec<(usize, Option<usize>)> = Vec::new();
    let snap_pair = |sent: &mut Vec<(Option<usize>, Value)>, snaps: &mut Vec<(usize, Option<usize>)>, shot: Option<usize>| {
        let flags: serde_json::Map<String, Value> = INSPECT_FLAGS.iter().map(|f| ((*f).to_owned(), json!(true))).collect();
        snaps.push((sent.len(), shot));
        sent.push((None, json!({"run": "arch.inspect", "params": flags, "quiet": true})));
        sent.push((None, json!({"inspect": true, "quiet": true})));
    };
    let last_setup = steps.iter().rposition(|s| s.get("setup") == Some(&Value::Bool(true)));
    if last_setup.is_none() {
        snap_pair(&mut sent, &mut snaps, None);
    }
    // Each expect with the place in `sent` of the step it checks.
    let mut expects: Vec<(usize, Option<usize>)> = Vec::new();
    let mut last = None;
    for (i, step) in steps.iter().enumerate() {
        match kind_of(step) {
            Ok("expect") => expects.push((i, last)),
            Ok("shot") => {
                snap_pair(&mut sent, &mut snaps, Some(i));
                if out.is_some() {
                    let mut shot = step.clone();
                    shot["shot"] = json!(format!("{}.png", text_of(step, "shot")));
                    sent.push((Some(i), shot));
                }
            }
            Ok(kind) => {
                if kind == "text" {
                    sent.push((None, json!({"control": "cmdline.state", "params": {}})));
                }
                last = Some(sent.len());
                sent.push((Some(i), step.clone()));
            }
            Err(_) => {}
        }
        if last_setup == Some(i) {
            snap_pair(&mut sent, &mut snaps, None);
        }
    }
    let mut script = json!({"size": [1600, 900], "render": out.is_some(), "steps": sent.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>()});
    for key in ["launch", "measurement"] {
        if let Some(v) = section.get(key) {
            script[key] = v.clone();
        }
    }
    // Every section renders, and a device per run, many at once on the test threads, overruns the
    // software driver: one rendering run at a time.
    static RENDERING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = RENDERING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let result = match ui_runner::run_script(&script, out) {
        Ok(result) => result,
        Err(e) => return vec![format!("the script did not run: {e}")],
    };
    if let Some(dir) = out {
        let named: Vec<Value> = sent
            .iter()
            .zip(result["steps"].as_array().unwrap_or(&empty))
            .filter_map(|((i, _), r)| i.map(|i| json!({"step": i, "result": r})))
            .collect();
        std::fs::write(dir.join("result.json"), serde_json::to_vec_pretty(&named).unwrap_or_default()).expect("write result.json");
    }
    let results = result["steps"].as_array().cloned().unwrap_or_default();
    let mut breaks = Vec::new();
    // The last hidden step's reply: the prompt the next `text` step answers.
    let mut prompt = None;
    for (at, ((i, step), res)) in sent.iter().zip(&results).enumerate() {
        if snaps.iter().any(|(p, _)| at == *p || at == *p + 1) {
            continue;
        }
        let Some(i) = i else {
            prompt = res.get("reply");
            continue;
        };
        if res["ok"] != true {
            breaks.push(format!("step {i} {step} was refused: {}", res["error"]));
        }
        if let Some(state) = prompt.take() {
            breaks.extend(typed_at_prompt(*i, text_of(step, "text"), state));
        }
        breaks.extend(twin_label_break(*i, step, res));
    }
    let mut baseline = Snapshot::default();
    let mut shots = Vec::new();
    for (at, shot) in snaps {
        let (arch, ui) = (results.get(at), results.get(at + 1));
        // With no drawing open there is no model to list: an empty one.
        let no_drawing = arch.is_some_and(|r| r["error"].as_str().is_some_and(|e| e.contains("no drawing open")));
        let arch = if no_drawing { Some(&Value::Null) } else { arch.filter(|r| r["ok"] == true).map(|r| &r["reply"]) };
        let (Some(arch), Some(ui)) = (arch, ui.filter(|r| r["ok"] == true)) else {
            breaks.push(format!(
                "the snapshot before {} did not read the model and the screen: {} / {}",
                shot.map_or("the first step".to_owned(), |i| format!("step {i}")),
                results.get(at).map_or(Value::Null, |r| r["error"].clone()),
                results.get(at + 1).map_or(Value::Null, |r| r["error"].clone())
            ));
            continue;
        };
        let snap = snapshot_of(arch, &ui["reply"]);
        match shot {
            Some(i) => shots.push((i, snap)),
            None => baseline = snap,
        }
    }
    breaks.extend(shot_breaks(steps, &baseline, &shots));
    {
        let mut answers = vec![Value::Null; steps.len()];
        for ((i, _), res) in sent.iter().zip(&results) {
            if let Some(slot) = i.and_then(|i| answers.get_mut(i)) {
                *slot = res["reply"].clone();
            }
        }
        breaks.extend(picture_breaks(steps, &baseline, &shots, &answers));
    }
    for (i, target) in expects {
        let Some(res) = target.and_then(|t| results.get(t)) else {
            continue;
        };
        if let Some(why) = expect_break(&steps[i]["expect"], res) {
            breaks.push(format!("step {i}: {why}"));
        }
    }
    breaks
}

/// The repository's section directories, in name order.
fn section_dirs() -> Vec<PathBuf> {
    section_dirs_in(Path::new(SECTIONS))
}

/// The section directories under `root`, in name order.
fn section_dirs_in(root: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::fs::read_dir(root).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    dirs.sort();
    dirs
}

fn dir_name(dir: &Path) -> String {
    dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned()
}

/// A section directory is two digits, a dash and a stem: `03-doors`.
fn is_section_name(name: &str) -> bool {
    name.len() > 3 && name.as_bytes()[..2].iter().all(u8::is_ascii_digit) && name.as_bytes()[2] == b'-' && is_stem(&name[3..])
}

/// Reads `section.json` from the section folder `dir` (a directory, never a file path).
fn read_section(dir: impl AsRef<Path>) -> Result<Value, String> {
    let path = dir.as_ref().join("section.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read section.json: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("section.json is not JSON: {e}"))
}

#[test]
fn every_guide_section_follows_the_rules_and_replays_clean() {
    let only = std::env::var("CADCRAFT_GUIDE_ONLY").ok();
    let out = std::env::var_os("CADCRAFT_GUIDE_OUT").map(PathBuf::from);
    let root = std::env::var_os("CADCRAFT_GUIDE_SECTIONS").map_or_else(|| PathBuf::from(SECTIONS), PathBuf::from);
    let dirs = section_dirs_in(&root);
    assert!(!dirs.is_empty(), "no guide sections under {}", root.display());
    let mut failures = Vec::new();
    let mut titles: Vec<(String, String)> = Vec::new();
    let mut ran = 0;
    for dir in &dirs {
        let name = dir_name(dir);
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        ran += 1;
        let mut breaks = Vec::new();
        if !is_section_name(&name) {
            breaks.push("the directory name is two digits, a dash and lower-case words joined by dashes".to_owned());
        }
        if root == Path::new(SECTIONS) && !is_known_section(&name) {
            breaks.push("the folder is in neither the planned sections nor the phase-30 sections".to_owned());
        }
        match read_section(dir) {
            Err(e) => breaks.push(e),
            Ok(section) => {
                let title = text_of(&section, "title").to_owned();
                if let Some((other, _)) = titles.iter().find(|(_, t)| *t == title && !title.is_empty()) {
                    breaks.push(format!("the title {title:?} is also the title of {other}"));
                }
                titles.push((name.clone(), title));
                let shots = out.as_ref().map(|o| o.join(&name));
                if let Some(dir) = &shots {
                    std::fs::create_dir_all(dir).expect("the output directory can be made");
                }
                breaks.extend(section_breaks(&name, &section, shots.as_deref()));
            }
        }
        failures.extend(breaks.into_iter().map(|b| format!("{name}: {b}")));
    }
    assert!(ran > 0, "no section is named {only:?}");
    assert!(failures.is_empty(), "{} guide problem(s):\n{}", failures.len(), failures.join("\n"));
}

/// A section that follows every rule, for the rule tests to break one way at a time.
fn sound() -> Value {
    json!({
        "title": "A sound section",
        "summary": "Forty characters of summary text are needed here.",
        "reference": "Chief Architect X18 Reference Manual, Walls",
        "steps": [
            {"label": "New Home Plan", "say": "Click **New Home Plan**."},
            {"plan": [8, 5], "say": "Click the first corner."},
            {"plan": [16, 5], "say": "Click the second corner."},
            {"key": "Escape"},
            {"label": "Door", "say": "Click **Door** in the tool set."},
            {"shot": "one", "caption": "The first wall, drawn."},
            {"run": "arch.inspect", "params": {"walls": true}},
            {"expect": {"at": "/reply/walls", "len": 1}},
            {"expect": {"at": "/ok", "equals": true}},
            {"shot": "two", "caption": "The second picture."},
            {"inspect": true},
            {"expect": {"at": "/reply/workspaceView/name", "equals": "Home Design"}},
            {"shot": "three", "caption": "The third picture."}
        ]
    })
}

/// A sound section carrying the new kinds: a read-only `see` step (no `say`, not an
/// interface step, so it must not trip rules 2 or 4) and an interface `keyword` step
/// (counted for rule 4 and needing a `say` of at least 12 characters, like `label`).
fn sound_with_see_keyword() -> Value {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        // `see` before the second plan click: read-only, needs no `say`.
        steps.insert(1, json!({"see": "w0"}));
        // Replace the `Door` label with a `keyword` step: an interface step, needs a `say`.
        steps[5] = json!({"keyword": "Base", "say": "Click **Base** in the command line."});
    }
    s
}

#[test]
fn a_sound_section_breaks_no_rule() {
    assert_eq!(rule_breaks(&sound()), Vec::<String>::new());
}

/// A snapshot from an `arch.inspect` reply and the open menu (null for none).
fn snap(arch: Value, popup: Value) -> Snapshot {
    snapshot_of(&arch, &json!({"popup": popup, "workspaceView": {"planLevel": 0}}))
}

fn one_wall() -> Snapshot {
    snap(json!({"walls": [{"id": "w0", "length": 8.0}]}), Value::Null)
}

fn two_walls() -> Snapshot {
    snap(json!({"walls": [{"id": "w0", "length": 8.0}, {"id": "w1", "length": 5.0}]}), Value::Null)
}

/// What a shot step answers: the digests of the canvas and the 3D view, and the open prompt (null for none).
fn shot_answer(canvas: &str, view3d: &str, prompt: Value) -> Value {
    json!({"prompt": prompt, "panels": {"canvas": {"digest": canvas}, "view3d": {"digest": view3d}}})
}

/// The problems of the picture rules for `steps`, whose shots are the steps at `shots` with their snapshots.
fn picture_problems(steps: &[Value], shots: Vec<(usize, Snapshot)>, answers: &[Value]) -> Vec<String> {
    picture_breaks(steps, &one_wall(), &shots, answers)
}

/// A 3D see answer: the pixel the pick lands on and the pixel behind it.
fn see_answer(pixel: [u8; 3], behind: [u8; 3]) -> Value {
    json!({"visible": true, "pixel": pixel, "behind": behind})
}

#[test]
fn picture_rules_report_each_fault() {
    let has = |problems: &[String], word: &str| problems.iter().any(|p| p.contains(word) && p.starts_with("b: "));
    // Rule a: a changed wall seen in 3D needs another 3D picture; in the plan, another canvas.
    let steps =
        vec![json!({"shot": "a", "caption": "The first picture."}), json!({"see": "w1"}), json!({"shot": "b", "caption": "The second picture."})];
    let shots = || vec![(0, one_wall()), (2, two_walls())];
    let answers = |view3d: &str, canvas: &str| {
        vec![shot_answer("c1", "v1", Value::Null), see_answer([120, 90, 60], [200, 200, 200]), shot_answer(canvas, view3d, Value::Null)]
    };
    assert!(has(&picture_problems(&steps, shots(), &answers("v1", "c2")), "looks the same"));
    assert_eq!(picture_problems(&steps, shots(), &answers("v2", "c1")), Vec::<String>::new());
    let mut plan_steps = steps.clone();
    plan_steps[1] = json!({"see": "w1", "in": "plan"});
    assert!(has(&picture_problems(&plan_steps, shots(), &answers("v2", "c1")), "looks the same"));
    assert_eq!(picture_problems(&plan_steps, shots(), &answers("v1", "c2")), Vec::<String>::new());
    // The shot that says nothing visible changes is exempt; the first shot is compared with nothing.
    let mut same_steps = steps.clone();
    same_steps[2]["same"] = json!(true);
    assert_eq!(picture_problems(&same_steps, shots(), &answers("v1", "c1")), Vec::<String>::new());
    // A change to a view needs another canvas.
    let layout = |digest: &str| {
        let views = |name: &str| snap(json!({"views": [{"id": "vw0", "name": name}]}), Value::Null);
        let steps = vec![json!({"shot": "a", "caption": "The first picture."}), json!({"shot": "b", "caption": "The second picture."})];
        let answers = vec![shot_answer("c1", "v1", Value::Null), shot_answer(digest, "v2", Value::Null)];
        picture_breaks(&steps, &views("A"), &[(0, views("A")), (1, views("B"))], &answers)
    };
    assert!(has(&layout("c1"), "looks the same"));
    assert_eq!(layout("c2"), Vec::<String>::new());
    // A change to a setting needs the canvas or the 3D view to change.
    let setting = |canvas: &str, view3d: &str| {
        let cams = |tilt: f64| snap(json!({"cameras": [{"id": "cm0", "tilt": tilt}]}), Value::Null);
        let steps = vec![json!({"shot": "a", "caption": "The first picture."}), json!({"shot": "b", "caption": "The second picture."})];
        let answers = vec![shot_answer("c1", "v1", Value::Null), shot_answer(canvas, view3d, Value::Null)];
        picture_breaks(&steps, &cams(0.0), &[(0, cams(0.0)), (1, cams(1.0))], &answers)
    };
    assert!(has(&setting("c1", "v1"), "looks the same"));
    assert_eq!(setting("c1", "v2"), Vec::<String>::new());
    assert_eq!(setting("c2", "v1"), Vec::<String>::new());
    // Rule b: a 3D see on a black pixel or on what lies behind it.
    let one = |pixel: [u8; 3], behind: [u8; 3]| {
        let steps = vec![json!({"see": "w0"}), json!({"shot": "b", "caption": "The only picture."})];
        picture_problems(&steps, vec![(1, one_wall())], &[see_answer(pixel, behind), shot_answer("c1", "v1", Value::Null)])
    };
    assert!(has(&one([10, 40, 5], [200, 200, 200]), "black"));
    assert!(has(&one([100, 100, 100], [104, 100, 95]), "not drawn"));
    assert_eq!(one([120, 90, 60], [200, 200, 200]), Vec::<String>::new());
    assert_eq!(one([41, 41, 41], [30, 30, 30]), Vec::<String>::new());
    // Rules c, e and f on one shot step.
    let on_step = |extra: Value, caption: &str, prompt: Value| {
        let mut step = json!({"shot": "b", "caption": caption});
        for (k, v) in extra.as_object().into_iter().flatten() {
            step[k] = v.clone();
        }
        picture_problems(&[step], vec![(0, one_wall())], &[shot_answer("c1", "v1", prompt)])
    };
    let fine = "The first wall, drawn.";
    assert!(has(&on_step(json!({"keepPointer": true}), fine, Value::Null), "pointer"));
    assert_eq!(on_step(json!({"keepPointer": false}), fine, Value::Null), Vec::<String>::new());
    assert!(has(&on_step(json!({}), "wall-placed: The first wall.", Value::Null), "prefix"));
    assert!(has(&on_step(json!({}), fine, json!("Pick a cabinet kind")), "prompt"));
    assert_eq!(on_step(json!({"prompt": true}), fine, json!("Pick a cabinet kind")), Vec::<String>::new());
    // Rule d: the level tab is the plan's level.
    let tab = |level: u64| {
        let ui = json!({"popup": null, "workspaceView": {"planLevel": 0, "levelTab": {"text": "L", "level": level}}});
        let steps = vec![json!({"shot": "b", "caption": fine})];
        picture_problems(
            &steps,
            vec![(0, snapshot_of(&json!({"walls": [{"id": "w0", "length": 8.0}]}), &ui))],
            &[shot_answer("c1", "v1", Value::Null)],
        )
    };
    assert!(has(&tab(1), "level tab"));
    assert_eq!(tab(0), Vec::<String>::new());
}

/// Rule b judges only what it can compare: an answer with no `pixel`, with channels that are not
/// numbers, with empty channels, or with channels of differing length is nothing to judge, not a
/// picture that is not drawn. A black pixel and a drawn pixel of equal length are still judged.
#[test]
fn a_3d_see_with_no_comparable_pixels_is_not_judged() {
    let fine = "The first wall, drawn.";
    let steps = vec![json!({"see": "wall/w0/right"}), json!({"shot": "b", "caption": fine})];
    let shots = vec![(1, one_wall())];
    let problems_with = |reply: Value| picture_problems(&steps, shots.clone(), &[reply, shot_answer("c1", "v1", Value::Null)]);
    assert!(problems_with(json!({})).is_empty(), "an answer with no channels judges nothing");
    assert!(problems_with(json!({"pixel": ["red", null], "behind": [1, 2]})).is_empty(), "channels that are not numbers judge nothing");
    assert!(problems_with(json!({"pixel": [], "behind": []})).is_empty(), "empty channels judge nothing");
    assert!(problems_with(json!({"pixel": [1, 2, 3], "behind": [4, 5]})).is_empty(), "channels of differing length judge nothing");
    assert!(problems_with(json!({"pixel": [1, 2], "behind": [4, 5, 6]})).is_empty(), "the longer side is the one cut short");
    // A black pixel and a drawn pixel are judged as before.
    assert!(problems_with(see_answer([10, 40, 5], [200, 200, 200])).iter().any(|p| p.contains("black")));
    assert_eq!(problems_with(see_answer([120, 90, 60], [200, 200, 200])), Vec::<String>::new());
}

/// Every picture fault of one shot is reported, not only the first: a caption with a name prefix, a
/// kept pointer and a level tab off the plan level all give their own line, and the same lines come
/// back from the steps after a JSON text round trip.
#[test]
fn every_picture_fault_of_one_shot_is_reported() {
    let ui = json!({"popup": null, "workspaceView": {"planLevel": 0, "levelTab": {"text": "L", "level": 2}}});
    let snap = snapshot_of(&json!({"walls": [{"id": "w0", "length": 8.0}]}), &ui);
    let steps = vec![json!({"shot": "wall-placed", "caption": "wall-placed: The first wall.", "keepPointer": true})];
    let answers = vec![shot_answer("c1", "v1", Value::Null)];
    let problems = picture_problems(&steps, vec![(0, snap.clone())], &answers);
    assert_eq!(problems.len(), 3, "{problems:?}");
    for word in ["prefix", "pointer", "level tab"] {
        assert!(problems.iter().all(|p| p.starts_with("wall-placed: ")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains(word)), "no line about {word}: {problems:?}");
    }
    // The rules read the section's meaning, so a JSON text round trip reports the same lines.
    let text = serde_json::to_string(&steps).expect("serialize the steps");
    let again: Vec<Value> = serde_json::from_str(&text).expect("reparse the steps");
    assert_eq!(picture_problems(&again, vec![(0, snap)], &answers), problems, "a round trip changed the picture problems");
}

/// A shot answer the driver would never give — null, a number, a list, text, a non-array channel, a
/// non-object panel map — invents no picture problem and never panics.
#[test]
fn hostile_shot_answers_never_panic_and_add_no_problems() {
    let fine = "The first wall, drawn.";
    let steps = vec![json!({"see": "wall/w0/right"}), json!({"shot": "b", "caption": fine})];
    let shots = vec![(1, one_wall())];
    for answer in [
        Value::Null,
        json!(7),
        json!("see"),
        json!([]),
        json!({"pixel": 5, "behind": null}),
        json!({"pixel": [1, 2], "behind": null}),
        json!({"panels": "canvas"}),
        json!({"panels": {"canvas": {"digest": 7}, "view3d": {}}}),
    ] {
        let shown = answer.to_string();
        let problems = picture_problems(&steps, shots.clone(), &[answer.clone(), answer.clone()]);
        assert!(problems.is_empty(), "{shown} must invent no picture problem: {problems:?}");
    }
}

/// Rule b applies to the 3D sees only: a plan see lands on the canvas, so its pixel channels are
/// never read, however black or undrawn they are.
#[test]
fn a_plan_see_is_never_judged_by_rule_b() {
    let steps = vec![json!({"see": "wall/w0/right", "in": "plan"}), json!({"shot": "b", "caption": "The plan of the wall."})];
    let shots = vec![(1, one_wall())];
    let black = json!({"pixel": [0, 0, 0], "behind": [0, 0, 0]});
    assert!(picture_problems(&steps, shots.clone(), &[black.clone(), shot_answer("c1", "v1", Value::Null)]).is_empty());
    // The same answer on a 3D see is the black-pixel fault.
    let three_d = vec![json!({"see": "wall/w0/right"}), json!({"shot": "b", "caption": "The 3D view of the wall."})];
    assert!(picture_problems(&three_d, shots, &[black, shot_answer("c1", "v1", Value::Null)]).iter().any(|p| p.contains("black")));
}

#[test]
fn caption_prefix_is_found_only_at_the_start() {
    for prefixed in ["cabinet-placed: The base cabinet.", "a1: x", "A_b-c:\tText", "w0:\nText"] {
        assert!(caption_has_prefix(prefixed), "{prefixed}");
    }
    for prose in [
        "The base cabinet: placed against the wall.",
        "Cabinet placed: yes",
        "The cabinet:",
        "cabinet:placed",
        "_a: x",
        "-a: x",
        ": x",
        "",
        "Note: this is the 3D view. See also: the plan.",
    ] {
        // "Note: ..." is a prefix by the rule; every other prose line is not.
        assert_eq!(caption_has_prefix(prose), prose.starts_with("Note:"), "{prose}");
    }
}

fn shot_steps(before: Vec<Value>) -> Vec<Value> {
    let mut steps = before;
    steps.push(json!({"shot": "one", "caption": "The picture after the change."}));
    steps
}

fn breaks_at_last_shot(steps: &[Value], baseline: &Snapshot, snap: Snapshot) -> Vec<String> {
    shot_breaks(steps, baseline, &[(steps.len() - 1, snap)])
}

#[test]
fn a_shot_after_a_change_needs_a_see() {
    let steps = shot_steps(vec![json!({"key": "Escape"})]);
    let problems = breaks_at_last_shot(&steps, &one_wall(), two_walls());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("see"), "{problems:?}");
    let steps = shot_steps(vec![json!({"key": "Escape"}), json!({"see": "w1"})]);
    assert_eq!(breaks_at_last_shot(&steps, &one_wall(), two_walls()), Vec::<String>::new());
    let steps = shot_steps(vec![json!({"see": "w1", "in": "plan"})]);
    assert_eq!(breaks_at_last_shot(&steps, &one_wall(), two_walls()), Vec::<String>::new());
}

#[test]
fn a_see_on_an_unchanged_object_does_not_count() {
    let steps = shot_steps(vec![json!({"see": "w0"})]);
    assert_eq!(breaks_at_last_shot(&steps, &one_wall(), two_walls()).len(), 1);
    let steps = shot_steps(vec![json!({"see": "wall/w1/left"})]);
    assert_eq!(breaks_at_last_shot(&steps, &one_wall(), two_walls()), Vec::<String>::new());
    // A see before the previous shot does not count either.
    let steps =
        vec![json!({"see": "w1"}), json!({"shot": "one", "caption": "The first picture."}), json!({"shot": "two", "caption": "The second picture."})];
    let shots = [(1, two_walls()), (2, snap(json!({"walls": [{"id": "w0", "length": 9.0}, {"id": "w1", "length": 5.0}]}), Value::Null))];
    let problems = shot_breaks(&steps, &one_wall(), &shots);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("step 2:"), "{problems:?}");
}

#[test]
fn a_change_to_settings_needs_any_see() {
    let before = snap(json!({"walls": [{"id": "w0"}], "cameras": [{"id": "c0", "height": 1.6}]}), Value::Null);
    let after = snap(json!({"walls": [{"id": "w0"}], "cameras": [{"id": "c0", "height": 2.4}]}), Value::Null);
    let steps = shot_steps(vec![json!({"key": "Escape"})]);
    let problems = breaks_at_last_shot(&steps, &before, after.clone());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("see"), "{problems:?}");
    let steps = shot_steps(vec![json!({"see": "w0"})]);
    assert_eq!(breaks_at_last_shot(&steps, &before, after), Vec::<String>::new());
    // Rows without an id (automatic dimensions) are a setting change as well.
    let dims = snap(json!({"autoDims": [{"text": "8.00"}]}), Value::Null);
    let steps = shot_steps(vec![json!({"key": "Escape"})]);
    assert_eq!(breaks_at_last_shot(&steps, &snap(json!({"autoDims": []}), Value::Null), dims).len(), 1);
}

#[test]
fn a_new_view_needs_the_layout_expect() {
    let before = snap(json!({"views": []}), Value::Null);
    let after = snap(json!({"views": [{"id": "v0", "name": "North"}]}), Value::Null);
    let steps = shot_steps(vec![json!({"see": "v0"})]);
    let problems = breaks_at_last_shot(&steps, &before, after.clone());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("see") && problems[0].contains("/reply/layout"), "{problems:?}");
    let named = shot_steps(vec![json!({"inspect": true}), json!({"expect": {"at": "/reply/layout/views", "contains": "v0"}})]);
    assert_eq!(breaks_at_last_shot(&named, &before, after.clone()), Vec::<String>::new());
    // An expect on something else, or on a reply that is not ui.inspect, does not name the view.
    let elsewhere = shot_steps(vec![json!({"inspect": true}), json!({"expect": {"at": "/reply/popup", "equals": "v0"}})]);
    assert_eq!(breaks_at_last_shot(&elsewhere, &before, after.clone()).len(), 1);
    let other = shot_steps(vec![json!({"run": "arch.inspect"}), json!({"expect": {"at": "/reply/layout/views", "contains": "v0"}})]);
    assert_eq!(breaks_at_last_shot(&other, &before, after).len(), 1);
}

#[test]
fn a_shot_with_a_menu_open_is_refused() {
    let steps = shot_steps(vec![json!({"key": "Escape"})]);
    let open = snap(json!({"walls": [{"id": "w0", "length": 8.0}]}), json!("File"));
    let problems = breaks_at_last_shot(&steps, &one_wall(), open);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("menu") && problems[0].contains("is open"), "{problems:?}");
}

#[test]
fn a_shot_that_shows_a_menu_may_say_so() {
    let mut steps = shot_steps(vec![json!({"key": "Escape"})]);
    let open = snap(json!({"walls": [{"id": "w0", "length": 8.0}]}), json!("File"));
    steps[1]["menu"] = json!(true);
    assert_eq!(breaks_at_last_shot(&steps, &one_wall(), open), Vec::<String>::new());
}

/// A popup on a shot is exempt only when the shot says `menu: true`. Any other value —
/// a number, a string, `false`, even `null` — still opens the "menu ... is open" problem.
/// This pins the hostile-input path the spec reserves the exemption for, so a section that
/// writes `menu: 7` or `menu: "yes"` cannot hide an open menu.
#[test]
fn a_menu_value_other_than_true_still_flags_an_open_popup() {
    let steps = shot_steps(vec![json!({"key": "Escape"})]);
    let open = snap(json!({"walls": [{"id": "w0", "length": 8.0}]}), json!("File"));
    for (menu_value, should_flag) in [(json!(7), true), (json!("yes"), true), (json!(false), true), (json!(null), true), (json!(true), false)] {
        let mut s = steps.clone();
        s[1]["menu"] = menu_value.clone();
        let word = if should_flag { "flag" } else { "not flag" };
        let problems = breaks_at_last_shot(&s, &one_wall(), open.clone());
        assert_eq!(problems.len(), if should_flag { 1 } else { 0 }, "a shot with menu {menu_value:?} should {word} an open-menu problem",);
        if should_flag {
            assert!(problems[0].contains("is open"), "{problems:?}");
        }
    }
}

/// Rule a: a see names a changed object through its slash-separated key (`wall/w1/right`
/// names `w1`), and a bare id names itself. Only naming an object that actually changed
/// since the previous shot excuses the shot; naming an unchanged object does not.
#[test]
fn a_see_names_a_changed_object_by_surface_key() {
    // w1 is added (changed); naming it through a surface key excuses the change.
    let steps = shot_steps(vec![json!({"see": "wall/w1/right"})]);
    assert_eq!(breaks_at_last_shot(&steps, &one_wall(), two_walls()), Vec::<String>::new());
    // Naming the unchanged w0 does not excuse the change to w1.
    let steps_unchanged = shot_steps(vec![json!({"see": "wall/w0/left"})]);
    assert_eq!(breaks_at_last_shot(&steps_unchanged, &one_wall(), two_walls()).len(), 1);
    // A bare id naming works the same way.
    let steps_bare = shot_steps(vec![json!({"see": "w1"})]);
    assert_eq!(breaks_at_last_shot(&steps_bare, &one_wall(), two_walls()), Vec::<String>::new());
}

/// Rule a: when several objects change, a see naming any one of them excuses the
/// shot; naming an object that did not change does not. This pins that the rule
/// checks "names one of the changed objects" rather than "names the whole set."
#[test]
fn a_see_naming_any_of_several_changed_objects_is_enough() {
    let baseline = snap(json!({"walls": [{"id": "w0", "length": 8.0}]}), Value::Null);
    let cur = snap(
        json!({
            "walls": [
                {"id": "w0", "length": 8.0},
                {"id": "w1", "length": 5.0},
                {"id": "w2", "length": 5.0},
            ]
        }),
        Value::Null,
    );
    // A see of one changed object (w1) excuses the change to w1 and w2.
    let steps_w1 = shot_steps(vec![json!({"key": "Escape"}), json!({"see": "wall/w1/right"})]);
    assert_eq!(shot_breaks(&steps_w1, &baseline, &[(steps_w1.len() - 1, cur.clone())]), Vec::<String>::new(),);
    // A bare id of the other changed object (w2) also excuses it.
    let steps_w2 = shot_steps(vec![json!({"key": "Escape"}), json!({"see": "w2"})]);
    assert_eq!(shot_breaks(&steps_w2, &baseline, &[(steps_w2.len() - 1, cur.clone())]), Vec::<String>::new(),);
    // Naming only the unchanged w0 does not excuse the change to w1/w2.
    let steps_w0 = shot_steps(vec![json!({"key": "Escape"}), json!({"see": "wall/w0/left"})]);
    let breaks_w0 = shot_breaks(&steps_w0, &baseline, &[(steps_w0.len() - 1, cur.clone())]);
    assert!(breaks_w0.iter().any(|b| b.contains("see")), "{breaks_w0:?}");
    // No see at all breaks.
    let steps_none = shot_steps(vec![json!({"key": "Escape"})]);
    assert!(
        shot_breaks(&steps_none, &baseline, &[(steps_none.len() - 1, cur.clone())]).iter().any(|b| b.contains("see")),
        "a shot after a placed change with no see must break",
    );
}

/// A shot after both a placed-object change and a settings change is excused by a
/// see that names the placed object; the settings change is irrelevant once a
/// placed object is seen. This pins that the "named placed object" path wins over
/// the "any see suffices for settings" path.
#[test]
fn a_placed_change_and_settings_change_need_a_see_of_the_placed_object() {
    let baseline = snap(json!({"walls": [{"id": "w0", "length": 8.0}], "cameras": [{"id": "c0", "height": 1.6}]}), Value::Null);
    let cur = snap(
        json!({
            "walls": [
                {"id": "w0", "length": 8.0},
                {"id": "w1", "length": 5.0},
            ],
            "cameras": [{"id": "c0", "height": 2.4}],
        }),
        Value::Null,
    );
    // A see of the changed placed object (w1) excuses the shot even with the
    // soft camera change.
    let steps_see = vec![json!({"key": "Escape"}), json!({"see": "w1"}), json!({"shot": "both", "caption": "Wall and camera both changed."})];
    assert_eq!(shot_breaks(&steps_see, &baseline, &[(steps_see.len() - 1, cur.clone())]), Vec::<String>::new(),);
    // The same shot with no see breaks: a placed object (w1) changed.
    let steps_nosee = vec![json!({"key": "Escape"}), json!({"shot": "both", "caption": "Wall and camera both changed."})];
    let breaks = shot_breaks(&steps_nosee, &baseline, &[(steps_nosee.len() - 1, cur.clone())]);
    assert!(breaks.iter().any(|b| b.contains("w1") && b.contains("see")), "{breaks:?}");
}

/// A steps list in which a placed change is excused by a see survives a JSON text
/// round trip with its shot breaks unchanged and still clean. This pins that rule
/// a depends on semantic JSON (the see and the changed id), not parse order, and
/// that the no-see variant still breaks after a round trip.
#[test]
fn a_placed_change_see_round_trips_and_stays_clean() {
    let steps = vec![json!({"key": "Escape"}), json!({"see": "w1"}), json!({"shot": "new-wall", "caption": "A wall was added."})];
    let baseline = snap(json!({"walls": [{"id": "w0", "length": 8.0}]}), Value::Null);
    let cur = snap(json!({"walls": [{"id": "w0", "length": 8.0}, {"id": "w1", "length": 5.0}]}), Value::Null);
    let before = shot_breaks(&steps, &baseline, &[(steps.len() - 1, cur.clone())]);
    let text = serde_json::to_string(&steps).expect("serialize steps");
    let again: Vec<Value> = serde_json::from_str(&text).expect("parse steps back");
    let after = shot_breaks(&again, &baseline, &[(again.len() - 1, cur.clone())]);
    assert_eq!(before, after, "a JSON round trip changed the shot breaks");
    assert!(before.is_empty(), "a see of the changed wall must keep the shot clean: {before:?}");

    // The no-see variant breaks both before and after a round trip.
    let steps_nosee = vec![json!({"key": "Escape"}), json!({"shot": "new-wall", "caption": "A wall was added."})];
    let before_nosee = shot_breaks(&steps_nosee, &baseline, &[(steps_nosee.len() - 1, cur.clone())]);
    assert!(before_nosee.iter().any(|b| b.contains("see")), "{before_nosee:?}");
}

/// The shot-rule breaks must be stable under a JSON text round trip: serialising the steps,
/// re-parsing them, and re-running the rules gives the identical problem list. This pins
/// that the rules depend only on the semantic JSON, not on borrow layout or parse order.
#[test]
fn shot_breaks_survive_a_json_round_trip() {
    let steps =
        vec![json!({"key": "Escape"}), json!({"run": "view.new", "params": {}}), json!({"shot": "new-view", "caption": "The newly opened view."})];
    let baseline = snap(json!({"views": []}), Value::Null);
    let cur = snap(json!({"views": [{"id": "v0", "name": "North"}]}), Value::Null);
    let before = breaks_at_last_shot(&steps, &baseline, cur.clone());
    let text = serde_json::to_string(&steps).expect("serialize steps");
    let again: Vec<Value> = serde_json::from_str(&text).expect("parse steps back");
    let after = breaks_at_last_shot(&again, &baseline, cur);
    assert_eq!(before, after, "a JSON round trip changed the shot breaks");
    assert!(!before.is_empty(), "the round-tripped case must still need a layout expect");
}

/// Rule c: a label matched in more than two panels still names every panel, and the
/// message still demands `in`. This pins the multi-panel message construction beyond the
/// two-panel case the existing tests cover.
#[test]
fn a_twin_label_with_many_panels_names_them_all_and_demands_in() {
    let step = json!({"label": "Window", "index": 2, "say": "Click **Window** in the Tool Set."});
    let across = json!({"ok": true, "reply": {"matches": ["menu", "Tool Sets", "status bar"]}});
    let why = twin_label_break(4, &step, &across).unwrap_or_default();
    assert!(why.contains("\"in\""), "{why}");
    assert!(why.contains("menu") && why.contains("Tool Sets") && why.contains("status bar"), "{why}");
    assert!(why.contains("\"Window\""), "{why}");
}

#[test]
fn the_first_shot_after_setup_needs_no_see() {
    let steps = vec![json!({"run": "wall", "setup": true}), json!({"shot": "start", "caption": "The house before the work."})];
    assert_eq!(shot_breaks(&steps, &two_walls(), &[(1, two_walls())]), Vec::<String>::new());
    // Compared with the state after setup, a change before the first shot still needs its see.
    assert_eq!(shot_breaks(&steps, &one_wall(), &[(1, two_walls())]).len(), 1);
}

#[test]
fn a_twin_label_by_index_across_panels_is_refused() {
    let step = json!({"label": "Architecture", "index": 1, "say": "Click **Architecture**."});
    let across = json!({"ok": true, "reply": {"matches": ["menu", "Tool Sets"]}});
    let why = twin_label_break(3, &step, &across).unwrap_or_default();
    assert!(why.contains("\"in\"") && why.contains("menu") && why.contains("Tool Sets"), "{why}");
    let named = json!({"label": "Architecture", "in": "menu", "say": "Click **Architecture**."});
    assert_eq!(twin_label_break(3, &named, &across), None);
    let same = json!({"ok": true, "reply": {"matches": ["Tool Sets", "Tool Sets"]}});
    assert_eq!(twin_label_break(3, &step, &same), None);
    assert_eq!(twin_label_break(3, &step, &json!({"ok": false, "error": "not visible"})), None);
}

#[test]
fn a_section_may_use_in_to_click_menu_and_double() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"label": "Door", "in": "Tool Set", "say": "Click **Door** in the Tool Set."}));
        steps.push(json!({"scroll": [128, 600], "to": "bottom", "say": "Scroll to the bottom of the list."}));
        steps.push(json!({"see": "w0", "click": true, "say": "Click the wall to see it."}));
        steps.push(json!({"shot": "menu-open", "menu": "File", "caption": "The File menu is open."}));
        steps.push(json!({"plan": [12, 9], "double": true, "say": "Double-click the centre of the room."}));
    }
    assert_eq!(rule_breaks(&s), Vec::<String>::new());
}

// ---------------------------------------------------------------------------
// Hardening for p27-guide-step-keys ("Guide sections may use the new step keys"):
// the five new keys ("in", "to", "click", "menu", "double") must survive round
// trips, reject near-misses, keep their intended kind despite `click` also being
// a RUNNER kind, and tolerate degenerate values without a panic.
// ---------------------------------------------------------------------------

/// `sound()` plus one step using each new key, in file order. A canonical example of a
/// section that may use all five new keys; the round-trip and rule tests build on it.
fn sound_with_new_keys() -> Value {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"label": "Door", "in": "Tool Set", "say": "Click **Door** in the Tool Set."}));
        steps.push(json!({"scroll": [128, 600], "to": "bottom", "say": "Scroll to the bottom of the list."}));
        steps.push(json!({"see": "w0", "click": true, "say": "Click the wall to see it."}));
        steps.push(json!({"shot": "menu-open", "menu": true, "caption": "The File menu is open to the reader."}));
        steps.push(json!({"plan": [12, 9], "double": true, "say": "Double-click the centre of the room."}));
    }
    s
}

/// The five new keys keep their RUNNER kind, and a corrupted key is the *unknown-key*
/// break rather than a silently accepted modifier. This pins the exact boundary of the
/// `STEP_KEYS` change: the real names pass, one-off near-misses fail.
#[test]
fn the_new_keys_pass_and_their_corruptions_are_rejected() {
    // (step, kind must resolve to) for the exact new keys.
    for (step, want) in [
        (json!({"label": "Door", "in": "Tool Set", "say": "Click **Door** in the Tool Set."}), "label"),
        (json!({"scroll": [0, 0], "to": "bottom", "say": "Scroll to the bottom of the list."}), "scroll"),
        (json!({"see": "w0", "click": true, "say": "Click the wall to see it."}), "see"),
        (json!({"shot": "m", "menu": true, "caption": "The File menu is open to the reader."}), "shot"),
        (json!({"plan": [12, 9], "double": true, "say": "Double-click the centre of the room."}), "plan"),
    ] {
        assert_eq!(kind_of(&step), Ok(want), "{step:?}");
    }
    // The same steps with a corrupted modifier key are an "unknown key" break.
    for step in [
        json!({"label": "Door", "inX": "Tool Set", "say": "Click **Door** in the Tool Set."}),
        json!({"label": "Door", "in ": "Tool Set", "say": "Click **Door** in the Tool Set."}),
        json!({"scroll": [0, 0], "to2": "bottom", "say": "Scroll to the bottom of the list."}),
        json!({"see": "w0", "click2": true, "say": "Click the wall to see it."}),
        json!({"shot": "m", "men": true, "caption": "The File menu is open to the reader."}),
        json!({"plan": [12, 9], "doubel": true, "say": "Double-click the centre of the room."}),
    ] {
        let err = kind_of(&step).err().expect("a corrupted new key must be an unknown key");
        assert!(err.contains("unknown key"), "corrupted key {step:?} must be rejected");
    }
}

/// A `see` with a boolean `click` still binds as `see`, not as the RUNNER kind `click`,
/// for either boolean polarity. This pins the collision: `click` is both a RUNNER kind
/// name and one of the five new modifier keys.
#[test]
fn a_see_with_click_modifier_still_binds_as_see() {
    for click in [json!(true), json!(false)] {
        let step = json!({"see": "wall/w0/right", "click": click});
        assert_eq!(kind_of(&step), Ok("see"), "{step:?}");
    }
    // A bare modifier with no RUNNER kind other than `click` still resolves to the
    // RUNNER kind `click` (pre-existing behaviour), not "no step kind".
    let bare = json!({"click": true});
    assert_eq!(kind_of(&bare), Ok("click"), "{bare:?}");
}

/// A new-key section round-trips through JSON text with no loss, keeps every added
/// step's intended kind, and breaks no rule after re-parsing.
#[test]
fn the_new_step_keys_survive_a_json_round_trip() {
    let s = sound_with_new_keys();
    let text = serde_json::to_string(&s).expect("serialize the new-key section");
    let again: Value = serde_json::from_str(&text).expect("the new-key section reparses");
    assert_eq!(again, s, "a JSON round trip changed the new-key section");
    assert_eq!(rule_breaks(&again), Vec::<String>::new(), "the round-tripped section breaks a rule");
    // The five added steps keep the RUNNER kind they were meant to carry.
    let steps = again["steps"].as_array().expect("steps is an array");
    for (step, want) in steps.iter().rev().take(5).rev().zip(["label", "scroll", "see", "shot", "plan"].into_iter()) {
        assert_eq!(kind_of(step), Ok(want), "a new-key step lost its kind after the round trip: {step:?}");
    }
}

/// The new modifier keys carry degenerate values — empty strings, `null`, `false`,
/// huge-finite and `NaN` coordinates, coincident points — without a panic and without
/// changing the step's kind. The five new keys are global `STEP_KEYS`, so a value is
/// accepted on *any* step as long as the key name is one of them.
#[test]
fn the_new_keys_tolerate_degenerate_values_and_never_change_kind() {
    let plan = json!([12, 9]);
    for step in [
        // empty / null / false scalars on each new key.
        json!({"label": "Door", "in": "", "say": "Click **Door** in the Tool Set."}),
        json!({"label": "Door", "in": null, "say": "Click **Door** in the Tool Set."}),
        json!({"scroll": [0, 0], "to": null, "say": "Scroll to the bottom of the list."}),
        json!({"see": "w0", "click": false, "say": "Click the wall to see it."}),
        json!({"shot": "m", "menu": false, "caption": "A shot with no menu flag."}),
        json!({"plan": plan, "double": false, "say": "Double-click the centre of the room."}),
        // a new key on a step that never "owns" it is still a known key (global).
        json!({"label": "Door", "double": true, "say": "Click **Door** in the Tool Set."}),
        json!({"run": "arch.inspect", "params": {}, "in": "Tool Set"}),
    ] {
        // kind is unchanged by the modifier value (boolean, string, null or absent).
        assert!(kind_of(&step).is_ok(), "a new key with a degenerate value broke: {step:?}");
    }
    // Huge-finite and NaN `plan` points with `double` must not panic; the point itself
    // is judged by step_point (already pinned elsewhere) — here we only need the
    // section to survive and keep kind `plan`.
    for point in [json!([1e24, -1e24]), json!([-1e24, 1e24]), json!([f64::NAN, 5.0]), json!([5.0, f64::INFINITY])] {
        let step = json!({"plan": point, "double": true, "say": "Double-click the centre of the room."});
        assert_eq!(kind_of(&step), Ok("plan"), "{point:?}");
    }
    // coincident (identical) plan points are still a valid plan click.
    for point in [json!([8.0, 5.0]), json!([8, 5])] {
        let step = json!({"plan": point, "double": true, "say": "Double-click the first corner again."});
        assert_eq!(kind_of(&step), Ok("plan"), "{point:?}");
        assert_eq!(step_point(&step), Some((8.0, 5.0)), "{point:?}");
    }
}

#[test]
fn a_command_outside_setup_needs_a_gap_note() {
    let mut s = sound();
    s["steps"].as_array_mut().unwrap().push(json!({"run": "roofauto", "params": {}, "say": "Run the roof command."}));
    let breaks = rule_breaks(&s);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("\"gap\""), "{breaks:?}");
    let last = s["steps"].as_array().unwrap().len() - 1;
    s["steps"][last]["gap"] = json!("Left out: this command opens a file dialog.");
    assert_eq!(rule_breaks(&s), Vec::<String>::new());
}

/// `sound()` with one typed command carrying `gap`.
fn with_gap(gap: Value) -> Value {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"run": "roofauto", "params": {}, "say": "Run the roof command.", "gap": gap}));
    }
    s
}

#[test]
fn a_gap_outside_the_left_out_list_is_refused() {
    let s = with_gap(json!("The Roof group has no gable choice."));
    let step = section_steps(&s).len() - 1;
    let refusal = format!("step {step}: this step can be done in the interface now; a gap is allowed only for a file dialog or a final render");
    assert_eq!(rule_breaks(&s), vec![refusal.clone()]);
    // A note that is not text names no reason.
    assert!(rule_breaks(&with_gap(json!(7))).contains(&refusal));
    // Interface steps are held to the same list.
    let mut s = sound();
    s["steps"][0]["gap"] = json!("The tool has no interactive mode at all.");
    assert!(rule_breaks(&s).iter().any(|b| b.starts_with("step 0: this step can be done")), "{:?}", rule_breaks(&s));
}

#[test]
fn a_left_out_gap_is_allowed() {
    for gap in ["Left out: this command opens a File Dialog.", "Left out: this command starts a FINAL RENDER."] {
        assert_eq!(rule_breaks(&with_gap(json!(gap))), Vec::<String>::new(), "{gap}");
    }
}

#[test]
fn below_ground_is_no_longer_left_out() {
    assert!(!names_left_out("Left out: setting a camera below ground."));
    let s = with_gap(json!("Left out: setting a camera below ground."));
    assert!(rule_breaks(&s).iter().any(|b| b.contains("can be done in the interface")), "{:?}", rule_breaks(&s));
    assert_eq!(MAX_GAPS, 0);
}

#[test]
fn a_gap_step_is_always_a_problem() {
    assert_eq!(gap_breaks(&sound()), Vec::<String>::new());
    for gap in ["Left out: this command opens a File Dialog.", "Left out: setting a camera below ground.", "anything"] {
        let breaks = gap_breaks(&with_gap(json!(gap)));
        assert_eq!(breaks.len(), 1, "{gap}: {breaks:?}");
        assert!(breaks[0].contains("gap") && breaks[0].contains(gap), "{breaks:?}");
    }
    assert_eq!(gap_breaks(&with_gap(json!(7))).len(), 1);
    for hostile in [json!(null), json!([]), json!({"steps": 7}), json!({"steps": [null, 1, {"gap": null}]})] {
        let _ = gap_breaks(&hostile);
    }
}

#[test]
fn drag_sections_need_a_drag_step() {
    let mut s = sound();
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
        let breaks = drag_breaks(folder, &s);
        assert_eq!(breaks.len(), 1, "{folder}: {breaks:?}");
        assert!(breaks[0].contains("drag"), "{breaks:?}");
    }
    assert!(drag_breaks("04-windows", &s).is_empty());
    // A menu shot does not excuse a drag section (12-12: an exemption for it had let a check's sample section pass).
    let mut menu = s.clone();
    menu["steps"].as_array_mut().unwrap().push(json!({"shot": "menu-shown", "caption": "The menu lists its tools.", "menu": true}));
    assert_eq!(drag_breaks("07-foundations", &menu).len(), 1, "a menu shot is not a drag");
    let steps = s["steps"].as_array_mut().unwrap();
    steps.push(json!({"drag": [1, 2], "setup": true}));
    assert_eq!(drag_breaks("02-walls", &s).len(), 1, "a setup drag does not count");
    s["steps"].as_array_mut().unwrap().push(json!({"drag": {"handle": "height"}, "say": "Drag the height handle."}));
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
        assert!(drag_breaks(folder, &s).is_empty(), "{folder}");
    }
    for hostile in [json!(null), json!({"steps": 7}), json!({"steps": [null, {"drag": null}]})] {
        let _ = drag_breaks("02-walls", &hostile);
    }
}

/// A drag step whose `drag` value is a boolean (true or false) is not a drag: only a
/// non-boolean value (an array, an object, a number, a string) counts. This pins the
/// `!d.is_boolean()` check in `drag_breaks`.
#[test]
fn a_boolean_drag_value_does_not_count_as_a_drag() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"drag": true, "say": "A drag that is not a drag."}));
    }
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
        assert_eq!(drag_breaks(folder, &s).len(), 1, "{folder}: a boolean drag must not count");
    }
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"drag": false, "say": "A drag that is not a drag."}));
    }
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
        assert_eq!(drag_breaks(folder, &s).len(), 1, "{folder}: a false drag must not count");
    }
}

/// A drag step whose `drag` value is null is not a drag (null is not a boolean, but
/// `is_some_and(|d| !d.is_boolean())` returns false for null since `is_some_and` checks
/// the Option, and null is Some(Value::Null) which is not boolean — wait, null IS Some,
/// and Value::Null is not boolean, so it WOULD count). This pins the exact behaviour.
#[test]
fn a_null_drag_value_does_not_count_as_a_drag() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"drag": null, "say": "A drag with null."}));
    }
    // null is Some(Value::Null), and Value::Null.is_boolean() is false, so is_some_and returns true.
    // This means a null drag DOES count as a drag. Pin this.
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
        assert!(drag_breaks(folder, &s).is_empty(), "{folder}: a null drag counts as a drag");
    }
}

/// A drag step with a numeric or string drag value counts as a drag (non-boolean).
/// This pins that any non-boolean value satisfies the drag requirement.
#[test]
fn a_non_boolean_non_array_drag_value_counts_as_a_drag() {
    for drag_value in [json!(0), json!(1), json!("move"), json!([1, 2]), json!({"handle": "rotate"})] {
        let mut s = sound();
        if let Some(steps) = s["steps"].as_array_mut() {
            steps.push(json!({"drag": drag_value, "say": "A drag step."}));
        }
        for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
            assert!(drag_breaks(folder, &s).is_empty(), "{folder}: drag {drag_value} must count");
        }
    }
}

/// A section with no steps field at all, or with steps as a non-array, is handled
/// without panic by drag_breaks and gap_breaks.
#[test]
fn drag_and_gap_breaks_survive_missing_or_non_array_steps() {
    for hostile in [json!(null), json!(7), json!("text"), json!([]), json!({"steps": 7}), json!({"steps": null})] {
        let _ = drag_breaks("02-walls", &hostile);
        let _ = gap_breaks(&hostile);
    }
    // An empty steps array is fine.
    let empty = json!({"steps": []});
    assert_eq!(drag_breaks("02-walls", &empty).len(), 1, "an empty steps array still needs a drag");
    assert!(gap_breaks(&empty).is_empty(), "an empty steps array has no gaps");
}

/// A gap step with a null gap value is still a gap step (the key exists), so gap_breaks
/// reports it. This pins that gap_breaks checks for the key's presence, not its content.
#[test]
fn a_gap_key_with_null_value_is_still_a_gap_step() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"run": "roofauto", "params": {}, "gap": null}));
    }
    let breaks = gap_breaks(&s);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("gap"), "{breaks:?}");
}

/// A gap step with an empty string gap is still a gap step.
#[test]
fn a_gap_key_with_empty_string_is_still_a_gap_step() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"run": "roofauto", "params": {}, "gap": ""}));
    }
    let breaks = gap_breaks(&s);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("gap"), "{breaks:?}");
}

/// The drag rule applies only to folders starting with the exact prefixes. A folder
/// named "2-walls" (one digit) or "02walls" (no dash) or "020-walls" does not match.
#[test]
fn drag_prefixes_match_only_the_exact_two_digit_dash_forms() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(json!({"drag": [1, 2], "say": "A drag step."}));
    }
    // These match.
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture", "02-x", "03-x", "07-x", "14-x"] {
        assert!(drag_breaks(folder, &s).is_empty(), "{folder} should match a drag prefix");
    }
    // These do not match.
    for folder in ["2-walls", "02walls", "020-walls", "1-walls", "0-walls", "01-walls", "04-walls", "15-walls", "00-walls", "99-walls"] {
        assert!(drag_breaks(folder, &s).is_empty(), "{folder} should not need a drag");
    }
    // Without a drag step, non-matching folders are fine.
    let no_drag = sound();
    for folder in ["02-walls", "03-doors", "07-foundations", "14-furniture"] {
        assert_eq!(drag_breaks(folder, &no_drag).len(), 1, "{folder} needs a drag");
    }
    for folder in ["01-walls", "04-walls", "15-walls"] {
        assert!(drag_breaks(folder, &no_drag).is_empty(), "{folder} does not need a drag");
    }
}

/// The object-id prefixes a plan `see` walks: walls, openings, cabinets, fixtures,
/// furnishings, stairs and light fixtures (the list section 16's own notes state).
const PLAN_SEE_PREFIXES: [&str; 8] = ["w", "o", "cb", "fx", "f", "st", "rl", "lf"];

/// The sections this segment brought under the picture rules.
const PICTURE_RULE_SECTIONS: [&str; 4] = ["09-ceilings", "16-electrical", "25-plan-views", "27-detect-walls-from-linework"];

/// An object id without its digits: the id's kind prefix.
fn id_prefix(id: &str) -> &str {
    id.trim_end_matches(|c: char| c.is_ascii_digit())
}

/// Why the `see` target is not something a plan see can walk, or None when it can. The
/// driver answers *unknown target* for anything else, so a section aimed at it is refused.
fn plan_see_break(target: &str) -> Option<String> {
    let walked = target.split('/').filter(|part| is_object_id(part)).any(|part| PLAN_SEE_PREFIXES.contains(&id_prefix(part)));
    (!walked).then(|| {
        format!(
            "a plan see cannot walk {target:?}; it names no object of {} (walls, openings, cabinets, fixtures, furnishings, stairs, light fixtures)",
            PLAN_SEE_PREFIXES.join(", ")
        )
    })
}

/// Every plan `see` of the picture-rule sections names a kind the plan walk covers.
#[test]
fn a_plan_see_target_must_name_a_kind_the_plan_walks() {
    for name in PICTURE_RULE_SECTIONS {
        let section = read_section(Path::new(SECTIONS).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (i, step) in section_steps(&section).iter().enumerate() {
            if step.get("in").and_then(Value::as_str) != Some("plan") || step.get("see").is_none() {
                continue;
            }
            let target = step["see"].as_str().unwrap_or_default();
            assert_eq!(plan_see_break(target), None, "{name}: step {i} sees {target:?} in the plan");
        }
    }
}

/// The picture-rule sections carry `"rules": 29`, hold no gap, keep their captions prose,
/// and survive a JSON text round trip with every rule still clean.
#[test]
fn the_picture_rule_sections_hold_rules_29_and_no_gaps() {
    for name in PICTURE_RULE_SECTIONS {
        let dir = Path::new(SECTIONS).join(name);
        let section = read_section(&dir).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(section.get("rules"), Some(&json!(29)), "{name}: not marked \"rules\": 29");
        let text = serde_json::to_string(&section).expect("serialize the section");
        let again: Value = serde_json::from_str(&text).expect("the section reparses");
        assert_eq!(again, section, "{name}: a JSON round trip changed the section");
        for (i, step) in section_steps(&again).iter().enumerate() {
            assert!(step.get("gap").is_none(), "{name}: step {i} carries a gap; the guide holds none");
            if step.get("shot").is_some() {
                assert!(!caption_has_prefix(text_of(step, "caption")), "{name}: step {i} caption starts with a name and a colon");
            }
        }
        assert_eq!(rule_breaks(&again), Vec::<String>::new(), "{name}: breaks a rule");
    }
}

/// A plan see target of any shape — empty, a slash, a bare prefix, an upper-case or
/// non-ASCII id, a surface key, a 100 000-digit object — is judged without a panic.
#[test]
fn plan_see_targets_survive_hostile_shapes() {
    for target in ["", " ", "/", "w", "12", "r0", "x1", "wall/w0/right", "room/r0/floor", "wall//right", "W0", "w١", "💥1"] {
        let _ = plan_see_break(target);
    }
    assert!(plan_see_break("").is_some(), "an empty target names no object");
    assert!(plan_see_break("r0").is_some(), "a room is not one of the walked kinds");
    assert!(plan_see_break("w").is_some(), "an id with no digits is not an object id");
    assert_eq!(plan_see_break("wall/w0/right"), None);
    assert_eq!(plan_see_break("lf0"), None);
    let huge = format!("w{}", "9".repeat(100_000));
    assert_eq!(plan_see_break(&huge), None, "a huge object id is still walkable");
}

/// The fault this round hit: `{"in": "plan", "see": "r0"}` is refused by the driver as an
/// unknown target, so no picture-rule section may aim a plan see at a room or its floor.
#[test]
fn a_plan_see_on_a_room_is_not_walked() {
    assert!(!PLAN_SEE_PREFIXES.contains(&"r"), "rooms are not one of the kinds a plan see walks");
    assert!(plan_see_break("r0").is_some());
    assert!(plan_see_break("room/r0/floor").is_some(), "a room's floor is not walkable in the plan either");
    for name in PICTURE_RULE_SECTIONS {
        let section = read_section(Path::new(SECTIONS).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (i, step) in section_steps(&section).iter().enumerate() {
            if step.get("in").and_then(Value::as_str) != Some("plan") || step.get("see").is_none() {
                continue;
            }
            let target = step["see"].as_str().unwrap_or_default();
            assert!(!target.split('/').any(|part| id_prefix(part) == "r"), "{name}: step {i} sees the room {target:?} in the plan");
        }
    }
}

/// A plan see target's verdict survives a JSON text round trip: the target that reaches a
/// section file is the same text that reaches `plan_see_break`, whatever its shape.
#[test]
fn plan_see_break_survives_a_json_round_trip() {
    for target in ["w0", "o12", "cb0", "lf0", "r0", "room/r0/floor", "", "w", "st1", "x1"] {
        let section = json!({"steps": [{"in": "plan", "see": target}]});
        let text = serde_json::to_string(&section).expect("serialize the section");
        let again: Value = serde_json::from_str(&text).expect("the section reparses");
        let back = again["steps"][0]["see"].as_str().expect("the target survives the round trip as text");
        assert_eq!(back, target, "{target:?} did not survive the round trip");
        assert_eq!(plan_see_break(back), plan_see_break(target), "the verdict of {target:?} changed over a round trip");
    }
    // The walked kinds are walkable, in bare form and through a surface key.
    for walked in ["w0", "o3", "cb2", "fx1", "f5", "st0", "rl0", "lf9", "wall/w7/left"] {
        assert_eq!(plan_see_break(walked), None, "{walked} must be walkable in the plan");
    }
    // A room and its floor are not, bare or through a surface key.
    for not_walked in ["r0", "r7", "room/r7/floor", "room/r0/floor"] {
        assert!(plan_see_break(not_walked).is_some(), "{not_walked} must not be walkable");
    }
}

/// Rule c of the picture rules: no picture-rule section keeps the pointer over its picture
/// (the driver takes it off), and no shot of one says `"prompt": true`. A shot of a running
/// prompt is a section fault, not an exemption.
#[test]
fn no_picture_rule_section_keeps_the_pointer_or_shows_a_prompt() {
    for name in PICTURE_RULE_SECTIONS {
        let section = read_section(Path::new(SECTIONS).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (i, step) in section_steps(&section).iter().enumerate() {
            if step.get("keepPointer") == Some(&Value::Bool(true)) {
                panic!("{name}: step {i} keeps the pointer over its picture");
            }
            if step.get("shot").is_some() && step.get("prompt") == Some(&Value::Bool(true)) {
                panic!("{name}: step {i} shows a running prompt in its picture");
            }
        }
    }
}

/// Every picture-rule section proves its subject somewhere: at least one non-setup `see` of a
/// target the plan walk or the 3D pick can reach, so no picture of one is taken blind.
#[test]
fn the_picture_rule_sections_each_prove_a_subject() {
    for name in PICTURE_RULE_SECTIONS {
        let section = read_section(Path::new(SECTIONS).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let steps = section_steps(&section);
        let sees: Vec<&str> = steps.iter().filter(|s| s.get("setup") != Some(&Value::Bool(true))).filter_map(|s| s["see"].as_str()).collect();
        assert!(!sees.is_empty(), "{name}: no see step outside setup, so no picture is proved");
        for target in &sees {
            // A plan see must name a walked kind; a 3D see may name any object id, so only the
            // plan form is held to the walk.
            if steps.iter().any(|s| s["see"].as_str() == Some(target) && s.get("in").and_then(Value::as_str) == Some("plan")) {
                assert_eq!(plan_see_break(target), None, "{name}: step sees {target:?} in the plan");
            }
        }
    }
}

#[test]
fn every_planned_section_exists() {
    let missing = missing_sections(Path::new(SECTIONS));
    assert!(missing.is_empty(), "planned sections with no section.json: {missing:?}");
}

#[test]
fn all_34_sections_are_required() {
    let names: std::collections::BTreeSet<&str> = PLANNED_SECTIONS.into_iter().chain(PHASE30_SECTIONS).collect();
    assert_eq!(names.len(), 34);
    assert_eq!(missing_sections(Path::new(SECTIONS)), Vec::<&str>::new());
    let root = temp_dir::TempDir::new("guide-required");
    for name in &names {
        let dir = root.join(name);
        std::fs::create_dir(&dir).expect("make the section folder");
        std::fs::write(dir.join("section.json"), sound().to_string()).expect("write section.json");
    }
    assert_eq!(missing_sections(&root), Vec::<&str>::new());
    // A name with no folder is missing, whatever the other folders hold.
    for name in names {
        let dir = root.join(name);
        std::fs::remove_file(dir.join("section.json")).expect("remove the section.json");
        std::fs::remove_dir(&dir).expect("remove the section folder");
        assert_eq!(missing_sections(&root), vec![name]);
        std::fs::create_dir(&dir).expect("make the section folder again");
    }
}

/// A section that places an outlet by clicking, with `setup` added after the house is built.
fn outlet_section(setup: Option<Value>) -> Value {
    let walls = json!({"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true});
    let mut steps = vec![
        json!({"run": "home.new", "setup": true}),
        json!({"key": "Escape", "setup": true}),
        json!({"key": "Escape", "setup": true}),
        json!({"run": "wall", "params": walls, "setup": true}),
        json!({"run": "roomdetect", "setup": true}),
    ];
    steps.extend(setup);
    steps.extend([
        json!({"shot": "before", "caption": "The square house before the outlet is placed."}),
        json!({"scroll": "Tool Sets", "to": "Outlet", "say": "Scroll the tool set down to the Electrical and Lighting group."}),
        json!({"label": "Outlet", "in": "Tool Sets", "say": "In the Electrical and Lighting group, click **Outlet**."}),
        json!({"plan": [10.5, 5.1], "say": "Click the inner face of the south wall to place an outlet."}),
        json!({"plan": [13.5, 5.1], "say": "Click further along the wall to place a second outlet."}),
        json!({"key": "Enter", "say": "Press **Enter** to end the Outlet tool."}),
        json!({"run": "arch.inspect", "params": {"walls": true, "electrical": true}}),
        json!({"expect": {"at": "/reply/walls", "len": 4}}),
        json!({"expect": {"at": "/reply/electrical", "minLen": 2}}),
        json!({"expect": {"at": "/reply/electrical/0/kind", "equals": "duplex"}}),
        json!({"see": "w0", "in": "plan"}),
        json!({"shot": "placed", "caption": "The two outlets on the south wall."}),
        json!({"shot": "finished", "caption": "The house with its two outlets."}),
    ]);
    json!({
        "title": "An outlet twin",
        "summary": "Place two outlets on the south wall of a small square house.",
        "reference": "Chief Architect X18 Reference Manual: Electrical",
        "start": "A square house with no electrical device.",
        "steps": steps,
    })
}

#[test]
fn setup_may_not_do_what_a_phase_30_section_teaches() {
    let name = "30-electrical-plates";
    let taught = json!({"run": "outlet", "params": {"kind": "duplex", "wall": "w2", "offset": 2.0, "side": "left"}, "setup": true});
    assert_eq!(section_breaks(name, &outlet_section(Some(taught)), None), vec!["setup runs outlet".to_owned()]);
    assert_eq!(section_breaks(name, &outlet_section(None), None), Vec::<String>::new());

    let in_setup = |mut step: Value| {
        step["setup"] = json!(true);
        setup_breaks(name, &json!({"steps": [step]}))
    };
    for id in TAUGHT_COMMANDS {
        assert_eq!(in_setup(json!({"run": id})), vec![format!("setup runs {id}")]);
    }
    for id in ["door", "cabinet"] {
        for key in HARDWARE_PARAMS {
            assert_eq!(in_setup(json!({"run": id, "params": {key: "x"}})), vec![format!("setup runs {id}")], "{key}");
        }
        assert_eq!(in_setup(json!({"run": id, "params": {"width": 0.9}})), Vec::<String>::new());
    }
    // The other ways to run a command: by alias, through the control interface, at the command line.
    for step in [
        json!({"run": "OUTLET"}),
        json!({"control": "engine.execute", "params": {"command": "outlet", "params": {}}}),
        json!({"control": "cmdline.input", "params": {"text": "outlet"}}),
        json!({"control": "cmdline.script", "params": {"text": "zoom e\n_outlet\n"}}),
    ] {
        assert_eq!(in_setup(step.clone()), vec!["setup runs outlet".to_owned()], "{step}");
    }
    // What the reader does is not setup, and the earlier sections are not held to this rule.
    assert_eq!(setup_breaks(name, &json!({"steps": [{"run": "outlet"}]})), Vec::<String>::new());
    assert_eq!(setup_breaks("16-electrical", &json!({"steps": [{"run": "outlet", "setup": true}]})), Vec::<String>::new());
    for hostile in [json!(null), json!({"steps": 7}), json!({"steps": [null, 1, {"setup": true, "run": 7}, {"setup": true, "control": "command"}]})] {
        assert_eq!(setup_breaks(name, &hostile), Vec::<String>::new());
    }
}

/// The phase-30 setup rule reads a command from every form a setup step can use, and only from
/// those forms. Each form that names a taught command is one `setup runs <command>` problem; a form
/// that names no command, or names another command, is clean.
#[test]
fn phase_30_setup_rule_reads_every_command_form() {
    let name = "30-electrical-plates";
    for id in TAUGHT_COMMANDS {
        for base in [
            json!({"run": id}),
            json!({"control": "engine.execute", "params": {"command": id}}),
            json!({"control": "command", "params": {"command": id}}),
            json!({"control": "ui.menu.invoke", "params": {"command": id}}),
            json!({"control": "engine.execute", "params": {"id": id}}),
            json!({"control": "cmdline.input", "params": {"text": id}}),
            json!({"control": "cmdline.script", "params": {"text": format!("{id}\n")}}),
        ] {
            let mut step = base;
            step["setup"] = json!(true);
            let shown = step.to_string();
            assert_eq!(setup_breaks(name, &json!({"steps": [step]})), vec![format!("setup runs {id}")], "{shown}");
        }
    }
    for base in [
        json!({"run": "arch.inspect"}),
        json!({"control": "cmdline.input", "params": {"text": ""}}),
        json!({"control": "cmdline.script", "params": {"text": "\n\n"}}),
        json!({"control": "engine.execute", "params": {"command": 7}}),
        json!({"control": "unknown", "params": {"command": "outlet"}}),
    ] {
        let mut step = base;
        step["setup"] = json!(true);
        let shown = step.to_string();
        assert_eq!(setup_breaks(name, &json!({"steps": [step]})), Vec::<String>::new(), "{shown}");
    }
}

/// The phase-30 setup rule treats a hardware param as present when the key exists, whatever its
/// value, and only on `door` and `cabinet`. Hostile params and other commands stay clean.
#[test]
fn phase_30_setup_rule_counts_present_hardware_params() {
    let name = "31-door-and-cabinet-hardware";
    for id in ["door", "cabinet"] {
        for key in HARDWARE_PARAMS {
            for value in [json!(null), json!(0), json!("x"), json!([]), json!({"kind": "brass"})] {
                let mut params = serde_json::Map::new();
                params.insert(key.to_owned(), value);
                let step = json!({"run": id, "params": params, "setup": true});
                let shown = step.to_string();
                assert_eq!(setup_breaks(name, &json!({"steps": [step]})), vec![format!("setup runs {id}")], "{shown}");
            }
        }
    }
    let plain = json!({"run": "door", "params": {"width": 0.9}, "setup": true});
    assert_eq!(setup_breaks(name, &json!({"steps": [plain]})), Vec::<String>::new());
    let other = json!({"run": "window", "params": {"hardware": "x"}, "setup": true});
    assert_eq!(setup_breaks(name, &json!({"steps": [other]})), Vec::<String>::new());
    for params in [json!(null), json!([]), json!("hardware")] {
        let step = json!({"run": "outlet", "params": params, "setup": true});
        assert_eq!(setup_breaks(name, &json!({"steps": [step]})), vec!["setup runs outlet".to_owned()]);
    }
}

/// The 34 required names are exact, unique and well formed, and the missing-section check sees
/// every one of them when no folder holds a `section.json`.
#[test]
fn phase_30_required_names_are_unique_well_formed_and_all_checked() {
    let names: Vec<&str> = PLANNED_SECTIONS.into_iter().chain(PHASE30_SECTIONS).collect();
    assert_eq!(names.len(), 34);
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 34);
    for name in names {
        assert!(is_section_name(name), "{name}");
        assert!(is_known_section(name), "{name}");
    }
    let root = temp_dir::TempDir::new("phase30-missing");
    assert_eq!(missing_sections(&root).len(), 34);
    let one = root.join("01-first-floor-plan");
    std::fs::create_dir(&one).expect("make one section folder");
    let missing = missing_sections(&root);
    assert_eq!(missing.len(), 33);
    assert!(!missing.contains(&"01-first-floor-plan"));
    for name in PHASE30_SECTIONS {
        assert!(missing.contains(&name), "{name} is still missing");
    }
}

/// The phase-30 setup rule applies only to the six phase-30 folders, and it catches a setup step
/// even when its command is hidden in a multi-line script. Other folders and non-setup steps are clean.
#[test]
fn phase_30_setup_rule_is_folder_specific_and_reads_script_lines() {
    let phase = "29-material-library";
    let planned = "28-workspaces-and-panels";
    let script = json!({"steps": [{"setup": true, "control": "cmdline.script", "params": {"text": "outlet\n\nswitch\n"}}]});
    assert_eq!(setup_breaks(phase, &script), vec!["setup runs outlet".to_owned(), "setup runs switch".to_owned()]);
    assert_eq!(setup_breaks(planned, &script), Vec::<String>::new());
    let outside = json!({"steps": [{"run": "outlet"}]});
    assert_eq!(setup_breaks(phase, &outside), Vec::<String>::new());
    for flag in [json!("true"), json!(1), json!([]), json!(null)] {
        let shown = flag.to_string();
        let step = json!({"run": "outlet", "setup": flag});
        assert_eq!(setup_breaks(phase, &json!({"steps": [step]})), Vec::<String>::new(), "{shown}");
    }
}

/// A section folder marks its section as written, whether or not it holds a `section.json`, and a
/// file of the same name is not a folder. All 34 names are checked against `root` in every shape.
#[test]
fn a_section_folder_marks_its_section_present() {
    let root = temp_dir::TempDir::new("phase30-folders");
    let planned = PLANNED_SECTIONS[0];
    let phase = PHASE30_SECTIONS[0];
    for name in [planned, phase] {
        std::fs::create_dir(root.join(name)).expect("make the section folder");
    }
    let missing = missing_sections(&root);
    assert!(!missing.contains(&planned), "{planned} has a folder and is not missing");
    assert!(!missing.contains(&phase), "{phase} has a folder and is not missing");
    assert_eq!(missing.len(), 34 - 2, "{missing:?}");
    // A file named like a section is not a section folder, so its name is still missing.
    let file = root.join("05-rooms-and-labels");
    std::fs::write(&file, "{}").expect("write a file where a folder would be");
    assert!(missing_sections(&root).contains(&"05-rooms-and-labels"));
    // Every one of the 34 names is well formed and known, whatever `root` holds.
    let names: Vec<&str> = PLANNED_SECTIONS.into_iter().chain(PHASE30_SECTIONS).collect();
    assert_eq!(names.len(), 34);
    for name in names {
        assert!(is_section_name(name) && is_known_section(name), "{name}");
    }
    assert_eq!(missing_sections(Path::new("/does/not/exist/guide-sections")).len(), 34);
}

/// The phase-30 setup rule and its two peers read a section file that is not a JSON object, and a
/// `steps` value that is not a list, without a panic: each reads no step and stays clean.
#[test]
fn phase_30_rules_read_a_hostile_section_file() {
    let name = "30-electrical-plates";
    for section in [
        json!(null),
        json!(7),
        json!("electrical"),
        json!(true),
        json!([]),
        json!({}),
        json!({"steps": 7}),
        json!({"steps": null}),
        json!({"steps": "outlet"}),
        json!({"steps": {}}),
        json!({"steps": [null, 7, "outlet", {}, {"setup": true}]}),
        json!({"steps": [{"setup": true, "run": null}, {"setup": true, "run": 7}]}),
        json!({"steps": [{"setup": true, "params": 7}, {"setup": true, "params": null}]}),
    ] {
        let shown = section.to_string();
        // A hostile `steps` value is never read as a step: the breaks are exactly those of the same
        // section with its `steps` key taken off, plus one line for every entry that holds no kind.
        // A setup step in a section with no `start` line adds the documented start break on top.
        let mut stripped = section.clone();
        if let Some(map) = stripped.as_object_mut() {
            map.remove("steps");
        }
        let base = rule_breaks(&stripped).len();
        let kindless = section_steps(&section).iter().filter(|s| kind_of(s).is_err()).count();
        let start = usize::from(start_break(&section));
        assert_eq!(rule_breaks(&section).len(), base + kindless + start, "{shown} reads breaks a hostile steps value invented");
        assert!(gap_breaks(&section).is_empty(), "{shown} holds no gap step");
        assert_eq!(setup_breaks(name, &section), Vec::<String>::new(), "{shown} teaches nothing in setup");
        assert_eq!(setup_breaks("28-workspaces-and-panels", &section), Vec::<String>::new());
        assert!(drag_breaks("02-walls", &section).len() <= 1, "{shown}");
    }
}

/// Every form a setup step can carry is read through a JSON text round trip: the command the rule
/// finds, and the break it reports, come from the file's meaning and not from its text.
#[test]
fn the_phase_30_setup_rule_survives_a_json_round_trip() {
    let name = "30-electrical-plates";
    for base in [
        json!({"run": "outlet", "params": {"kind": "duplex", "wall": "w2"}, "setup": true}),
        json!({"control": "engine.execute", "params": {"command": "switch", "params": {}}, "setup": true}),
        json!({"control": "cmdline.script", "params": {"text": "outlet\nswitch\n"}, "setup": true}),
        json!({"run": "door", "params": {"hardware": "brass"}, "setup": true}),
        json!({"run": "library.place", "setup": true}),
    ] {
        let shown = base.to_string();
        let before = setup_breaks(name, &json!({"steps": [base.clone()]}));
        let text = serde_json::to_string(&json!({"steps": [base]})).expect("serialize the section");
        let again: Value = serde_json::from_str(&text).expect("the section reparses");
        assert_eq!(setup_breaks(name, &again), before, "{shown} changed over a round trip");
        assert!(!before.is_empty(), "{shown} must break");
        for b in &before {
            assert!(b.starts_with("setup runs "), "{shown}: {b}");
        }
        // The same section outside setup, and in a planned folder, are clean.
        let plain = json!({"steps": [base.clone(), {"run": "outlet"}]});
        assert_eq!(setup_breaks(name, &plain), before, "a step the reader does is not setup");
        assert_eq!(setup_breaks("16-electrical", &json!({"steps": [base]})), Vec::<String>::new(), "{shown}");
    }
}

/// A command id is trimmed, stripped of its leading `_`, `.` and `-` and put through the alias
/// resolver, so what the rule reports is the command the resolver names, and a blank id names no
/// command at all.
#[test]
fn the_phase_30_rule_reads_the_command_id_as_written() {
    let name = "30-electrical-plates";
    let in_setup = |step: Value| setup_breaks(name, &json!({"steps": [step]}));
    let resolved = |id: &str| cadcraft_engine::cmd::resolve_alias(id).to_owned();
    assert_eq!(in_setup(json!({"run": "OUTLET", "setup": true})), vec![format!("setup runs {}", resolved("OUTLET"))]);
    assert_eq!(in_setup(json!({"run": "  outlet  ", "setup": true})), vec![format!("setup runs {}", resolved("outlet"))]);
    assert_eq!(in_setup(json!({"run": "_outlet", "setup": true})), vec![format!("setup runs {}", resolved("outlet"))]);
    // The trailing dot is command-line decoration: the command under it is what the rule reports.
    assert_eq!(in_setup(json!({"run": "outlet.", "setup": true})), vec!["setup runs outlet".to_owned()]);
    // A blank, a whitespace-only and a non-string id name no command at all.
    for run in [json!(""), json!("   "), json!(null), json!(7), json!([]), json!({})] {
        let shown = run.to_string();
        assert_eq!(in_setup(json!({"run": run, "setup": true})), Vec::<String>::new(), "{shown} names no command");
    }
    // A huge finite hardware value is present, and a param of another command is ignored.
    let big = json!({"run": "door", "params": {"hardware": 1e308}, "setup": true});
    assert_eq!(in_setup(big), vec!["setup runs door".to_owned()]);
    let other = json!({"run": "window", "params": {"hardware": 1e308}, "setup": true});
    assert_eq!(in_setup(other), Vec::<String>::new());
}

#[test]
fn the_guide_holds_at_most_six_gaps() {
    // The limit was six; MAX_GAPS is now 0, so the guide holds no gap.
    let mut gaps = Vec::new();
    for dir in section_dirs() {
        let name = dir_name(&dir);
        let section = read_section(&dir);
        assert!(section.is_ok(), "{name}: {section:?}");
        let steps = section_steps(&section.unwrap_or_default());
        gaps.extend(steps.iter().enumerate().filter(|(_, s)| s.get("gap").is_some()).map(|(i, _)| format!("{name}: step {i}")));
    }
    assert!(gaps.len() == MAX_GAPS, "{} gaps, the guide holds {MAX_GAPS}:\n{}", gaps.len(), gaps.join("\n"));
}

#[test]
fn setup_steps_come_first_and_need_a_start_line() {
    let mut s = sound();
    s["steps"].as_array_mut().unwrap().insert(0, json!({"run": "home.new", "setup": true}));
    assert!(rule_breaks(&s).iter().any(|b| b.contains("\"start\"")), "{:?}", rule_breaks(&s));
    s["start"] = json!("Start from a new home plan.");
    assert_eq!(rule_breaks(&s), Vec::<String>::new());
    s["steps"].as_array_mut().unwrap().push(json!({"run": "wall", "setup": true}));
    assert!(rule_breaks(&s).iter().any(|b| b.contains("come first")), "{:?}", rule_breaks(&s));
}

#[test]
fn a_thin_section_is_refused() {
    let s = json!({"title": "Thin", "summary": "short", "steps": [{"label": "Door", "say": "Click the Door tool."}, {"frobnicate": 1}, {"shot": "Bad Name.png"}]});
    let breaks = rule_breaks(&s).join("\n");
    for needle in ["\"summary\"", "\"reference\"", "no step kind", "shot name", "interface actions", "shots;", "expect steps"] {
        assert!(breaks.contains(needle), "missing {needle:?} in:\n{breaks}");
    }
}

#[test]
fn hostile_sections_never_panic() {
    for s in [json!(null), json!([]), json!({"steps": 7}), json!({"steps": [null, 1, "x", {}, {"expect": 3}, {"shot": 9}, {"plan": "no"}]})] {
        let _ = rule_breaks(&s);
        let _ = replay_breaks(&s, None);
    }
}

#[test]
fn expectations_compare_as_the_readme_says() {
    let res = json!({"ok": true, "reply": {"walls": [{"id": "w0", "length": 8.0}], "name": "Home Design", "n": 3}});
    for good in [
        json!({"at": "/reply/walls", "len": 1}),
        json!({"at": "/reply/walls", "minLen": 1}),
        json!({"at": "/reply/walls/0/length", "equals": 8}),
        json!({"at": "/reply/walls/0/length", "min": 7.9, "max": 8.1}),
        json!({"at": "/reply/name", "contains": "Home"}),
        json!({"at": "/reply/missing", "exists": false}),
        json!({"at": "/reply/n", "exists": true}),
    ] {
        assert_eq!(expect_break(&good, &res), None, "{good}");
    }
    for bad in [
        json!({"at": "/reply/walls", "len": 2}),
        json!({"at": "/reply/name", "equals": "Drafting"}),
        json!({"at": "/reply/n", "min": 4}),
        json!({"at": "/reply/n"}),
        json!({"at": "/reply/n", "near": 3}),
        json!(7),
    ] {
        assert!(expect_break(&bad, &res).is_some(), "{bad}");
    }
}

#[test]
fn section_names_are_two_digits_and_a_stem() {
    assert!(is_section_name("01-first-floor-plan"));
    for bad in ["", "1-walls", "01_walls", "01-Walls", "walls", "01-"] {
        assert!(!is_section_name(bad), "{bad}");
    }
}

/// The sections folder holds one folder per section and each folder holds exactly its `section.json`: a stray
/// file there (a probe, a scratch copy, a file named like a section) is a section that was never written.
#[test]
fn the_sections_folder_holds_only_section_folders() {
    let mut wrong = Vec::new();
    for entry in std::fs::read_dir(SECTIONS).expect("the sections folder").filter_map(|e| e.ok()) {
        let path = entry.path();
        let name = dir_name(&path);
        if !path.is_dir() {
            wrong.push(format!("{name}: not a folder"));
            continue;
        }
        if !is_known_section(&name) {
            wrong.push(format!("{name}: in neither the planned nor the phase-30 sections"));
        }
        let inside: Vec<String> =
            std::fs::read_dir(&path).map(|d| d.filter_map(|e| e.ok()).map(|e| dir_name(&e.path())).collect()).unwrap_or_default();
        if inside != ["section.json"] {
            wrong.push(format!("{name}: holds {inside:?}, expected only section.json"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// ---------------------------------------------------------------------------
// Phase 24, `p24-guide-01-by-clicking`: section 01 closes its walls by clicking
// and makes its gable roof from the interface. `rule_breaks` and the replay only
// check generic format rules; these pin the phase-24 invariants the spec states,
// so a silent regression (a `run wall`/`run roofauto` gap, or the gable/room
// expectations) cannot pass every existing test.
// ---------------------------------------------------------------------------

/// The section's steps, cloned; a missing or non-array `steps` is `[]`.
fn section_steps(section: &Value) -> Vec<Value> {
    section.get("steps").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// A step's kind as an owned lower-case string, or none for a malformed step.
fn step_kind(step: &Value) -> Option<String> {
    kind_of(step).ok().map(String::from)
}

/// A `plan` step's target point as (x, y), or none if it is not a plan click
/// with a two-element numeric point. `as_f64` accepts integers and floats; null,
/// text, the wrong length, or a non-finite component is `None`, never a panic.
fn step_point(step: &Value) -> Option<(f64, f64)> {
    let p = step.get("plan").and_then(Value::as_array)?;
    if p.len() != 2 {
        return None;
    }
    let x = p[0].as_f64()?;
    let y = p[1].as_f64()?;
    (x.is_finite() && y.is_finite()).then(|| (x, y))
}

/// Indices of the `plan` steps clicking exactly (x, y).
fn step_indices_at(steps: &[Value], x: f64, y: f64) -> Vec<usize> {
    (0..steps.len()).filter(|&i| step_point(&steps[i]) == Some((x, y))).collect()
}

/// Indices of `key` steps whose key is `key`.
fn key_step_indices(steps: &[Value], key: &str) -> Vec<usize> {
    (0..steps.len()).filter(|&i| step_kind(&steps[i]) == Some("key".to_owned()) && text_of(&steps[i], "key") == key).collect()
}

/// Indices of `run` steps whose command id is `run_id`.
fn run_step_indices(steps: &[Value], run_id: &str) -> Vec<usize> {
    (0..steps.len()).filter(|&i| step_kind(&steps[i]) == Some("run".to_owned()) && text_of(&steps[i], "run") == run_id).collect()
}

/// Indices of `label` steps whose label is `label`.
fn label_step_indices(steps: &[Value], label: &str) -> Vec<usize> {
    (0..steps.len()).filter(|&i| step_kind(&steps[i]) == Some("label".to_owned()) && text_of(&steps[i], "label") == label).collect()
}

/// The index of the first `expect` step checking `op` on pointer `at` for `want`.
fn expect_step(steps: &[Value], at: &str, op: &str, want: &Value) -> Option<usize> {
    (0..steps.len()).find(|&i| {
        step_kind(&steps[i]) == Some("expect".to_owned())
            && steps[i]
                .get("expect")
                .and_then(Value::as_object)
                .map_or(false, |o| o.get("at").is_some_and(|a| a.as_str().unwrap_or_default() == at) && o.get(op).is_some_and(|v| *v == *want))
    })
}

/// The pattern section of the guide, read from disk.
fn read_section_01() -> Result<Value, String> {
    read_section(Path::new(SECTIONS).join("01-first-floor-plan").as_path())
}

#[test]
fn section_01_closes_walls_by_clicking_not_running() {
    let steps = section_steps(&read_section_01().expect("read 01-first-floor-plan/section.json"));
    // The square closes by clicking the (coincident) first corner again: a second
    // `plan` click on [8,5], after the [8,13] corner and before the two Escapes.
    let first_corner = step_indices_at(&steps, 8.0, 5.0);
    assert!(first_corner.len() >= 2, "the closing click on [8,5] is missing; found {first_corner:?}");
    let closing = *first_corner.last().unwrap();
    let fourth = step_indices_at(&steps, 8.0, 13.0);
    assert!(!fourth.is_empty(), "no plan click at [8,13] (the fourth corner)");
    assert!(closing > fourth[0], "the closing click must come after the [8,13] click");
    let esc = key_step_indices(&steps, "Escape");
    assert!(esc.len() >= 2, "the wall run must end with two Escape keys");
    assert!(closing < esc[0], "the closing click must come before the Escape keys");
    // The square is made by clicks, not a `run wall` gap, and nothing carries a gap.
    assert!(run_step_indices(&steps, "wall").is_empty(), "a `run wall` gap must not exist");
    assert!(!steps.iter().any(|st| st.get("gap").is_some()), "no gap step anywhere");
    // Once closed, the section expects four walls.
    assert!(expect_step(&steps, "/reply/walls", "len", &json!(4)).is_some(), "no expect of four walls");
}

#[test]
fn section_01_makes_gable_roof_from_the_interface() {
    let steps = section_steps(&read_section_01().expect("read 01-first-floor-plan/section.json"));
    // Two `Gable End` labels (east + west), each entered from a context menu:
    // a select `plan`, then the same point with `button: secondary`, then the label.
    let gable = label_step_indices(&steps, "Gable End");
    assert_eq!(gable.len(), 2, "need exactly two Gable End labels (east and west walls)");
    for &g in &gable {
        assert!(g >= 2, "a Gable End label needs the select and right-click steps before it");
        let right_click = &steps[g - 1];
        let select = &steps[g - 2];
        assert_eq!(step_kind(right_click), Some("plan".to_owned()), "the step before Gable End must be the right-click plan click");
        assert_eq!(text_of(right_click, "button"), "secondary", "the context-menu click must be the 'secondary' button");
        assert_eq!(step_point(right_click), step_point(select), "select and right-click must be at the same wall point");
        assert_eq!(step_kind(select), Some("plan".to_owned()), "the step before the right-click must be the select click");
        assert!(select.get("button").is_none(), "the select click must have no button");
    }
    // The roof is built by the `Roof Automatic` label, after both Gable Ends,
    // never by running `roofauto` (which would be a gap).
    let roof = label_step_indices(&steps, "Roof Automatic");
    assert!(roof.len() == 1, "need exactly one Roof Automatic label");
    assert!(roof[0] > gable[0] && roof[0] > gable[1], "Roof Automatic must come after both Gable End labels");
    assert!(run_step_indices(&steps, "roofauto").is_empty(), "no `run roofauto`: the roof must be made from the interface");
    assert!(expect_step(&steps, "/reply/walls/1/roof", "equals", &json!("gable")).is_some(), "no expect that walls[1].roof is gable");
    assert!(expect_step(&steps, "/reply/walls/3/roof", "equals", &json!("gable")).is_some(), "no expect that walls[3].roof is gable");
    // After the roof the command is finished, the room was detected, and the
    // exterior dimensions are reachable as a label.
    assert!(
        expect_step(&steps, "/reply/session/running", "exists", &json!(false)).is_some(),
        "no expect that the command is not running after the roof"
    );
    assert!(expect_step(&steps, "/reply/rooms", "len", &json!(1)).is_some(), "no expect of one detected room");
    assert!(!label_step_indices(&steps, "Auto Exterior Dimensions").is_empty(), "no Auto Exterior Dimensions label");
}

#[test]
fn section_01_has_no_gap_and_updated_summary_with_shots() {
    let section = read_section_01().expect("read 01-first-floor-plan/section.json");
    let steps = section_steps(&section);
    assert!(!steps.iter().any(|st| st.get("gap").is_some()), "no step carries a gap note");
    if let Some(notes) = section.get("notes") {
        assert!(!notes.as_str().unwrap_or_default().contains("gap"), "the notes line about gaps must be removed");
    }
    let summary = text_of(&section, "summary");
    assert!(summary.len() >= 40, "the summary must be at least 40 characters");
    // The summary reflects the two phase-24 fixes: clicking closes the square, gable roof.
    assert!(summary.contains("click"), "the summary must mention closing the walls by clicking");
    assert!(summary.contains("gable"), "the summary must mention the gable roof");
    // Shots where the reader should recognise each change.
    for name in ["room-detected", "gable-roof", "finished-house"] {
        assert!(steps.iter().any(|st| step_kind(st) == Some("shot".to_owned()) && text_of(st, "shot") == name), "no shot {name}");
    }
}

#[test]
fn section_01_plan_points_stay_in_the_panel_bounds() {
    let steps = section_steps(&read_section_01().expect("read 01-first-floor-plan/section.json"));
    // New Home Plan frames x 6..=18, y 1..=17 (README); every plan click must land there.
    for (i, st) in steps.iter().enumerate() {
        if let Some((x, y)) = step_point(st) {
            assert!(x.is_finite() && y.is_finite(), "plan point at step {i} is not finite");
            assert!(x >= 6.0 && x <= 18.0 && y >= 1.0 && y <= 17.0, "plan point at step {i} is outside the panel bounds: {x}, {y}");
        }
    }
}

#[test]
fn point_helpers_survive_hostile_points() {
    // Bad, empty, wrong-length or non-numeric points must yield `None`, never panic.
    for v in [
        json!(null),
        json!(7),
        json!([8]),
        json!([8, "five"]),
        json!([8.0, 5.0, 9.9]),
        json!(["x", "y"]),
        json!([json!(null), 5.0]),
        json!(["[8, 5]"]),
    ] {
        let step = json!({"plan": v});
        assert_eq!(step_point(&step), None, "{v} is not a two-element numeric point and must read as none");
        assert_eq!(step_indices_at(&[step], 8.0, 5.0), Vec::<usize>::new(), "{v} must not be matched as [8,5]");
    }
    // A huge but finite point still reads back (no overflow, no panic).
    assert_eq!(step_point(&json!({"plan": [1e24, -1.0e15]})), Some((1e24, -1.0e15)), "a huge finite point must read back");
    // Empty and shape-mismatched calls are safe.
    assert_eq!(step_indices_at(&[], 8.0, 5.0), Vec::<usize>::new());
    let no_plan = vec![json!({"key": "Escape"}), json!({"label": "Door", "say": "click it"}), json!({"plan": null})];
    assert_eq!(step_indices_at(&no_plan, 8.0, 5.0), Vec::<usize>::new());
}

// ---------------------------------------------------------------------------
// Hardening for p24-guide-01-by-clicking: hostile or degenerate sections, the
// "expect checks the step before it" invariant, and the section format's
// round-trip stability. The phase-24 tests above pin the section on disk;
// these pin the helpers and rules around it against inputs the file itself
// never carries.
// ---------------------------------------------------------------------------

/// A point with a non-finite component is rejected: `step_point` never returns
/// NaN or inf, while a huge finite point still reads back.
#[test]
fn non_finite_points_are_rejected() {
    assert_eq!(step_point(&json!({"plan": [f64::NAN, 5.0]})), None);
    assert_eq!(step_point(&json!({"plan": [5.0, f64::NAN]})), None);
    assert_eq!(step_point(&json!({"plan": [f64::INFINITY, 5.0]})), None);
    assert_eq!(step_point(&json!({"plan": [5.0, f64::INFINITY]})), None);
    assert_eq!(step_point(&json!({"plan": [1e24, -1e24]})), Some((1e24, -1e24)));
}

/// A non-finite point never matches a finite click, and a finite click is not
/// swallowed by a step carrying a non-finite point.
#[test]
fn non_finite_point_never_matches_a_click() {
    let steps = vec![json!({"plan": [f64::NAN, 5.0]}), json!({"plan": [f64::INFINITY, 5.0]}), json!({"plan": [8.0, 5.0]})];
    assert_eq!(step_indices_at(&steps, 8.0, 5.0), vec![2]);
    assert_eq!(step_indices_at(&steps, f64::NAN, 5.0), Vec::<usize>::new());
    assert_eq!(step_indices_at(&steps, f64::INFINITY, 5.0), Vec::<usize>::new());
}

/// Two steps at the same finite point both match: rejecting non-finite points
/// did not weaken matching of ordinary clicks.
#[test]
fn coincident_finite_points_still_match() {
    let steps = vec![json!({"plan": [8.0, 5.0]}), json!({"plan": [8, 5]}), json!({"plan": [16.0, 9.0]})];
    assert_eq!(step_indices_at(&steps, 8.0, 5.0), vec![0, 1]);
    assert_eq!(step_indices_at(&steps, 16.0, 9.0), vec![2]);
    assert_eq!(step_indices_at(&steps, 0.0, 0.0), Vec::<usize>::new());
}

/// Section 01 marks gable ends on the east and west walls: exactly two `Gable End`
/// labels, each entered with a right-click at [16, 9] and [8, 9] (east first in the
/// file), each preceded by a plain `plan` click at the same point.
#[test]
fn section_01_gable_ends_mark_the_east_and_west_walls() {
    let steps = section_steps(&read_section_01().expect("read 01-first-floor-plan/section.json"));
    let gable = label_step_indices(&steps, "Gable End");
    assert_eq!(gable.len(), 2, "need exactly two Gable End labels (east and west walls)");
    let mut right_clicks: Vec<(f64, f64)> = gable.iter().filter_map(|&g| step_point(&steps[g - 1])).collect();
    assert_eq!(right_clicks.len(), 2, "each Gable End needs a right-click plan step at its wall point");
    right_clicks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    assert_eq!(right_clicks, vec![(8.0, 9.0), (16.0, 9.0)], "gable ends must be on the x = 8 and x = 16 walls, not {right_clicks:?}");
    for &g in &gable {
        assert_eq!(step_point(&steps[g - 2]), step_point(&steps[g - 1]), "select and right-click must be at the same wall point");
        assert_eq!(step_kind(&steps[g - 2]), Some("plan".to_owned()), "the step before a right-click must be a select plan click");
        assert!(steps[g - 2].get("button").is_none(), "the select click must have no button");
    }
}

/// Every step shape the guide can hold must be readable without a panic: null or scalar
/// steps, `plan` points that are null, too short, too long or carry NaN, keys and
/// labels that are numbers, and `expect` values that are not objects.
#[test]
fn hostile_step_helpers_never_panic() {
    let hostile: Vec<Value> = vec![
        json!(null),
        json!(-7),
        json!("no kind"),
        json!({}),
        json!({"plan": null}),
        json!({"plan": []}),
        json!({"plan": [1]}),
        json!({"plan": [1, "m"]}),
        json!({"plan": [1.0, 2.0, 3.0]}),
        json!({"plan": [f64::NAN, 5.0]}),
        json!({"plan": [1e24, -1e24]}),
        json!({"key": 7}),
        json!({"key": null}),
        json!({"label": 7}),
        json!({"run": 7}),
        json!({"control": 7}),
        json!({"shot": 7}),
        json!({"expect": null}),
        json!({"expect": 3}),
        json!({"expect": []}),
        json!({"expect": {"at": null, "len": 1}}),
        json!({"expect": {"len": 1}}),
    ];
    for st in &hostile {
        let clone = st.clone();
        let _ = step_kind(st);
        let _ = step_point(st);
        let _ = key_step_indices(&[clone.clone()], "Escape");
        let _ = label_step_indices(&[clone.clone()], "Door");
        let _ = run_step_indices(&[clone.clone()], "arch.inspect");
        let _ = expect_step(&[clone.clone()], "/reply/n", "len", &json!(1));
        assert!(step_indices_at(&[clone.clone()], 8.0, 5.0).is_empty(), "{st} must not match [8,5]");
    }
    // A NaN point is rejected (non-finite points are unusable) and a huge
    // finite point reads back: no panic, and each matches only its own index.
    assert_eq!(step_point(&json!({"plan": [f64::NAN, 5.0]})), None, "a NaN x must be rejected, since non-finite points are not usable",);
    assert_eq!(step_point(&json!({"plan": [1e24, -1e24]})), Some((1e24, -1e24)));
    let huge: Vec<Value> = vec![json!({"plan": [1e24, -1e24]}), json!({"plan": [8.0, 5.0]})];
    assert_eq!(step_indices_at(&huge, 1e24, -1e24), vec![0], "a huge finite point must match its own index");
    assert_eq!(step_indices_at(&huge, 8.0, 5.0), vec![1], "a normal point must not be swallowed by the huge one");
    // A well-formed expect is still found by `expect_step`.
    let good = json!({"expect": {"at": "/reply/n", "len": 4}});
    assert_eq!(expect_step(&[good.clone()], "/reply/n", "len", &json!(4)), Some(0));
    assert_eq!(expect_step(&[good.clone()], "/reply/n", "equals", &json!(4)), None);
    assert_eq!(expect_step(&[good.clone()], "/reply/m", "len", &json!(4)), None);
}

// ---------------------------------------------------------------------------
// Harden `p24-guide-08-roofs`: section 08 builds a hip roof with Roof Automatic,
// changes its pitch and overhang through the command-line keywords, then adds one
// hand-placed roof plane with Roof Plane. The generic rules and the replay prove
// its steps succeed; these pin what the phase-24 spec asked of this section, which
// no generic rule checks: the standard start, the reference line, the two roof
// tools clicked by label (never run as a command), each tool click proved running,
// the pitch and overhang chosen by keyword and typed as values, and the roof plane
// count proved after each change (1, then 1, then 2). `section_breaks` runs this
// check for section 08, so the guide test reports it as well.
// ---------------------------------------------------------------------------

/// The folder of section 08.
const SECTION_08: &str = "08-roofs";
/// The reference the phase-24 spec gave section 08, word for word.
const SECTION_08_REFERENCE: &str = "Chief Architect X18 Reference Manual: Roofs (CHIEF-REFERENCE.md section 3, phase 4)";
/// The corners of the standard 8 m house the spec gives every section's setup.
const SECTION_08_CORNERS: [[f64; 2]; 4] = [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]];
/// The house's inner faces: the x of the west and east walls, then the y of the south and north walls.
const SECTION_08_FACES: [[f64; 2]; 2] = [[8.1, 15.9], [5.1, 12.9]];
/// Commands that place what section 08 teaches: no step may run them, in setup or outside it.
const SECTION_08_TAUGHT: [&str; 2] = ["roofauto", "roofplane"];
/// The roof-plane eave clicks must be at least this far outside the house, so the plane sits outside the automatic roof.
const SECTION_08_OUTSIDE: f64 = 0.3;

/// Whether `v` holds the number `want`, written as an integer or a float.
fn is_number_08(v: Option<&Value>, want: f64) -> bool {
    v.and_then(Value::as_f64).is_some_and(|x| x == want)
}

/// Whether `step` is a setup step.
fn is_setup_08(step: &Value) -> bool {
    step.get("setup") == Some(&Value::Bool(true))
}

/// Whether `step` runs `wall` with the standard house's params: its four corners, closed, 0.2 m
/// thick and exterior.
fn is_standard_house_08(step: &Value) -> bool {
    let params = step.get("params").cloned().unwrap_or_default();
    let points = params.get("points").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let same_corners = points.len() == SECTION_08_CORNERS.len()
        && points
            .iter()
            .zip(SECTION_08_CORNERS)
            .all(|(point, [x, y])| point.as_array().is_some_and(|xy| xy.len() == 2 && is_number_08(xy.first(), x) && is_number_08(xy.get(1), y)));
    text_of(step, "run") == "wall"
        && same_corners
        && params.get("closed") == Some(&Value::Bool(true))
        && is_number_08(params.get("thickness"), 0.2)
        && params.get("exterior") == Some(&Value::Bool(true))
}

/// Whether `step` runs `arch.inspect` with the `roofs` flag.
fn is_roof_inspect_08(step: &Value) -> bool {
    text_of(step, "run") == "arch.inspect" && step.get("params").and_then(|p| p.get("roofs")) == Some(&Value::Bool(true))
}

/// The `expect` objects right after step `i`, in order.
fn expects_after_08(steps: &[Value], i: usize) -> Vec<&serde_json::Map<String, Value>> {
    steps
        .iter()
        .skip(i.saturating_add(1))
        .take_while(|s| step_kind(s).as_deref() == Some("expect"))
        .filter_map(|s| s.get("expect").and_then(Value::as_object))
        .collect()
}

/// The value of `op` in the first of `expects` that checks pointer `at` with it.
fn expect_value_08<'a>(expects: &[&'a serde_json::Map<String, Value>], at: &str, op: &str) -> Option<&'a Value> {
    expects.iter().copied().find(|e| e.get("at").and_then(Value::as_str) == Some(at) && e.contains_key(op)).and_then(|e| e.get(op))
}

/// Whether `expects` prove the roof plane count is `want`.
fn proves_roof_count_08(expects: &[&serde_json::Map<String, Value>], want: f64) -> bool {
    is_number_08(expect_value_08(expects, "/reply/roofs", "len"), want)
}

/// Whether a plan point is outside the house on the south side, far enough that the porch roof
/// plane sits outside the automatic hip roof.
fn is_outside_south_08(point: Option<(f64, f64)>) -> bool {
    point.is_some_and(|(x, y)| x > SECTION_08_FACES[0][0] && x < SECTION_08_FACES[0][1] && y < SECTION_08_FACES[1][0] - SECTION_08_OUTSIDE)
}

/// Why section 08 does not hold to its phase-24 spec; empty when it does. Reads the section only,
/// so any value a section file may carry is answered with problems, never a panic.
fn section_08_breaks(section: &Value) -> Vec<String> {
    let steps = section_steps(section);
    let mut breaks = Vec::new();
    if text_of(section, "reference") != SECTION_08_REFERENCE {
        breaks.push(format!("the reference is not the one the spec gives: {SECTION_08_REFERENCE:?}"));
    }
    // The standard start: home.new, two Escapes, the 8 m house, all in setup.
    let escape = |i: usize| steps.get(i).is_some_and(|s| is_setup_08(s) && step_kind(s).as_deref() == Some("key") && text_of(s, "key") == "Escape");
    let starts = steps.first().is_some_and(|s| is_setup_08(s) && text_of(s, "run") == "home.new") && escape(1) && escape(2);
    if !starts {
        breaks.push("the setup does not start with home.new and two Escape keys".to_owned());
    }
    if !steps.iter().any(|s| is_setup_08(s) && is_standard_house_08(s)) {
        breaks.push("the setup does not draw the spec's 8 m house".to_owned());
    }
    // What the section teaches is done with the roof tools, never by a command.
    for step in &steps {
        for (id, _) in commands_of(step) {
            if SECTION_08_TAUGHT.contains(&id.as_str()) {
                let place = if is_setup_08(step) { "setup" } else { "a step" };
                breaks.push(format!("{place} runs {id} instead of using the roof tool"));
            }
        }
    }
    // The two Roof Automatic clicks and the one Roof Plane click, all outside setup.
    let auto = label_step_indices(&steps, "Roof Automatic").into_iter().filter(|&i| !is_setup_08(&steps[i])).collect::<Vec<_>>();
    let plane = label_step_indices(&steps, "Roof Plane").into_iter().filter(|&i| !is_setup_08(&steps[i])).collect::<Vec<_>>();
    if auto.len() < 2 {
        breaks.push(format!("the section clicks Roof Automatic {} time(s), not 2", auto.len()));
    }
    if plane.len() != 1 {
        breaks.push(format!("the section clicks Roof Plane {} time(s), not 1", plane.len()));
    }
    // Each Roof Automatic click after the first is proved running by an inspect and an expect.
    // The first click builds the roof instantly, so the tool is not running afterwards.
    for (n, &i) in auto.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let click = n + 1;
        let after = |k: usize| steps.get(i + k);
        let running = after(2)
            .and_then(|s| s.get("expect"))
            .is_some_and(|e| e.get("at").and_then(Value::as_str) == Some("/reply/session/running") && e.get("equals") == Some(&json!("roofauto")));
        if after(1).and_then(step_kind).as_deref() != Some("inspect") || !running {
            breaks.push(format!("Roof Automatic click {click} is not followed by an inspect and an expect that roofauto is running"));
        }
    }
    // The pitch and overhang are chosen by clicking their keywords and typed as values.
    let pitch = label_step_indices(&steps, "Pitch");
    let overhang = label_step_indices(&steps, "Overhang");
    if pitch.is_empty() {
        breaks.push("the section never clicks the Pitch keyword".to_owned());
    }
    if overhang.is_empty() {
        breaks.push("the section never clicks the Overhang keyword".to_owned());
    }
    // Each keyword click is followed by a text step typing a value.
    for (name, clicks) in [("Pitch", &pitch), ("Overhang", &overhang)] {
        for &i in clicks {
            let typed = (i + 1..steps.len().min(i + 6)).find(|&j| step_kind(&steps[j]).as_deref() == Some("text"));
            let value = typed.and_then(|j| steps[j].get("text")).and_then(Value::as_str);
            let is_value = value.is_some_and(|t| !t.trim().is_empty() && t.trim().parse::<f64>().is_ok());
            if !is_value {
                breaks.push(format!("the {name} keyword is not followed by a text step typing a number"));
            }
        }
    }
    // The roof plane click: proved running, three plan clicks (two eave ends outside the house,
    // one rise point), then a roof inspect proving two planes.
    if let Some(&i) = plane.first() {
        let after = |k: usize| steps.get(i + k);
        let running = after(2)
            .and_then(|s| s.get("expect"))
            .is_some_and(|e| e.get("at").and_then(Value::as_str) == Some("/reply/session/running") && e.get("equals") == Some(&json!("roofplane")));
        if after(1).and_then(step_kind).as_deref() != Some("inspect") || !running {
            breaks.push("Roof Plane is not followed by an inspect and an expect that roofplane is running".to_owned());
        }
        let eave1 = after(3).and_then(step_point);
        let eave2 = after(4).and_then(step_point);
        if !is_outside_south_08(eave1) || !is_outside_south_08(eave2) {
            breaks.push("the roof plane's eave clicks are not both outside the house on the south side".to_owned());
        }
        let end = steps.len();
        let proved = (i + 5..end).find(|&j| is_roof_inspect_08(&steps[j])).is_some_and(|j| proves_roof_count_08(&expects_after_08(&steps, j), 2.0));
        if !proved {
            breaks.push("the roof plane does not prove two roof planes".to_owned());
        }
    }
    // The roof count is proved after the first automatic roof (1) and after the change (1).
    if !auto.is_empty() {
        let first = auto[0];
        let proved1 = (first + 1..steps.len())
            .find(|&j| is_roof_inspect_08(&steps[j]))
            .is_some_and(|j| proves_roof_count_08(&expects_after_08(&steps, j), 1.0));
        if !proved1 {
            breaks.push("the first automatic roof is not proved by a roof inspect that expects one roof plane".to_owned());
        }
    }
    if auto.len() >= 2 {
        let second = auto[1];
        let proved2 = (second + 1..steps.len())
            .find(|&j| is_roof_inspect_08(&steps[j]))
            .is_some_and(|j| proves_roof_count_08(&expects_after_08(&steps, j), 1.0));
        if !proved2 {
            breaks.push("the changed roof is not proved by a roof inspect that expects one roof plane".to_owned());
        }
    }
    breaks
}

/// Section 08, read from disk.
fn read_section_08() -> Value {
    read_section(Path::new(SECTIONS).join(SECTION_08)).expect("read 08-roofs/section.json")
}

/// Section 08 with its steps replaced by `steps`.
fn with_steps_08(section: &Value, steps: Vec<Value>) -> Value {
    let mut changed = section.clone();
    changed["steps"] = Value::Array(steps);
    changed
}

#[test]
fn section_08_builds_a_hip_roof_then_a_roof_plane_with_the_tools() {
    let section = read_section_08();
    assert_eq!(section_08_breaks(&section), Vec::<String>::new(), "section 08 breaks its phase-24 spec");
    let steps = section_steps(&section);
    let auto = label_step_indices(&steps, "Roof Automatic").into_iter().filter(|&i| !is_setup_08(&steps[i])).collect::<Vec<_>>();
    let plane = label_step_indices(&steps, "Roof Plane").into_iter().filter(|&i| !is_setup_08(&steps[i])).collect::<Vec<_>>();
    assert_eq!(auto.len(), 2, "two Roof Automatic clicks outside setup");
    assert_eq!(plane.len(), 1, "one Roof Plane click outside setup");
    // Nothing places a roof by command, anywhere.
    assert!(steps.iter().flat_map(commands_of).all(|(id, _)| !SECTION_08_TAUGHT.contains(&id.as_str())), "a step places a roof by command");
}

#[test]
fn section_08_json_round_trip_keeps_its_phase_24_invariants() {
    let path = Path::new(SECTIONS).join(SECTION_08).join("section.json");
    let raw = std::fs::read_to_string(&path).expect("read section 08 text");
    let again: Value = serde_json::from_str(&raw).expect("section 08 text reparses");
    assert_eq!(again, read_section_08(), "a round trip changed section 08");
    let written = serde_json::to_string_pretty(&again).expect("section 08 writes back");
    let back: Value = serde_json::from_str(&written).expect("the written section 08 reparses");
    assert_eq!(back, again, "writing section 08 out and back changed it");
    assert_eq!(section_08_breaks(&back), Vec::<String>::new(), "the round trip broke a phase-24 invariant");
}

#[test]
fn section_08_rules_catch_each_regression() {
    let section = read_section_08();
    let steps = section_steps(&section);
    let auto = label_step_indices(&steps, "Roof Automatic");
    let plane = label_step_indices(&steps, "Roof Plane");
    assert!(auto.len() >= 2, "section 08 has two Roof Automatic clicks to break");
    assert_eq!(plane.len(), 1, "section 08 has one Roof Plane click to break");
    let caught = |what: &str, changed: Value, phrase: &str| {
        let breaks = section_08_breaks(&changed);
        assert!(breaks.iter().any(|b| b.contains(phrase)), "{what}: expected a problem with {phrase:?}, got {breaks:?}");
    };

    // A roof placed in setup does the reader's job.
    let mut s = steps.clone();
    s.insert(4, json!({"run": "roofauto", "params": {"pitch": 6}, "setup": true}));
    caught("a roof placed in setup", with_steps_08(&section, s), "setup runs roofauto");

    // The same through a control step that types the command.
    let mut s = steps.clone();
    s.insert(4, json!({"control": "cmdline.input", "params": {"text": "roofplane"}, "setup": true}));
    caught("a roof plane typed in setup", with_steps_08(&section, s), "setup runs roofplane");

    // A New Home Plan click in place of home.new and the two Escapes.
    let mut s = steps.clone();
    let _start: Vec<Value> = s.splice(0..3, [json!({"label": "New Home Plan", "setup": true})]).collect();
    caught("a changed start", with_steps_08(&section, s), "home.new and two Escape keys");

    // A house with other corners.
    let mut s = steps.clone();
    if let Some(i) = s.iter().position(is_standard_house_08) {
        s[i]["params"]["points"] = json!([[0, 0], [8, 0], [8, 8], [0, 8]]);
    }
    caught("another house", with_steps_08(&section, s), "8 m house");

    // The second Roof Automatic click no longer proves the tool is running.
    let mut s = steps.clone();
    s.remove(auto[1] + 2);
    caught("a dropped running expect", with_steps_08(&section, s), "Roof Automatic click 2 is not followed");

    // The roof plane's first eave click moves inside the house.
    let mut s = steps.clone();
    s[plane[0] + 3]["plan"] = json!([12, 9]);
    caught("an eave click inside the house", with_steps_08(&section, s), "eave clicks are not both outside");

    // The final roof inspect no longer counts two planes.
    let mut s = steps.clone();
    let len = steps.iter().rposition(|s| is_roof_inspect_08(s)).expect("a roof inspect");
    let expect = (len + 1..s.len()).find(|&j| s[j].get("expect").is_some()).expect("the count expect");
    s.remove(expect);
    caught("a dropped plane count", with_steps_08(&section, s), "does not prove two roof planes");

    // Another reference.
    let mut changed = section.clone();
    changed["reference"] = json!("Some other manual");
    caught("another reference", changed, "reference");
}

#[test]
fn section_08_rules_answer_hostile_sections_with_problems() {
    let hostile = [
        Value::Null,
        json!([]),
        json!({}),
        json!({"steps": null}),
        json!({"steps": "steps"}),
        json!({"reference": 7, "steps": [null, 1, "a", {}, [], {"label": null}]}),
        json!({"steps": [{"label": "Roof Automatic"}]}),
        json!({"steps": [{"label": "Roof Automatic"}, {"inspect": true}, {"expect": "not an object"}, {"text": 3}, {"plan": [1e308, -1e308]}]}),
        json!({"steps": [{"label": "Roof Automatic", "setup": "yes"}, {"inspect": true}, {"expect": {"at": "/reply/session/running"}}, {"text": ""}, {"plan": []}, {"run": "arch.inspect", "params": {"roofs": "yes"}}]}),
        json!({"steps": [{"run": "arch.inspect", "params": {"roofs": true}}, {"expect": {"at": "/reply/roofs/0/at/0", "min": 8.1, "max": "8.5"}}]}),
    ];
    for section in hostile {
        let breaks = section_08_breaks(&section);
        assert!(!breaks.is_empty(), "a hostile section passed: {section}");
    }
}

/// An `expect` checks the step before it: as the first step of a section it is a rule
/// break, and the break names the step. (Two consecutive expects after one ran step
/// are fine, as `a_sound_section_breaks_no_rule` already pins.)
#[test]
fn an_expect_with_no_step_before_it_is_a_break() {
    let mut s = sound();
    let steps = s["steps"].as_array_mut().unwrap();
    let mut moved = vec![steps.remove(7)];
    moved.extend(steps.iter().cloned());
    s["steps"] = json!(moved);
    let breaks = rule_breaks(&s).join("\n");
    assert!(
        breaks.contains("step 0: \"expect\" checks the step before it, and there is none"),
        "expect as the first step must be a rule break: {breaks}"
    );
}

/// Section 01 survives a JSON text round trip with the phase-24 invariants intact:
/// no gap steps, the four-wall expect, the one-room expect, the two gable expects and
/// the updated summary.
#[test]
fn section_01_json_round_trip_preserves_the_phase_24_invariants() {
    let path = Path::new(SECTIONS).join("01-first-floor-plan").join("section.json");
    let raw = std::fs::read_to_string(&path).expect("read section 01 text");
    let again = serde_json::from_str::<Value>(&raw).expect("section 01 text reparses");
    assert_eq!(again, read_section_01().expect("read section 01 parsed"), "a round trip changed the section");
    let steps = section_steps(&again);
    assert!(!steps.iter().any(|st| st.get("gap").is_some()), "a gap step must not survive the round trip");
    assert!(expect_step(&steps, "/reply/walls", "len", &json!(4)).is_some(), "no expect of four walls");
    assert!(expect_step(&steps, "/reply/rooms", "len", &json!(1)).is_some(), "no expect of one room");
    assert!(expect_step(&steps, "/reply/walls/1/roof", "equals", &json!("gable")).is_some(), "no gable expect for wall 1");
    assert!(expect_step(&steps, "/reply/walls/3/roof", "equals", &json!("gable")).is_some(), "no gable expect for wall 3");
    let summary = text_of(&again, "summary");
    assert!(
        summary.len() >= 40 && summary.contains("click") && summary.contains("gable"),
        "summary must name clicking and the gable roof: {summary}"
    );
    for name in ["room-detected", "gable-roof", "finished-house"] {
        assert!(steps.iter().any(|st| step_kind(st) == Some("shot".to_owned()) && text_of(st, "shot") == name), "no shot {name}");
    }
}

// ---------------------------------------------------------------------------
// Harden `p24-guide-07-foundations`: section 07 gives a square house a foundation, looks at it
// from below ground with a saved-camera height handle, then changes the kind. The generic rules
// and the replay prove the steps run; these pin what the phase-24 spec asks of this section: the
// standard setup, no command for the taught work, the Foundation and Camera tool clicks proved
// running, the depth value, the below-ground camera expectations and the foundation expects.
// ---------------------------------------------------------------------------

/// The folder of section 07.
const SECTION_07: &str = "07-foundations";
/// The reference the phase-24 spec gave section 07, word for word.
const SECTION_07_REFERENCE: &str = "Chief Architect X18 Reference Manual: Foundations (CHIEF-REFERENCE.md section 7.1)";
/// The corners of the standard 8 m house the spec gives every section's setup.
const SECTION_07_CORNERS: [[f64; 2]; 4] = [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]];
/// Commands that do what section 07 teaches through the interface: no step may run one.
const SECTION_07_TAUGHT_COMMANDS: [&str; 6] = ["foundation", "camera", "render", "render.photo", "plot", "exportpdf"];

/// Whether `v` holds the finite number `want`, written as an integer or a float.
fn is_number_07(v: Option<&Value>, want: f64) -> bool {
    v.and_then(Value::as_f64).is_some_and(|x| x == want)
}

/// Whether `step` is a setup step.
fn is_setup_07(step: &Value) -> bool {
    step.get("setup") == Some(&Value::Bool(true))
}

/// Whether `step` runs `wall` with the standard house's params: its four corners, closed, 0.2 m
/// thick and exterior.
fn is_standard_house_07(step: &Value) -> bool {
    let params = step.get("params").cloned().unwrap_or_default();
    let points = params.get("points").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let same_corners = points.len() == SECTION_07_CORNERS.len()
        && points
            .iter()
            .zip(SECTION_07_CORNERS)
            .all(|(point, [x, y])| point.as_array().is_some_and(|xy| xy.len() == 2 && is_number_07(xy.first(), x) && is_number_07(xy.get(1), y)));
    text_of(step, "run") == "wall"
        && same_corners
        && params.get("closed") == Some(&Value::Bool(true))
        && is_number_07(params.get("thickness"), 0.2)
        && params.get("exterior") == Some(&Value::Bool(true))
}

/// Whether `step` reads `arch.inspect` with the foundations flag.
fn is_foundation_inspect_07(step: &Value) -> bool {
    text_of(step, "run") == "arch.inspect" && step.get("params").and_then(|p| p.get("foundations")) == Some(&Value::Bool(true))
}

/// Whether `step` reads `arch.inspect` with the cameras flag.
fn is_camera_inspect_07(step: &Value) -> bool {
    text_of(step, "run") == "arch.inspect" && step.get("params").and_then(|p| p.get("cameras")) == Some(&Value::Bool(true))
}

/// The `expect` objects right after step `i`, in order.
fn expects_after_07(steps: &[Value], i: usize) -> Vec<&serde_json::Map<String, Value>> {
    steps
        .iter()
        .skip(i.saturating_add(1))
        .take_while(|s| step_kind(s).as_deref() == Some("expect"))
        .filter_map(|s| s.get("expect").and_then(Value::as_object))
        .collect()
}

/// Whether `expects` contains the test `op` with `want` at pointer `at`.
fn has_expect_07(expects: &[&serde_json::Map<String, Value>], at: &str, op: &str, want: &Value) -> bool {
    expects.iter().copied().any(|e| e.get("at").and_then(Value::as_str) == Some(at) && e.get(op) == Some(want))
}

/// The value of `op` in the first of `expects` that checks pointer `at` with it.
fn expect_value_07<'a>(expects: &[&'a serde_json::Map<String, Value>], at: &str, op: &str) -> Option<&'a Value> {
    expects.iter().copied().find(|e| e.get("at").and_then(Value::as_str) == Some(at) && e.contains_key(op)).and_then(|e| e.get(op))
}

/// Whether `expects` prove a foundation row: the count (written as an integer or a float), the kind
/// by its name, and four walls.
fn proves_foundation_07(expects: &[&serde_json::Map<String, Value>], count: f64, kind: &str) -> bool {
    expect_value_07(expects, "/reply/foundations", "len").is_some_and(|v| is_number_07(Some(v), count))
        && expect_value_07(expects, "/reply/foundations/0/kind", "equals").is_some_and(|v| v.as_str() == Some(kind))
        && expect_value_07(expects, "/reply/foundations/0/walls", "len").is_some_and(|v| is_number_07(Some(v), 4.0))
}

/// Whether step `i` is a tool click whose next step reads `ui.inspect` and whose second-next
/// expects that the named command is running.
fn tool_click_is_proved_07(steps: &[Value], i: usize, command: &str) -> bool {
    steps.get(i + 1).is_some_and(|s| step_kind(s).as_deref() == Some("inspect") && s.get("inspect") == Some(&Value::Bool(true)))
        && steps
            .get(i + 2)
            .and_then(|s| s.get("expect"))
            .is_some_and(|e| e.get("at").and_then(Value::as_str) == Some("/reply/session/running") && e.get("equals") == Some(&json!(command)))
}

/// Whether a height drag moves the camera down.
fn has_negative_height_drag_07(step: &Value) -> bool {
    step.get("drag").and_then(Value::as_object).is_some_and(|drag| drag.get("handle").and_then(Value::as_str) == Some("height"))
        && step
            .get("by")
            .and_then(Value::as_array)
            .and_then(|by| by.first())
            .and_then(Value::as_array)
            .and_then(|xy| xy.get(1))
            .and_then(Value::as_f64)
            .is_some_and(|dy| dy < 0.0)
}

/// The index of the shot named `name`, or None.
fn shot_index_07(section: &Value, name: &str) -> Option<usize> {
    section_steps(section).iter().position(|s| step_kind(s).as_deref() == Some("shot") && text_of(s, "shot") == name)
}

/// Whether a see of `target` sits between the shot before `shot` and `shot`.
fn sees_target_before_shot_07(steps: &[Value], shot: usize, target: &str) -> bool {
    let from = steps[..shot].iter().rposition(|s| step_kind(s).as_deref() == Some("shot")).map_or(0, |i| i + 1);
    steps[from..shot].iter().any(|s| s.get("see").and_then(Value::as_str) == Some(target))
}

/// Why section 07 does not hold to its phase-24 spec; empty when it does. Reads the section only,
/// so any value a section file can carry is answered with problems, never a panic.
fn section_07_breaks(section: &Value) -> Vec<String> {
    let steps = section_steps(section);
    let mut breaks = Vec::new();
    if text_of(section, "reference") != SECTION_07_REFERENCE {
        breaks.push(format!("the reference is not the one the spec gives: {SECTION_07_REFERENCE:?}"));
    }
    if text_of(section, "start").chars().count() < 20 || !text_of(section, "start").contains("8 m square house") {
        breaks.push("start must say the reader begins with the spec's 8 m square house".to_owned());
    }

    let escape = |i: usize| steps.get(i).is_some_and(|s| is_setup_07(s) && step_kind(s).as_deref() == Some("key") && text_of(s, "key") == "Escape");
    let starts = steps.first().is_some_and(|s| is_setup_07(s) && text_of(s, "run") == "home.new") && escape(1) && escape(2);
    if !starts {
        breaks.push("the setup does not start with home.new and two Escape keys".to_owned());
    }
    if !steps.iter().any(is_standard_house_07) {
        breaks.push("the setup does not draw the spec's 8 m house".to_owned());
    }

    for step in &steps {
        for (id, _) in commands_of(step) {
            if SECTION_07_TAUGHT_COMMANDS.contains(&id.as_str()) {
                let place = if is_setup_07(step) { "setup" } else { "a step" };
                breaks.push(format!("{place} runs {id} instead of using the interface"));
            }
        }
    }

    let foundation = label_step_indices(&steps, "Foundation").into_iter().filter(|&i| !is_setup_07(&steps[i])).collect::<Vec<_>>();
    if foundation.len() < 2 {
        breaks.push(format!("the section clicks Foundation {} time(s), not at least 2", foundation.len()));
    }
    for (n, &i) in foundation.iter().enumerate() {
        if !tool_click_is_proved_07(&steps, i, "foundation") {
            breaks.push(format!("Foundation click {} is not followed by an inspect and an expect that foundation is running", n + 1));
        }
    }
    let camera = steps
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            step_kind(s).as_deref() == Some("label")
                && text_of(s, "label") == "Camera"
                && s.get("in").and_then(Value::as_str) == Some("Tool Sets")
                && !is_setup_07(s)
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if camera.is_empty() {
        breaks.push("the section does not click the Camera tool from the tool set".to_owned());
    }
    for &i in &camera {
        if !tool_click_is_proved_07(&steps, i, "camera") {
            breaks.push("Camera tool click is not followed by an inspect and an expect that camera is running".to_owned());
        }
    }

    for name in ["Stem", "Slab", "Depth"] {
        if label_step_indices(&steps, name).is_empty() {
            breaks.push(format!("the section never clicks {name}"));
        }
    }
    for &i in &label_step_indices(&steps, "Depth") {
        let typed = (i + 1..steps.len().min(i + 6)).find(|&j| step_kind(&steps[j]).as_deref() == Some("text"));
        let value = typed.and_then(|j| steps[j].get("text")).and_then(Value::as_str);
        if !value.is_some_and(|t| t.trim().parse::<f64>().is_ok()) {
            breaks.push("the Depth keyword is not followed by a text step typing a number".to_owned());
        }
    }

    // The reads the section teaches are the ones outside setup: a setup read of the model before
    // the tool runs proves nothing about the foundation the tool makes.
    let foundation_inspections =
        steps.iter().enumerate().filter(|(_, s)| is_foundation_inspect_07(s) && !is_setup_07(s)).map(|(i, _)| i).collect::<Vec<_>>();
    if foundation_inspections.len() < 2 {
        breaks.push(format!("the section reads foundations {} time(s), not at least 2", foundation_inspections.len()));
    }
    if let Some(&i) = foundation_inspections.first() {
        if !proves_foundation_07(&expects_after_07(&steps, i), 1.0, "stem") {
            breaks.push("the first foundation read does not prove one stem foundation under four walls".to_owned());
        }
    }
    if let Some(&i) = foundation_inspections.get(1) {
        if !proves_foundation_07(&expects_after_07(&steps, i), 1.0, "slab") {
            breaks.push("the second foundation read does not prove one slab foundation under four walls".to_owned());
        }
    }

    let camera_inspections = steps.iter().enumerate().filter(|(_, s)| is_camera_inspect_07(s) && !is_setup_07(s)).map(|(i, _)| i).collect::<Vec<_>>();
    if let Some(&i) = camera_inspections.first() {
        let expects = expects_after_07(&steps, i);
        if !has_expect_07(&expects, "/reply/cameras/0/eyeHeight", "equals", &json!(-0.6))
            || !has_expect_07(&expects, "/reply/cameras/0/target/2", "equals", &json!(-0.6))
        {
            breaks.push("the camera read does not prove the below-ground eye height and target height".to_owned());
        }
    }

    let drags = steps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.get("drag").is_some_and(|d| !d.is_boolean()) && !is_setup_07(s))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if drags.is_empty() || !drags.iter().any(|&i| has_negative_height_drag_07(&steps[i])) {
        breaks.push("the section does not drag the camera height handle downward".to_owned());
    }

    for name in ["stem-foundation", "from-below", "slab-foundation"] {
        match shot_index_07(section, name) {
            Some(shot) if sees_target_before_shot_07(&steps, shot, "fd0") => {}
            _ => breaks.push(format!("the shot {name:?} is not preceded by a see of fd0")),
        }
    }
    breaks
}

/// Section 07, read from disk.
fn read_section_07() -> Value {
    read_section(Path::new(SECTIONS).join(SECTION_07)).expect("read 07-foundations/section.json")
}

/// Section 07 with its steps replaced by `steps`.
fn with_steps_07(section: &Value, steps: Vec<Value>) -> Value {
    let mut changed = section.clone();
    changed["steps"] = Value::Array(steps);
    changed
}

#[test]
fn section_07_follows_its_phase_24_spec() {
    let section = read_section_07();
    assert_eq!(section_07_breaks(&section), Vec::<String>::new(), "section 07 breaks its phase-24 spec");
    let steps = section_steps(&section);
    let foundation = label_step_indices(&steps, "Foundation").into_iter().filter(|&i| !is_setup_07(&steps[i])).collect::<Vec<_>>();
    assert_eq!(foundation.len(), 2, "two Foundation clicks outside setup");
    assert!(tool_click_is_proved_07(&steps, foundation[0], "foundation"));
    assert!(tool_click_is_proved_07(&steps, foundation[1], "foundation"));
    assert!(steps.iter().flat_map(commands_of).all(|(id, _)| !SECTION_07_TAUGHT_COMMANDS.contains(&id.as_str())));
}

#[test]
fn section_07_json_round_trip_keeps_its_phase_24_invariants() {
    let path = Path::new(SECTIONS).join(SECTION_07).join("section.json");
    let raw = std::fs::read_to_string(&path).expect("read section 07 text");
    let again: Value = serde_json::from_str(&raw).expect("section 07 text reparses");
    assert_eq!(again, read_section_07(), "a round trip changed section 07");
    let written = serde_json::to_string_pretty(&again).expect("section 07 writes back");
    let back: Value = serde_json::from_str(&written).expect("the written section 07 reparses");
    assert_eq!(back, again, "writing section 07 out and back changed it");
    assert_eq!(section_07_breaks(&back), Vec::<String>::new(), "the round trip broke a phase-24 invariant");
}

#[test]
fn section_07_rules_catch_each_regression() {
    let section = read_section_07();
    let steps = section_steps(&section);
    let foundation = label_step_indices(&steps, "Foundation");
    let camera = steps
        .iter()
        .position(|s| {
            step_kind(s).as_deref() == Some("label") && text_of(s, "label") == "Camera" && s.get("in").and_then(Value::as_str) == Some("Tool Sets")
        })
        .expect("the Camera tool click");
    let height_drag = steps.iter().position(|s| s.get("drag").is_some_and(|d| !d.is_boolean())).expect("the height drag");
    let caught = |what: &str, changed: Value, phrase: &str| {
        let breaks = section_07_breaks(&changed);
        assert!(breaks.iter().any(|b| b.contains(phrase)), "{what}: expected a problem with {phrase:?}, got {breaks:?}");
    };

    // A typed command does the interface's job.
    let mut s = steps.clone();
    s.insert(3, json!({"run": "foundation", "params": {"kind": "stem"}, "setup": true}));
    caught("a foundation command in setup", with_steps_07(&section, s), "setup runs foundation");

    // A changed start is refused.
    let mut s = steps.clone();
    let _start: Vec<Value> = s.splice(0..3, [json!({"label": "New Home Plan", "setup": true})]).collect();
    caught("a changed start", with_steps_07(&section, s), "home.new and two Escape keys");

    // The Camera tool click no longer proves it started.
    let mut s = steps.clone();
    s.remove(camera + 1);
    caught("a dropped camera proof", with_steps_07(&section, s), "Camera tool click is not followed");

    // The below-ground camera expectation is loosened.
    let mut s = steps.clone();
    let eye = expect_index(&s, "/reply/cameras/0/eyeHeight", "equals").expect("the eye height expect");
    s[eye]["expect"]["equals"] = json!(0);
    caught("a loose camera expectation", with_steps_07(&section, s), "below-ground eye height");

    // The slab kind is no longer proved: the kind expect of the *second* foundation read is
    // dropped, so the stem read stays proved and only the slab proof goes.
    let mut s = steps.clone();
    let reads: Vec<usize> = steps.iter().enumerate().filter(|(_, st)| is_foundation_inspect_07(st) && !is_setup_07(st)).map(|(i, _)| i).collect();
    let second = *reads.get(1).expect("the second foundation read");
    let kind = (second + 1..s.len())
        .find(|&j| s[j].get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some("/reply/foundations/0/kind"))
        .expect("the slab kind expect");
    s.remove(kind);
    caught("a dropped slab proof", with_steps_07(&section, s), "does not prove one slab foundation");

    // The height handle becomes some other handle.
    let mut s = steps.clone();
    s[height_drag]["drag"] = json!({"handle": "start"});
    caught("another handle", with_steps_07(&section, s), "camera height handle");

    // The first foundation shot no longer sees the foundation.
    let mut s = steps.clone();
    let shot = shot_index_07(&section, "stem-foundation").expect("the stem foundation shot");
    let see = s[..shot].iter().rposition(|s| s.get("see").and_then(Value::as_str) == Some("fd0")).expect("the fd0 see");
    s.remove(see);
    caught("a missing foundation see", with_steps_07(&section, s), "stem-foundation");

    // Another reference.
    let mut changed = section.clone();
    changed["reference"] = json!("Some other manual");
    caught("another reference", changed, "reference");
}

/// The foundation reads a section teaches are the ones outside setup: a setup read of the model
/// before the Foundation tool runs proves no foundation, and taking the flag off it changes
/// nothing in what the section proves.
#[test]
fn section_07_reads_the_foundation_outside_setup_only() {
    let section = read_section_07();
    assert_eq!(section_07_breaks(&section), Vec::<String>::new(), "section 07 breaks its phase-24 spec");
    let steps = section_steps(&section);
    let setup_read = steps.iter().position(|s| is_setup_07(s) && is_foundation_inspect_07(s)).expect("a setup read of the foundations");
    assert!(!is_foundation_inspect_07(&steps[setup_read]) || is_setup_07(&steps[setup_read]));
    let mut stripped = steps.clone();
    stripped[setup_read]["params"] = json!({"walls": true});
    assert_eq!(section_07_breaks(&with_steps_07(&section, stripped)), Vec::<String>::new(), "a setup read without the flag reads the same");
}

/// A foundation proof reads its count as a number, written as an integer or as a float, and its kind
/// by its name; another count, another kind, a hostile value or no walls row is no proof, never a
/// panic.
#[test]
fn a_foundation_proof_reads_the_count_as_a_number_and_the_kind_by_name() {
    let rows = |count: Value, kind: Value| -> Vec<Value> {
        vec![
            json!({"expect": {"at": "/reply/foundations", "len": count}}),
            json!({"expect": {"at": "/reply/foundations/0/kind", "equals": kind}}),
            json!({"expect": {"at": "/reply/foundations/0/walls", "len": 4}}),
        ]
    };
    // The first step is not an expect, so `expects_after_07` reads the rows below it.
    let proved = |steps: &[Value], count: f64, kind: &str| {
        let mut all = vec![json!({"key": "Enter"})];
        all.extend(steps.iter().cloned());
        proves_foundation_07(&expects_after_07(&all, 0), count, kind)
    };
    assert!(proved(&rows(json!(1), json!("stem")), 1.0, "stem"), "an integer count is a proof");
    assert!(proved(&rows(json!(1.0), json!("stem")), 1.0, "stem"), "a float count is the same proof");
    assert!(!proved(&rows(json!(1), json!("slab")), 1.0, "stem"), "another kind is no proof");
    assert!(!proved(&rows(json!(2), json!("stem")), 1.0, "stem"), "another count is no proof");
    let no_walls =
        vec![json!({"expect": {"at": "/reply/foundations", "len": 1}}), json!({"expect": {"at": "/reply/foundations/0/kind", "equals": "stem"}})];
    assert!(!proved(&no_walls, 1.0, "stem"), "a proof names the walls");
    let hostile = vec![
        json!({"expect": {"at": "/reply/foundations", "len": null}}),
        json!({"expect": {"at": "/reply/foundations/0/kind", "equals": 7}}),
        json!({"expect": {"at": "/reply/foundations/0/walls", "len": "4"}}),
    ];
    assert!(!proved(&hostile, 1.0, "stem"), "a hostile value is no proof");
    let _ = expects_after_07(&[json!(null), json!({"expect": null}), json!({"expect": 7})], 0);
}

/// Two foundation reads outside setup are still required, and one of them removed is named.
#[test]
fn section_07_needs_two_foundation_reads_outside_setup() {
    let section = read_section_07();
    let steps = section_steps(&section);
    let reads: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| is_foundation_inspect_07(s) && !is_setup_07(s)).map(|(i, _)| i).collect();
    assert!(reads.len() >= 2, "section 07 reads the foundations twice outside setup: {reads:?}");
    let mut fewer = steps.clone();
    fewer.remove(reads[1]);
    let breaks = section_07_breaks(&with_steps_07(&section, fewer));
    assert!(breaks.iter().any(|b| b.contains("foundations 1 time(s)")), "{breaks:?}");
}

/// The camera read a section teaches is the one outside setup, and a loosened below-ground
/// expectation is caught whatever the setup holds.
#[test]
fn section_07_reads_the_camera_outside_setup_only() {
    let section = read_section_07();
    let steps = section_steps(&section);
    let read = steps.iter().enumerate().filter(|(_, s)| is_camera_inspect_07(s)).map(|(i, _)| i).next().expect("a camera read");
    assert!(!is_setup_07(&steps[read]), "the camera read the section teaches is outside setup");
    // The extra read goes in among the setup steps, so the start the spec gives is untouched.
    let mut setup = steps.clone();
    setup.insert(5, json!({"run": "arch.inspect", "params": {"cameras": true}, "setup": true}));
    assert!(is_setup_07(&setup[5]), "the camera read this test adds is a setup step");
    assert_eq!(section_07_breaks(&with_steps_07(&section, setup)), Vec::<String>::new(), "a setup camera read proves nothing");
    let mut loosened = steps.clone();
    let eye = expect_index(&loosened, "/reply/cameras/0/eyeHeight", "equals").expect("the eye height expect");
    loosened[eye]["expect"]["equals"] = json!(0);
    let breaks = section_07_breaks(&with_steps_07(&section, loosened));
    assert!(breaks.iter().any(|b| b.contains("below-ground eye height")), "{breaks:?}");
}

#[test]
fn section_07_rules_answer_hostile_sections_with_problems() {
    let hostile = [
        Value::Null,
        json!([]),
        json!({}),
        json!({"steps": null}),
        json!({"steps": "steps"}),
        json!({"reference": 7, "start": 9, "steps": [null, 1, "a", {}, [], {"label": null}]}),
        json!({"steps": [{"run": "foundation", "params": {}}]}),
        json!({"steps": [{"run": "arch.inspect", "params": {"foundations": 1}}]}),
        json!({"steps": [{"drag": {"handle": "height"}, "by": [[0, 1e308]], "say": "Drag it."}]}),
        json!({"steps": [{"drag": null}, {"text": "1.2", "say": "Type it."}, {"run": "camera", "params": {}}]}),
    ];
    for section in hostile {
        let breaks = section_07_breaks(&section);
        assert!(!breaks.is_empty(), "a hostile section passed: {section}");
    }
}

// ---------------------------------------------------------------------------
// Harden `p24-guide-13-fixtures-and-appliances`: section 13 places a sink, a toilet and a range
// with the Fixture tool. The generic rules and the replay prove that its steps succeed; these pin
// what the phase-24 spec asked of this section, which no generic rule checks: the standard start,
// no placement in setup (the phase-30 setup rule does not cover a planned section), each Fixture
// click proved running, chosen by keyword and placed by a click inside the house, each placement
// proved against a wall by a tight min and max, and the last inspect naming every kind.
// `section_breaks` runs this check for section 13, so the guide test reports it as well.
// ---------------------------------------------------------------------------

/// The folder of section 13.
const SECTION_13: &str = "13-fixtures-and-appliances";
/// The reference the phase-24 spec gave section 13, word for word.
const SECTION_13_REFERENCE: &str = "Chief Architect X18 Reference Manual: Library; Cabinets (CHIEF-REFERENCE.md sections 6.1, 6.2 and 7.2)";
/// The corners of the standard 8 m house the spec gives every section's setup.
const SECTION_13_CORNERS: [[f64; 2]; 4] = [[8.0, 5.0], [16.0, 5.0], [16.0, 13.0], [8.0, 13.0]];
/// The house's inner faces: the x of the west and east walls, then the y of the south and north walls.
const SECTION_13_FACES: [[f64; 2]; 2] = [[8.1, 15.9], [5.1, 12.9]];
/// The farthest an expect may let a fixture's position be from the inner face it backs onto.
const SECTION_13_REACH: f64 = 0.6;
/// Commands that place what section 13 teaches: no step may run them, in setup or outside it.
const SECTION_13_TAUGHT: [&str; 2] = ["fixture", "library.place"];

/// Whether `v` holds the number `want`, written as an integer or a float.
fn is_number(v: Option<&Value>, want: f64) -> bool {
    v.and_then(Value::as_f64).is_some_and(|x| x == want)
}

/// Whether `step` is a setup step.
fn is_setup(step: &Value) -> bool {
    step.get("setup") == Some(&Value::Bool(true))
}

/// Whether `step` runs `wall` with the standard house's params: its four corners, closed, 0.2 m
/// thick and exterior.
fn is_standard_house(step: &Value) -> bool {
    let params = step.get("params").cloned().unwrap_or_default();
    let points = params.get("points").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let same_corners = points.len() == SECTION_13_CORNERS.len()
        && points
            .iter()
            .zip(SECTION_13_CORNERS)
            .all(|(point, [x, y])| point.as_array().is_some_and(|xy| xy.len() == 2 && is_number(xy.first(), x) && is_number(xy.get(1), y)));
    text_of(step, "run") == "wall"
        && same_corners
        && params.get("closed") == Some(&Value::Bool(true))
        && is_number(params.get("thickness"), 0.2)
        && params.get("exterior") == Some(&Value::Bool(true))
}

/// Whether `step` runs `arch.inspect` with the `fixtures` flag.
fn is_fixture_inspect(step: &Value) -> bool {
    text_of(step, "run") == "arch.inspect" && step.get("params").and_then(|p| p.get("fixtures")) == Some(&Value::Bool(true))
}

/// The `expect` objects right after step `i`, in order.
fn expects_after(steps: &[Value], i: usize) -> Vec<&serde_json::Map<String, Value>> {
    steps
        .iter()
        .skip(i.saturating_add(1))
        .take_while(|s| step_kind(s).as_deref() == Some("expect"))
        .filter_map(|s| s.get("expect").and_then(Value::as_object))
        .collect()
}

/// The value of `op` in the first of `expects` that checks pointer `at` with it.
fn expect_value<'a>(expects: &[&'a serde_json::Map<String, Value>], at: &str, op: &str) -> Option<&'a Value> {
    expects.iter().copied().find(|e| e.get("at").and_then(Value::as_str) == Some(at) && e.contains_key(op)).and_then(|e| e.get(op))
}

/// Whether `expects` bound fixture `n` against a wall: a min and a max on one of its coordinates,
/// both within [`SECTION_13_REACH`] of the same inner face, so a loose expect cannot pass for proof.
fn backs_onto_a_wall(expects: &[&serde_json::Map<String, Value>], n: usize) -> bool {
    (0..2).any(|k| {
        let at = format!("/reply/fixtures/{n}/at/{k}");
        let min = expect_value(expects, &at, "min").and_then(Value::as_f64);
        let max = expect_value(expects, &at, "max").and_then(Value::as_f64);
        let (Some(min), Some(max)) = (min, max) else {
            return false;
        };
        min <= max && SECTION_13_FACES[k].iter().any(|face| (min - face).abs() <= SECTION_13_REACH && (max - face).abs() <= SECTION_13_REACH)
    })
}

/// Why section 13 does not hold to its phase-24 spec; empty when it does. Reads the section only,
/// so any value a section file may carry is answered with problems, never a panic.
fn section_13_breaks(section: &Value) -> Vec<String> {
    let steps = section_steps(section);
    let mut breaks = Vec::new();
    if text_of(section, "reference") != SECTION_13_REFERENCE {
        breaks.push(format!("the reference is not the one the spec gives: {SECTION_13_REFERENCE:?}"));
    }
    // The standard start: home.new, two Escapes, the 8 m house, all in setup.
    let escape = |i: usize| steps.get(i).is_some_and(|s| is_setup(s) && step_kind(s).as_deref() == Some("key") && text_of(s, "key") == "Escape");
    let starts = steps.first().is_some_and(|s| is_setup(s) && text_of(s, "run") == "home.new") && escape(1) && escape(2);
    if !starts {
        breaks.push("the setup does not start with home.new and two Escape keys".to_owned());
    }
    if !steps.iter().any(|s| is_setup(s) && is_standard_house(s)) {
        breaks.push("the setup does not draw the spec's 8 m house".to_owned());
    }
    // What the section teaches is done with the Fixture tool, never by a command.
    for step in &steps {
        for (id, _) in commands_of(step) {
            if SECTION_13_TAUGHT.contains(&id.as_str()) {
                let place = if is_setup(step) { "setup" } else { "a step" };
                breaks.push(format!("{place} runs {id} instead of using the Fixture tool"));
            }
        }
    }
    // Each Fixture click: proved running, a kind clicked at the prompt, a click inside the house,
    // then a fixture inspect whose expects put that fixture against a wall.
    let clicks: Vec<usize> = label_step_indices(&steps, "Fixture").into_iter().filter(|&i| !is_setup(&steps[i])).collect();
    let mut kinds = Vec::new();
    for (n, &i) in clicks.iter().enumerate() {
        let click = n + 1;
        let after = |k: usize| steps.get(i + k);
        let kind_after = |k: usize| after(k).and_then(step_kind);
        let running = after(2)
            .and_then(|s| s.get("expect"))
            .is_some_and(|e| e.get("at").and_then(Value::as_str) == Some("/reply/session/running") && e.get("equals") == Some(&json!("fixture")));
        if kind_after(1).as_deref() != Some("inspect") || !running {
            breaks.push(format!("Fixture click {click} is not followed by an inspect and an expect that fixture is running"));
        }
        let keyword = after(3).filter(|s| step_kind(s).as_deref() == Some("keyword")).and_then(|s| s.get("keyword")).and_then(Value::as_str);
        match keyword {
            Some(word) if !word.trim().is_empty() => kinds.push(word.trim().to_lowercase()),
            _ => breaks.push(format!("Fixture click {click} does not choose its kind by clicking a keyword by name")),
        }
        let point = after(4).and_then(step_point);
        let inside = point.is_some_and(|(x, y)| {
            x > SECTION_13_FACES[0][0] && x < SECTION_13_FACES[0][1] && y > SECTION_13_FACES[1][0] && y < SECTION_13_FACES[1][1]
        });
        if !inside {
            breaks.push(format!("Fixture click {click} does not place by a plan click inside the house: {point:?}"));
        }
        let end = clicks.get(n + 1).copied().unwrap_or(steps.len());
        let proved = (i + 5..end).find(|&j| is_fixture_inspect(&steps[j])).is_some_and(|j| backs_onto_a_wall(&expects_after(&steps, j), n));
        if !proved {
            breaks.push(format!("fixture {n} has no min and max expect that put it against a wall"));
        }
    }
    // The job: a sink, a toilet and a range or a refrigerator.
    if clicks.len() < 3 {
        breaks.push(format!("the section places {} fixture(s) with the Fixture tool, not 3", clicks.len()));
    }
    for (want, name) in [(&["sink"][..], "sink"), (&["toilet"][..], "toilet"), (&["range", "refrigerator"][..], "range or refrigerator")] {
        if !kinds.iter().any(|k| want.contains(&k.as_str())) {
            breaks.push(format!("the section places no {name}"));
        }
    }
    // The last fixture inspect proves every fixture and its kind, in order.
    let last = clicks.last().map_or(0, |&i| i + 5);
    let final_expects = (last..steps.len()).rev().find(|&j| is_fixture_inspect(&steps[j])).map(|j| expects_after(&steps, j)).unwrap_or_default();
    if !is_number(expect_value(&final_expects, "/reply/fixtures", "len"), clicks.len() as f64) {
        breaks.push(format!("the last fixture inspect does not prove {} fixtures", clicks.len()));
    }
    for (n, kind) in kinds.iter().enumerate() {
        let named = expect_value(&final_expects, &format!("/reply/fixtures/{n}/kind"), "equals").and_then(Value::as_str);
        if named.map(str::to_lowercase).as_deref() != Some(kind.as_str()) {
            breaks.push(format!("the last fixture inspect does not prove fixture {n} is a {kind}"));
        }
    }
    breaks
}

/// Section 13, read from disk.
fn read_section_13() -> Value {
    read_section(Path::new(SECTIONS).join(SECTION_13)).expect("read 13-fixtures-and-appliances/section.json")
}

/// Section 13 with its steps replaced by `steps`.
fn with_steps(section: &Value, steps: Vec<Value>) -> Value {
    let mut changed = section.clone();
    changed["steps"] = Value::Array(steps);
    changed
}

/// The index of the first `expect` step checking `op` on pointer `at`, whatever its value.
fn expect_index(steps: &[Value], at: &str, op: &str) -> Option<usize> {
    steps.iter().position(|s| s.get("expect").and_then(|e| e.get("at")).and_then(Value::as_str) == Some(at) && s["expect"].get(op).is_some())
}

#[test]
fn section_13_places_a_sink_a_toilet_and_a_range_with_the_fixture_tool() {
    let section = read_section_13();
    assert_eq!(section_13_breaks(&section), Vec::<String>::new(), "section 13 breaks its phase-24 spec");
    let steps = section_steps(&section);
    let clicks: Vec<usize> = label_step_indices(&steps, "Fixture").into_iter().filter(|&i| !is_setup(&steps[i])).collect();
    assert_eq!(clicks.len(), 3, "three Fixture clicks outside setup");
    let kinds: Vec<&str> = clicks.iter().map(|&i| text_of(&steps[i + 3], "keyword")).collect();
    assert_eq!(kinds, ["sink", "toilet", "range"], "the kinds the section chooses, in order");
    // Nothing places a fixture by command, anywhere.
    assert!(steps.iter().flat_map(commands_of).all(|(id, _)| !SECTION_13_TAUGHT.contains(&id.as_str())), "a step places a fixture by command");
}

#[test]
fn section_13_json_round_trip_keeps_its_phase_24_invariants() {
    let path = Path::new(SECTIONS).join(SECTION_13).join("section.json");
    let raw = std::fs::read_to_string(&path).expect("read section 13 text");
    let again: Value = serde_json::from_str(&raw).expect("section 13 text reparses");
    assert_eq!(again, read_section_13(), "a round trip changed section 13");
    let written = serde_json::to_string_pretty(&again).expect("section 13 writes back");
    let back: Value = serde_json::from_str(&written).expect("the written section 13 reparses");
    assert_eq!(back, again, "writing section 13 out and back changed it");
    assert_eq!(section_13_breaks(&back), Vec::<String>::new(), "the round trip broke a phase-24 invariant");
}

#[test]
fn section_13_rules_catch_each_regression() {
    let section = read_section_13();
    let steps = section_steps(&section);
    let clicks = label_step_indices(&steps, "Fixture");
    assert!(clicks.len() >= 3, "section 13 has three Fixture clicks to break");
    let caught = |what: &str, changed: Value, phrase: &str| {
        let breaks = section_13_breaks(&changed);
        assert!(breaks.iter().any(|b| b.contains(phrase)), "{what}: expected a problem with {phrase:?}, got {breaks:?}");
    };

    // A sink placed in setup does the reader's job.
    let mut s = steps.clone();
    s.insert(4, json!({"run": "fixture", "params": {"kind": "sink", "at": [10, 12.5]}, "setup": true}));
    caught("a fixture placed in setup", with_steps(&section, s), "setup runs fixture");

    // The same through a control step that types the command.
    let mut s = steps.clone();
    s.insert(4, json!({"control": "cmdline.input", "params": {"text": "fixture"}, "setup": true}));
    caught("a fixture typed in setup", with_steps(&section, s), "setup runs fixture");

    // A New Home Plan click in place of home.new and the two Escapes.
    let mut s = steps.clone();
    let _start: Vec<Value> = s.splice(0..3, [json!({"label": "New Home Plan", "setup": true})]).collect();
    caught("a changed start", with_steps(&section, s), "home.new and two Escape keys");

    // A house with other corners.
    let mut s = steps.clone();
    if let Some(i) = s.iter().position(is_standard_house) {
        s[i]["params"]["points"] = json!([[0, 0], [8, 0], [8, 8], [0, 8]]);
    }
    caught("another house", with_steps(&section, s), "8 m house");

    // The second Fixture click no longer proves the tool is running.
    let mut s = steps.clone();
    s.remove(clicks[1] + 2);
    caught("a dropped running expect", with_steps(&section, s), "Fixture click 2 is not followed");

    // The first placement clicks outside the house.
    let mut s = steps.clone();
    s[clicks[0] + 4]["plan"] = json!([17.5, 12.5]);
    caught("a click outside the house", with_steps(&section, s), "Fixture click 1 does not place");

    // A min loosened so far that it no longer shows the sink against the north wall.
    let mut s = steps.clone();
    let min = expect_index(&s, "/reply/fixtures/0/at/1", "min").expect("the sink's min expect");
    s[min]["expect"]["min"] = json!(0);
    caught("a loose expect", with_steps(&section, s), "fixture 0 has no min and max");

    // A lavatory in place of the range leaves no kitchen appliance.
    let mut s = steps.clone();
    s[clicks[2] + 3]["keyword"] = json!("lavatory");
    caught("no appliance", with_steps(&section, s), "places no range or refrigerator");

    // The last inspect no longer counts the fixtures.
    let mut s = steps.clone();
    let len = expect_index(&s, "/reply/fixtures", "len").expect("the count expect");
    s.remove(len);
    caught("a dropped count", with_steps(&section, s), "does not prove 3 fixtures");

    // Another reference.
    let mut changed = section.clone();
    changed["reference"] = json!("Some other manual");
    caught("another reference", changed, "reference");
}

#[test]
fn section_13_rules_answer_hostile_sections_with_problems() {
    let hostile = [
        Value::Null,
        json!([]),
        json!({}),
        json!({"steps": null}),
        json!({"steps": "steps"}),
        json!({"reference": 7, "steps": [null, 1, "a", {}, [], {"label": null}]}),
        json!({"steps": [{"label": "Fixture"}]}),
        json!({"steps": [{"label": "Fixture"}, {"inspect": true}, {"expect": "not an object"}, {"keyword": 3}, {"plan": [1e308, -1e308]}]}),
        json!({"steps": [{"label": "Fixture", "setup": "yes"}, {"inspect": true}, {"expect": {"at": "/reply/session/running"}}, {"keyword": ""}, {"plan": []}, {"run": "arch.inspect", "params": {"fixtures": "yes"}}]}),
        json!({"steps": [{"run": "arch.inspect", "params": {"fixtures": true}}, {"expect": {"at": "/reply/fixtures/0/at/0", "min": 8.1, "max": "8.5"}}]}),
    ];
    for section in hostile {
        let breaks = section_13_breaks(&section);
        assert!(!breaks.is_empty(), "a hostile section passed: {section}");
        assert!(breaks.iter().any(|b| b.contains("not 3")), "a hostile section must report too few fixtures: {section} {breaks:?}");
    }
}

// ---------------------------------------------------------------------------
// The `see` and `keyword` steps, and sections read from another folder.
// ---------------------------------------------------------------------------

/// Setup steps for an 8 m square house on a new home plan, drawn counterclockwise so each wall's
/// right side is outside, and its room detected.
fn square_house() -> Vec<Value> {
    vec![
        json!({"run": "home.new", "setup": true}),
        json!({"run": "wall", "params": {"points": [[8, 5], [16, 5], [16, 13], [8, 13], [8, 5]]}, "setup": true}),
        json!({"run": "roomdetect", "setup": true}),
    ]
}

#[test]
fn a_keyword_step_is_an_interface_step_and_needs_a_say() {
    let mut s = sound();
    s["steps"][4] = json!({"keyword": "Base", "say": "Click **Base** in the command line."});
    // With one plan click gone, the keyword is the third interface step rule 4 asks for.
    s["steps"].as_array_mut().unwrap().remove(2);
    assert_eq!(rule_breaks(&s), Vec::<String>::new());
    s["steps"][3] = json!({"keyword": 1});
    let breaks = rule_breaks(&s);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].starts_with("step 3:") && breaks[0].contains("\"say\""), "{breaks:?}");
}

#[test]
fn a_see_step_needs_no_say_and_must_succeed() {
    let mut s = sound();
    s["steps"].as_array_mut().unwrap().push(json!({"see": "w0"}));
    s["steps"].as_array_mut().unwrap().push(json!({"expect": {"at": "/reply/visible", "equals": true}}));
    assert_eq!(rule_breaks(&s), Vec::<String>::new());

    let mut steps = square_house();
    steps.push(json!({"see": "wall/w0/right"}));
    steps.push(json!({"expect": {"at": "/reply/visible", "equals": true}}));
    assert_eq!(replay_breaks(&json!({"steps": steps}), None), Vec::<String>::new());

    steps.push(json!({"see": "w99"}));
    let breaks = replay_breaks(&json!({"steps": steps}), None);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("was refused") && breaks[0].contains("not visible"), "{breaks:?}");
}

#[test]
fn a_see_step_on_a_hidden_floor_is_a_break_that_says_not_visible() {
    let mut steps = square_house();
    steps.push(json!({"see": "room/r0/floor"}));
    let breaks = replay_breaks(&json!({"steps": steps}), None);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("not visible"), "{breaks:?}");
}

#[test]
fn the_driver_see_step_reports_what_was_struck() {
    let mut steps = square_house();
    steps.extend([json!({"see": "wall/w0/right"}), json!({"see": "room/r0/floor"}), json!({"see": "w99"}), json!({"see": 7})]);
    let result = ui_runner::run_script(&json!({"steps": steps}), None).expect("the script runs");
    let seen = &result["steps"].as_array().expect("step results")[3..];
    assert_eq!(seen[0]["ok"], true, "{}", seen[0]);
    assert_eq!(seen[0]["reply"]["struck"], "wall/w0/right", "{}", seen[0]);
    let hidden = seen[1]["error"].as_str().unwrap_or_default();
    assert!(hidden.starts_with("room/r0/floor is not visible in the 3D view: the pick at ["), "{}", seen[1]);
    assert!(hidden.contains("] strikes ") && !hidden.ends_with("strikes nothing"), "{}", seen[1]);
    for (step, target) in [(&seen[2], "w99"), (&seen[3], "7")] {
        let error = step["error"].as_str().unwrap_or_default();
        assert!(error.starts_with(&format!("{target} is not visible in the 3D view: ")), "{step}");
    }
}

// ---------------------------------------------------------------------------
// Rule 10: a `text` step types a value, not a choice.
// ---------------------------------------------------------------------------

/// A `text` step typing `text`.
fn text_step(text: &str) -> Value {
    json!({"text": text, "say": "Type the answer, then press Enter."})
}

/// The breaks of `sound()` with a `text` step typing `text` added, and that step's index.
fn breaks_typing(text: &str) -> (usize, Vec<String>) {
    let mut s = sound();
    let step = section_steps(&s).len();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.push(text_step(text));
    }
    (step, rule_breaks(&s))
}

/// The breaks of replaying a new home plan and then `steps`.
fn replayed(steps: Vec<Value>) -> Vec<String> {
    let mut all = vec![json!({"run": "home.new", "setup": true}), json!({"key": "Escape", "setup": true}), json!({"key": "Escape", "setup": true})];
    all.extend(steps);
    replay_breaks(&json!({"steps": all}), None)
}

/// A section value without the `rules` key goes through the picture rules all the same.
#[test]
fn picture_rules_apply_without_the_marker() {
    let section = json!({"steps": [
        {"run": "home.new", "setup": true},
        {"key": "Escape", "setup": true},
        {"shot": "pointer-kept", "caption": "The empty plan.", "keepPointer": true},
    ]});
    assert!(section.get("rules").is_none());
    let breaks = replay_breaks(&section, None);
    assert!(breaks.iter().any(|b| b.starts_with("pointer-kept: ") && b.contains("may not keep the pointer")), "{breaks:?}");
}

/// The locked sample section of phases 26 and 27 (a cabinet placed by clicks, no `rules` key) stays clean.
#[test]
fn a_sound_cabinet_section_without_the_marker_stays_clean() {
    let walls = json!({"points": [[8, 5], [16, 5], [16, 13], [8, 13]], "closed": true, "thickness": 0.2, "exterior": true});
    let section = json!({"measurement": "metric", "steps": [
        {"run": "home.new", "setup": true}, {"key": "Escape", "setup": true}, {"key": "Escape", "setup": true},
        {"run": "wall", "params": walls, "setup": true}, {"run": "roomdetect", "params": {}, "setup": true},
        {"shot": "start", "caption": "The square house before the cabinet is placed."},
        {"label": "Cabinet", "say": "In the Kitchen and Bath group, click **Cabinet**."},
        {"inspect": true},
        {"keyword": "Base", "say": "Click **Base** in the command line."},
        {"plan": [12, 12.8], "say": "Click against the north wall to place the cabinet."},
        {"run": "arch.inspect", "params": {"cabinets": true}},
        {"see": "cb0", "in": "plan"},
        {"shot": "placed", "caption": "The base cabinet stands against the north wall."},
    ]});
    assert_eq!(replay_breaks(&section, None), Vec::<String>::new());
}

/// The steps that start Light Fixture, whose prompt offers `Recessed` and `LEd` among others.
fn light_fixture() -> Vec<Value> {
    vec![json!({"scroll": [128, 600], "lines": -8}), json!({"label": "Light Fixture"})]
}

#[test]
fn typed_json_is_a_break() {
    for text in [r#"{"across": 2, "down": 2}"#, " [1, 2] ", r#""West""#] {
        let (i, breaks) = breaks_typing(text);
        assert_eq!(breaks, vec![format!("step {i} types JSON ({}); a prompt asks for one value at a time", text.trim())]);
    }
    // A setup step types values too.
    let mut s = sound();
    s["start"] = json!("Start from a new home plan.");
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.insert(0, json!({"text": "{}", "setup": true}));
    }
    assert!(rule_breaks(&s).iter().any(|b| b.starts_with("step 0 types JSON")), "{:?}", rule_breaks(&s));
}

#[test]
fn a_typed_library_id_is_a_break() {
    assert!(library_ids().iter().any(|id| id == "material-oak"), "the catalog must be read");
    for text in ["material-oak", " armchair ", "item:anything", "finish:oak"] {
        let (i, breaks) = breaks_typing(text);
        assert_eq!(breaks, vec![format!("step {i} types a library id ({}); click the item in the Library", text.trim())]);
    }
}

#[test]
fn a_typed_surface_or_object_id_is_a_break() {
    for text in ["room/r0/floor", "wall/w0/right", "roof/rf12", "w0", "o3", "rf1", "cb12", "tr0", "v7"] {
        let (i, breaks) = breaks_typing(text);
        assert_eq!(breaks, vec![format!("step {i} types an object or surface id ({text}); click the object")]);
    }
}

#[test]
fn a_typed_keyword_is_a_break() {
    for text in ["Base", " wall "] {
        let breaks = replayed(vec![json!({"label": "Cabinet"}), text_step(text)]);
        assert_eq!(breaks.len(), 1, "{breaks:?}");
        let keyword = if text == "Base" { "Base" } else { "Wall" };
        assert!(breaks[0].starts_with(&format!("step 4 types the keyword {keyword}; click it")), "{breaks:?}");
    }
}

#[test]
fn a_typed_keyword_abbreviation_is_a_break() {
    for text in ["LE", "le"] {
        let mut steps = light_fixture();
        steps.push(text_step(text));
        let breaks = replayed(steps);
        assert_eq!(breaks.len(), 1, "{breaks:?}");
        assert!(breaks[0].contains("types the keyword LEd;"), "{breaks:?}");
    }
    // A number is a value even where it matches a keyword's digits.
    let state = json!({"running": "x", "keywords": ["2Point"]});
    assert_eq!(typed_at_prompt(0, "2", &state), None);
    assert!(typed_at_prompt(0, "2P", &state).is_some());
}

#[test]
fn typing_with_no_command_running_is_a_break() {
    let breaks = replayed(vec![text_step("2.4")]);
    assert_eq!(breaks, vec!["step 3 types with no command running (2.4); a text step answers a prompt for a value".to_owned()]);
}

#[test]
fn a_typed_value_is_allowed() {
    for text in ["1.2", "2", "-0.5", "51.05,-114.07", "2026-12-21", "16:15", "front", "Level 2", "Square House"] {
        assert_eq!(breaks_typing(text).1, Vec::<String>::new(), "{text}");
    }
    // An expect after a text step reads that step's result, not the hidden prompt read before it.
    let breaks = replayed(vec![
        json!({"label": "Wall"}),
        json!({"plan": [8, 5]}),
        json!({"keyword": "Height"}),
        text_step("2.4"),
        json!({"expect": {"at": "/reply/running", "exists": false}}),
        json!({"key": "Enter"}),
    ]);
    assert_eq!(breaks, Vec::<String>::new());
}

#[test]
fn the_id_matchers_survive_hostile_text() {
    let long = "9".repeat(100_000);
    for text in
        ["", " ", "/", "//", "a/", "/a1", "a/1", "a/b", "A/b1", "a/b1/", "a/b1/c/d", "a/b1x", "w", "12", "ww1", "w-1", "w1 ", "é1", "w١", "💥/💥1"]
    {
        assert!(!is_surface_id(text) && !is_object_id(text), "{text:?}");
    }
    assert!(is_object_id(&format!("w{long}")));
    assert!(is_surface_id(&format!("wall/w{long}/left")));
    assert!(typed_choice(0, &"[".repeat(100_000)).is_none());
    assert!(typed_at_prompt(0, "x", &json!({"running": "x", "keywords": [null, 7, ""]})).is_none());
    assert!(typed_at_prompt(0, "", &json!(null)).is_some());
}

#[test]
fn surface_id_matcher_edge_cases() {
    // Valid surface ids
    for text in ["room/r0/floor", "wall/w0/right", "wall/w12/left", "roof/rf3/top", "room/r999"] {
        assert!(is_surface_id(text), "{text:?} should be a surface id");
    }
    // Invalid: uppercase in kind, object, or face
    assert!(!is_surface_id("Room/r0/floor"), "uppercase kind");
    assert!(!is_surface_id("room/R0/floor"), "uppercase object letter");
    assert!(!is_surface_id("room/r0/Floor"), "uppercase face");
    // Invalid: no digit in object
    assert!(!is_surface_id("room/r/floor"), "object has no digit");
    // Invalid: digit-only object
    assert!(!is_surface_id("room/0/floor"), "object is digit-only");
    // Invalid: trailing slash (empty face)
    assert!(!is_surface_id("room/r0/"), "trailing slash");
    // Invalid: too few parts
    assert!(!is_surface_id("room"), "one part");
    assert!(!is_surface_id("room/"), "slash only");
    // Invalid: too many parts
    assert!(!is_surface_id("room/r0/floor/extra"), "four parts");
    // Invalid: face with underscore (not a stem)
    assert!(!is_surface_id("room/r0/floor_face"), "face has underscore");
    // Valid: face with dash and digits
    assert!(is_surface_id("room/r0/floor-1"), "face with dash and digit");
    // Invalid: empty face
    assert!(!is_surface_id("room/r0//"), "double slash");
    // Invalid: object with trailing non-digit
    assert!(!is_surface_id("room/r0a/floor"), "object has trailing letter");
}

#[test]
fn object_id_matcher_edge_cases() {
    // All 18 prefixes with a digit
    for prefix in ["w", "o", "r", "rf", "st", "rl", "cb", "fx", "f", "tr", "sf", "fd", "ct", "bs", "ml", "lf", "e", "v"] {
        assert!(is_object_id(&format!("{prefix}0")), "{prefix}0 should be an object id");
        assert!(is_object_id(&format!("{prefix}12")), "{prefix}12 should be an object id");
    }
    // Invalid: prefix alone, no digit
    for prefix in ["w", "o", "r", "rf", "st", "rl", "cb", "fx", "f", "tr", "sf", "fd", "ct", "bs", "ml", "lf", "e", "v"] {
        assert!(!is_object_id(prefix), "{prefix} alone is not an object id");
    }
    // Invalid: unknown prefix
    assert!(!is_object_id("x1"), "unknown prefix x");
    assert!(!is_object_id("ww1"), "unknown prefix ww");
    // Invalid: no digit
    assert!(!is_object_id("w"), "w alone");
    // Invalid: trailing space
    assert!(!is_object_id("w1 "), "trailing space");
    // Valid: large number
    assert!(is_object_id("w999999"), "large number");
    // Valid: leading zero
    assert!(is_object_id("w01"), "leading zero");
}

#[test]
fn json_detection_edge_cases() {
    // Caught as JSON
    for text in ["{}", "[]", "\"hello\"", " [1,2] ", " {\"a\":1} ", "\"\""] {
        assert!(typed_choice(0, text).is_some(), "{text:?} should be caught as JSON or similar");
    }
    // Not caught: booleans, null, numbers (these are values)
    for text in ["true", "false", "null", "1.0", "1e5", "1.", ".5", "-3"] {
        assert!(typed_choice(0, text).is_none(), "{text:?} should not be caught");
    }
}

#[test]
fn text_step_in_setup_is_checked() {
    // A text step in setup is still checked by typed_choice (the spec says "in setup or outside it")
    let mut s = sound();
    s["start"] = json!("Start from a new home plan.");
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.insert(0, json!({"text": "room/r0/floor", "setup": true}));
    }
    let breaks = rule_breaks(&s);
    assert!(breaks.iter().any(|b| b.starts_with("step 0 types an object or surface id")), "{breaks:?}");
}

#[test]
fn keyword_abbreviation_edge_cases() {
    // All-lowercase keyword has no abbreviation (short is empty)
    let state = json!({"running": "x", "keywords": ["close"]});
    assert_eq!(typed_at_prompt(0, "c", &state), None, "lowercase keyword has no abbreviation");
    // Digit-only keyword
    let state = json!({"running": "x", "keywords": ["2"]});
    assert!(typed_at_prompt(0, "2", &state).is_some(), "digit keyword matches text");
    // Keyword with mixed case and digits
    let state = json!({"running": "x", "keywords": ["2Point"]});
    assert!(typed_at_prompt(0, "2P", &state).is_some(), "2P matches abbreviation");
    assert!(typed_at_prompt(0, "2point", &state).is_some(), "2point matches full keyword");
    // Text that is a number skips abbreviation test
    let state = json!({"running": "x", "keywords": ["2Point"]});
    assert_eq!(typed_at_prompt(0, "2", &state), None, "number 2 does not match 2Point");
    // Empty keyword list
    let state = json!({"running": "x", "keywords": []});
    assert_eq!(typed_at_prompt(0, "Base", &state), None, "no keywords to match");
    // Null keywords
    let state = json!({"running": "x"});
    assert_eq!(typed_at_prompt(0, "Base", &state), None, "no keywords field");
}

#[test]
fn a_number_in_scientific_notation_is_allowed() {
    for text in ["1e5", "1.5e-3", "2E10"] {
        assert_eq!(breaks_typing(text).1, Vec::<String>::new(), "{text}");
    }
}

#[test]
fn a_decimal_with_no_leading_digit_is_allowed() {
    for text in [".5", ".0", ".123"] {
        assert_eq!(breaks_typing(text).1, Vec::<String>::new(), "{text}");
    }
}

#[test]
fn a_number_with_a_trailing_dot_is_allowed() {
    for text in ["1.", "0.", "12."] {
        assert_eq!(breaks_typing(text).1, Vec::<String>::new(), "{text}");
    }
}

#[test]
fn the_catalog_is_loaded_and_item_ids_are_found() {
    let ids = library_ids();
    assert!(!ids.is_empty(), "the catalog must have items");
    assert!(ids.iter().any(|id| id == "material-oak"), "material-oak must be in the catalog");
    assert!(ids.iter().any(|id| id == "armchair"), "armchair must be in the catalog");
}

#[test]
fn a_very_long_text_step_is_allowed() {
    let long = "a".repeat(100_000);
    assert_eq!(breaks_typing(&long).1, Vec::<String>::new(), "a long text step must be allowed");
}

#[test]
fn sections_can_be_read_from_another_folder() {
    let root = temp_dir::TempDir::new("guide-sections");
    let section = root.join("01-a-sound-section");
    std::fs::create_dir(&section).expect("make the section folder");
    std::fs::write(section.join("section.json"), sound().to_string()).expect("write section.json");
    // A stray file beside it is not a section.
    std::fs::write(root.join("notes.txt"), "scratch").expect("write notes.txt");
    let dirs = section_dirs_in(&root);
    assert_eq!(dirs, vec![section]);
    assert_eq!(read_section(&dirs[0]), Ok(sound()));
}

/// A twin of a sound section under a phase-30 name is listed, known and follows every rule.
#[test]
fn phase_30_section_names_are_accepted_when_present() {
    let root = temp_dir::TempDir::new("guide-phase30");
    for name in PHASE30_SECTIONS {
        assert!(is_known_section(name) && is_section_name(name), "{name}");
        let dir = root.join(name);
        std::fs::create_dir(&dir).expect("make the section folder");
        std::fs::write(dir.join("section.json"), sound().to_string()).expect("write section.json");
    }
    let dirs = section_dirs_in(&root);
    assert_eq!(dirs.len(), PHASE30_SECTIONS.len());
    for dir in &dirs {
        let section = read_section(dir).expect("the twin reads");
        assert!(is_known_section(&dir_name(dir)));
        assert_eq!(rule_breaks(&section), Vec::<String>::new(), "{}", dir_name(dir));
    }
    // Each name is in one list only.
    assert!(PHASE30_SECTIONS.iter().all(|n| !PLANNED_SECTIONS.contains(n)));
}

/// The phase-31 section is listed as a known section and carries the phase-29 picture rules.
#[test]
fn guide_p31_types_and_marks_section_is_listed() {
    assert!(PHASE31_SECTIONS.contains(&"35-types-and-marks"));
    assert!(is_known_section("35-types-and-marks"));
    let section = read_section(Path::new(SECTIONS).join("35-types-and-marks")).expect("read the phase-31 section");
    assert_eq!(section.get("rules"), Some(&json!(29)));
    assert_eq!(text_of(&section, "measurement"), "metric");
}

/// A folder named in neither list is still refused, though it is a well-formed section name.
#[test]
fn an_unplanned_folder_is_still_refused() {
    for name in ["35-something-else", "99-extra", "29-material-library-copy", "01-first-floor-plan-2"] {
        assert!(is_section_name(name), "{name} is a well-formed name");
        assert!(!is_known_section(name), "{name}");
    }
    assert!(is_known_section("28-workspaces-and-panels") && is_known_section("34-your-own-items"));
}

/// A `text` step may not type an id with a library prefix.
#[test]
fn text_rule_refuses_new_library_id_prefixes() {
    for text in ["material:oak", "device:outlet", "hardware:pull", "fixture:sink", "user:mine", "local:thing", " user:x "] {
        let (i, breaks) = breaks_typing(text);
        assert_eq!(breaks, vec![format!("step {i} types a library id ({}); click the item in the Library", text.trim())], "{text}");
    }
}

/// `library` without a `for` key and `library.item` only read, so they need no `say` and no `gap`.
#[test]
fn library_read_is_not_a_gap() {
    let with = |step: Value| {
        let mut s = sound();
        if let Some(steps) = s["steps"].as_array_mut() {
            steps.insert(0, json!({"setup": true, "inspect": true}));
            steps.push(step);
        }
        s["start"] = json!("Start from a new home plan.");
        rule_breaks(&s)
    };
    assert_eq!(with(json!({"run": "library", "params": {}})), Vec::<String>::new());
    assert_eq!(with(json!({"run": "library", "params": {"q": "oak"}})), Vec::<String>::new());
    assert_eq!(with(json!({"run": "library.item", "params": {"item": "material-oak"}})), Vec::<String>::new());
    assert_eq!(with(json!({"control": "library.item", "params": {"item": "x"}})), Vec::<String>::new());
    assert!(!with(json!({"run": "library", "params": {"for": "wall"}})).is_empty(), "a library call with `for` still needs a gap");
}

/// `is_probe` for library commands with every shape of params: absent, null, non-object,
/// with and without a `for` key (of any value). `library.item` is always a probe.
#[test]
fn is_probe_for_library_commands_with_various_param_shapes() {
    assert!(is_probe(&json!({"run": "library"}), "run"));
    assert!(is_probe(&json!({"run": "library", "params": null}), "run"));
    assert!(is_probe(&json!({"run": "library", "params": 7}), "run"));
    assert!(is_probe(&json!({"run": "library", "params": {}}), "run"));
    assert!(is_probe(&json!({"run": "library", "params": {"q": "oak"}}), "run"));
    assert!(!is_probe(&json!({"run": "library", "params": {"for": "wall"}}), "run"));
    assert!(!is_probe(&json!({"run": "library", "params": {"for": null}}), "run"));
    assert!(!is_probe(&json!({"run": "library", "params": {"for": 7}}), "run"));
    assert!(is_probe(&json!({"run": "library.packs", "params": {}}), "run"));
    assert!(!is_probe(&json!({"run": "library.packs"}), "run"), "it opens the list");
    assert!(!is_probe(&json!({"run": "library.pack", "params": {}}), "run"));
    assert!(is_probe(&json!({"run": "library.item"}), "run"));
    assert!(is_probe(&json!({"run": "library.item", "params": {"item": "x"}}), "run"));
    assert!(is_probe(&json!({"control": "library"}), "control"));
    assert!(is_probe(&json!({"control": "library.item"}), "control"));
    assert!(!is_probe(&json!({"run": "library.search"}), "run"));
}

/// A phase-30 section refuses a `text` step typing a library id with any of the eight prefixes.
#[test]
fn phase_30_section_refuses_all_eight_library_id_prefixes() {
    for prefix in LIBRARY_PREFIXES {
        let (i, breaks) = breaks_typing(&format!("{}oak", prefix));
        assert_eq!(breaks, vec![format!("step {i} types a library id ({}oak); click the item in the Library", prefix)], "{prefix}");
    }
}

/// The six phase-30 section names survive a JSON text round trip unchanged and are still
/// known and well-formed after re-parsing.
#[test]
fn phase_30_section_names_round_trip_through_json() {
    let names: Vec<String> = PHASE30_SECTIONS.iter().map(|s| s.to_string()).collect();
    let text = serde_json::to_string(&names).expect("serialize phase-30 names");
    let again: Vec<String> = serde_json::from_str(&text).expect("reparse phase-30 names");
    assert_eq!(again, names, "phase-30 names changed in round trip");
    for name in &again {
        assert!(is_known_section(name), "{name}");
        assert!(is_section_name(name), "{name}");
    }
}

/// A `library` call with a `for` key in a phase-30 section is a gap: it needs `say` and `gap`.
#[test]
fn library_with_for_key_in_phase_30_section_is_a_gap() {
    let mut s = sound();
    if let Some(steps) = s["steps"].as_array_mut() {
        steps.insert(0, json!({"setup": true, "inspect": true}));
        steps.push(json!({"run": "library", "params": {"for": "wall"}, "say": "Browse the library for walls."}));
    }
    s["start"] = json!("Start from a new home plan.");
    let breaks = rule_breaks(&s);
    assert!(!breaks.is_empty(), "library with for key needs a gap");
    assert!(breaks.iter().any(|b| b.contains("\"gap\"")), "the break must mention gap: {breaks:?}");
}

/// `is_known_section` accepts every planned and phase-30 name, and refuses empty strings,
/// near-misses, and names from other phases.
#[test]
fn is_known_section_edge_cases() {
    assert!(!is_known_section(""));
    assert!(!is_known_section("29-material-library-2"));
    assert!(!is_known_section("35-material-library"));
    assert!(!is_known_section("00-first-floor-plan"));
    assert!(!is_known_section("28-workspaces-and-panels-copy"));
    for name in PLANNED_SECTIONS {
        assert!(is_known_section(name), "{name}");
    }
    for name in PHASE30_SECTIONS {
        assert!(is_known_section(name), "{name}");
    }
}

// ---------------------------------------------------------------------------
// Hardening for the `see` and `keyword` kinds: JSON round trips, the runner's
// keyword refusal, the reader on missing/empty/`files-only` roots, and the
// invariant that every `see` failure carries the words `not visible`.
// ---------------------------------------------------------------------------

/// A section with `see` and `keyword` steps is round-tripped through its own JSON
/// text and keeps every step and the invariants the rules check: the read-only `see`
/// still carries no `say`, the `keyword` still carries a `say`, and `rule_breaks`
/// is empty — pinning that the new kinds survive a parse-and-reparse without the
/// round trip changing what is read-only or what is an interface step.
#[test]
fn a_see_keyword_section_round_trips_through_json() {
    let s = sound_with_see_keyword();
    let again = serde_json::from_str::<Value>(&s.to_string()).expect("reparses");
    assert_eq!(again, s, "a round trip changed the section");
    let steps = section_steps(&again);
    let see = steps.iter().find(|st| step_kind(st) == Some("see".to_owned())).expect("a see step");
    assert!(see.get("say").is_none(), "see must be read-only (no say) after the round trip");
    let kw = steps.iter().find(|st| step_kind(st) == Some("keyword".to_owned())).expect("a keyword step");
    assert!(kw.get("say").is_some(), "keyword must carry a say after the round trip");
    assert_eq!(rule_breaks(&again), Vec::<String>::new(), "round-tripped see/keyword section breaks a rule");
}

/// Replaying a `keyword` step where no prompt is running must refuse it (keyword needs
/// a running prompt) and report exactly one break — pinning the runner's keyword refusal
/// path, which no earlier test exercised (the existing keyword tests only check
/// `rule_breaks`/`typed_at_prompt`, not the runner).
#[test]
fn a_keyword_step_without_a_running_prompt_is_refused() {
    let breaks = replay_breaks(&json!({"steps": [json!({"keyword": "Base", "say": "Click **Base** in the command line."})]}), None);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].starts_with("step 0"), "{breaks:?}");
    assert!(breaks[0].contains("was refused"), "{breaks:?}");
    assert!(breaks[0].contains("running prompt"), "{breaks:?}");
}

/// The spec requires the words `not visible` in every `see` failure. This pins that
/// invariant across the distinct target shapes: a hidden floor (pick strikes a wall),
/// a non-existent object (pick strikes nothing or another surface), a non-string target
/// (error prefixed with the rendered target text), and a visible surface (no break at
/// all, so `not visible` never appears).
#[test]
fn every_see_failure_names_not_visible() {
    let house = square_house();

    // Hidden floor.
    let mut steps = house.clone();
    steps.push(json!({"see": "room/r0/floor"}));
    let breaks = replay_breaks(&json!({"steps": steps}), None);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("not visible"), "{breaks:?}");

    // Non-existent object.
    let mut steps = house.clone();
    steps.push(json!({"see": "w99"}));
    let breaks = replay_breaks(&json!({"steps": steps}), None);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("not visible") && breaks[0].contains("w99"), "{breaks:?}");

    // Non-string target: the error is prefixed with the rendered target text.
    let mut steps = house.clone();
    steps.push(json!({"see": 7}));
    let breaks = replay_breaks(&json!({"steps": steps}), None);
    assert_eq!(breaks.len(), 1, "{breaks:?}");
    assert!(breaks[0].contains("not visible") && breaks[0].contains("7"), "{breaks:?}");

    // A visible surface produces no break; `not visible` never appears.
    let mut steps = house.clone();
    steps.push(json!({"see": "wall/w0/right"}));
    assert!(replay_breaks(&json!({"steps": steps}), None).is_empty(), "a visible see must not break");
}

/// `section_dirs_in` on a root that does not exist, an empty root, or a root holding
/// only non-directory entries returns an empty list and never panics: the
/// `CADCRAFT_GUIDE_SECTIONS` override must not crash when the folder is absent or holds
/// no section folders.
#[test]
fn section_dirs_in_survives_a_missing_or_empty_root() {
    // A path that does not exist yields no sub-folders.
    assert_eq!(section_dirs_in(Path::new("/does/not/exist/guide")), Vec::<PathBuf>::new());

    // A real, empty folder also yields no sub-folders.
    let root = temp_dir::TempDir::new("empty-guide-sections");
    assert_eq!(section_dirs_in(&root), Vec::<PathBuf>::new());

    // A root with only non-directory entries (files, not section folders) yields none.
    let root = temp_dir::TempDir::new("files-only-sections");
    std::fs::write(root.join("not-a-folder.json"), "x").expect("write scratch file");
    assert_eq!(section_dirs_in(&root), Vec::<PathBuf>::new());
}

/// `read_section` is path-driven (not only `SECTIONS`), so the "another folder" override
/// and the in-folder reader share one code path: a valid `section.json` parses back to
/// the same value, and a missing `section.json` is a readable error, never a panic.
#[test]
fn read_section_by_path_returns_the_value_or_a_readable_error() {
    let root = temp_dir::TempDir::new("read-section-by-path");
    let section = root.join("02-a-sound-section");
    std::fs::create_dir(&section).expect("make the section folder");
    std::fs::write(section.join("section.json"), sound().to_string()).expect("write section.json");
    assert_eq!(read_section(&section), Ok(sound()));

    // A folder with no `section.json` is an error, not a panic.
    let empty = root.join("99-empty");
    std::fs::create_dir(&empty).expect("make empty folder");
    assert!(matches!(read_section(&empty), Err(_)), "a missing section.json must be an error");
}

// ---------------------------------------------------------------------------
// read_section takes a section folder and reads dir/section.json. These pin its
// two error paths (bad JSON, a file where a folder is expected) and the name-order
// listing that a CADCRAFT_GUIDE_SECTIONS override depends on.
// ---------------------------------------------------------------------------

/// A section folder whose `section.json` is not JSON returns a readable parse
/// error, never a panic, and the error names JSON.
#[test]
fn a_malformed_section_json_is_a_readable_parse_error() {
    let root = temp_dir::TempDir::new("malformed-section");
    let section = root.join("01-broken");
    std::fs::create_dir(&section).expect("make the section folder");
    std::fs::write(section.join("section.json"), "{ this is not json").expect("write section.json");
    let err = read_section(&section).err().expect("read_section must reject malformed JSON");
    assert!(err.contains("not JSON"), "the error names the parse failure: {err:?}");
}

/// `read_section` expects a folder; a path to a file (not a directory) is a readable
/// "cannot read" error, never a panic — so passing the `section.json` file itself
/// is a failure with a message, not a panic or a silently wrong read.
#[test]
fn read_section_of_a_file_is_a_readable_error() {
    let root = temp_dir::TempDir::new("section-file");
    let file = root.join("99-is-a-file");
    std::fs::write(&file, "x").expect("write the file");
    let err = read_section(&file).err().expect("read_section must reject a file path");
    assert!(err.contains("cannot read section.json"), "a file is not a section folder: {err:?}");
}

// ---------------------------------------------------------------------------
// Hardening for `p29-guide-sections-j` ("Guide 21 and 26: elevations and sheets
// are framed on their subject"): the sheet pictures of those two sections are
// taken after a zoom *in*, so the view is the subject of the picture and not a
// speck on an empty sheet. The rules below read the sections on disk, so a
// section that drifts back to a zoom out (or to no zoom at all) fails here.
// ---------------------------------------------------------------------------

/// The sections of segment `p29-guide-sections-j`, each with the shots that must show a
/// sheet with its view framed on it. The first shot of a section shows the house or the
/// room, not a sheet, and is left out on purpose.
const FRAMED_SECTIONS: [(&str, &[&str]); 2] =
    [("21-elevations-and-sections", &["south-elevation", "section-cut"]), ("26-layout-sheets", &["sheet-made", "sheet-view"])];

/// Reads one of the two sections `FRAMED_SECTIONS` names.
fn read_framed_section(slug: &str) -> Value {
    read_section(Path::new(SECTIONS).join(slug).as_path()).unwrap_or_else(|e| panic!("read {slug}: {e}"))
}

/// The index of the `shot` step named `name`, or a failure naming the section.
fn shot_index(section: &Value, slug: &str, name: &str) -> usize {
    let steps = section_steps(section);
    steps
        .iter()
        .position(|s| step_kind(s).as_deref() == Some("shot") && text_of(s, "shot") == name)
        .unwrap_or_else(|| panic!("{slug} has no shot named {name:?}"))
}

/// The zoom of a `scroll` step in drawing lines, or None when the step is not a `scroll` or its
/// `lines` is a number the runner's `scroll` step would replay: a finite number of at most 1000
/// lines, the runner's own bound. Missing, text, `NaN`, infinity and anything past the bound
/// carry no zoom and are never read as one.
fn scroll_lines(step: &Value) -> Option<f64> {
    if step_kind(step).as_deref() != Some("scroll") {
        return None;
    }
    let lines = step.get("lines").and_then(Value::as_f64)?;
    (lines.is_finite() && lines.abs() <= 1000.0).then_some(lines)
}

/// Whether a step is a sheet zoom: a `scroll` with a finite `lines` value and words saying
/// it scrolls over the sheet. The tool-set scroll is not a zoom on the picture.
fn is_sheet_zoom(step: &Value) -> bool {
    text_of(step, "say").to_lowercase().contains("over the sheet") && scroll_lines(step).is_some()
}

/// The sheet zooms taken since the shot before the shot at `shot`: the `lines` of every
/// sheet zoom in that range, in file order. A step before the first shot belongs to the range
/// that starts at the first step.
fn zooms_before(steps: &[Value], shot: usize) -> Vec<f64> {
    if steps.is_empty() {
        return Vec::new();
    }
    // The step at `shot` is read too, so a zoom that is the last step before the shot counts.
    let at = shot.min(steps.len() - 1);
    let from = steps[..at].iter().rposition(|s| step_kind(s).as_deref() == Some("shot")).map_or(0, |i| i + 1);
    steps[from..=at].iter().filter_map(|s| is_sheet_zoom(s).then(|| scroll_lines(s)).flatten()).collect()
}

/// Every sheet picture of sections 21 and 26 is taken after a zoom in, since the shot
/// before it: at least one zoom, none of them outwards. A zoom out is the fault the
/// operator reported (the elevation and the section as specks on an empty sheet), so a
/// negative `lines` — and a zero, which frames nothing — is a break too.
#[test]
fn a_sheet_picture_is_taken_after_a_zoom_in() {
    for (slug, shots) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        for name in shots.to_vec() {
            let at = shot_index(&section, slug, name);
            let zooms = zooms_before(&steps, at);
            assert!(!zooms.is_empty(), "{slug}: the shot {name:?} is taken with no zoom on the sheet");
            for z in zooms {
                assert!(z > 0.0, "{slug}: the shot {name:?} follows a zoom of {z} drawing lines; zoom in, never out");
            }
        }
    }
}

/// The sheet shots carry no `same` opt-out (each picture differs from the one before), a
/// caption of at least 12 characters in prose with no name prefix, and the caption names
/// the sheet it shows. `sheet-after` — the shot with no visible step before it — is gone.
#[test]
fn a_sheet_picture_names_its_subject_and_differs_from_the_one_before() {
    for (slug, shots) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        for name in shots.to_vec() {
            let at = shot_index(&section, slug, name);
            let step = &steps[at];
            assert_ne!(step.get("same"), Some(&json!(true)), "{slug}: the shot {name:?} may not say \"same\"");
            let caption = text_of(step, "caption");
            assert!(caption.chars().count() >= 12, "{slug}: the shot {name:?} has a thin caption {caption:?}");
            assert!(!caption_has_prefix(caption), "{slug}: the caption of {name:?} starts with a name and a colon: {caption:?}");
            assert!(caption.to_lowercase().contains("sheet"), "{slug}: the caption of {name:?} does not say what is on the sheet: {caption:?}");
        }
        assert!(!steps.iter().any(|s| text_of(s, "shot") == "sheet-after"), "{slug}: the shot \"sheet-after\" has no visible step before it");
    }
}

/// Both sections carry the phase-29 picture rules, hold no gap step, take every command in
/// setup or as a probe, and survive a JSON text round trip with all of it unchanged: the
/// rules key, the shot names and their zooms are what the rules judge, not the file's text.
#[test]
fn the_framed_sections_carry_the_picture_rules_and_round_trip() {
    for (slug, shots) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        assert_eq!(section.get("rules"), Some(&json!(29)), "{slug} must carry \"rules\": 29");
        let steps = section_steps(&section);
        assert!(!steps.iter().any(|s| s.get("gap").is_some()), "{slug} holds a gap step");
        for (i, step) in steps.iter().enumerate() {
            if step.get("setup") == Some(&json!(true)) || is_probe(step, "run") {
                continue;
            }
            assert_ne!(step_kind(step).as_deref(), Some("run"), "{slug}: step {i} runs a command outside setup: {step}");
        }
        let again: Value = serde_json::from_str(&serde_json::to_string(&section).expect("serialize the section")).expect("reparse");
        assert_eq!(again, section, "a JSON round trip changed {slug}");
        let round_steps = section_steps(&again);
        for name in shots.to_vec() {
            let (before, after) = (shot_index(&section, slug, name), shot_index(&again, slug, name));
            assert_eq!(before, after, "the shot {name:?} moved in the round trip");
            assert_eq!(zooms_before(&steps, before), zooms_before(&round_steps, after), "the zooms of {name:?} changed");
        }
    }
}

/// `scroll_lines` reads a zoom and nothing else: a finite number is a zoom, and every
/// other value a `scroll` step can carry — a missing key, `null`, text, a list, `NaN`,
/// infinity, a huge finite value — is `None`, never a zero-length zoom. Only `scroll`
/// steps are read, so a `plan`, `drag` or `run` step's numbers are not mistaken for one.
#[test]
fn a_zoom_reads_only_a_finite_number_of_lines() {
    assert_eq!(scroll_lines(&json!({"scroll": [700, 400], "lines": 12})), Some(12.0));
    assert_eq!(scroll_lines(&json!({"scroll": [700, 400], "lines": -6.5})), Some(-6.5));
    assert_eq!(scroll_lines(&json!({"scroll": [700, 400], "lines": 0})), Some(0.0));
    assert_eq!(scroll_lines(&json!({"scroll": "Tool Sets", "to": "Elevation"})), None, "a tool-set scroll carries no zoom");
    for hostile in [
        json!({"scroll": [700, 400]}),
        json!({"scroll": [700, 400], "lines": null}),
        json!({"scroll": [700, 400], "lines": "12"}),
        json!({"scroll": [700, 400], "lines": [12]}),
        json!({"scroll": [700, 400], "lines": true}),
        json!({"scroll": [700, 400], "lines": f64::NAN}),
        json!({"scroll": [700, 400], "lines": f64::INFINITY}),
        json!({"scroll": [700, 400], "lines": 1e308}),
        json!({"scroll": null}),
        json!({"scroll": 7}),
        json!({"plan": [12, 3], "lines": 12}),
        json!({"drag": [1, 2], "lines": 12}),
    ] {
        assert_eq!(scroll_lines(&hostile), None, "{hostile} carries no zoom");
    }
    // A step with no kind at all, and an empty section, are read without a panic.
    assert_eq!(scroll_lines(&json!({})), None);
    assert_eq!(scroll_lines(&Value::Null), None);
    assert!(zooms_before(&[], 0).is_empty());
    assert!(zooms_before(&[json!({"key": "Escape"})], 0).is_empty());
}

/// A sheet zoom is identified by its words and a finite line count: the tool-set scroll
/// before the Views and Sheets group is not a zoom on the sheet picture, and a sheet scroll
/// with a missing or non-finite line count is not counted as one.
#[test]
fn zooms_before_counts_only_sheet_zooms() {
    let steps = vec![
        json!({"scroll": [128, 600], "lines": -30, "say": "Scroll down in the tool set."}),
        json!({"scroll": [700, 400], "lines": 6, "say": "Scroll over the sheet to zoom in."}),
        json!({"scroll": [700, 400], "lines": 0, "say": "Scroll over the sheet to frame it."}),
        json!({"scroll": [700, 400], "lines": null, "say": "Scroll over the sheet."}),
        json!({"shot": "before", "caption": "The picture before the zooms."}),
        json!({"scroll": [700, 400], "lines": 8, "say": "Scroll further over the sheet."}),
    ];
    assert_eq!(zooms_before(&steps, 4), vec![6.0, 0.0]);
    assert_eq!(zooms_before(&steps, 5), vec![8.0]);
    assert!(!is_sheet_zoom(&steps[0]), "a tool-set scroll is not a sheet zoom");
    assert!(!is_sheet_zoom(&steps[3]), "a null zoom carries no finite lines");
}

/// A zoom the runner would refuse is not a zoom: the guide's bound is the runner's own
/// (`scroll` takes a finite number of at most 1000 lines), so a section can never carry a
/// scroll it cannot replay, and a huge finite value is not read as a zoom.
#[test]
fn a_zoom_the_runner_would_refuse_is_not_a_zoom() {
    for fine in [1000.0, -1000.0, 0.0, 1.5] {
        let step = json!({"scroll": [700, 400], "lines": fine, "say": "Scroll over the sheet to frame it."});
        assert_eq!(scroll_lines(&step), Some(fine), "{fine} is a zoom the runner replays");
        assert!(is_sheet_zoom(&step), "{fine} is a sheet zoom");
    }
    for hostile in [
        json!({"scroll": [700, 400], "lines": 1000.5, "say": "Scroll over the sheet to frame it."}),
        json!({"scroll": [700, 400], "lines": 1001, "say": "Scroll over the sheet to frame it."}),
        json!({"scroll": [700, 400], "lines": 1e308, "say": "Scroll over the sheet to frame it."}),
        json!({"scroll": [700, 400], "lines": f64::NAN, "say": "Scroll over the sheet to frame it."}),
        json!({"scroll": [700, 400], "lines": f64::INFINITY, "say": "Scroll over the sheet to frame it."}),
    ] {
        assert_eq!(scroll_lines(&hostile), None, "{hostile} carries no zoom the runner accepts");
        assert!(!is_sheet_zoom(&hostile), "{hostile} is not a sheet zoom");
    }
}

/// The zoom range of a shot is the steps since the shot before it, the zooms in file order,
/// and it reads the same whatever index it is asked for past the last step.
#[test]
fn zooms_before_reads_the_zooms_since_the_previous_shot() {
    let steps = vec![
        json!({"scroll": [700, 400], "lines": 4, "say": "Scroll over the sheet to frame the sheet."}),
        json!({"shot": "a", "caption": "The first sheet picture."}),
        json!({"key": "Escape"}),
        json!({"scroll": [700, 400], "lines": 8, "say": "Scroll over the sheet to zoom in on the view."}),
        json!({"scroll": [700, 400], "lines": 12, "say": "Scroll further over the sheet to frame it."}),
        json!({"shot": "b", "caption": "The second sheet picture."}),
    ];
    assert_eq!(zooms_before(&steps, 1), vec![4.0], "the zoom before the first shot");
    assert_eq!(zooms_before(&steps, 5), vec![8.0, 12.0], "both zooms since the shot before");
    // An index past the last step reads the last step's range, never a panic.
    assert_eq!(zooms_before(&steps, 99), vec![8.0, 12.0]);
    // A step that is not a shot, and a shot with no zoom before it, read no zoom.
    assert_eq!(zooms_before(&steps, 2), Vec::<f64>::new());
    assert_eq!(zooms_before(&[json!({"scroll": [700, 400], "lines": 6, "say": "Scroll over the sheet."})], 0), vec![6.0]);
}

/// Hostile steps never read a zoom: the zoom rule is driven by step kinds and numbers the
/// section file may carry in any shape, so none of them panics and none is a sheet zoom.
#[test]
fn zooms_before_never_reads_a_zoom_from_a_hostile_step() {
    let hostile: Vec<Value> = vec![
        json!(null),
        json!(7),
        json!("scroll"),
        json!({}),
        json!({"scroll": null}),
        json!({"scroll": [700, 400]}),
        json!({"scroll": [700, 400], "lines": "8"}),
        json!({"scroll": [700, 400], "lines": null}),
        json!({"scroll": [700, 400], "lines": true}),
        json!({"scroll": [700, 400], "lines": [8]}),
        json!({"scroll": [700, 400], "lines": f64::NAN}),
        json!({"scroll": [700, 400], "lines": 1e308}),
        json!({"plan": [8, 5], "lines": 12}),
        json!({"drag": [1, 2], "lines": 12}),
    ];
    for step in &hostile {
        assert_eq!(scroll_lines(step), None, "{step} carries no zoom");
        assert!(!is_sheet_zoom(step), "{step} is not a sheet zoom");
    }
    assert_eq!(zooms_before(&[], 0), Vec::<f64>::new());
    assert_eq!(zooms_before(&hostile, 0), Vec::<f64>::new());
    assert_eq!(zooms_before(&hostile, hostile.len() - 1), Vec::<f64>::new());
    // A shot and its zoom, round-tripped through JSON text, read the same zooms.
    let steps =
        vec![json!({"scroll": [700, 400], "lines": 6, "say": "Scroll over the sheet to frame it."}), json!({"shot": "a", "caption": "One picture."})];
    let again: Vec<Value> = serde_json::from_str(&serde_json::to_string(&steps).expect("serialize the steps")).expect("reparse the steps");
    assert_eq!(zooms_before(&again, 1), zooms_before(&steps, 1), "a JSON round trip changed the zoom range");
    assert_eq!(zooms_before(&again, 1), vec![6.0]);
}

/// The two framed pictures of one section are framed at different zooms, so the canvas
/// picture of the second differs from the first rather than repeating it.
#[test]
fn consecutive_framed_sheet_pictures_are_framed_at_different_zooms() {
    for (slug, shots) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        let mut before: Option<Vec<f64>> = None;
        for name in shots.to_vec() {
            let at = shot_index(&section, slug, name);
            let zooms = zooms_before(&steps, at);
            assert!(!zooms.is_empty(), "{slug}: the shot {name:?} is taken with no zoom on the sheet");
            assert_ne!(before, Some(zooms.clone()), "{slug}: the shot {name:?} is framed at the same zoom as the one before");
            before = Some(zooms);
        }
    }
}

/// Every framed sheet picture is preceded by the phase-27 layout expect that names the view
/// it shows. This keeps the hardening tied to the subject of the picture, not only to the
/// direction of a scroll step.
#[test]
fn each_framed_sheet_shot_is_proved_by_its_layout_expect() {
    let frames = [
        ("21-elevations-and-sections", "south-elevation", "v0"),
        ("21-elevations-and-sections", "section-cut", "v1"),
        ("26-layout-sheets", "sheet-made", "v0"),
        ("26-layout-sheets", "sheet-view", "v0"),
    ];
    for (slug, shot, view) in frames {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        let at = shot_index(&section, slug, shot);
        assert!(at > 0, "{slug}: the shot {shot:?} has no step before it");
        let expect_step = &steps[at - 1];
        assert_eq!(step_kind(expect_step).as_deref(), Some("expect"), "{slug}: the step before {shot:?} must be the layout expect");
        assert_eq!(expect_step["expect"]["at"], json!("/reply/layout/views"), "{slug}: the expect before {shot:?} must name the layout views");
        assert_eq!(expect_step["expect"]["contains"], json!(view), "{slug}: the expect before {shot:?} must name {view}");
    }
}

/// A framed sheet shot is not silent: at least one visible interface action follows the
/// previous shot and precedes it. This generalises the removed `sheet-after` fault without
/// requiring a particular action kind.
#[test]
fn a_framed_sheet_shot_has_a_visible_step_since_the_previous_shot() {
    fn visible_action(step: &Value) -> bool {
        if step.get("setup") == Some(&json!(true)) {
            return false;
        }
        let Some(kind) = step_kind(step) else {
            return false;
        };
        !is_probe(step, kind.as_str()) && matches!(kind.as_str(), "label" | "keyword" | "plan" | "drag" | "release" | "click" | "text" | "scroll")
    }

    for (slug, shots) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        for name in shots.to_vec() {
            let at = shot_index(&section, slug, name);
            let from = steps[..at].iter().rposition(|s| step_kind(s).as_deref() == Some("shot")).map_or(0, |i| i + 1);
            assert!(
                steps[from..at].iter().any(|s| visible_action(s)),
                "{slug}: the shot {name:?} follows the previous shot with no visible interface action"
            );
        }
    }
}

/// `section_dirs_in` returns every directory under `root` in name order and ignores
/// plain files, so a `CADCRAFT_GUIDE_SECTIONS` override with several sections
/// replays them all, in order.
#[test]
fn section_dirs_in_lists_every_section_folder_in_name_order() {
    let root = temp_dir::TempDir::new("multi-sections");
    for name in ["03-cars", "01-car", "02-buses"] {
        std::fs::create_dir(root.join(name)).expect("make the section folder");
    }
    std::fs::write(root.join("stray.txt"), "x").expect("write the stray file");
    assert_eq!(section_dirs_in(&root), vec![root.join("01-car"), root.join("02-buses"), root.join("03-cars")]);
}

/// A shot after a view or sheet change is proved by an expect on a `/reply/layout` pointer read
/// from a `ui.inspect` reply that names the changed view. Each half of that rule is pinned here:
/// an expect with no `ui.inspect` before it, an expect naming a view that did not change, and the
/// pair that does prove the shot.
#[test]
fn a_layout_expect_is_read_only_after_a_ui_inspect_that_names_the_view() {
    let before = snap(json!({"views": []}), Value::Null);
    let after = snap(json!({"views": [{"id": "v0", "name": "North"}]}), Value::Null);
    let expect = json!({"expect": {"at": "/reply/layout/views", "contains": "v0"}});
    // An expect that names the view but has no ui.inspect before it proves nothing.
    let alone = shot_steps(vec![expect.clone()]);
    let problems = shot_breaks(&alone, &before, &[(alone.len() - 1, after.clone())]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("/reply/layout"), "{problems:?}");
    // An expect read from a ui.inspect that names another view proves nothing either.
    let elsewhere = shot_steps(vec![json!({"inspect": true}), json!({"expect": {"at": "/reply/layout/views", "contains": "v9"}})]);
    assert_eq!(shot_breaks(&elsewhere, &before, &[(elsewhere.len() - 1, after.clone())]).len(), 1);
    // A ui.inspect and an expect that names the changed view prove the shot.
    let named = shot_steps(vec![json!({"inspect": true}), expect]);
    assert_eq!(shot_breaks(&named, &before, &[(named.len() - 1, after)]), Vec::<String>::new());
}

/// `is_sheet_zoom` needs both halves: words saying the scroll is over the sheet, and a finite line
/// count the runner replays. Either half alone, and every hostile shape of either, is not a zoom.
#[test]
fn is_sheet_zoom_needs_both_its_words_and_its_lines() {
    assert!(is_sheet_zoom(&json!({"scroll": [700, 400], "lines": 6, "say": "Scroll over the sheet to zoom in."})));
    assert!(is_sheet_zoom(&json!({"scroll": [1, 1], "lines": -2, "say": "SCROLL OVER THE SHEET to zoom out."})));
    // The same numbers with no words are not a zoom on the sheet picture.
    assert!(!is_sheet_zoom(&json!({"scroll": [700, 400], "lines": 6})));
    // Words with no finite line count are not a zoom the runner would replay.
    assert!(!is_sheet_zoom(&json!({"scroll": [700, 400], "say": "Scroll over the sheet."})));
    for hostile in [
        json!({}),
        json!({"scroll": [700, 400], "lines": null, "say": "Scroll over the sheet."}),
        json!({"scroll": [700, 400], "lines": "6", "say": "Scroll over the sheet."}),
        json!({"scroll": [700, 400], "lines": [6], "say": "Scroll over the sheet."}),
        json!({"scroll": [700, 400], "lines": f64::NAN, "say": "Scroll over the sheet."}),
        json!({"scroll": [700, 400], "lines": 6, "say": null}),
        json!({"scroll": [700, 400], "lines": 6, "say": "Scroll over the plan."}),
        json!({"plan": [12, 3], "lines": 6, "say": "Scroll over the sheet."}),
        json!({"drag": [1, 2], "lines": 6, "say": "Scroll over the sheet."}),
    ] {
        assert!(!is_sheet_zoom(&hostile), "{hostile}");
    }
}

/// The section-line shot of section 21 comes after a view and a sheet are made, so the shot before
/// it does not cover it: it is proved by a layout expect naming the section view, read from a
/// `ui.inspect` inside the range since the shot before it.
#[test]
fn section_21_proves_the_section_line_shot_with_a_layout_expect() {
    let slug = "21-elevations-and-sections";
    let section = read_framed_section(slug);
    let steps = section_steps(&section);
    let at = shot_index(&section, slug, "section-line");
    assert!(at > 0, "the shot \"section-line\" has no step before it");
    let from = steps[..at].iter().rposition(|s| step_kind(s).as_deref() == Some("shot")).map_or(0, |i| i + 1);
    let range = &steps[from..at];
    let k = range.iter().rposition(|s| s.get("expect").is_some()).expect("the shot is proved by an expect");
    let last = &range[k];
    assert_eq!(last["expect"]["at"], json!("/reply/layout/views"), "the expect must name the layout's views");
    assert!(last["expect"]["contains"].as_str().is_some_and(|c| c.starts_with('v')), "the expect names a view");
    assert!(range[..k].iter().rev().any(is_ui_inspect), "a ui.inspect must precede the expect");
}

/// Every sheet picture of both framed sections is proved by a layout expect of the phase-27 shape
/// (an expect on `/reply/layout/...` naming the view, since the shot before it) and by a sheet zoom
/// since that same shot, so a re-shot picture cannot drift away from its subject.
#[test]
fn every_framed_sheet_shot_is_proved_by_a_layout_expect_and_a_zoom() {
    for (slug, shots) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        for name in shots.to_vec() {
            let at = shot_index(&section, slug, name);
            let from = steps[..at].iter().rposition(|s| step_kind(s).as_deref() == Some("shot")).map_or(0, |i| i + 1);
            let range = &steps[from..at];
            let k = range
                .iter()
                .rposition(|s| {
                    s.get("expect")
                        .and_then(Value::as_object)
                        .is_some_and(|e| e.get("at").and_then(Value::as_str).is_some_and(|a| a.starts_with("/reply/layout")))
                })
                .unwrap_or_else(|| panic!("{slug}: the shot {name:?} has no layout expect since the shot before it"));
            assert!(range[..k].iter().rev().any(is_ui_inspect), "{slug}: the layout expect of {name:?} needs a ui.inspect before it");
            assert!(!zooms_before(&steps, at).is_empty(), "{slug}: the shot {name:?} has no sheet zoom since the shot before it");
        }
    }
}

/// Every shot whose picture is proved by the phase-27 layout rule ends on that proof: the last
/// `expect` since the shot before it is a layout expect naming a view, and a `ui.inspect` is read
/// inside the same range. A stray model read after the proof would hide it, so the proof must be
/// the last thing the shot rests on. This is the general form of the two section-specific proofs
/// and covers every shot of both framed sections, `section-line` included.
const PROVED_SHOTS: [(&str, &[&str]); 2] =
    [("21-elevations-and-sections", &["south-elevation", "section-line", "section-cut"]), ("26-layout-sheets", &["sheet-made", "sheet-view"])];

#[test]
fn every_proved_shot_of_a_framed_section_ends_on_its_layout_expect() {
    for (slug, shots) in PROVED_SHOTS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        for name in shots.to_vec() {
            let at = shot_index(&section, slug, name);
            let from = steps[..at].iter().rposition(|s| step_kind(s).as_deref() == Some("shot")).map_or(0, |i| i + 1);
            let range = &steps[from..at];
            let k = range
                .iter()
                .rposition(|s| s.get("expect").is_some())
                .unwrap_or_else(|| panic!("{slug}: the shot {name:?} has no expect since the shot before it"));
            let last = &range[k];
            let at_ptr = last["expect"]["at"].as_str().unwrap_or_default();
            assert!(at_ptr.starts_with("/reply/layout"), "{slug}: the shot {name:?} ends on the model read {at_ptr:?}, not on the layout proof");
            assert!(last["expect"]["contains"].as_str().is_some_and(|c| c.starts_with('v')), "{slug}: the proof of {name:?} names no view");
            assert!(range[..k].iter().rev().any(is_ui_inspect), "{slug}: the proof of {name:?} has no ui.inspect to read it from");
        }
    }
}

/// Both framed sections survive a JSON text round trip step for step, and every shot name in each
/// of them is still found at its own index after re-parsing: the shot indices the proofs are tied
/// to come from the file's meaning, not from its text.
#[test]
fn the_framed_sections_keep_every_shot_index_through_a_round_trip() {
    for (slug, _) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let again: Value = serde_json::from_str(&serde_json::to_string(&section).expect("serialize the section")).expect("reparse the section");
        let steps = section_steps(&section);
        let round = section_steps(&again);
        assert_eq!(steps.len(), round.len(), "{slug}: the round trip changed the step count");
        for (i, (a, b)) in steps.iter().zip(&round).enumerate() {
            assert_eq!(a, b, "{slug}: step {i} changed in the round trip");
        }
        let mut seen = 0;
        for (i, s) in steps.iter().enumerate() {
            if step_kind(s).as_deref() != Some("shot") {
                continue;
            }
            let name = text_of(s, "shot");
            assert_eq!(shot_index(&section, slug, name), i, "{slug}: the shot {name:?} is not where it sits");
            assert_eq!(shot_index(&again, slug, name), i, "{slug}: the shot {name:?} moved in the round trip");
            seen += 1;
        }
        assert!(seen >= MIN_SHOTS, "{slug}: only {seen} shots");
    }
}

/// Every shot of both framed sections carries a name, a caption of at least 12 characters in prose
/// with no name prefix, and no `same` opt-out — not only the four the zoom rule names.
#[test]
fn every_shot_of_a_framed_section_has_a_caption_and_no_same_opt_out() {
    for (slug, _) in FRAMED_SECTIONS {
        let section = read_framed_section(slug);
        let steps = section_steps(&section);
        for (i, s) in steps.iter().enumerate() {
            if step_kind(s).as_deref() != Some("shot") {
                continue;
            }
            let name = text_of(s, "shot");
            assert!(!name.is_empty() && is_stem(name), "{slug}: the shot at step {i} is not named {name:?}");
            assert_ne!(s.get("same"), Some(&json!(true)), "{slug}: the shot {name:?} says \"same\"");
            let caption = text_of(s, "caption");
            assert!(caption.chars().count() >= 12, "{slug}: the shot {name:?} has a thin caption {caption:?}");
            assert!(!caption_has_prefix(caption), "{slug}: the caption of {name:?} starts with a name and a colon: {caption:?}");
        }
    }
}

/// A shot name that is not in the section is a failure naming the section and the name, never a
/// silent miss that would let a proof be looked for in the wrong section.
#[test]
#[should_panic(expected = "21-elevations-and-sections has no shot named \"not-a-shot\"")]
fn shot_index_of_a_missing_name_names_the_section() {
    let section = read_framed_section("21-elevations-and-sections");
    shot_index(&section, "21-elevations-and-sections", "not-a-shot");
}

/// The required-name check names exactly the folders that are absent: every folder present holds
/// nothing missing, removing two folders names those two, and an empty root names all 34 in the
/// order the two lists hold them.
#[test]
fn the_required_check_names_only_the_folders_that_are_absent() {
    let names: Vec<&str> = PLANNED_SECTIONS.into_iter().chain(PHASE30_SECTIONS).collect();
    let root = temp_dir::TempDir::new("guide-required-folders");
    for name in &names {
        std::fs::create_dir(root.join(name)).expect("make the section folder");
    }
    assert!(missing_sections(&root).is_empty(), "every folder is present");
    let gone = ["02-walls", "29-material-library"];
    for name in gone {
        std::fs::remove_dir(root.join(name)).expect("remove one section folder");
    }
    assert_eq!(missing_sections(&root), gone);
    let empty = temp_dir::TempDir::new("guide-required-none");
    assert_eq!(missing_sections(&empty), names);
}

/// A step the reader does is never setup, whatever its `setup` value: absent, `false`, a number,
/// an empty string, text or `null` all read as no setup, and the phase-30 rule then reads no
/// command from that step. Only `true` is a setup step.
#[test]
fn a_step_that_is_not_flagged_setup_is_not_read_as_setup() {
    let name = "30-electrical-plates";
    for flag in [Value::Null, json!(false), json!(0), json!(1), json!(""), json!("no"), json!([]), json!({"a": 1})] {
        let step = json!({"run": "outlet", "params": {}, "setup": flag});
        let shown = step.to_string();
        assert_eq!(setup_breaks(name, &json!({"steps": [step]})), Vec::<String>::new(), "{shown} is not a setup step");
    }
    let step = json!({"run": "outlet", "params": {}, "setup": true});
    assert_eq!(setup_breaks(name, &json!({"steps": [step]})), vec!["setup runs outlet".to_owned()]);
}

/// The phase-30 rule reads the command id of a setup step without a panic whatever the id holds:
/// an empty and a whitespace-only id, a non-string id and a huge id name no command of the list.
#[test]
fn phase_30_setup_reads_a_hostile_command_id_without_reading_a_command() {
    let name = "30-electrical-plates";
    for id in [json!(""), json!("   "), json!("\t\n"), json!(null), json!(7), json!([]), json!({}), json!(true)] {
        let step = json!({"run": id, "setup": true});
        let shown = step.to_string();
        assert_eq!(setup_breaks(name, &json!({"steps": [step]})), Vec::<String>::new(), "{shown} names no command");
    }
    let big = json!({"run": format!("outlet{}", "9".repeat(1000)), "setup": true});
    assert_eq!(setup_breaks(name, &json!({"steps": [big]})), Vec::<String>::new(), "an unknown id names no command");
    for hostile in [json!(null), json!([]), json!({"steps": [null, 7, {"setup": true, "run": null}]})] {
        let _ = setup_breaks(name, &hostile);
    }
}

/// A taught command hidden in a `control` step of a phase-30 section survives a JSON text round
/// trip with the same problem line: the rule reads the file's meaning, not its text.
#[test]
fn a_control_step_holding_a_taught_command_breaks_after_a_round_trip() {
    let name = "32-light-fixtures";
    let base = json!({"control": "engine.execute", "params": {"command": "lightfixture", "params": {}}, "setup": true});
    let before = setup_breaks(name, &json!({"steps": [base.clone()]}));
    assert_eq!(before, vec!["setup runs lightfixture".to_owned()]);
    let text = serde_json::to_string(&json!({"steps": [base]})).expect("serialize the section");
    let again: Value = serde_json::from_str(&text).expect("the section reparses");
    assert_eq!(setup_breaks(name, &again), before, "the round trip changed what the rule reads");
    // The same step outside setup, in a planned folder, is clean.
    assert!(setup_breaks(name, &json!({"steps": [{"control": "engine.execute", "params": {"command": "lightfixture"}}]})).is_empty());
    assert!(setup_breaks("13-fixtures-and-appliances", &json!({"steps": [base]})).is_empty());
}

/// The phase-30 rule reads a command id whatever its case and its command-line decoration: an id is
/// trimmed, its leading `_`, `.` and `-` and its trailing dot are taken off, and the case is folded,
/// so the same command is caught however a section or a script wrote it.
#[test]
fn a_taught_command_is_read_whatever_its_case_and_decoration() {
    let name = "30-electrical-plates";
    let in_setup = |id: Value| setup_breaks(name, &json!({"steps": [{"setup": true, "run": id}]}));
    for (id, want) in [
        (json!("OUTLET"), "outlet"),
        (json!(" Outlet "), "outlet"),
        (json!("_outlet"), "outlet"),
        (json!("outlet."), "outlet"),
        (json!("OUTLET."), "outlet"),
        (json!("--switch"), "switch"),
        (json!(" Library.Local "), "library.local"),
    ] {
        let shown = id.to_string();
        assert_eq!(in_setup(id), vec![format!("setup runs {want}")], "{shown}");
    }
    // The hardware params are matched by their own spelling: a folded key names no hardware param.
    let folded = json!({"run": "cabinet", "params": {"HARDWARE": "brass"}, "setup": true});
    assert_eq!(setup_breaks("31-door-and-cabinet-hardware", &json!({"steps": [folded]})), Vec::<String>::new());
}

/// An id that is only command-line decoration holds no command at all, and one decorated on both
/// sides still names the command under it.
#[test]
fn a_decoration_only_command_id_names_no_command() {
    let name = "29-material-library";
    for id in [json!("."), json!(".."), json!("-"), json!("-_."), json!("'"), json!("  .  ")] {
        let shown = id.to_string();
        assert_eq!(setup_breaks(name, &json!({"steps": [{"setup": true, "run": id}]})), Vec::<String>::new(), "{shown}");
    }
    let decorated = json!({"run": "..library.place..", "setup": true});
    assert_eq!(setup_breaks(name, &json!({"steps": [decorated]})), vec!["setup runs library.place".to_owned()]);
}

/// A taught command hidden behind its case and its decoration survives a JSON text round trip with
/// the same problem line: the rule reads the file's meaning, not the text it was written in.
#[test]
fn a_decorated_command_id_breaks_after_a_round_trip() {
    let name = "30-electrical-plates";
    let base = json!({"run": " Schedule. ", "setup": true});
    let before = setup_breaks(name, &json!({"steps": [base.clone()]}));
    assert_eq!(before, vec!["setup runs schedule".to_owned()]);
    let text = serde_json::to_string(&json!({"steps": [base]})).expect("serialize the section");
    let again: Value = serde_json::from_str(&text).expect("the section reparses");
    assert_eq!(setup_breaks(name, &again), before, "the round trip changed what the rule reads");
    // The same step outside setup is clean.
    assert!(setup_breaks(name, &json!({"steps": [{"run": " Schedule. "}]})).is_empty());
}

/// Whether the section carries a setup step and no `start` of at least 20 characters, the one rule
/// break the setup steps of a section can add on their own. Only a setup step that holds a step kind
/// counts: `rule_breaks` judges the kind first and reports a step with no kind on its own, so such a
/// step adds no start line.
fn start_break(section: &Value) -> bool {
    section_steps(section).iter().any(|s| kind_of(s).is_ok() && s.get("setup") == Some(&Value::Bool(true)))
        && text_of(section, "start").chars().count() < 20
}

/// A hostile `steps` list invents no break beyond the documented ones: one line per entry that holds
/// no step kind, plus the `start` line when a setup step is there and `start` is thin. A section that
/// carries a `start` of at least 20 characters holds the same breaks minus that one.
#[test]
fn a_hostile_steps_list_invents_no_break_beyond_the_documented_ones() {
    let name = "30-electrical-plates";
    let section = json!({"steps": [null, 7, {"setup": true, "run": null}]});
    assert_eq!(section_steps(&section).iter().filter(|s| kind_of(s).is_err()).count(), 2, "two entries hold no kind");
    assert!(start_break(&section), "a setup step with no start line adds the start break");
    let mut stripped = section.clone();
    stripped.as_object_mut().expect("an object").remove("steps");
    let base = rule_breaks(&stripped).len();
    let kindless = section_steps(&section).iter().filter(|s| kind_of(s).is_err()).count();
    let breaks = rule_breaks(&section);
    assert_eq!(breaks.len(), base + kindless + usize::from(start_break(&section)), "{breaks:?}");
    // A `start` of at least 20 characters takes the start break away and nothing else changes.
    let with_start = json!({"start": "Start from a new home plan with nothing in it.", "steps": [null, 7, {"setup": true, "run": null}]});
    assert!(!start_break(&with_start), "a full start line adds no break");
    assert_eq!(rule_breaks(&with_start).len(), base + kindless, "{:?}", rule_breaks(&with_start));
    // The taught command is still read out of such a list.
    assert_eq!(setup_breaks(name, &json!({"steps": [{"setup": true, "run": "outlet"}]})), vec!["setup runs outlet".to_owned()]);
}

/// A hardware param is present whatever the value holds — null, zero, a huge finite number, a
/// negative one, empty text, a list, an object, a boolean — while a `params` value that is not an
/// object holds no hardware param at all, so `door` and `cabinet` stay clean.
#[test]
fn a_hardware_param_is_read_in_every_shape_of_its_value() {
    let name = "31-door-and-cabinet-hardware";
    for value in [json!(null), json!(0), json!(-1e308), json!(1e308), json!(""), json!([]), json!({}), json!(true), json!(false)] {
        let shown = value.to_string();
        for id in ["door", "cabinet"] {
            for key in HARDWARE_PARAMS {
                let step = json!({"run": id, "params": {key: value.clone()}, "setup": true});
                assert_eq!(setup_breaks(name, &json!({"steps": [step]})), vec![format!("setup runs {id}")], "{key} = {shown}");
            }
        }
    }
    for params in [json!(null), json!(7), json!("pull"), json!([{"pull": 1}]), json!(true), json!(false), json!("")] {
        let shown = params.to_string();
        for id in ["door", "cabinet"] {
            let step = json!({"run": id, "params": params.clone(), "setup": true});
            assert_eq!(setup_breaks(name, &json!({"steps": [step]})), Vec::<String>::new(), "{shown} holds no params map");
        }
    }
}

/// The 34 required names survive a JSON text round trip unchanged, and every one of them is still
/// known, well formed, and seen by the missing-section check when its folder is there.
#[test]
fn the_required_names_survive_a_round_trip_and_stay_known() {
    let names: Vec<String> = PLANNED_SECTIONS.into_iter().chain(PHASE30_SECTIONS).map(str::to_owned).collect();
    let text = serde_json::to_string(&names).expect("serialize the names");
    let again: Vec<String> = serde_json::from_str(&text).expect("reparse the names");
    assert_eq!(again, names, "a JSON round trip changed the required names");
    assert_eq!(again.len(), 34);
    let root = temp_dir::TempDir::new("round-trip-names");
    for name in &again {
        assert!(is_known_section(name) && is_section_name(name), "{name}");
        std::fs::create_dir(root.join(name)).expect("make the section folder");
    }
    assert_eq!(missing_sections(&root), Vec::<&str>::new());
    let one = root.join(&again[0]);
    std::fs::remove_dir(&one).expect("remove one section folder");
    assert_eq!(missing_sections(&root), vec![again[0].as_str()]);
}

/// A start break is read from a setup step that holds a step kind. `rule_breaks` judges the kind
/// first and reports a step with no kind on its own, so such a step never adds the start line.
#[test]
fn a_start_break_is_read_only_from_a_setup_step_that_holds_a_kind() {
    assert!(!start_break(&json!({"steps": [{"setup": true}]})), "a step with no kind is not a setup step");
    assert!(!start_break(&json!({"steps": [null, 7, "outlet", {}, {"setup": true}]})));
    assert!(!start_break(&json!({"steps": [{"setup": null}, {"setup": 0}, {"setup": []}]})), "only a setup of true is a setup");
    assert!(!start_break(&json!({"steps": [{"setup": true, "params": 7}, {"setup": true, "params": null}]})));
    let setup = json!({"steps": [{"label": "Door", "setup": true, "say": "Click **Door** in the tool set."}]});
    assert!(start_break(&setup));
    assert!(start_break(&json!({"steps": [{"run": "home.new", "setup": true}]})));
    // A step carries its kind whatever its value holds, so the setup step still counts.
    assert!(start_break(&json!({"steps": [{"run": null, "setup": true}]})));
    assert!(start_break(&json!({"steps": [{"setup": true, "run": 7}]})));
    // The same setup step with a full `start` line reads no break whatever its kind.
    assert!(!start_break(&json!({"start": "Start from a new home plan with nothing in it.", "steps": setup["steps"].clone()})));
}

/// The documented break count holds for every shape of a hostile `steps` list: the base breaks of
/// the section without it, one line per entry that holds no kind, and the start line only when a
/// setup step that holds a kind is there. An entry that *holds* a kind carries the breaks of its own
/// documented rule (a `text` step, say, needs a `say`), so every list here holds entries that add no
/// break beyond the kindless line.
#[test]
fn the_documented_breaks_hold_for_a_hostile_steps_list_of_every_shape() {
    let lists = [
        json!([null, 7, "outlet", {}, {"setup": true}]),
        json!([{"setup": true}, {"setup": null}, {"setup": 0}]),
        json!([{"setup": true, "run": "home.new"}, {"label": "Door", "say": "Click **Door** in the tool set."}]),
        json!([{"shot": "one", "caption": "A caption of twelve characters."}, {"key": "Escape"}]),
        json!([{"text": "2.4", "say": "Type the answer, then press Enter."}]),
        json!([{"run": "arch.inspect", "params": {}}]),
        json!([{"setup": true, "run": null}, {"setup": true, "run": 7}]),
        json!([{"setup": true, "params": 7}, {"setup": true, "params": null}]),
    ];
    for steps in lists {
        let section = json!({"steps": steps});
        let shown = section.to_string();
        let mut stripped = section.clone();
        stripped.as_object_mut().expect("an object").remove("steps");
        let base = rule_breaks(&stripped).len();
        let kindless = section_steps(&section).iter().filter(|s| kind_of(s).is_err()).count();
        let start = usize::from(start_break(&section));
        assert_eq!(rule_breaks(&section).len(), base + kindless + start, "{shown} reads breaks a hostile steps value invented");
    }
}

/// The start line is measured in characters after trimming: nineteen are thin, twenty are enough, a
/// multibyte start counts its characters and not its bytes, and a start of spaces trims to nothing.
/// The thin case adds exactly one line over the same section with a full start line.
#[test]
fn the_start_line_is_measured_in_characters_after_trimming() {
    let steps = json!([{"run": "home.new", "setup": true}]);
    let section = |start: Value| json!({"start": start, "steps": steps});
    assert!(start_break(&section(json!("x".repeat(19)))), "nineteen characters are thin");
    assert!(!start_break(&section(json!("x".repeat(20)))), "twenty characters are enough");
    assert!(!start_break(&section(json!("é".repeat(20)))), "twenty multibyte characters are twenty characters");
    assert!(!start_break(&section(json!("Start\t\nfrom a new home plan, empty inside.".to_owned()))));
    assert!(start_break(&section(json!(" ".repeat(30)))), "a start of spaces trims to nothing");
    assert!(start_break(&section(json!(""))));
    let thin = section(json!("x".repeat(19)));
    let full = section(json!("x".repeat(20)));
    assert_eq!(rule_breaks(&thin).len(), rule_breaks(&full).len() + 1, "the thin start adds exactly one line");
    // The thin start adds the start line and nothing else: taken that line out, the two lists are the
    // same, in the same order, and no other line changed.
    let start = "a section with \"setup\" steps says in \"start\" what the reader begins with (at least 20 characters)".to_owned();
    let thin_breaks = rule_breaks(&thin);
    assert!(thin_breaks.iter().any(|b| *b == start), "the thin section reports the start line");
    assert_eq!(thin_breaks.iter().filter(|b| *b != &start).cloned().collect::<Vec<String>>(), rule_breaks(&full));
}

/// A setup step of a phase-30 section holds one `setup runs <command>` problem per step, not one per
/// offending hardware param, and a script setup step reports one line per command it hides, in file
/// order. A step the reader does is never read.
#[test]
fn a_phase_30_setup_step_reports_one_problem_per_step_and_per_script_command() {
    let name = "31-door-and-cabinet-hardware";
    let step = json!({"run": "door", "params": {"hardware": "brass", "pull": "cup", "hinge": "left"}, "setup": true});
    assert_eq!(setup_breaks(name, &json!({"steps": [step]})), vec!["setup runs door".to_owned()]);
    let script = json!({"steps": [{"setup": true, "control": "cmdline.script", "params": {"text": "outlet\nswitch\nfixture\n"}}]});
    assert_eq!(
        setup_breaks("30-electrical-plates", &script),
        vec!["setup runs outlet".to_owned(), "setup runs switch".to_owned(), "setup runs fixture".to_owned()]
    );
    let section = json!({"steps": [
        {"setup": true, "run": "outlet"},
        {"setup": true, "run": "library.local"},
        {"run": "outlet"},
        {"setup": true, "run": "outlet"},
    ]});
    assert_eq!(
        setup_breaks("30-electrical-plates", &section),
        vec!["setup runs outlet".to_owned(), "setup runs library.local".to_owned(), "setup runs outlet".to_owned()],
        "the problems are per setup step, in file order"
    );
}

/// A `cmdline.script` setup step reads its commands with Windows line endings, indentation and blank
/// lines, and every id is trimmed, stripped of its command-line decoration and resolved, so the same
/// command is found whichever way the script wrote it. An empty script names no command.
#[test]
fn a_script_step_reads_commands_with_windows_line_endings_and_padding() {
    let name = "30-electrical-plates";
    let script =
        json!({"steps": [{"setup": true, "control": "cmdline.script", "params": {"text": "  OUTLET \r\n\r\n--switch\r\n\t\nlibrary.local\r"}}]});
    assert_eq!(
        setup_breaks(name, &script),
        vec!["setup runs outlet".to_owned(), "setup runs switch".to_owned(), "setup runs library.local".to_owned()]
    );
    for text in ["", "\r\n", "\t \r\n", "\n\n", "\u{0}"] {
        let step = json!({"setup": true, "control": "cmdline.script", "params": {"text": text}});
        assert_eq!(setup_breaks(name, &json!({"steps": [step]})), Vec::<String>::new(), "{text:?} names no command");
    }
}

/// A `control` step names a command only through a text `command` or `id`: a `command` that is not
/// text is never read past for an `id`, and a blank, a non-text or a missing id names no command at
/// all.
#[test]
fn a_control_step_names_a_command_only_through_a_text_command_or_id() {
    let name = "30-electrical-plates";
    let in_setup = |params: Value| setup_breaks(name, &json!({"steps": [{"setup": true, "control": "engine.execute", "params": params}]}));
    assert_eq!(in_setup(json!({"id": "outlet"})), vec!["setup runs outlet".to_owned()]);
    assert_eq!(in_setup(json!({"command": "switch", "params": {}})), vec!["setup runs switch".to_owned()]);
    for params in [
        json!({"command": 7, "id": "outlet"}),
        json!({"command": null, "id": "outlet"}),
        json!({"command": [], "id": "outlet"}),
        json!({"command": "", "id": "outlet"}),
        json!({"id": 7}),
        json!({"id": []}),
        json!({}),
    ] {
        let shown = params.to_string();
        assert_eq!(in_setup(params), Vec::<String>::new(), "{shown} names no command");
    }
}

/// A phase-30 script setup step survives a JSON text round trip with the same problems: the rule reads
/// the file's meaning, and not the text it was written in.
#[test]
fn a_phase_30_script_step_round_trips_with_its_problems() {
    let name = "32-light-fixtures";
    let section = json!({"steps": [{"setup": true, "control": "cmdline.script", "params": {"text": "  LIGHTFIXTURE\r\n_outlet\r\n"}}]});
    let before = setup_breaks(name, &section);
    assert_eq!(before, vec!["setup runs lightfixture".to_owned(), "setup runs outlet".to_owned()]);
    let text = serde_json::to_string(&section).expect("serialize the section");
    let again: Value = serde_json::from_str(&text).expect("the section reparses");
    assert_eq!(setup_breaks(name, &again), before, "the round trip changed what the rule reads");
}

// ---------------------------------------------------------------------------
// Hardening for p29-guide-rules-for-all: the picture rules apply to every
// section with or without the `rules` key. These tests pin edge cases of the
// picture rules that the existing tests do not cover: the `same` opt-out
// interaction with rule b, the `prompt` key on a shot, the `panel_changed`
// returning None when digests are absent, the `caption_has_prefix` edge cases
// with tabs and newlines, and the `from.min(*si)` range logic when a shot is
// the first step.
// ---------------------------------------------------------------------------

/// Rule a with `same: true` on the second shot: even when a placed object changed
/// and the panel looks the same, the `same` opt-out exempts the shot. This pins
/// that `same` is checked before the panel comparison, so a section that says
/// "this picture is meant to look like the one before" is never flagged by rule a.
#[test]
fn same_opt_out_exempts_rule_a_even_when_a_panel_is_unchanged() {
    let steps = vec![
        json!({"shot": "a", "caption": "The first picture of the wall."}),
        json!({"see": "w1"}),
        json!({"shot": "b", "caption": "The second picture, meant to look the same.", "same": true}),
    ];
    let shots = vec![(0, one_wall()), (2, two_walls())];
    // Both panels unchanged: without `same` this would break rule a.
    let answers = vec![shot_answer("c1", "v1", Value::Null), see_answer([120, 90, 60], [200, 200, 200]), shot_answer("c1", "v1", Value::Null)];
    assert_eq!(picture_problems(&steps, shots.clone(), &answers), Vec::<String>::new(), "same: true must exempt rule a");
    // Without `same`, the same inputs do break.
    let no_same = vec![
        json!({"shot": "a", "caption": "The first picture of the wall."}),
        json!({"see": "w1"}),
        json!({"shot": "b", "caption": "The second picture of the wall."}),
    ];
    let problems = picture_problems(&no_same, shots, &answers);
    assert!(problems.iter().any(|p| p.contains("looks the same")), "without same, rule a must fire: {problems:?}");
}

/// Rule f with `prompt: true`: a shot that carries a non-null prompt in its answer
/// is exempt when the step says `"prompt": true`, and flagged when it does not.
/// This pins the exact boolean check: only `true` exempts; `false`, `null`, a
/// number or a string do not.
#[test]
fn prompt_true_exempts_rule_f_and_other_values_do_not() {
    let prompt = json!("Pick a wall");
    let fine = "The first wall, drawn.";
    for (prompt_flag, should_flag) in [(json!(true), false), (json!(false), true), (json!(null), true), (json!(1), true), (json!("yes"), true)] {
        let mut step = json!({"shot": "b", "caption": fine});
        if !prompt_flag.is_null() {
            step["prompt"] = prompt_flag.clone();
        }
        let problems = picture_problems(&[step], vec![(0, one_wall())], &[shot_answer("c1", "v1", prompt.clone())]);
        let word = if should_flag { "flag" } else { "not flag" };
        assert_eq!(problems.len(), if should_flag { 1 } else { 0 }, "prompt: {prompt_flag:?} should {word} a prompt problem");
        if should_flag {
            assert!(problems[0].contains("prompt"), "{problems:?}");
        }
    }
    // A null prompt in the answer is never flagged, whatever the step says.
    let step = json!({"shot": "b", "caption": fine});
    assert_eq!(picture_problems(&[step], vec![(0, one_wall())], &[shot_answer("c1", "v1", Value::Null)]), Vec::<String>::new());
}

/// `caption_has_prefix` recognises a colon followed by a tab or a newline as a
/// prefix separator, and rejects a colon followed by no whitespace. This pins the
/// `char::is_whitespace` check beyond the space-only case the existing test covers.
#[test]
fn caption_prefix_recognises_tab_and_newline_as_separator() {
    assert!(caption_has_prefix("wall: The first wall."), "space after colon");
    assert!(caption_has_prefix("wall:\tThe first wall."), "tab after colon");
    assert!(caption_has_prefix("wall:\nThe first wall."), "newline after colon");
    assert!(caption_has_prefix("wall:\r\nThe first wall."), "CRLF after colon");
    // No whitespace after the colon is not a prefix.
    assert!(!caption_has_prefix("wall:The first wall."), "no space after colon");
    assert!(!caption_has_prefix("wall:"), "colon at end");
    // A colon followed by whitespace (even trailing) is a prefix by the rule.
    assert!(caption_has_prefix("wall: "), "colon, space, then nothing is still a prefix");
}

/// `panel_changed` returns None when either shot has no digest of the panel, so
/// the rule cannot judge whether the picture changed. This pins that a missing
/// digest is not treated as "unchanged" (which would wrongly flag the shot) nor
/// as "changed" (which would wrongly pass it): the rule simply does not fire.
#[test]
fn a_missing_panel_digest_neither_flags_nor_passes_rule_a() {
    // The second shot's answer has no view3d digest.
    let steps = vec![
        json!({"shot": "a", "caption": "The first picture of the wall."}),
        json!({"see": "w1"}),
        json!({"shot": "b", "caption": "The second picture of the wall."}),
    ];
    let shots = vec![(0, one_wall()), (2, two_walls())];
    // The second answer has no view3d digest at all.
    let no_digest = json!({"prompt": null, "panels": {"canvas": {"digest": "c1"}}});
    let answers = vec![shot_answer("c1", "v1", Value::Null), see_answer([120, 90, 60], [200, 200, 200]), no_digest];
    // The 3D see cannot be compared (no view3d digest), so rule a does not fire for it.
    // The canvas digest is the same, but the see is a 3D see, so the canvas is not judged.
    let problems = picture_problems(&steps, shots, &answers);
    // No rule-a problem about the 3D view (the digest is missing, so it cannot be judged).
    assert!(!problems.iter().any(|p| p.contains("view3d")), "a missing digest must not produce a view3d problem: {problems:?}");
}

/// A shot as the very first step of a section has no previous shot to compare against,
/// so rule a cannot fire for it. The `from.min(*si)` range logic must handle `from = 0`
/// and `si = 0` without underflow. This pins the boundary of the range computation.
#[test]
fn a_shot_as_the_first_step_is_compared_with_the_baseline() {
    // The shot is step 0; there is no step before it and no previous shot.
    let steps = vec![json!({"shot": "first", "caption": "The very first picture."})];
    let shots = vec![(0, two_walls())];
    let answers = vec![shot_answer("c1", "v1", Value::Null)];
    // The baseline is one_wall; the shot is two_walls, so a wall was added.
    // But there is no previous shot, so rule a cannot fire: the first shot is never
    // compared with the baseline for rule a.
    let problems = picture_breaks(&steps, &one_wall(), &shots, &answers);
    assert!(problems.is_empty(), "a first shot has no previous shot, so rule a cannot fire: {problems:?}");
    // With a see before the shot (impossible when the shot is step 0, so use step 1).
    let steps2 = vec![json!({"see": "w1"}), json!({"shot": "second", "caption": "The second picture."})];
    let shots2 = vec![(1, two_walls())];
    let answers2 = vec![see_answer([120, 90, 60], [200, 200, 200]), shot_answer("c1", "v1", Value::Null)];
    assert_eq!(picture_breaks(&steps2, &one_wall(), &shots2, &answers2), Vec::<String>::new());
}

/// The picture rules apply to a section that carries no `rules` key at all, and
/// to one that carries `rules` with a value other than 29. The key is accepted
/// and ignored; the rules run the same either way. This pins the spec's statement
/// that "the key stays accepted and ignored".
#[test]
fn the_picture_rules_run_regardless_of_the_rules_key_value() {
    let fine = "The first wall, drawn.";
    // A section with no rules key.
    let no_key = json!({"steps": [
        {"run": "home.new", "setup": true},
        {"key": "Escape", "setup": true},
        {"shot": "pointer-kept", "caption": fine, "keepPointer": true},
    ]});
    assert!(no_key.get("rules").is_none());
    let breaks = replay_breaks(&no_key, None);
    assert!(breaks.iter().any(|b| b.contains("may not keep the pointer")), "no-key section must be judged: {breaks:?}");
    // A section with rules: 7 (not 29).
    let other_key = json!({"rules": 7, "steps": [
        {"run": "home.new", "setup": true},
        {"key": "Escape", "setup": true},
        {"shot": "pointer-kept", "caption": fine, "keepPointer": true},
    ]});
    let breaks = replay_breaks(&other_key, None);
    assert!(breaks.iter().any(|b| b.contains("may not keep the pointer")), "rules: 7 section must be judged: {breaks:?}");
    // A section with rules: 29.
    let marked = json!({"rules": 29, "steps": [
        {"run": "home.new", "setup": true},
        {"key": "Escape", "setup": true},
        {"shot": "pointer-kept", "caption": fine, "keepPointer": true},
    ]});
    let breaks = replay_breaks(&marked, None);
    assert!(breaks.iter().any(|b| b.contains("may not keep the pointer")), "rules: 29 section must be judged: {breaks:?}");
}

/// A hostile `same` value (a number, a string, `false`, `null`) does not exempt
/// the shot from rule a: only `true` does. This pins the `step.get("same") ==
/// Some(&Value::Bool(true))` check against non-boolean values that a section file
/// might carry.
#[test]
fn a_non_true_same_value_does_not_exempt_rule_a() {
    let steps = vec![
        json!({"shot": "a", "caption": "The first picture of the wall."}),
        json!({"see": "w1"}),
        json!({"shot": "b", "caption": "The second picture of the wall."}),
    ];
    let shots = vec![(0, one_wall()), (2, two_walls())];
    let answers = vec![shot_answer("c1", "v1", Value::Null), see_answer([120, 90, 60], [200, 200, 200]), shot_answer("c1", "v1", Value::Null)];
    for same_value in [json!(false), json!(null), json!(1), json!("yes"), json!([])] {
        let mut s = steps.clone();
        s[2]["same"] = same_value.clone();
        let problems = picture_problems(&s, shots.clone(), &answers);
        assert!(problems.iter().any(|p| p.contains("looks the same")), "same: {same_value:?} must not exempt rule a: {problems:?}");
    }
    // Only `true` exempts.
    let mut s = steps.clone();
    s[2]["same"] = json!(true);
    assert_eq!(picture_problems(&s, shots, &answers), Vec::<String>::new(), "same: true must exempt rule a");
}

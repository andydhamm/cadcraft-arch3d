//! The canvas's right-click menus, after AutoCAD's shortcut menus:
//!
//! - **No command running** ([`entries`], opened by holding the button: a quick right-click is
//!   Enter, which repeats the last command): Repeat the last command, Recent Commands, the
//!   Clipboard and Isolate; with a selection the editing commands, Draw Order, Group, the edit
//!   commands of the selected object type, Select Similar and Deselect All; then Undo/Redo,
//!   Pan/Zoom, Quick Select, Find, Properties and Options.
//! - **While a command runs** ([`command_entries`]): a quick right-click is Enter; holding the
//!   button for [`HOLD_SECS`] opens Enter, Cancel, Recent Input, the prompt's options, Snap
//!   Overrides and Pan/Zoom instead (AutoCAD's time-sensitive right-click; Options ▸ User
//!   Preferences ▸ Right-Click Customization sets how long, `rightClickDuration`). With that turned
//!   off (`timeSensitiveRightClick`), Command mode says what a right-click does
//!   (`rightClickCommand`: the menu, Enter, or the menu only when the prompt has options).
//!   With it off, `rightClickDefault` and `rightClickEdit` can make a right-click with no command
//!   running repeat the last command instead of opening the menu.
//! - **Shift/Ctrl+right-click** ([`snap_entries`]): the object snap menu. Its items type the point
//!   modifiers and snap overrides (`_from`, `_endp`, `_non`…) at the current point prompt.
//!
//! An item for a command appears only when that command is registered, so the menus pick up
//! commands as they land. Choosing an item ([`choose`]) starts its command like the menu bar, or
//! gives the running command the same input as typing it on the command line.

use cadcraft_doc::EntityKind;
use cadcraft_engine::snap::mode;
use cadcraft_engine::{Input, find_command};
use serde_json::json;

use crate::CadApp;
use crate::menus::{Entry, activate, entry_ui};

/// Clipboard ▸ (AutoCAD's order).
const CLIPBOARD: &[&str] = &["cutclip", "copyclip", "copybase", "pasteclip", "pasteblock", "pasteorig"];
/// Isolate ▸ (object isolation commands).
const ISOLATE: &[&str] = &["isolateobjects", "hideobjects", "unisolateobjects"];
/// With a selection: commands that act on it, and its label when it differs from the command's.
const EDIT: &[(&str, Option<&str>)] = &[("erase", None), ("move", None), ("copy", Some("Copy Selection")), ("scale", None), ("rotate", None)];
/// Draw Order ▸.
const DRAW_ORDER: &[&str] = &["draworder.front", "draworder.back", "draworder.above", "draworder.under"];
const GROUP: &[&str] = &["group", "ungroup"];
/// With a selection: selection tools.
const SELECT: &[&str] = &["addselected", "selectsimilar", "ai_deselect"];
const VIEW: &[&str] = &["u", "redo", "pan", "zoom"];
const TOOLS: &[&str] = &["qselect", "find"];
/// Last in the menu: Properties with a selection, Options always.
const SETTINGS: &[&str] = &["options"];

/// How many recent commands and inputs the menus list.
pub const RECENT: usize = 8;
/// How long the right button must be held while a command runs to open the command menu instead
/// of acting as Enter, by default (AutoCAD's time-sensitive right-click; 250 ms there by
/// default). OPTIONS `rightClickDuration` changes it.
pub const HOLD_SECS: f64 = 0.25;

/// Item ids that are not commands: keys, typed text and snap menu items.
pub const ENTER: &str = "key:enter";
pub const CANCEL: &str = "key:cancel";
/// Types the rest at the prompt (Recent Input, Pan/Zoom).
pub const TYPE: &str = "type:";
/// Gives the running command the keyword that follows.
pub const KEYWORD: &str = "keyword:";
/// An object snap menu item ([`choose_snap`]).
pub const SNAP: &str = "snap:";
/// Dimension Style ▸ item: the selected dimensions take the style that follows.
pub const DIM_STYLE: &str = "dimstyle:";
/// Precision ▸ item: the selected dimensions show this many decimal places (an override).
pub const DIM_PRECISION: &str = "dimprecision:";

fn item(app: &CadApp, id: &str, label: Option<&str>) -> Option<Entry> {
    let spec = find_command(id)?;
    Some(Entry::Item {
        label: label.unwrap_or(spec.label).to_string(),
        id: id.to_string(),
        shortcut: spec.shortcut.map(str::to_string),
        enabled: crate::clipboard::offered(&app.session, spec),
        checked: None,
    })
}

fn items(app: &CadApp, ids: &[&str]) -> Vec<Entry> {
    ids.iter().filter_map(|id| item(app, id, None)).collect()
}

/// A submenu, left out when none of its commands exist.
fn sub(label: &str, children: Vec<Entry>) -> Option<Entry> {
    (!children.is_empty()).then(|| Entry::Sub { label: label.into(), children })
}

/// Push a group unless it is empty.
fn push(groups: &mut Vec<Vec<Entry>>, group: Vec<Entry>) {
    if !group.is_empty() {
        groups.push(group);
    }
}

/// The id prefix of the arch object entries: `arch:<op>:<command prefix>:<arch id>`.
pub const ARCH: &str = "arch:";

type ArchKind = (fn(cadcraft_doc::Handle) -> bool, u64, &'static str, fn(cadcraft_doc::ArchId) -> String);

/// The arch object kinds by handle range: its test, range offset, command prefix and label.
fn arch_kinds() -> Vec<ArchKind> {
    use cadcraft_doc::arch as a;
    vec![
        (a::is_opening_handle, a::OPENING_HANDLE_OFFSET, "opening", a::opening_label),
        (a::is_room_handle, a::ROOM_HANDLE_OFFSET, "room", a::room_label),
        (a::is_roof_handle, a::ROOF_HANDLE_OFFSET, "roof", a::roof_label),
        (a::is_stair_handle, a::STAIR_HANDLE_OFFSET, "stair", a::stair_label),
        (a::is_railing_handle, a::RAILING_HANDLE_OFFSET, "railing", a::railing_label),
        (a::is_plant_handle, a::PLANT_HANDLE_OFFSET, "plant", a::plant_label),
        (a::is_light_handle, a::LIGHT_HANDLE_OFFSET, "lightfixture", a::light_label),
        (a::is_cabinet_handle, a::CABINET_HANDLE_OFFSET, "cabinet", a::cabinet_label),
        (a::is_fixture_handle, a::FIXTURE_HANDLE_OFFSET, "fixture", a::fixture_label),
        (a::is_furnishing_handle, a::FURNISHING_HANDLE_OFFSET, "furnishing", a::furnishing_label),
        (a::is_electrical_handle, a::ELECTRICAL_HANDLE_OFFSET, "electrical", a::electrical_label),
        (a::is_connection_handle, a::CONNECTION_HANDLE_OFFSET, "connection", a::connection_label),
        (a::is_tray_handle, a::TRAY_HANDLE_OFFSET, "tray", a::tray_label),
        (a::is_soffit_handle, a::SOFFIT_HANDLE_OFFSET, "soffit", a::soffit_label),
        (a::is_foundation_handle, a::FOUNDATION_HANDLE_OFFSET, "foundation", a::foundation_label),
        (a::is_post_handle, a::POST_HANDLE_OFFSET, "post", a::post_label),
        (a::is_beam_handle, a::BEAM_HANDLE_OFFSET, "beam", a::beam_label),
        (a::is_countertop_handle, a::COUNTERTOP_HANDLE_OFFSET, "countertop", a::countertop_label),
        (a::is_backsplash_handle, a::BACKSPLASH_HANDLE_OFFSET, "backsplash", a::backsplash_label),
        (a::is_molding_line_handle, a::MOLDING_LINE_HANDLE_OFFSET, "moldingline", a::molding_line_label),
    ]
}

/// The command prefix and arch id (`cb0`, `f1`..) of the arch object behind proxy handle `h`.
fn arch_object(h: cadcraft_doc::Handle) -> Option<(&'static str, String)> {
    use cadcraft_doc::arch as a;
    let id_of = |offset: u64| {
        let id = h.0.checked_sub(a::ARCH_HANDLE_BASE)?.checked_sub(offset)?;
        u32::try_from(id).ok().map(cadcraft_doc::ArchId)
    };
    for (is, offset, prefix, label) in arch_kinds() {
        if is(h) {
            return id_of(offset).map(|id| (prefix, label(id)));
        }
    }
    let wall = h.0.checked_sub(a::ARCH_HANDLE_BASE).filter(|n| *n < a::OPENING_HANDLE_OFFSET)?;
    Some(("wall", a::wall_label(cadcraft_doc::ArchId(u32::try_from(wall).ok()?))))
}

/// The one selected arch object as (command prefix, arch id); `None` for no selection, several
/// objects or a drawing entity.
fn selected_arch(app: &CadApp) -> Option<(&'static str, String)> {
    match app.session.selection().as_slice() {
        [h] => arch_object(*h),
        _ => None,
    }
}

/// The entries leading the menu of a selected arch object: Edit, Set as Default, Replace from
/// Library and Delete, then Move and Rotate for a furnishing. A kind that does not support one
/// leaves it out.
pub fn arch_entries(app: &CadApp) -> Vec<Entry> {
    let Some((prefix, label)) = selected_arch(app) else { return Vec::new() };
    let item = |text: &str, op: &str| Entry::Item {
        label: text.into(),
        id: format!("{ARCH}{op}:{prefix}:{label}"),
        shortcut: None,
        enabled: true,
        checked: None,
    };
    let mut out = Vec::new();
    if find_command(&format!("{prefix}.edit")).is_some() {
        out.push(item("Edit", "edit"));
    }
    if prefix == "wall" && find_command("wall.gable").is_some() {
        let gable = app
            .session
            .doc()
            .ok()
            .and_then(|d| d.arch.walls.iter().find(|w| cadcraft_doc::arch::wall_label(w.id) == label))
            .is_some_and(|w| matches!(w.roof_directive, cadcraft_doc::arch::RoofDirective::Gable));
        out.push(Entry::Item {
            label: crate::i18n::t("Gable End").to_string(),
            id: format!("{ARCH}gable:{prefix}:{label}"),
            shortcut: None,
            enabled: true,
            checked: Some(gable),
        });
    }
    if prefix == "opening"
        && app.session.doc().is_ok_and(|d| {
            d.arch.openings.iter().any(|o| {
                cadcraft_doc::arch::opening_label(o.id) == label
                    && matches!(o.kind, cadcraft_doc::arch::OpeningKind::Door)
                    && o.door_type().is_some_and(|d| d.operation == cadcraft_doc::arch::opening_type::DoorOperation::Swing)
            })
        })
    {
        let hardware = [
            ("No Hardware", "none"),
            ("Passage knob set", "hardware:door-passage-knob"),
            ("Privacy knob set", "hardware:door-privacy-knob"),
            ("Entry knob set", "hardware:door-entry-knob"),
            ("Passage lever set", "hardware:door-passage-lever"),
            ("Privacy lever set", "hardware:door-privacy-lever"),
            ("Entry lever set", "hardware:door-entry-lever"),
            ("Handleset", "hardware:door-entry-handleset"),
            ("Deadbolt", "hardware:door-deadbolt"),
        ];
        let children = hardware
            .into_iter()
            .map(|(text, set)| Entry::Item {
                label: text.into(),
                id: format!("{ARCH}hardware:{prefix}:{label}:{set}"),
                shortcut: None,
                enabled: true,
                checked: None,
            })
            .collect();
        out.push(Entry::Sub { label: "Hardware".into(), children });
    }
    let defaults = match prefix {
        "cabinet" | "furnishing" => true,
        "opening" => app.session.doc().is_ok_and(|d| {
            d.arch.openings.iter().any(|o| {
                cadcraft_doc::arch::opening_label(o.id) == label
                    && matches!(o.kind, cadcraft_doc::arch::OpeningKind::Door | cadcraft_doc::arch::OpeningKind::Window)
            })
        }),
        _ => false,
    };
    if defaults && find_command("arch.default").is_some() {
        out.push(item("Set as Default", "default"));
    }
    if prefix == "furnishing" && find_command("library.place").is_some() {
        out.push(item("Replace from Library", "replace"));
    }
    if find_command(&format!("{prefix}.delete")).is_some() {
        out.push(item("Delete", "delete"));
    }
    if prefix == "furnishing" {
        // Move and Rotate start the interactive tools, acting on the selection. A tool that is
        // not registered leaves no entry behind: an entry is never shown disabled.
        for (label, command) in [("Move", "move"), ("Rotate", "rotate")] {
            if find_command(command).is_some() {
                out.push(item(label, command));
            }
        }
    }
    out
}

/// Run a chosen arch object entry (`arch:<op>:<prefix>:<id>`, without the `arch:`).
fn choose_arch(app: &mut CadApp, rest: &str) {
    let mut parts = rest.splitn(4, ':');
    let (Some(op), Some(prefix), Some(label), tail) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return };
    let params = json!({ "id": label });
    match op {
        // The interactive tools, as the palette starts them: they act on the selection.
        "move" | "rotate" => app.start(op),
        "edit" => {
            // Properties shows the selected object; the kind's command takes the fields it is given.
            let _ = app.run("ui.dock", json!({"operation": "open", "panel": "properties"}));
            let _ = app.run(&format!("{prefix}.edit"), params);
        }
        "gable" => {
            if let Some(wall) = app.session.doc().ok().and_then(|d| d.arch.walls.iter().find(|w| cadcraft_doc::arch::wall_label(w.id) == label)) {
                let gable = !matches!(wall.roof_directive, cadcraft_doc::arch::RoofDirective::Gable);
                if let Err(e) = app.run("wall.gable", json!({ "wall": label, "gable": gable })) {
                    app.session.echo(e);
                }
            }
        }
        "default" => {
            if let Err(e) = app.run("arch.default", params) {
                app.session.echo(e);
            }
        }
        "hardware" => {
            let set = tail.unwrap_or("none");
            use serde_json::Value;
            let hardware = if set == "none" { Value::Null } else { Value::String(set.to_string()) };
            if let Err(e) = app.run("opening.edit", json!({ "id": label, "hardware": hardware })) {
                app.session.echo(e);
            }
        }
        "replace" => crate::pane3d::begin_replace(app, label),
        "delete" => match app.run(&format!("{prefix}.delete"), params) {
            Ok(_) => app.session.set_selection(Vec::new()),
            Err(e) => app.session.echo(e),
        },
        _ => {}
    }
}

/// The idle menu's groups of entries (separated by lines). A selected arch object's own entries
/// come first.
pub fn entries(app: &CadApp) -> Vec<Vec<Entry>> {
    let mut groups = Vec::new();
    push(&mut groups, arch_entries(app));
    let mut first = Vec::new();
    if let Some(last) = app.session.last_command.as_deref().and_then(find_command) {
        let label = crate::tf!("Repeat {command}", command = last.id.to_ascii_uppercase());
        first.push(Entry::Item {
            label,
            id: last.id.to_string(),
            shortcut: None,
            enabled: crate::clipboard::offered(&app.session, last),
            checked: None,
        });
    }
    let recent: Vec<Entry> = app
        .session
        .recent_commands(RECENT)
        .iter()
        .filter_map(|id| find_command(id))
        .map(|c| Entry::Item {
            label: c.id.to_ascii_uppercase(),
            id: c.id.to_string(),
            shortcut: None,
            enabled: crate::clipboard::offered(&app.session, c),
            checked: None,
        })
        .collect();
    first.extend(sub("Recent Commands", recent));
    push(&mut groups, first);
    // In the Block Editor: save the block or go back to the drawing.
    if app.session.state().is_ok_and(|st| st.block_edit.is_some()) {
        push(&mut groups, items(app, &["bsave", "bsaveas", "bclose"]));
    }
    let mut clip: Vec<Entry> = sub("Clipboard", items(app, CLIPBOARD)).into_iter().collect();
    clip.extend(sub("Isolate", items(app, ISOLATE)));
    push(&mut groups, clip);
    let selected = !app.session.selection().is_empty();
    if selected {
        let mut edit: Vec<Entry> = EDIT.iter().filter_map(|(id, label)| item(app, id, *label)).collect();
        edit.extend(sub("Draw Order", items(app, DRAW_ORDER)));
        edit.extend(items(app, GROUP));
        push(&mut groups, edit);
        push(&mut groups, object_entries(app));
        push(&mut groups, items(app, SELECT));
    }
    push(&mut groups, items(app, VIEW));
    push(&mut groups, items(app, TOOLS));
    let mut last = if selected { items(app, &["properties"]) } else { Vec::new() };
    last.extend(items(app, SETTINGS));
    push(&mut groups, last);
    groups
}

/// The edit commands of the selected objects' type (when they are all of one type), with their
/// labels: Edit Text for text, Block Editor and Edit Attributes for block references, Hatch Edit
/// and Generate Boundary for hatches, Polyline Edit, Spline Edit…
fn object_commands(app: &CadApp) -> Vec<(&'static str, Option<&'static str>)> {
    let Ok(d) = app.session.doc() else { return Vec::new() };
    let sel = app.session.selection();
    let ents: Vec<_> = sel.iter().filter_map(|h| d.entity(*h)).collect();
    let Some(first) = ents.first() else { return Vec::new() };
    let ty = first.kind.type_name();
    if ents.iter().any(|e| e.kind.type_name() != ty) {
        return Vec::new();
    }
    match &first.kind {
        EntityKind::Text(_) | EntityKind::MText(_) | EntityKind::AttDef(_) => vec![("textedit", None)],
        EntityKind::Insert(_) => {
            let mut v = vec![("bedit", None), ("refedit", None)];
            if ents.iter().any(|e| matches!(&e.kind, EntityKind::Insert(i) if i.attribs.iter().any(|a| !a.constant))) {
                v.push(("attedit", Some("Edit Attributes...")));
            }
            // A single selected associative array: ARRAYEDIT opens the live window on it.
            if ents.len() == 1 && d.array_params(first).is_some() {
                v.push(("arrayedit", None));
            }
            v
        }
        EntityKind::Hatch(_) => vec![("hatchedit", None), ("hatchgenerateboundary", None)],
        EntityKind::LwPolyline(_) | EntityKind::Polyline3d(_) => vec![("pedit", Some("Polyline Edit"))],
        EntityKind::Spline(_) => vec![("splinedit", Some("Spline Edit"))],
        EntityKind::Dimension(_) => vec![("dimtedit", None)],
        EntityKind::MLeader(_) => vec![("mleaderedit", None)],
        EntityKind::Viewport(_) => vec![("vpclip", None)],
        EntityKind::Image(_) => vec![("imageclip", None)],
        _ => Vec::new(),
    }
}

/// [`object_commands`] that are registered, as menu items, then the dimension shortcut menu's
/// items when the selection is dimensions. The Edit Text entry of a single selected text, mtext or
/// attribute definition opens the Edit Text window instead of the TEXTEDIT command line; the
/// double-click keeps its in-place editing (#842), and several selected texts still take the
/// command line.
pub fn object_entries(app: &CadApp) -> Vec<Entry> {
    let mut out: Vec<Entry> = object_commands(app)
        .into_iter()
        .filter_map(|(id, label)| if id == "textedit" { edit_text_window_entry(app).or_else(|| item(app, id, label)) } else { item(app, id, label) })
        .collect();
    out.extend(dimension_entries(app));
    out
}

/// The Edit Text entry as the `textedit:<handle>` dialog id, for a single selected text, mtext
/// or attribute definition; `None` otherwise, so the command line entry stands in.
fn edit_text_window_entry(app: &CadApp) -> Option<Entry> {
    use cadcraft_engine::doc::EntityKind;
    let sel = app.session.selection();
    if sel.len() != 1 {
        return None;
    }
    let h = *sel.first()?;
    let d = app.session.doc().ok()?;
    d.entity(h).filter(|e| matches!(e.kind, EntityKind::Text(_) | EntityKind::MText(_) | EntityKind::AttDef(_)))?;
    Some(Entry::Item { label: "Edit Text".into(), id: format!("textedit:{}", h.hex()), shortcut: None, enabled: true, checked: None })
}

/// For selected dimensions (and only dimensions): Align Text ▸, Dimension Style ▸ (the
/// drawing's styles, then Save as New Style), Precision ▸ and Remove Style Overrides.
fn dimension_entries(app: &CadApp) -> Vec<Entry> {
    let Ok(d) = app.session.doc() else { return Vec::new() };
    let sel = app.session.selection();
    let dims: Vec<&cadcraft_doc::Dimension> =
        sel.iter().filter_map(|h| d.entity(*h)).filter_map(|e| if let EntityKind::Dimension(dm) = &e.kind { Some(dm) } else { None }).collect();
    if dims.is_empty() || dims.len() != sel.len() {
        return Vec::new();
    }
    let mut out: Vec<Entry> =
        sub("Align Text", items(app, &["dimtedit.home", "dimtedit.angle", "dimtedit.left", "dimtedit.center", "dimtedit.right"]))
            .into_iter()
            .collect();
    // Style names are the drawing's own.
    let mut styles: Vec<Entry> = d
        .dim_styles
        .iter()
        .map(|st| Entry::Item { label: st.name.clone(), id: format!("{DIM_STYLE}{}", st.name), shortcut: None, enabled: true, checked: None })
        .collect();
    styles.extend(item(app, "dimstyle.saveas", None));
    out.extend(sub("Dimension Style", styles));
    // The precisions as samples in the selected dimensions' unit format when they share one:
    // linear ones in DIMLUNIT, an angular dimension's in DIMAUNIT (#3691); else plain decimals.
    let labels = crate::palettes::selected_precision_labels(d, &dims)
        .unwrap_or_else(|| (0..=8usize).map(|n| if n == 0 { "0".to_string() } else { format!("0.{}", "0".repeat(n)) }).collect());
    let precision = labels
        .into_iter()
        .enumerate()
        .map(|(n, label)| Entry::Item { label, id: format!("{DIM_PRECISION}{n}"), shortcut: None, enabled: true, checked: None })
        .collect();
    out.extend(sub("Precision", precision));
    // Available while some selected dimension overrides its style.
    if let Some(Entry::Item { label, id, shortcut, .. }) = item(app, "dimoverride.clear", None) {
        out.push(Entry::Item { label, id, shortcut, enabled: dims.iter().any(|dm| !dm.overrides.is_empty()), checked: None });
    }
    out
}

/// Precision ▸: the selected dimensions show `places` decimal places (DIMDEC, or DIMADEC for
/// angular dimensions), as overrides.
fn set_precision(app: &mut CadApp, places: u8) {
    let (mut linear, mut angular) = (Vec::new(), Vec::new());
    if let Ok(d) = app.session.doc() {
        for h in app.session.selection() {
            if let Some(EntityKind::Dimension(dm)) = d.entity(h).map(|e| &e.kind) {
                let list =
                    if matches!(dm.kind, cadcraft_doc::DimKind::Angular | cadcraft_doc::DimKind::Angular3P) { &mut angular } else { &mut linear };
                list.push(h.hex());
            }
        }
    }
    for (hs, key) in [(linear, "decimals"), (angular, "angularDecimals")] {
        if !hs.is_empty() {
            let _ = app.run("properties.set", json!({ "handles": hs, key: places }));
        }
    }
}

/// The command menu while a command runs (`None` when none does): Enter and Cancel, Recent Input,
/// the prompt's options, Snap Overrides at point prompts, Pan and Zoom.
pub fn command_entries(app: &CadApp) -> Option<Vec<Vec<Entry>>> {
    let prompt = app.session.current_prompt()?;
    let typed = |label: &str, id: String| Entry::Item { label: label.into(), id, shortcut: None, enabled: true, checked: None };
    let mut groups = vec![vec![typed("Enter", ENTER.into()), typed("Cancel", CANCEL.into())]];
    let recent: Vec<Entry> = app.cmd.recent_input.iter().rev().take(RECENT).map(|t| typed(t, format!("{TYPE}{t}"))).collect();
    push(&mut groups, sub("Recent Input", recent).into_iter().collect());
    push(&mut groups, prompt.keywords.iter().map(|k| typed(k, format!("{KEYWORD}{k}"))).collect());
    if cadcraft_engine::pointmod::accepts(&prompt) {
        let mut snaps = Vec::new();
        for g in snap_entries(app) {
            for e in g {
                snaps.push(prefix_ids(e, SNAP));
            }
        }
        push(&mut groups, sub("Snap Overrides", snaps).into_iter().collect());
    }
    // Typed transparently ('zoom.extents), so the command keeps running.
    let view = |label: &str, ids: &[&str]| {
        let children = ids.iter().filter_map(|id| item(app, id, None)).map(|e| prefix_ids(e, &format!("{TYPE}'"))).collect();
        sub(label, children)
    };
    let pan = view("Pan", &["pan.left", "pan.right", "pan.up", "pan.down"]);
    let zoom = view("Zoom", &["zoom.extents", "zoom.all", "zoom.previous", "zoom.in", "zoom.out"]);
    push(&mut groups, pan.into_iter().chain(zoom).collect());
    Some(groups)
}

fn prefix_ids(e: Entry, prefix: &str) -> Entry {
    match e {
        Entry::Item { label, id, shortcut, enabled, checked } => Entry::Item { label, id: format!("{prefix}{id}"), shortcut, enabled, checked },
        Entry::Sub { label, children } => Entry::Sub { label, children: children.into_iter().map(|c| prefix_ids(c, prefix)).collect() },
    }
}

/// Run a chosen item of any of the canvas menus.
pub fn choose(app: &mut CadApp, id: &str) {
    if id == ENTER {
        app.cmd.buffer.clear();
        app.cmdline("");
    } else if id == CANCEL {
        crate::cmdline::escape(app);
    } else if let Some(text) = id.strip_prefix(TYPE) {
        app.cmd.buffer.clear();
        app.cmdline(text);
    } else if let Some(k) = id.strip_prefix(KEYWORD) {
        app.cmd.buffer.clear();
        if let Err(e) = app.session.input(Input::Keyword(k.to_string())) {
            app.session.echo(e.to_string());
        }
    } else if let Some(s) = id.strip_prefix(SNAP) {
        choose_snap(app, s);
    } else if let Some(rest) = id.strip_prefix(ARCH) {
        choose_arch(app, rest);
    } else if id.starts_with("textedit:") {
        // The Edit Text window of the single selected text object; the id carries the handle.
        app.ui.dialog = Some(id.to_string());
    } else if let Some(name) = id.strip_prefix(DIM_STYLE) {
        let hs: Vec<String> = app.session.selection().iter().map(|h| h.hex()).collect();
        let _ = app.run("properties.set", json!({ "handles": hs, "dimStyle": name }));
    } else if let Some(n) = id.strip_prefix(DIM_PRECISION).and_then(|n| n.parse::<u8>().ok()) {
        set_precision(app, n.min(8));
    } else if id == "arrayedit" {
        // A single selected array: ARRAYEDIT (null params) and the live window on it.
        app.cmd.buffer.clear();
        crate::arraydlg::open_edit(app);
    } else {
        activate(app, id);
    }
}

/// Remember a line typed at the command line for Recent Input (only lines typed at a command's
/// prompts; command names are the history's).
pub fn note_input(app: &mut CadApp, text: &str) {
    let t = text.trim();
    if !app.session.prompting() || t.is_empty() {
        return;
    }
    let recent = &mut app.cmd.recent_input;
    recent.retain(|r| r != t);
    recent.push(t.to_string());
    if recent.len() > RECENT {
        recent.remove(0);
    }
}

/// The object snap menu's groups: (label, what it types) per item; the label of a snap mode is
/// its name in [`mode::ALL`].
const SNAP_GROUPS: &[&[(u32, &str)]] = &[
    &[(mode::END, "_endp"), (mode::MID, "_mid"), (mode::INT, "_int"), (mode::APP, "_app"), (mode::EXT, "_ext")],
    &[(mode::CEN, "_cen"), (mode::GCEN, "_gcen"), (mode::QUA, "_qua"), (mode::TAN, "_tan")],
    &[(mode::PER, "_per"), (mode::PAR, "_par"), (mode::NOD, "_nod"), (mode::INS, "_ins"), (mode::NEA, "_nea")],
];
/// The point filters submenu.
const FILTERS: &[&str] = &[".X", ".Y", ".Z", ".XY", ".XZ", ".YZ"];
/// The id of the Osnap Settings item (the Drafting Settings dialog).
const OSNAP_SETTINGS: &str = "dsettings";

/// The object snap menu (Shift/Ctrl+right-click): Temporary track point, From, Mid Between 2
/// Points, Point Filters, the snap modes, None and Osnap Settings. An item's id is the text it
/// types; the modifiers are only available at a point prompt.
pub fn snap_entries(app: &CadApp) -> Vec<Vec<Entry>> {
    let on = app.session.current_prompt().is_some_and(|p| cadcraft_engine::pointmod::accepts(&p));
    let typed = |label: &str, id: &str| Entry::Item { label: label.into(), id: id.into(), shortcut: None, enabled: on, checked: None };
    let name = |m: u32| mode::ALL.iter().find(|(b, _)| *b == m).map_or("", |(_, n)| *n);
    let mut groups = vec![vec![
        typed("Temporary track point", "_tt"),
        typed("From", "_from"),
        typed("Mid Between 2 Points", "_m2p"),
        Entry::Sub { label: "Point Filters".into(), children: FILTERS.iter().map(|f| typed(f, &f.to_ascii_lowercase())).collect() },
    ]];
    groups.extend(SNAP_GROUPS.iter().map(|g| g.iter().map(|(m, id)| typed(name(*m), id)).collect()));
    groups.push(vec![typed("None", "_non")]);
    groups.push(vec![Entry::Item { label: "Osnap Settings...".into(), id: OSNAP_SETTINGS.into(), shortcut: None, enabled: true, checked: None }]);
    groups
}

/// Run an item of the object snap menu: type its modifier at the prompt, or open the settings.
pub fn choose_snap(app: &mut CadApp, id: &str) {
    if id == OSNAP_SETTINGS {
        activate(app, id);
    } else {
        app.cmdline(id);
    }
}

/// Lay out menu groups, separated by lines; the chosen item's id lands in `clicked`.
pub fn groups_ui(ui: &mut egui::Ui, groups: &[Vec<Entry>], clicked: &mut Option<String>) {
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            ui.separator();
        }
        for e in group {
            entry_ui(ui, e, clicked);
        }
    }
}

/// A right-click menu of the drawing. Only real clicks open and close it: with the drawing focused, egui makes Enter and
/// Space clicks of it, and those go to the command line.
pub(crate) fn popup(drawing: &egui::Response) -> egui::Popup<'static> {
    let open = if drawing.secondary_clicked() { Some(true) } else { drawing.clicked_by(egui::PointerButton::Primary).then_some(false) };
    egui::Popup::context_menu(drawing).open_memory(open.map(egui::SetOpenCommand::Bool))
}

/// Attach the menu to the canvas response: it opens on a right-click, as the object snap menu
/// when that click held Shift or Ctrl (`CanvasState::snap_menu`).
pub fn show(app: &mut CadApp, resp: &egui::Response) {
    let mut clicked = None;
    let snap = app.canvas.snap_menu;
    // Right-Click Customization: with the time-sensitive right-click off and nothing selected
    // (Default mode) or a selection (Edit mode), a right-click may repeat the last command instead
    // of opening the menu, and enters the text on the command line when there is some. With
    // nothing typed and no last command yet, it opens the menu. With the time-sensitive
    // right-click on, a quick click is already Enter ([`in_command`]) and a longer one is this
    // menu, as in AutoCAD.
    let o = &app.options;
    let mode =
        if o.right_click_default == o.right_click_edit || app.session.selection().is_empty() { o.right_click_default } else { o.right_click_edit };
    if !snap && !o.time_sensitive_right_click && mode == crate::options::IdleClick::Repeat {
        let clicked = resp.secondary_clicked();
        // Text on the command line comes first: the click enters it, as the Enter key does.
        if clicked && !app.cmd.buffer.trim().is_empty() {
            crate::cmdline::submit(app);
            return;
        }
        if let Some(last) = app.session.last_command.clone() {
            if clicked {
                app.start(&last);
            }
            return;
        }
    }
    popup(resp).show(|ui| {
        let groups = if snap { snap_entries(app) } else { entries(app) };
        groups_ui(ui, &groups, &mut clicked);
    });
    match clicked {
        Some(id) if snap => choose_snap(app, &id),
        Some(id) => choose(app, &id),
        None => {}
    }
}

/// The same menu as the plan's, on the 3D pane: a right-click picks the object under it, and the
/// menu opens with that object's entries first.
pub fn show_in_3d(app: &mut CadApp, resp: &egui::Response) {
    let mut clicked = None;
    popup(resp).show(|ui| groups_ui(ui, &entries(app), &mut clicked));
    if let Some(id) = clicked {
        choose(app, &id);
    }
}

/// When the right button went down on the canvas: (time, position).
#[derive(Clone, Copy, Default)]
struct Press(f64, egui::Pos2);

/// The canvas's right button (Shift/Ctrl+right-click is the snap menu's). With the time-sensitive
/// right-click on, a quick click is Enter — returns `true` when the caller should send it; between
/// commands that runs what was typed or repeats the last command — and while a command runs a
/// click held for OPTIONS `rightClickDuration` opens the command menu ([`command_entries`]) at the
/// pointer (between commands a held click is left to the caller's shortcut menu). With it turned
/// off, `rightClickCommand` says whether a click while a command runs opens the menu or is Enter,
/// and between commands the caller follows `rightClickDefault` and `rightClickEdit`. Call it every
/// frame with whether the pointer is on the canvas and whether a right-click ended there; it also
/// shows the menu while it is open.
pub fn in_command(app: &mut CadApp, ui: &egui::Ui, inside: bool, right_clicked: bool) -> bool {
    let ctx = ui.ctx().clone();
    let press_id = egui::Id::unique("cc_command_menu_press");
    let popup_id = egui::Id::unique("cc_command_menu");
    let secondary = egui::PointerButton::Secondary;
    let (pressed, released, now, pos) =
        ctx.input(|i| (i.pointer.button_pressed(secondary), i.pointer.button_released(secondary), i.time, i.pointer.interact_pos()));
    if pressed
        && inside
        && let Some(p) = pos
    {
        ctx.data_mut(|d| d.insert_temp(press_id, Press(now, p)));
    }
    let running = app.session.prompting() && !app.canvas.snap_menu;
    let o = &app.options;
    let timed = o.time_sensitive_right_click;
    // Without the time-sensitive right-click, Command mode says whether a click opens the menu.
    let menu = match o.right_click_command {
        crate::options::CommandClick::Menu => true,
        crate::options::CommandClick::Enter => false,
        crate::options::CommandClick::MenuWithOptions => app.session.current_prompt().is_some_and(|p| !p.keywords.is_empty()),
    };
    let hold = f64::from(o.right_click_hold_ms) / 1000.0;
    let mut open = false;
    let mut quick = false;
    if released && let Some(Press(t0, p0)) = ctx.data_mut(|d| d.remove_temp::<Press>(press_id)) {
        // A drag isn't a click; a click held long enough asks for the menu.
        let still = pos.is_some_and(|p| p.distance(p0) <= 6.0);
        let held = if timed { now - t0 >= hold } else { menu };
        open = running && still && held;
        quick = !held;
    }
    let enter = running && inside && right_clicked && !open && (timed || !menu);
    if !running {
        // Between commands a quick click is Enter too (as in AutoCAD): it runs the typed command,
        // or repeats the last one; held, it opens the shortcut menu. A grip with options keeps
        // its menu.
        let something = !app.cmd.buffer.trim().is_empty() || app.session.last_command.is_some();
        return timed && quick && inside && right_clicked && !app.canvas.snap_menu && app.canvas.grip_menu.is_none() && something;
    }
    let mut clicked = None;
    let popup = egui::Popup::new(popup_id, ctx, egui::PopupAnchor::PointerFixed, ui.layer_id())
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)));
    popup.show(|ui| {
        if let Some(groups) = command_entries(app) {
            groups_ui(ui, &groups, &mut clicked);
        }
    });
    if let Some(id) = clicked {
        choose(app, &id);
    }
    enter
}

#[cfg(test)]
mod arch_tests {
    use super::*;
    use cadcraft_doc::ArchId;
    use cadcraft_engine::Session;

    fn labels(app: &CadApp) -> Vec<String> {
        arch_entries(app).into_iter().filter_map(|e| if let Entry::Item { label, .. } = e { Some(label) } else { None }).collect()
    }

    fn app_with_cabinet() -> CadApp {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [1.0, 1.0], "width": 0.6})).expect("a cabinet");
        s.execute("line", &json!({"points": [[0.0, 0.0], [5.0, 5.0]]})).expect("a line");
        CadApp::new(s, crate::Services::default())
    }

    fn app_with_furnishing() -> CadApp {
        crate::start_page::install_library_readers();
        let mut s = Session::new();
        s.execute("library.place", &json!({"item": "armchair", "at": [12.0, 9.0], "rotation": 0.0})).expect("a furnishing");
        CadApp::new(s, crate::Services::default())
    }

    /// The id of the entry labelled `label`, looking inside submenus too.
    fn find_entry(groups: &[Vec<Entry>], label: &str) -> Option<String> {
        groups.iter().flatten().find_map(|e| match e {
            Entry::Item { label: l, id, .. } if l == label => Some(id.clone()),
            Entry::Sub { children, .. } => find_entry(&[children.clone()], label),
            _ => None,
        })
    }

    #[test]
    fn door_context_menu_sets_a_hardware_set() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);

        let entry = arch_entries(&app)
            .into_iter()
            .find_map(|e| match e {
                Entry::Sub { label, children } if label == "Hardware" => Some(children),
                _ => None,
            })
            .expect("hinged door has a Hardware submenu");
        let lever = entry.iter().find(|e| matches!(e, Entry::Item { label, .. } if label == "Passage lever set")).expect("lever set exists");
        let id = match lever {
            Entry::Item { id, .. } => id,
            _ => panic!("expected a hardware item"),
        };

        choose(&mut app, id);
        assert_eq!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().handle.key(), "lever");
        assert_eq!(app.session.doc().unwrap().arch.openings[0].hardware.as_ref().unwrap().function.key(), "passage");
    }

    /// A door with a style that resolves to Swing operation shows the Hardware submenu.
    #[test]
    fn door_with_swing_operation_shows_hardware_submenu() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        // A door with a style that resolves to Swing (e.g. "hinged")
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let has_hardware = arch_entries(&app).iter().any(|e| matches!(e, Entry::Sub { label, .. } if label == "Hardware"));
        assert!(has_hardware, "a door with swing operation shows the Hardware submenu");
    }

    /// A door with a style that resolves to Sliding operation does NOT show the Hardware submenu.
    #[test]
    fn door_with_sliding_operation_hides_hardware_submenu() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        // A door with a style that resolves to Sliding (e.g. "sliding")
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "sliding" })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let has_hardware = arch_entries(&app).iter().any(|e| matches!(e, Entry::Sub { label, .. } if label == "Hardware"));
        assert!(!has_hardware, "a door with sliding operation hides the Hardware submenu");
    }

    /// A door with an explicit operation that is Swing shows the Hardware submenu even if the style is Sliding.
    #[test]
    fn door_with_explicit_swing_operation_shows_hardware_submenu() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        // A door with style "sliding" but operation "swing"
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "sliding", "operation": "swing" })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let has_hardware = arch_entries(&app).iter().any(|e| matches!(e, Entry::Sub { label, .. } if label == "Hardware"));
        assert!(has_hardware, "a door with explicit swing operation shows the Hardware submenu");
    }

    /// The Hardware submenu of a hinged door: No Hardware plus the seven named sets, each one
    /// `opening.edit`, in the order the menu states them.
    #[test]
    fn door_hardware_submenu_offers_no_hardware_and_the_seven_sets() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);

        let children = arch_entries(&app)
            .into_iter()
            .find_map(|e| match e {
                Entry::Sub { label, children } if label == "Hardware" => Some(children),
                _ => None,
            })
            .expect("a hinged door has a Hardware submenu");
        let ids: Vec<String> = children
            .iter()
            .filter_map(|e| match e {
                Entry::Item { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), 9, "No Hardware and the eight door sets: {ids:?}");
        let none = ids.iter().find(|id| id.ends_with(":none")).expect("No Hardware");
        assert!(none.starts_with(&format!("{ARCH}hardware:opening:o0:")), "the clear entry is the door's own: {none}");
        for set in [
            "hardware:door-passage-knob",
            "hardware:door-privacy-knob",
            "hardware:door-entry-knob",
            "hardware:door-passage-lever",
            "hardware:door-privacy-lever",
            "hardware:door-entry-lever",
            "hardware:door-entry-handleset",
            "hardware:door-deadbolt",
        ] {
            assert!(ids.iter().any(|id| id.ends_with(&format!(":{set}"))), "the menu names the set {set}");
        }
    }

    fn id_of(app: &CadApp, label: &str) -> Option<String> {
        entries(app).into_iter().flatten().find_map(|e| match e {
            Entry::Item { label: l, id, .. } if l == label => Some(id),
            _ => None,
        })
    }

    #[test]
    fn hardware_submenu_is_absent_on_a_window() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        app.run("window", json!({ "wall": "w0", "offset": 5.0, "width": 1.0, "height": 1.2 })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let hardware = arch_entries(&app).iter().any(|e| matches!(e, Entry::Sub { label, .. } if label == "Hardware"));
        assert!(!hardware, "a window has no Hardware submenu");
        // The window's own entries are the ones an opening certainly has: it is edited, and it can
        // be saved as the drawing's default.
        for label in ["Edit", "Set as Default"] {
            assert!(id_of(&app, label).is_some(), "the window still has its {label} entry");
        }
    }

    #[test]
    fn arch_context_menu_leads_with_edit_default_replace_delete() {
        let mut app = app_with_cabinet();
        app.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(ArchId(0))]);
        // A cabinet is not placed from the library, so there is no Replace; the rest keep their order.
        assert_eq!(labels(&app), ["Edit", "Set as Default", "Delete"]);
        let groups = entries(&app);
        assert!(groups.len() > 1, "the drafting entries follow after a separator");
        assert_eq!(groups[0].len(), 3, "the arch entries are their own first group");
        assert!(groups[1..].iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id == "options")), "today's entries are still there");
    }

    #[test]
    fn arch_context_menu_entries_run_the_kind_commands() {
        let mut app = app_with_cabinet();
        app.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(ArchId(0))]);
        let default = id_of(&app, "Set as Default").expect("Set as Default");
        choose(&mut app, &default);
        assert!(app.session.doc().is_ok_and(|d| d.arch.defaults.contains_key("cabinet.base")), "Set as Default ran arch.default");
        let delete = id_of(&app, "Delete").expect("Delete");
        choose(&mut app, &delete);
        assert!(app.session.doc().is_ok_and(|d| d.arch.cabinets.is_empty()), "Delete ran cabinet.delete");
        assert!(app.session.selection().is_empty(), "the deleted object is no longer selected");
    }

    #[test]
    fn furnishing_context_menu_move_and_rotate_start_the_tools() {
        for (label, command) in [("Move", "move"), ("Rotate", "rotate")] {
            let mut app = app_with_furnishing();
            app.session.set_selection(vec![cadcraft_doc::arch::furnishing_handle(ArchId(0))]);
            let item = id_of(&app, label).expect("a furnishing entry");
            assert!(item.starts_with(ARCH), "the furnishing's own entry comes first: {item}");
            choose(&mut app, &item);
            assert!(app.session.current_prompt().is_some(), "{command} waits for a point");
            assert_eq!(app.session.last_command.as_deref(), Some(command));
        }
    }

    #[test]
    fn wall_context_menu_has_a_gable_end_entry() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        let labels: Vec<_> = arch_entries(&app)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item { label, .. } => Some(label),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|label| label == "Gable End"), "wall entries include the Gable End toggle: {labels:?}");
        assert!(labels.iter().position(|label| label == "Gable End").is_some());
    }

    #[test]
    fn gable_end_entry_runs_wall_gable_and_toggles() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        let item = id_of(&app, "Gable End").expect("Gable End exists");
        choose(&mut app, &item);
        assert!(app.session.doc().is_ok_and(|d| d.arch.walls[0].roof_directive == cadcraft_doc::arch::RoofDirective::Gable));
        choose(&mut app, &item);
        assert!(app.session.doc().is_ok_and(|d| d.arch.walls[0].roof_directive == cadcraft_doc::arch::RoofDirective::Hip));
    }

    #[test]
    fn multiple_walls_selected_no_gable_entry() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.run("wall", json!({ "points": [[0.0, 10.0], [10.0, 10.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0)), cadcraft_doc::arch::arch_handle(ArchId(1))]);
        let labels: Vec<_> = arch_entries(&app)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item { label, .. } => Some(label),
                _ => None,
            })
            .collect();
        assert!(!labels.iter().any(|label| label == "Gable End"), "multiple walls: no Gable End entry: {labels:?}");
    }

    #[test]
    fn gable_entry_checked_when_wall_is_gable() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.run("wall.gable", json!({ "wall": "w0", "gable": true })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        let checked = arch_entries(&app)
            .into_iter()
            .find_map(|e| match e {
                Entry::Item { label, checked, .. } if label == "Gable End" => Some(checked),
                _ => None,
            })
            .expect("Gable End entry exists");
        assert_eq!(checked, Some(true), "gable wall: Gable End entry is checked");
    }

    #[test]
    fn gable_entry_unchecked_when_wall_is_hip() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.run("wall.gable", json!({ "wall": "w0", "gable": false })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        let checked = arch_entries(&app)
            .into_iter()
            .find_map(|e| match e {
                Entry::Item { label, checked, .. } if label == "Gable End" => Some(checked),
                _ => None,
            })
            .expect("Gable End entry exists");
        assert_eq!(checked, Some(false), "hip wall: Gable End entry is unchecked");
    }

    #[test]
    fn door_has_no_gable_entry() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1 })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let labels: Vec<_> = arch_entries(&app)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item { label, .. } => Some(label),
                _ => None,
            })
            .collect();
        assert!(!labels.iter().any(|label| label == "Gable End"), "door: no Gable End entry: {labels:?}");
    }

    /// A wall's own entries: the `arch:` id shape, the order (Gable End between Edit and Delete)
    /// and the kinds a wall does not support (Set as Default, Replace from Library, Hardware).
    #[test]
    fn wall_arch_entries_carry_the_id_shape_and_leave_unsupported_kinds_out() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);

        let ids: Vec<String> = arch_entries(&app)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert!(!ids.is_empty(), "a wall has entries: {ids:?}");
        assert!(ids.iter().all(|id| id.starts_with(ARCH)), "every one is the menu's own: {ids:?}");
        // An id is `<ARCH><op>:<prefix>:<arch id>`, so an entry is found by its operation's lead.
        let op = |id: &str, op: &str| id.starts_with(&format!("{ARCH}{op}:wall:"));
        // A wall's Gable End is its own entry, and it names the wall.
        let gable: Vec<String> = ids.iter().filter(|id| op(id, "gable")).cloned().collect();
        assert_eq!(gable, vec![format!("{ARCH}gable:wall:w0")], "the wall's gable entry names it: {ids:?}");
        // The wall registers no `wall.edit` and no `wall.delete`, and it is neither saved as the
        // drawing's default nor placed from the library: an entry whose kind does not support it is
        // left out, never shown disabled (the spec).
        for absent in ["edit", "delete", "default", "replace", "hardware"] {
            assert!(!ids.iter().any(|id| op(id, absent)), "the wall has no {absent} entry: {ids:?}");
        }
    }

    /// The menu is the drawing's own whenever the selection is not exactly one arch object: two
    /// arch objects, an arch object and a drawing entity, or a drawing entity alone.
    #[test]
    fn more_than_one_selected_object_leaves_no_arch_entries() {
        let mut app = app_with_cabinet();
        let wall = cadcraft_doc::arch::arch_handle(ArchId(0));
        let cabinet = cadcraft_doc::arch::cabinet_handle(ArchId(0));
        let line = app.session.doc().ok().and_then(|d| d.model.handles().first().copied());
        assert!(line.is_some(), "the segment's line exists");
        for selection in [vec![wall, cabinet], vec![cabinet, wall], vec![cabinet, line.expect("a line")]] {
            let selection = selection.clone();
            app.session.set_selection(selection.clone());
            assert!(arch_entries(&app).is_empty(), "not one object: {selection:?}");
            let groups = entries(&app);
            assert!(!groups.iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id.starts_with(ARCH))));
            assert!(groups.iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id == "options")), "today's entries remain");
        }
    }

    /// Hostile handles: one below the base, one past every kind's offset range, the maximum value
    /// and zero. None of them is an arch object, so none gets an entry.
    #[test]
    fn a_handle_outside_the_arch_ranges_carries_no_arch_entries() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        let base = cadcraft_doc::arch::ARCH_HANDLE_BASE;
        let outside = [
            cadcraft_doc::Handle(base - 1),
            cadcraft_doc::Handle(base + 0x000F_0000),
            cadcraft_doc::Handle(base + 0x8000 * 40),
            cadcraft_doc::Handle(u64::MAX),
            cadcraft_doc::Handle(0),
        ];
        for h in outside {
            assert!(arch_object(h).is_none(), "no arch object for {h:?}");
            app.session.set_selection(vec![h]);
            assert!(arch_entries(&app).is_empty(), "no arch entries for {h:?}");
        }
        // The base handle itself is a wall, and is the one of these that is.
        let wall = cadcraft_doc::Handle(base);
        assert_eq!(arch_object(wall), Some(("wall", "w0".to_string())));
        app.session.set_selection(vec![wall]);
        let ids: Vec<String> = arch_entries(&app)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        // The base handle is wall w0, and the wall's one entry is its Gable End toggle.
        assert_eq!(ids, vec![format!("{ARCH}gable:wall:w0")], "the base handle's entries: {ids:?}");
    }

    /// Every arch kind is resolved at its own handle offset, and the wall owns the whole range below
    /// the first kind's offset. A handle one below an offset belongs to the kind below it.
    #[test]
    fn arch_object_resolves_every_kind_at_its_own_handle_offset() {
        use cadcraft_doc::arch as a;
        let kinds = arch_kinds();
        assert!(!kinds.is_empty(), "the table names the arch kinds");
        for (is, offset, prefix, label) in &kinds {
            let h = cadcraft_doc::Handle(a::ARCH_HANDLE_BASE + offset);
            assert!(is(h), "{prefix} must own its base handle");
            assert_eq!(arch_object(h), Some((*prefix, label(cadcraft_doc::ArchId(0)))), "{prefix} at {h:?}");
            if *offset > 0 {
                let below = cadcraft_doc::Handle(a::ARCH_HANDLE_BASE + (offset - 1));
                assert_ne!(arch_object(below).map(|(p, _)| p), Some(*prefix), "{prefix} reaches below its offset");
            }
        }
        // The wall is everything from the base up to the first kind's offset.
        assert_eq!(arch_object(cadcraft_doc::Handle(a::ARCH_HANDLE_BASE)).map(|(p, _)| p), Some("wall"));
        let first = kinds.first().expect("a kind").1;
        assert!(first > 0, "the first kind sits above the wall's range: {first:#x}");
        let last = cadcraft_doc::Handle(a::ARCH_HANDLE_BASE + first - 1);
        assert_eq!(arch_object(last).map(|(p, _)| p), Some("wall"), "{last:?} is the wall's last handle");
    }

    /// The spec: an entry a kind does not support is left out, never shown disabled. So every item of
    /// a selected arch object's entries is enabled with a non-empty label, no id is repeated, and
    /// only the Gable End toggle carries a tick.
    #[test]
    fn arch_entries_are_never_shown_disabled() {
        let mut cabinet = app_with_cabinet();
        cabinet.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(ArchId(0))]);
        let mut wall = CadApp::new(Session::new(), crate::Services::default());
        wall.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        wall.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        let mut door = CadApp::new(Session::new(), crate::Services::default());
        door.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], "closed": true })).unwrap();
        door.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();
        door.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let gable = crate::i18n::t("Gable End");

        for (kind, entries) in [("cabinet", arch_entries(&cabinet)), ("wall", arch_entries(&wall)), ("door", arch_entries(&door))] {
            assert!(!entries.is_empty(), "{kind} has entries");
            let mut ids: Vec<String> = Vec::new();
            for e in &entries {
                match e {
                    Entry::Item { label, id, enabled, checked, .. } => {
                        assert!(*enabled, "{kind}: {label} is offered, so it must be enabled");
                        assert!(!label.is_empty(), "{kind}: every entry is labelled");
                        assert_eq!(checked.as_ref().map(|_| label.as_str()), (label == gable).then_some(gable), "{kind}: only {gable} takes a tick");
                        ids.push(id.clone());
                    }
                    Entry::Sub { label, children } => {
                        assert!(!label.is_empty(), "{kind}");
                        assert!(!children.is_empty(), "{kind}: the {label} submenu is not empty");
                    }
                }
            }
            let count = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), count, "{kind}: no id is offered twice: {ids:?}");
        }
    }

    /// `arch.default` through the menu, and undo: Set as Default is one undo step like the kind's own
    /// commands, so the drawing's default for the kind goes back to what it was.
    #[test]
    fn set_as_default_round_trips_through_undo() {
        let mut app = app_with_cabinet();
        app.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(ArchId(0))]);
        assert!(app.session.doc().unwrap().arch.defaults.is_empty(), "no default yet");
        let default = id_of(&app, "Set as Default").expect("Set as Default");
        choose(&mut app, &default);
        assert!(app.session.doc().unwrap().arch.defaults.contains_key("cabinet.base"), "the cabinet's kind is now the default");
        app.session.execute("undo", &json!({})).unwrap();
        assert!(app.session.doc().unwrap().arch.defaults.is_empty(), "undo clears the default");
    }

    /// A malformed or half-formed arch id runs nothing and changes nothing: it must not panic and
    /// must not delete, edit or replace.
    #[test]
    fn a_malformed_arch_id_runs_nothing() {
        let mut app = app_with_cabinet();
        let before = app.session.doc().unwrap().arch.cabinets.len();
        for id in [
            "arch:",
            "arch:delete:wall",
            "arch:edit:wall",
            "arch:hardware:opening:o0",
            "arch:replace:furnishing",
            "arch:bogus:cabinet:cb0",
            "arch:delete:cabinet",
        ] {
            choose(&mut app, id);
        }
        assert_eq!(app.session.doc().unwrap().arch.cabinets.len(), before, "no cabinet was deleted");
        assert!(app.session.doc().unwrap().arch.furnishings.is_empty(), "nothing was replaced");
    }

    /// Delete through the menu, undo, and the entries come back: the round trip the spec's
    /// "the kind's delete command" asks for.
    #[test]
    fn arch_delete_round_trips_through_undo() {
        let mut app = app_with_cabinet();
        app.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(ArchId(0))]);
        let delete = id_of(&app, "Delete").expect("Delete");
        choose(&mut app, &delete);
        assert!(app.session.doc().unwrap().arch.cabinets.is_empty(), "the cabinet is gone");
        assert!(app.session.selection().is_empty(), "and no longer selected");
        assert!(arch_entries(&app).is_empty(), "with nothing selected there are no arch entries");
        app.session.execute("undo", &json!({})).unwrap();
        assert_eq!(app.session.doc().unwrap().arch.cabinets.len(), 1, "undo brings it back");
        app.session.set_selection(vec![cadcraft_doc::arch::cabinet_handle(ArchId(0))]);
        let labels = labels(&app);
        assert!(labels.iter().any(|l| l == "Delete"), "the entries are back: {labels:?}");
    }

    /// A hardware set through the menu, and No Hardware clearing it again.
    #[test]
    fn door_hardware_can_be_set_and_cleared_from_the_menu() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        app.run("door", json!({ "wall": "w0", "offset": 3.0, "width": 0.9, "height": 2.1, "style": "hinged" })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);

        let groups = entries(&app);
        let lever = find_entry(&groups, "Entry lever set").expect("the Hardware submenu names it");
        choose(&mut app, &lever);
        let hardware = app.session.doc().unwrap().arch.openings[0].hardware.clone().expect("a hardware set");
        assert_eq!(hardware.handle.key(), "lever");
        assert_eq!(hardware.function.key(), "entry");

        let groups = entries(&app);
        let none = find_entry(&groups, "No Hardware").expect("No Hardware is always offered");
        choose(&mut app, &none);
        assert!(app.session.doc().unwrap().arch.openings[0].hardware.is_none(), "No Hardware clears it");
    }

    #[test]
    fn non_arch_context_menu_is_unchanged() {
        let mut app = app_with_cabinet();
        assert!(arch_entries(&app).is_empty(), "nothing selected: no arch entries");
        let line = app.session.doc().ok().and_then(|d| d.model.handles().first().copied());
        assert!(line.is_some(), "the line exists");
        app.session.set_selection(line.into_iter().collect());
        assert!(arch_entries(&app).is_empty(), "a line is not an arch object");
        let any_arch = entries(&app).iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id.starts_with(ARCH)));
        assert!(!any_arch, "no arch entry among the drafting ones");
    }

    /// A hardware id chosen on a window is hostile input — the menu only offers it for a door whose
    /// type swings — so it runs the window's own edit, which refuses it, and changes nothing.
    #[test]
    fn a_hardware_entry_chosen_on_a_window_changes_nothing() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        app.run("window", json!({ "wall": "w0", "offset": 5.0, "width": 1.0, "height": 1.2 })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::opening_handle(ArchId(0))]);
        let before = app.session.doc().unwrap().arch.openings[0].clone();

        choose(&mut app, &format!("{ARCH}hardware:opening:o0:hardware:door-passage-lever"));

        let after = app.session.doc().unwrap();
        assert_eq!(after.arch.openings.len(), 1, "the window is still there");
        assert_eq!(after.arch.openings[0].kind, cadcraft_doc::arch::OpeningKind::Window);
        assert_eq!(after.arch.openings[0].width, before.width, "the refused hardware left the size alone");
        assert!(app.session.selection().len() == 1, "the selection is untouched");
    }
}

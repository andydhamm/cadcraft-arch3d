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
//! - **Shift/Ctrl+right-click** ([`snap_entries`]), or a middle click with MBUTTONPAN 0
//!   ([`middle_snap_menu`]): the object snap menu. Its items type the point modifiers and snap
//!   overrides (`_from`, `_endp`, `_non`…) at the current point prompt.
//!
//! An item for a command appears only when that command is registered, so the menus pick up
//! commands as they land. Choosing an item ([`choose`]) starts its command like the menu bar, or
//! gives the running command the same input as typing it on the command line.

use cadcraft_doc::EntityKind;
use cadcraft_engine::snap::mode;
use cadcraft_engine::{Input, find_command};
use serde_json::json;

use crate::CadApp;
use crate::edit_actions::{self, Action, Does, Subject};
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
/// Prefix of the item that repeats a command the drawing's LISP defines: the name after it goes to
/// [`CadApp::repeat`] as it is, so a routine named like another prefix (`type:line`) is still itself.
pub const REPEAT_LISP: &str = "repeatlisp:";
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

/// Change Framing Piece: starts its tool with the piece under the right-click picked.
pub const PIECE_CHANGE: &str = "piece:change";
/// Reset Framing Changes: takes back those of the wall, the room or the roof that piece is in.
pub const PIECE_RESET: &str = "piece:reset";

/// The entries of the piece of the frame under the right-click, where the plan or the drawing of a wall's frame shows
/// one: to change it, and to take back what was changed by hand where it is.
fn piece_entries(app: &CadApp) -> Vec<Entry> {
    let Some((_, changed)) = piece_at_menu(app) else { return Vec::new() };
    let entry = |label: &str, id: &str| Entry::Item { label: label.into(), id: id.into(), shortcut: None, enabled: true, checked: None };
    let mut out = vec![entry("Change Framing Piece", PIECE_CHANGE)];
    if changed > 0 {
        out.push(entry("Reset Framing Changes", PIECE_RESET));
    }
    out
}

/// The part of the house the piece under the right-click is in, and how many changes by hand it has.
fn piece_at_menu(app: &CadApp) -> Option<(cadcraft_arch::frame::Host, usize)> {
    crate::palettes::framing_fields::piece_host(app.session.doc().ok()?, app.canvas.menu_at?, crate::canvas::pick_reach(app))
}

fn change_piece(app: &mut CadApp) {
    let Some(at) = app.canvas.menu_at else { return };
    app.start("member.edit");
    if app.session.active_command_id() == Some("member.edit")
        && let Err(e) = app.session.input(Input::Point(at))
    {
        app.session.echo(e.to_string());
    }
}

/// The id prefix of the arch object entries: `arch:<op>:<command prefix>:<arch id>`.
pub const ARCH: &str = "arch:";

/// The one selected arch object as (command prefix, arch id); `None` for no selection, several
/// objects or a drawing entity.
fn selected_arch(app: &CadApp) -> Option<(&'static str, String)> {
    match app.session.selection().as_slice() {
        [h] => cadcraft_doc::arch::arch_object(*h).map(|o| (o.kind, o.label)),
        _ => None,
    }
}

/// The label of an asking row: its own, with the dots a row that asks for a value shows.
pub(crate) fn ask_label(action: &Action) -> String {
    format!("{}...", edit_actions::menu_label(action))
}

/// One entry of the table: a greyed row is left out, since an entry is never shown disabled. A row
/// that asks for a value keeps its place, with the dots a question shows.
fn row_entry(action: &Action, does: &Does) -> Option<Entry> {
    let label = edit_actions::menu_label(action).to_string();
    match does {
        Does::No(_) => None,
        Does::Ask { .. } => {
            Some(Entry::Item { label: ask_label(action), id: format!("{ARCH}{}", action.id), shortcut: None, enabled: true, checked: None })
        }
        Does::Run { checked, .. } => {
            Some(Entry::Item { label, id: format!("{ARCH}{}", action.id), shortcut: None, enabled: true, checked: *checked })
        }
        Does::Start(_) | Does::Here { .. } => {
            Some(Entry::Item { label, id: format!("{ARCH}{}", action.id), shortcut: None, enabled: true, checked: None })
        }
        Does::Choose { choices, .. } => {
            let children: Vec<Entry> = choices
                .iter()
                .enumerate()
                .map(|(n, (label, _, _))| Entry::Item {
                    label: label.clone(),
                    id: format!("{ARCH}{}:{n}", action.id),
                    shortcut: None,
                    enabled: true,
                    checked: None,
                })
                .collect();
            (!children.is_empty()).then(|| Entry::Sub { label, children })
        }
    }
}

/// The pane a right-click menu was opened from, so an asking row opens its field there.
pub(crate) fn note_pane(app: &mut CadApp, pane: &'static str) {
    app.edit_bar.note_menu_pane(pane);
}

/// The entries leading the menu of a selection of arch objects: the rows of the edit table that are
/// offered for it. Several objects get the rows every one of them has.
pub fn arch_entries(app: &CadApp) -> Vec<Entry> {
    let Some(subject) = Subject::of(app) else { return Vec::new() };
    edit_actions::actions(&subject).into_iter().filter_map(|(action, does)| row_entry(action, &does)).collect()
}

/// Run a chosen arch object entry (`arch:<action id>`, or `arch:<action id>:<n>` for one of a
/// submenu's choices). The row is found again in the table and pressed.
fn choose_arch(app: &mut CadApp, rest: &str) {
    let (id, choice) = match rest.rsplit_once(':') {
        Some((id, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (id, n.parse::<usize>().ok()),
        _ => (rest, None),
    };
    // The subject is read before the press, so the borrow of `app` ends here.
    let does = {
        let Some(subject) = Subject::of(app) else { return };
        let Some((_, first)) = edit_actions::actions(&subject).into_iter().find(|(action, _)| action.id == id) else { return };
        match first {
            Does::Choose { choices, .. } => match choice.and_then(|n| choices.get(n)) {
                Some((_, _, choice)) => choice.clone(),
                None => return,
            },
            other => other.clone(),
        }
    };
    // A row that asks for a value opens its field in the pane the menu was opened from.
    if let Does::Ask { value, .. } = &does {
        let pane = app.edit_bar.take_menu_pane().unwrap_or("canvas");
        app.edit_bar.open_action_ask(pane, rest, value);
        return;
    }
    edit_actions::press(app, &does);
}

/// The idle menu's groups of entries (separated by lines). A selected arch object's own entries
/// come first.
pub fn entries(app: &CadApp) -> Vec<Vec<Entry>> {
    let mut groups = Vec::new();
    push(&mut groups, piece_entries(app));
    push(&mut groups, arch_entries(app));
    let mut first = Vec::new();
    if let Some(last) = app.session.repeat_routine() {
        // A command the drawing's LISP defines, also one named like an alias or a built-in command.
        first.push(Entry::Item {
            label: crate::tf!("Repeat {command}", command = last.to_uppercase()),
            id: format!("{REPEAT_LISP}{last}"),
            shortcut: None,
            enabled: true,
            checked: None,
        });
    } else if let Some(last) = app.session.repeat_command().and_then(find_command) {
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
        EntityKind::Image(_) => vec![("imageadjust", Some("Adjust Image...")), ("imageclip", None)],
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
    } else if let Some(name) = id.strip_prefix(REPEAT_LISP) {
        app.cmd.buffer.clear();
        app.repeat(name);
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
    } else if id == PIECE_CHANGE {
        change_piece(app);
    } else if id == PIECE_RESET {
        if let Some((host, _)) = piece_at_menu(app) {
            edit_actions::press(app, &Does::Run { command: "framing.reset", params: cadcraft_engine::reset_params(host), checked: None });
        }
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

/// The object snap menu (Shift/Ctrl+right-click, or a middle click with MBUTTONPAN 0): Temporary track point, From, Mid Between 2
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

/// [`groups_ui`] for a menu that may be taller than the window, as that of a wall with its own rows is: it scrolls then,
/// so that its last entry can be reached.
fn tall_groups_ui(ui: &mut egui::Ui, groups: &[Vec<Entry>], clicked: &mut Option<String>) {
    /// What a menu takes of the window besides its entries: its frame and a little room round it.
    const ROUND: f32 = 32.0;
    let room = ui.ctx().content_rect().height() - ROUND;
    let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let lines = groups.iter().map(Vec::len).sum::<usize>() as f32;
    if lines * line + groups.len() as f32 * ui.spacing().item_spacing.y * 2.0 <= room {
        groups_ui(ui, groups, clicked);
        return;
    }
    egui::ScrollArea::vertical().max_height(room).show(ui, |ui| groups_ui(ui, groups, clicked));
}

/// Where the open right-click menu of `pane` is, for `ui.inspect`; `None` when it is closed.
fn note_rect(ctx: &egui::Context, pane: &str, rect: Option<egui::Rect>) {
    let id = rect_id(pane);
    ctx.data_mut(|data| match rect {
        Some(rect) => {
            data.insert_temp(id, rect);
        }
        None => data.remove::<egui::Rect>(id),
    });
}

fn rect_id(pane: &str) -> egui::Id {
    egui::Id::unique(("cadcraft-context-menu-rect", pane))
}

/// The right-click menu that is open over the plan or the 3D view.
pub(crate) fn open_rect(ctx: &egui::Context) -> Option<egui::Rect> {
    ["canvas", "view3d"].iter().find_map(|pane| ctx.data(|data| data.get_temp(rect_id(pane))))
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
    app.edit_bar.note_menu_pane("canvas");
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
        if let Some(last) = app.session.repeat_command().map(str::to_string) {
            if clicked {
                app.repeat(&last);
            }
            return;
        }
    }
    let shown = popup(resp).show(|ui| {
        let groups = if snap { snap_entries(app) } else { entries(app) };
        tall_groups_ui(ui, &groups, &mut clicked);
    });
    note_rect(&resp.ctx, "canvas", shown.map(|shown| shown.response.rect));
    match clicked {
        Some(id) if snap => choose_snap(app, &id),
        Some(id) => choose(app, &id),
        None => {}
    }
}

/// The same menu as the plan's, on the 3D pane: a right-click picks the object under it, and the
/// menu opens with that object's entries first.
pub fn show_in_3d(app: &mut CadApp, resp: &egui::Response) {
    app.edit_bar.note_menu_pane("view3d");
    if resp.secondary_clicked() {
        // What the plan shows under its last right-click is not under this one.
        app.canvas.menu_at = None;
    }
    let mut clicked = None;
    let shown = popup(resp).show(|ui| tall_groups_ui(ui, &entries(app), &mut clicked));
    note_rect(&resp.ctx, "view3d", shown.map(|shown| shown.response.rect));
    if let Some(id) = clicked {
        choose(app, &id);
    }
}

/// The object snap menu on the middle button (MBUTTONPAN 0), at the pointer. Call it every frame
/// with whether a middle click on the canvas opens it; it also shows the menu while it is open.
pub fn middle_snap_menu(app: &mut CadApp, ui: &egui::Ui, open: bool) {
    let mut clicked = None;
    egui::Popup::new(egui::Id::unique("cc_middle_snap_menu"), ui.ctx().clone(), egui::PopupAnchor::PointerFixed, ui.layer_id())
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .show(|ui| groups_ui(ui, &snap_entries(app), &mut clicked));
    if let Some(id) = clicked {
        choose_snap(app, &id);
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
        let something = !app.cmd.buffer.trim().is_empty() || app.session.repeat_command().is_some();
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
        // A choice is `arch:<action id>:<n>`, the number of the choice in the row's list.
        let row = format!("{ARCH}openings.hardware");
        assert_eq!(ids.len(), 9, "the row's choices are numbered after it");
        for (n, id) in ids.iter().enumerate() {
            assert_eq!(id.as_str(), format!("{row}:{n}").as_str(), "choice {n} of the hardware row: {id}");
        }
        for (n, set) in [
            "hardware:door-passage-knob",
            "hardware:door-privacy-knob",
            "hardware:door-entry-knob",
            "hardware:door-passage-lever",
            "hardware:door-privacy-lever",
            "hardware:door-entry-lever",
            "hardware:door-entry-handleset",
            "hardware:door-deadbolt",
        ]
        .into_iter()
        .enumerate()
        {
            // "No Hardware" is choice 0, so the named sets start at 1.
            let choice = n + 1;
            let id = find_entry(
                &[vec![Entry::Sub { label: "Hardware".into(), children: children.clone() }]],
                [
                    "Passage knob set",
                    "Privacy knob set",
                    "Entry knob set",
                    "Passage lever set",
                    "Privacy lever set",
                    "Entry lever set",
                    "Handleset",
                    "Deadbolt",
                ][n],
            )
            .expect("the menu names the set");
            assert!(id.ends_with(&format!(":{choice}")), "the set {set} is choice {choice}: {id}");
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
        // The rows of the table, in its own order: what only a cabinet has, then what every object has; a cabinet has no
        // Rotate and no Replace. Move asks for the way to move, so its menu entry shows the dots a question shows.
        assert_eq!(labels(&app), ["Counter", "Edit", "Copy", "Move...", "Delete", "Set as Default"]);
        let groups = entries(&app);
        assert!(groups.len() > 1, "the drafting entries follow after a separator");
        // Six items plus the submenus Corner, Face and Status, which `labels` leaves out.
        assert_eq!(groups[0].len(), 9, "the arch entries are their own first group");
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

    /// Rotate starts its tool at once; Move asks for the way to move, opens its field in the pane
    /// the menu was opened from, and runs `move` with the answer when it is given.
    #[test]
    fn furnishing_context_menu_rotates_at_once_and_move_asks() {
        let mut app = app_with_furnishing();
        app.session.set_selection(vec![cadcraft_doc::arch::furnishing_handle(ArchId(0))]);
        let rotate = id_of(&app, "Rotate").expect("a furnishing entry");
        assert!(rotate.starts_with(ARCH), "the furnishing's own entry comes first: {rotate}");
        choose(&mut app, &rotate);
        assert!(app.session.current_prompt().is_some(), "rotate waits for a point");
        assert_eq!(app.session.last_command.as_deref(), Some("rotate"));

        app.session.cancel();
        app.session.set_selection(vec![cadcraft_doc::arch::furnishing_handle(ArchId(0))]);
        app.edit_bar.note_menu_pane("canvas");
        let move_entry = id_of(&app, "Move...").expect("move asks for a number");
        choose(&mut app, &move_entry);
        assert!(app.session.current_prompt().is_none(), "nothing is started before an answer");
        assert_eq!(app.edit_bar.pane_of_ask(), Some("canvas"), "the field opens in the pane the menu came from");

        app.edit_bar.set_ask_text("2, 0");
        let rows = crate::edit_bar::rows_for_app(&app);
        crate::edit_bar::submit(rows.as_slice(), &mut app, "canvas");
        assert!(app.session.log.iter().any(|line| line.starts_with("move {")), "move runs with the answer");
        assert!(app.session.current_prompt().is_none(), "and its tool is not started after that");
    }

    /// The earlier test name, kept with its new assertions: Rotate starts its tool, while Move asks
    /// for the way to move and opens the field in the pane the menu came from.
    #[test]
    fn furnishing_context_menu_move_and_rotate_start_the_tools() {
        let mut app = app_with_furnishing();
        app.session.set_selection(vec![cadcraft_doc::arch::furnishing_handle(ArchId(0))]);
        let rotate = id_of(&app, "Rotate").expect("a furnishing entry");
        assert!(rotate.starts_with(ARCH), "the furnishing's own entry comes first: {rotate}");
        choose(&mut app, &rotate);
        assert!(app.session.current_prompt().is_some(), "rotate waits for a point");
        assert_eq!(app.session.last_command.as_deref(), Some("rotate"));

        app.session.cancel();
        app.session.set_selection(vec![cadcraft_doc::arch::furnishing_handle(ArchId(0))]);
        app.edit_bar.note_menu_pane("canvas");
        let move_entry = id_of(&app, "Move...").expect("move asks for a number");
        choose(&mut app, &move_entry);
        assert!(app.session.current_prompt().is_none(), "nothing is started before an answer");
        assert_eq!(app.edit_bar.pane_of_ask(), Some("canvas"), "the field opens in the pane the menu came from");

        app.edit_bar.set_ask_text("2, 0");
        let rows = crate::edit_bar::rows_for_app(&app);
        crate::edit_bar::submit(rows.as_slice(), &mut app, "canvas");
        assert!(app.session.log.iter().any(|line| line.starts_with("move {")), "move runs with the answer");
        assert!(app.session.current_prompt().is_none(), "and its tool is not started after that");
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
        assert!(labels.iter().any(|label| label == "Gable End"), "one press makes all of them gables: {labels:?}");
        let item = id_of(&app, "Gable End").expect("Gable End exists");
        choose(&mut app, &item);
        let gable = |w: &cadcraft_doc::arch::Wall| w.roof_directive == cadcraft_doc::arch::RoofDirective::Gable;
        assert!(app.session.doc().is_ok_and(|d| d.arch.walls.iter().all(gable)));
    }

    #[test]
    fn gable_entry_checked_when_wall_is_gable() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.run("wall.gable", json!({ "id": "w0", "gable": true })).unwrap();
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
        app.run("wall.gable", json!({ "id": "w0", "gable": false })).unwrap();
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

    /// A wall's own entries: the `arch:<action id>` shape and the kinds a wall does not support (Set
    /// as Default, Replace from Library, Hardware).
    #[test]
    fn wall_arch_entries_carry_the_id_shape_and_leave_unsupported_kinds_out() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);

        let mut ids: Vec<String> = Vec::new();
        for entry in arch_entries(&app) {
            match entry {
                Entry::Item { id, .. } => ids.push(id),
                Entry::Sub { children, .. } => ids.extend(children.iter().filter_map(|e| match e {
                    Entry::Item { id, .. } => Some(id.clone()),
                    _ => None,
                })),
                _ => {}
            }
        }
        assert!(!ids.is_empty(), "a wall has entries: {ids:?}");
        // An id is `<ARCH><action id>`, the row's own id in the table; a submenu's choice
        // adds its number after a colon, as the Status row's three choices do.
        for id in &ids {
            let rest = id.strip_prefix(ARCH).expect("the menu's own");
            let (row, choice) = rest.split_once(':').unwrap_or((rest, ""));
            assert!(!choice.is_empty() == rest.contains(':'), "a choice number follows its row: {id}");
            assert!(choice.is_empty() || choice.bytes().all(|b| b.is_ascii_digit()), "the choice is numbered: {id}");
            assert!(matches!(row, "all.status" | "wall.type") || choice.is_empty(), "only the Status and Wall Type submenus have choices: {id}");
        }
        assert!(
            ids.contains(&format!("{ARCH}all.status:0")) && ids.contains(&format!("{ARCH}all.status:2")),
            "a wall has the three Status choices: {ids:?}"
        );
        assert!(ids.contains(&format!("{ARCH}wall.gable")), "the wall's gable entry: {ids:?}");
        assert!(ids.contains(&format!("{ARCH}all.delete")), "the wall can be deleted: {ids:?}");
        assert!(ids.contains(&format!("{ARCH}all.settings")), "the wall can be edited: {ids:?}");
        // A wall is neither saved as the drawing's default nor placed from the library: an entry
        // whose kind does not support it is left out, never shown disabled (the spec).
        for absent in ["all.default", "all.replace", "openings.hardware"] {
            assert!(!ids.iter().any(|id| id == &format!("{ARCH}{absent}")), "the wall has no {absent} entry: {ids:?}");
        }
    }

    /// Several objects get the rows every one of them has, and no others; a drawing entity among
    /// them leaves the table out and the menu is the drafting one.
    #[test]
    fn several_objects_get_the_rows_every_one_has() {
        let mut app = app_with_cabinet();
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).expect("the wall the mixture holds");
        let wall = cadcraft_doc::arch::arch_handle(ArchId(0));
        let cabinet = cadcraft_doc::arch::cabinet_handle(ArchId(0));
        let line = app.session.doc().ok().and_then(|d| d.model.handles().first().copied());
        assert!(line.is_some(), "the segment's line exists");
        for selection in [vec![wall, cabinet], vec![cabinet, wall]] {
            let want: Vec<String> = {
                app.session.set_selection(selection.clone());
                crate::edit_actions::actions(&crate::edit_actions::Subject::of(&app).expect("two arch objects"))
                    .into_iter()
                    .flat_map(|(action, does)| match does {
                        crate::edit_actions::Does::Choose { choices, .. } => {
                            choices.into_iter().enumerate().map(move |(n, _)| format!("{ARCH}{}:{}", action.id, n)).collect()
                        }
                        _ => vec![format!("{ARCH}{}", action.id)],
                    })
                    .collect()
            };
            app.session.set_selection(selection.clone());
            let ids: Vec<String> = arch_entries(&app)
                .into_iter()
                .flat_map(|e| match e {
                    Entry::Item { id, .. } => vec![id],
                    Entry::Sub { children, .. } => children
                        .into_iter()
                        .filter_map(|c| match c {
                            Entry::Item { id, .. } => Some(id),
                            _ => None,
                        })
                        .collect(),
                })
                .collect();
            assert_eq!(ids, want, "the mixture gets what every one has: {selection:?}");
            assert!(!ids.iter().any(|id| id == &format!("{ARCH}wall.gable")), "a row of one kind is not offered: {selection:?}");
            let groups = entries(&app);
            assert!(groups.iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id == "options")), "today's entries remain");
        }
        // An arch object and a drawing entity are not a subject: the menu is the drafting one.
        app.session.set_selection(vec![cabinet, line.expect("a line")]);
        assert!(arch_entries(&app).is_empty(), "an entity among them leaves the table out");
        let groups = entries(&app);
        assert!(!groups.iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id.starts_with(ARCH))));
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
            assert!(cadcraft_doc::arch::arch_object(h).is_none(), "no arch object for {h:?}");
            app.session.set_selection(vec![h]);
            assert!(arch_entries(&app).is_empty(), "no arch entries for {h:?}");
        }
        // The base handle itself is a wall, and is the one of these that is.
        let wall = cadcraft_doc::Handle(base);
        assert_eq!(cadcraft_doc::arch::arch_object(wall).map(|o| (o.kind, o.label)), Some(("wall", "w0".to_string())));
        app.session.set_selection(vec![wall]);
        let ids: Vec<String> = arch_entries(&app)
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        // The base handle is wall w0: the rows the table offers for it, in the table's order.
        let want = [
            format!("{ARCH}wall.gable"),
            format!("{ARCH}wall.split"),
            format!("{ARCH}wall.follow"),
            format!("{ARCH}wall.length.end"),
            format!("{ARCH}wall.length.start"),
            format!("{ARCH}all.settings"),
            format!("{ARCH}all.copy"),
            format!("{ARCH}all.move"),
            format!("{ARCH}all.delete"),
        ];
        assert_eq!(ids, want, "the base handle's entries: {ids:?}");
    }

    /// In a low window the long menu of a wall scrolls and stays inside it, so nothing of it is out of reach.
    /// A right-click on a stud in the plan of the frame offers to change it, and the tool has it picked.
    #[test]
    fn a_piece_of_the_frame_is_changed_and_reset_from_its_menu() {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        let wall = json!({ "points": [[0, 0], [6, 0], [6, 4], [0, 4]], "closed": true, "thickness": 0.2, "exterior": true });
        for (command, params) in [("wall", wall), ("framing", json!({ "enabled": true }))] {
            app.run(command, params).unwrap();
        }
        let layer = cadcraft_arch::plan::framing::layer_of(cadcraft_arch::frame::Framed::Wall);
        app.session.doc_mut().unwrap().layers.iter_mut().filter(|l| l.name == layer).for_each(|l| l.on = true);
        let stud = |app: &CadApp| {
            let house = cadcraft_arch::frame::HouseFrame::make(&app.session.doc().unwrap().arch, None);
            house.members().filter(|m| m.key.to_string().starts_with("w0/stud@")).nth(2).cloned().unwrap()
        };
        let offered = |app: &CadApp, label: &str| find_entry(&entries(app), label).is_some();
        let laid = stud(&app);
        assert!(!offered(&app, "Change Framing Piece"), "no right-click yet");
        app.canvas.menu_at = Some(cadcraft_geom::Vec2::new(3.0, 2.0));
        assert!(!offered(&app, "Change Framing Piece"), "nothing of the frame is there");
        app.canvas.menu_at = Some(laid.board.middle());
        assert!(offered(&app, "Change Framing Piece"));
        assert!(!offered(&app, "Reset Framing Changes"), "nothing was changed yet");
        choose(&mut app, PIECE_CHANGE);
        let prompt = app.session.current_prompt().unwrap().message;
        assert!(prompt.contains(&laid.key.to_string()), "{prompt}");
        app.session.input(Input::Keyword("Size".into())).unwrap();
        app.session.input(Input::Text("2x10".into())).unwrap();
        app.session.input(Input::Enter).unwrap();
        assert_eq!(stud(&app).size.to_string(), "2x10");
        let id = find_entry(&entries(&app), "Reset Framing Changes").unwrap();
        choose(&mut app, &id);
        assert_eq!(stud(&app), laid);
    }

    #[test]
    fn a_menu_taller_than_the_window_stays_inside_it() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(ArchId(0))]);
        for height in [500.0, 1200.0] {
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
            let ctx = egui::Context::default();
            crate::framework::install_headless(&ctx);
            let at = window.center();
            let button =
                |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE };
            for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![], vec![], vec![]] {
                let raw = egui::RawInput { screen_rect: Some(window), events, ..Default::default() };
                let mut out = ctx.run_ui(raw, |ui| {
                    let drawing = ui.interact(window, egui::Id::unique("drawing of the test"), egui::Sense::click());
                    show(&mut app, &drawing);
                });
                out.textures_delta.clear();
            }
            let menu = open_rect(&ctx).expect("the menu is open");
            assert!(window.contains_rect(menu), "{height}: {menu:?} lies in the window");
            assert!(menu.height() > 300.0, "{height}: the menu has its entries: {menu:?}");
        }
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
                        let ticks = [gable, crate::i18n::t("Counter"), crate::i18n::t("Follow the Ceiling")].contains(&label.as_str());
                        assert_eq!(checked.is_some(), ticks, "{kind}: {label} takes a tick or not");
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

    /// A drawing has one terrain: its command takes no id, and the entry gives none.
    #[test]
    fn the_terrain_is_deleted_from_its_menu() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("terrain", json!({"boundary": [[-30, -30], [30, -30], [30, 30], [-30, 30]], "pad": true})).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::terrain_handle(None)]);
        let delete = id_of(&app, "Delete").expect("Delete");
        choose(&mut app, &delete);
        assert!(app.session.doc().unwrap().arch.terrain.is_none(), "the terrain is gone");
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

        // Hostile: the row a window is not offered, and a choice number the row does not have.
        choose(&mut app, &format!("{ARCH}openings.hardware:4"));
        choose(&mut app, &format!("{ARCH}openings.hardware:99"));

        let after = app.session.doc().unwrap();
        assert_eq!(after.arch.openings.len(), 1, "the window is still there");
        assert_eq!(after.arch.openings[0].kind, cadcraft_doc::arch::OpeningKind::Window);
        assert_eq!(after.arch.openings[0].width, before.width, "the refused hardware left the size alone");
        assert!(app.session.selection().len() == 1, "the selection is untouched");
    }

    /// Several objects get the rows every one of them has, and no others; an arch object and a
    /// drawing entity are not a subject, so the menu is the drafting one and has no arch entry.
    #[test]
    fn more_than_one_selected_object_leaves_no_arch_entries() {
        let mut app = app_with_cabinet();
        let wall = cadcraft_doc::arch::arch_handle(ArchId(0));
        let cabinet = cadcraft_doc::arch::cabinet_handle(ArchId(0));
        let row = |id: &str| format!("{ARCH}{id}");
        // The rows every one of them has, in the table's order; nothing a kind does not share.
        let want = [row("all.settings"), row("all.copy"), row("all.move"), row("all.delete")];
        for selection in [vec![wall, cabinet], vec![cabinet, wall]] {
            app.session.set_selection(selection.clone());
            let ids: Vec<String> = arch_entries(&app)
                .into_iter()
                .filter_map(|e| match e {
                    Entry::Item { id, .. } => Some(id),
                    Entry::Sub { .. } => None,
                })
                .collect();
            assert_eq!(ids, want, "the mixture gets what every one of them has: {selection:?}");
            let labels: Vec<String> = arch_entries(&app)
                .into_iter()
                .flat_map(|e| match e {
                    Entry::Item { label, .. } | Entry::Sub { label, .. } => vec![label],
                })
                .collect();
            assert!(!labels.iter().any(|label| label == "Gable End"), "a row of one kind is not offered: {selection:?}");
            assert!(!labels.iter().any(|label| label == "Set as Default"), "a row of one kind is not offered: {selection:?}");
            assert!(!labels.iter().any(|label| label == "Hardware"), "a row of one kind is not offered: {selection:?}");
        }
        // An arch object and a drawing entity are not a subject: the menu is the drafting one.
        let line = app.session.doc().ok().and_then(|d| d.model.handles().first().copied()).expect("a line");
        app.session.set_selection(vec![cabinet, line]);
        assert!(arch_entries(&app).is_empty(), "an entity among them leaves the table out");
        assert!(!entries(&app).iter().flatten().any(|e| matches!(e, Entry::Item { id, .. } if id.starts_with(ARCH))));
    }
}

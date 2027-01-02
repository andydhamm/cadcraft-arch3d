//! The one table of what can be done with what is selected (phase 35).
//!
//! The right-click menu, the edit toolbar and the tests all read [`actions`], so a row is written
//! once in a kind's own file and nowhere else. A row names its kinds, whether it is offered for
//! several objects, an icon, a label, a tip, the command it runs and what a press does.

use cadcraft_doc::Handle;
use cadcraft_engine::find_command;
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::{CadApp, menus::UI_COMMANDS};

pub(crate) mod every;
pub(crate) mod frame;
pub(crate) mod openings;
pub(crate) mod roofs;
pub(crate) mod rooms;
pub(crate) mod status;
pub(crate) mod walls;

/// The kind name of a selection that is not one kind.
pub(crate) const MIXED: &str = "mixed";

/// A kind that holds for every kind, "mixed" among them.
pub(crate) const ALL: &[&str] = &["*"];

/// What is selected: the objects of one kind, or a mixture of them.
///
/// `None` when nothing is selected, when a drawing entity is among the objects (their menu is the
/// drafting one) or when no drawing is open.
pub(crate) struct Subject<'a> {
    /// The app the selection belongs to.
    pub app: &'a CadApp,
    /// The one kind of every selected object, or [`MIXED`].
    pub kind: &'static str,
    /// The objects' labels (`w0`), in selection order.
    pub ids: Vec<String>,
    /// The handles of the selected arch objects.
    pub handles: Vec<Handle>,
}

impl<'a> Subject<'a> {
    /// The selection as a subject, or `None` when it is not arch objects of any number of kinds.
    pub fn of(app: &'a CadApp) -> Option<Self> {
        let selection = app.session.selection();
        if selection.is_empty() {
            return None;
        }
        let doc = app.session.doc().ok()?;
        let mut kind: Option<&'static str> = None;
        let mut ids = Vec::with_capacity(selection.len());
        let mut handles = Vec::with_capacity(selection.len());
        for handle in selection.iter() {
            let object = cadcraft_doc::arch::arch_object(*handle)?;
            let this = kind_of(doc, object.kind, &object.label);
            match kind {
                None => kind = Some(this),
                Some(k) if k != this => kind = Some(MIXED),
                _ => {}
            }
            ids.push(object.label);
            handles.push(*handle);
        }
        Some(Self { app, kind: kind?, ids, handles })
    }

    /// The arch model the selection belongs to.
    pub fn model(&self) -> Option<&'a cadcraft_doc::arch::ArchModel> {
        Some(&self.app.session.doc().ok()?.arch)
    }

    /// The subject of the 3D pane: the selection when there is one, and otherwise the saved camera the
    /// pane has loaded, with its name as the id.
    pub fn in_view3d(app: &'a CadApp) -> Option<Self> {
        if !app.session.selection().is_empty() {
            return Self::of(app);
        }
        let model = &app.session.doc().ok()?.arch;
        let name = model.active_camera.clone()?;
        model.camera_by_name(&name)?;
        Some(Self { app, kind: "camera", ids: vec![name], handles: Vec::new() })
    }

    /// The single selected object's label, or `None` for several.
    pub fn one(&self) -> Option<&str> {
        match self.ids.len() {
            1 => Some(self.ids[0].as_str()),
            _ => None,
        }
    }
}

/// The kind a selected object is offered rows for: an opening is named after its kind, and an
/// object of several kinds is [`MIXED`].
fn kind_of(doc: &cadcraft_doc::Drawing, kind: &'static str, id: &str) -> &'static str {
    if kind != "opening" {
        return kind;
    }
    let Some(opening) = doc.arch.openings.iter().find(|o| cadcraft_doc::arch::opening_label(o.id) == id) else {
        return "opening";
    };
    match opening.kind {
        cadcraft_doc::arch::OpeningKind::Door => "door",
        cadcraft_doc::arch::OpeningKind::Window => "window",
        _ => "opening",
    }
}

/// What a value a row asks for is measured in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    /// A distance in the drawing's units.
    Length,
    /// A plain number.
    Number,
    /// A point.
    Vector,
}

/// What a press does.
#[derive(Clone)]
pub(crate) enum Does {
    /// Greyed, and why (English, a sentence without a full stop).
    No(&'static str),
    /// Run a command with these params.
    Run {
        /// The command to run.
        command: &'static str,
        /// Its params.
        params: Value,
        /// A tick on the row, when it is a toggle.
        checked: Option<bool>,
    },
    /// Start the interactive tool; it acts on the selection.
    Start(&'static str),
    /// Run the command with `at`, the place clicked last; without one, or when the command refuses
    /// it, start its tool.
    Here {
        /// The command to run.
        command: &'static str,
        /// Its params, without the place.
        params: Value,
        /// What `at` is, for the toolbar's tip.
        at: &'static str,
    },
    /// A submenu: the same command, asked for one of these.
    Choose {
        /// The command every choice runs.
        command: &'static str,
        /// (label, tick, what that choice does).
        choices: Vec<(String, Option<bool>, Does)>,
    },
    /// Ask for a number and run the command with it under `key` (`params` has the rest).
    Ask {
        /// The command to run.
        command: &'static str,
        /// Its params, without the asked value.
        params: Value,
        /// The param the answer goes into.
        key: &'static str,
        /// What the answer is measured in.
        unit: Unit,
        /// The value in force now, shown as the prompt's default.
        value: String,
    },
}

impl Does {
    /// The command this does runs, or would run when greyed; `None` for [`Does::No`].
    pub fn command(&self) -> Option<&'static str> {
        match self {
            Does::No(_) => None,
            Does::Run { command, .. } | Does::Here { command, .. } | Does::Ask { command, .. } | Does::Choose { command, .. } => Some(command),
            Does::Start(command) => Some(command),
        }
    }
}

/// One row of the table.
pub struct Action {
    /// Its id, unique in the table.
    pub id: &'static str,
    /// What the bar shows.
    pub label: &'static str,
    /// What it is for, shown as a tip.
    pub tip: &'static str,
    /// Its picture.
    pub icon: Icon,
    /// The kinds it is offered for; [`ALL`] holds for every kind and for [`MIXED`].
    pub kinds: &'static [&'static str],
    /// Whether it is offered for several objects at once.
    pub several: bool,
    /// The command it runs: a greyed row still names the one it would run.
    pub command: &'static str,
    /// What a press does, from what is selected.
    pub does: fn(&Subject) -> Does,
}

impl Action {
    /// The command this row runs; the command of a greyed row is the one it would run.
    pub fn command_of(&self, _subject: &Subject) -> &'static str {
        self.command
    }
}

/// The menu label of a row: `all.settings` is the menu's "Edit".
pub(crate) fn menu_label(action: &Action) -> &'static str {
    if action.id == "all.settings" { "Edit" } else { action.label }
}

/// The rows of every file, in order: openings, walls, rooms, roofs, frame, status, every.
pub(crate) fn table() -> impl Iterator<Item = &'static Action> {
    [openings::ROWS, walls::ROWS, rooms::ROWS, roofs::ROWS, frame::ROWS, status::ROWS, every::ROWS].into_iter().flatten()
}

/// The rows of [`table`] the subject is offered for, and only those marked [`Action::several`] when more than one object
/// is selected.
pub(crate) fn actions(subject: &Subject) -> Vec<(&'static Action, Does)> {
    let mut out = Vec::new();
    for action in table() {
        let offered = action.kinds.iter().any(|k| *k == ALL[0] || *k == subject.kind);
        if !offered || (subject.ids.len() > 1 && !action.several) {
            continue;
        }
        out.push((action, (action.does)(subject)));
    }
    out
}

/// What `command` does with the selection: `Run` with `id` put into the params for one object, and
/// `arch.each` over all of them for several. Until `arch.each` is there, several objects get
/// [`Does::No`].
pub(crate) fn edit(subject: &Subject, command: &'static str, params: Value) -> Does {
    match subject.one() {
        Some(id) => {
            let mut params = params;
            if let Some(map) = params.as_object_mut() {
                map.insert("id".to_string(), json!(id));
            }
            Does::Run { command, params, checked: None }
        }
        None => {
            if find_command("arch.each").is_some() {
                Does::Run { command: "arch.each", params: json!({ "command": command, "ids": subject.ids, "params": params }), checked: None }
            } else {
                Does::No("Select one object")
            }
        }
    }
}

/// Whether running `command` takes the selection away with it.
fn deletes(command: &str) -> bool {
    command == "erase.selection" || command.ends_with(".delete")
}

/// Do what a row does: `Run`, `Here` and `Start` write what they run to the command history and
/// run it, an error is echoed, and the selection is cleared after a deletion. `Choose` and `Ask` do
/// nothing here: whoever shows them does.
pub(crate) fn press(app: &mut CadApp, does: &Does) {
    match does {
        Does::No(_) | Does::Choose { .. } | Does::Ask { .. } => {}
        Does::Start(command) => {
            app.session.echo(command.to_string());
            app.start(command);
        }
        Does::Here { command, params, .. } => {
            let Some(at) = app.edit_bar.place() else {
                app.session.echo(command.to_string());
                app.start(command);
                return;
            };
            let mut params = params.clone();
            if let Some(map) = params.as_object_mut() {
                map.insert("at".to_string(), json!(at));
            }
            app.session.echo(format!("{command} {params}"));
            if app.run(command, params).is_err() {
                app.start(command);
            }
        }
        Does::Run { command, params, .. } => {
            app.session.echo(format!("{command} {params}"));
            let _ = app.run(command, params.clone());
            if deletes(command) {
                app.session.set_selection(Vec::new());
            }
        }
    }
}

/// Whether `id` names a command of the engine or of the app itself.
pub(crate) fn known(command: &str) -> bool {
    find_command(command).is_some() || UI_COMMANDS.iter().any(|(id, ..)| *id == command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_menu;
    use crate::menus;
    use cadcraft_doc::{ArchId, Handle};

    fn app_with_cabinet() -> CadApp {
        let mut s = cadcraft_engine::Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [1.0, 1.0], "width": 0.6})).expect("a cabinet");
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("a wall");
        s.execute("line", &json!({"points": [[0.0, 0.0], [5.0, 5.0]]})).expect("a line");
        CadApp::new(s, crate::Services::default())
    }

    fn rows() -> Vec<&'static Action> {
        openings::ROWS
            .iter()
            .chain(walls::ROWS.iter())
            .chain(rooms::ROWS.iter())
            .chain(roofs::ROWS.iter())
            .chain(frame::ROWS.iter())
            .chain(status::ROWS.iter())
            .chain(every::ROWS.iter())
            .collect()
    }

    /// Every row names a command that is registered, an icon, a label and a tip, and the command it
    /// names is the one its `does` names.
    #[test]
    fn every_action_names_a_registered_command_an_icon_and_a_tip() {
        let mut app = app_with_cabinet();
        for action in rows() {
            assert!(known(action.command), "{}: {} is not a command", action.id, action.command);
            assert!(!action.label.is_empty(), "{} has no label", action.id);
            assert!(!action.tip.is_empty(), "{} has no tip", action.id);
            assert!(
                matches!(
                    action.icon,
                    Icon::Properties
                        | Icon::Copy
                        | Icon::Move
                        | Icon::Erase
                        | Icon::ArchMolding
                        | Icon::Hatch
                        | Icon::ArchCeiling
                        | Icon::ArchLightSet
                        | Icon::ArchLabel
                        | Icon::ArchFill
                        | Icon::ArchCabinet
                        | Icon::ArchCountertop
                        | Icon::MakeCurrent
                        | Icon::Rotate
                        | Icon::Gear
                        | Icon::Import
                        | Icon::ArchWindow
                        | Icon::ArchRoof
                        | Icon::ArchShutter
                        | Icon::ArchWindowBox
                        | Icon::ArchCorner
                        | Icon::ArchGutter
                        | Icon::ArchDormer
                        | Icon::ArchSkylight
                        | Icon::Lengthen
                        | Icon::ArchSplit
                        | Icon::ArchWall
                        | Icon::ArchRailing
                        | Icon::ArchStair
                        | Icon::ArchBeam
                        | Icon::ArchSheet
                        | Icon::ZoomFit
                        | Icon::ArchCamera
                        | Icon::Restore
                ),
                "{}: icon",
                action.id
            );
            // A row for every kind is shown against one object of a kind of its own.
            let kind = action.kinds.iter().find(|k| **k != ALL[0]).copied();
            app.session.set_selection(match kind {
                Some("cabinet") => vec![cabinet_handle(ArchId(0))],
                _ => vec![wall_handle(ArchId(0))],
            });
            if let Some(command) = (action.does)(&Subject::of(&app).expect("a subject")).command() {
                assert_eq!(command, action.command, "{}: the row and its press name different commands", action.id);
            }
        }
    }

    fn cabinet_handle(id: ArchId) -> Handle {
        cadcraft_doc::arch::cabinet_handle(id)
    }

    fn wall_handle(id: ArchId) -> Handle {
        cadcraft_doc::arch::arch_handle(id)
    }

    /// A roof offers its gutters and the dormer tools; a dormer can be deleted; a
    /// window offers the corner join and the take-apart.
    #[test]
    fn the_phase_40_details_have_rows_for_their_selection() {
        let mut s = cadcraft_engine::Session::new();
        s.execute(
            "wall",
            &json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true }),
        )
        .expect("a wall");
        s.execute("roofauto", &json!({ "style": "gable", "pitch": 6 })).expect("a roof");
        s.execute("window", &json!({ "wall": "w0", "offset": 5.0, "width": 1.2, "height": 1.2, "sill": 0.9 })).expect("a window");
        s.execute("dormer", &json!({ "at": [5.0, 0.8] })).expect("a dormer");
        let mut app = CadApp::new(s, crate::Services::default());
        let offered = |app: &mut CadApp, handle: Handle| -> Vec<&'static str> {
            app.session.set_selection(vec![handle]);
            actions(&Subject::of(app).expect("a subject")).iter().map(|(a, _)| a.id).collect()
        };
        let roof = offered(&mut app, cadcraft_doc::arch::roof_handle(ArchId(0)));
        for id in ["roofs.gutters", "roof.dormer", "roof.skylight"] {
            assert!(roof.contains(&id), "a roof offers {id}: {roof:?}");
        }
        let dormer = offered(&mut app, cadcraft_doc::arch::dormer_handle(ArchId(0)));
        assert!(dormer.contains(&"roofs.dormerDelete"), "a dormer can be deleted: {dormer:?}");
        let window = offered(&mut app, cadcraft_doc::arch::opening_handle(ArchId(0)));
        for id in ["openings.shutters", "openings.windowBox", "openings.corner", "openings.uncorner"] {
            assert!(window.contains(&id), "a window offers {id}: {window:?}");
        }
    }

    /// No id is offered twice.
    #[test]
    fn action_ids_are_unique() {
        let mut ids: Vec<&str> = rows().iter().map(|a| a.id).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count, "an id is offered twice: {ids:?}");
    }

    /// What the menu offers is what the table offers.
    #[test]
    fn the_menu_and_the_table_offer_the_same() {
        let mut app = app_with_cabinet();
        app.session.set_selection(vec![cabinet_handle(ArchId(0))]);
        let subject = Subject::of(&app).expect("a cabinet is selected");
        let table: Vec<String> = actions(&subject)
            .into_iter()
            .filter(|(_, does)| !matches!(does, Does::No(_)))
            .flat_map(|(action, does)| match does {
                Does::Choose { choices, .. } => {
                    std::iter::once(menu_label(action).to_string()).chain(choices.into_iter().map(|(label, _, _)| label)).collect()
                }
                Does::Ask { .. } => vec![context_menu::ask_label(action)],
                _ => vec![menu_label(action).to_string()],
            })
            .collect();
        let menu: Vec<String> = context_menu::arch_entries(&app)
            .into_iter()
            .flat_map(|e| match e {
                menus::Entry::Item { label, .. } => vec![label],
                menus::Entry::Sub { label, children } => std::iter::once(label)
                    .chain(children.into_iter().filter_map(|c| match c {
                        menus::Entry::Item { label, .. } => Some(label),
                        menus::Entry::Sub { .. } => None,
                    }))
                    .collect(),
            })
            .collect();
        assert!(!table.is_empty(), "the cabinet has rows");
        assert_eq!(menu, table, "the menu and the table offer different things");
    }

    /// Objects of two kinds get what every one of them has, and nothing else.
    #[test]
    fn a_mixed_selection_gets_what_every_object_has() {
        let mut app = app_with_cabinet();
        app.session.set_selection(vec![wall_handle(ArchId(0)), cabinet_handle(ArchId(1))]);
        let subject = Subject::of(&app).expect("two objects are selected");
        assert_eq!(subject.kind, MIXED);
        let offered = actions(&subject);
        assert!(!offered.is_empty(), "a mixture still has rows");
        for (action, _) in &offered {
            // Status is the one row named for mixtures: every status kind shares it, and it
            // is greyed when one of them has no status.
            assert!(action.id == "all.status" || action.kinds.iter().any(|k| *k == ALL[0]), "{} is not offered for a mixture", action.id);
            assert!(action.several, "{} is not offered for several objects", action.id);
        }
        // A drawing entity among them leaves the table out: their menu is the drafting one.
        let line = app.session.doc().ok().and_then(|d| d.model.handles().first().copied());
        app.session.set_selection(vec![cabinet_handle(ArchId(0)), line.expect("a line")]);
        assert!(Subject::of(&app).is_none(), "an arch object and an entity are not a subject");
        assert!(context_menu::arch_entries(&app).is_empty());
    }
}

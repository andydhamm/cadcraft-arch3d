//! The project browser panel (phase 36): floors, plan views, elevations and sections, cameras,
//! sheets and other layouts, schedules, framing drawings and saved views, each once and with a
//! name of its own.
//!
//! This ground segment leaves it empty: the panel says that it is not available yet until the
//! segments that fill it in land.

use serde_json::{Value, json};

use crate::CadApp;

/// The panel's state. Not saved: it is read from the drawing every frame.
#[derive(Clone, Debug, Default)]
pub struct State {}

/// Keys of the running browser (walk the tree, open an item, rename). Nothing yet.
pub fn take_keys(app: &mut CadApp, ctx: &egui::Context) {
    let _ = (app, ctx);
}

/// The panel's body: the browser is not available yet. It scrolls itself, so no scroll area is put
/// round it.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let _ = app;
    ui.label(crate::tl!("Not yet"));
}

/// `ui.inspect`'s `projectBrowser`: `null` while the panel is not shown, else the items it lists.
pub fn inspect(app: &CadApp) -> Value {
    if !app.ui.docking.layout().contains(&crate::docking::Panel::Project) {
        return Value::Null;
    }
    json!({"items": []})
}

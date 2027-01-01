//! Toolbars (phase 36): five places (the tool bar, the three Tool Sets tabs and the edit toolbar),
//! each with the program's bar and any number of the user's own. Only what differs from the
//! program is stored, so someone who changed nothing has no new line in the settings file and sees
//! what they saw.
//!
//! This ground segment holds what the phase's segments build on: the saved bars, the window that
//! customizes them and what `ui.inspect` reports. Nothing is stored yet.

pub(crate) mod dialog;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::CadApp;

/// The user's toolbars, saved with the interface. Empty here: only what differs from the program's
/// bars is stored, and a tool a later version adds turns up on a changed program's bar, never on an
/// own one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bars {}

/// `ui.toolbars`: the toolbars of the drawing. Nothing is stored yet, so it says so.
pub fn command(app: &mut CadApp, params: &Value) -> Result<Value, String> {
    let _ = (app, params);
    Err("toolbars: not available yet".to_string())
}

/// The five places a toolbar can live in, in the order they are shown.
const PLACES: [&str; 5] = ["toolBar", "draftingTab", "homeDesignTab", "modelingTab", "editBar"];

/// `ui.inspect`'s `toolbars`: each place with the number of the user's own toolbars it holds, in
/// the order the places are. Nothing is stored yet, so every count is 0.
pub fn inspect(app: &CadApp, ctx: &egui::Context) -> Value {
    let _ = (app, ctx);
    Value::Array(PLACES.iter().map(|place| json!({"place": place, "own": 0})).collect())
}

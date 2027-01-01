//! The Customize Toolbars... window (phase 36): the five places, each with the program's bar and
//! the user's own toolbars under it.
//!
//! This ground segment leaves it empty: it says that it is not available yet.

use serde_json::Value;

use crate::CadApp;

/// The window's state while it is open. Not saved.
#[derive(Clone, Debug, Default)]
pub struct State {}

/// Draw the window while `app.ui.dialog` names `toolbars` (dialogs.rs).
pub fn show(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let _ = app;
    egui::Window::new(crate::tl!("Customize Toolbars..."))
        .id(egui::Id::unique("Customize Toolbars"))
        .open(open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label(crate::tl!("Not yet"));
        });
}

/// `ui.inspect`'s `toolbarDialog`: `null` while the window is closed.
pub fn inspect(app: &CadApp) -> Value {
    let _ = app;
    Value::Null
}

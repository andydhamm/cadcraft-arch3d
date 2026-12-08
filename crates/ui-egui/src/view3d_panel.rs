//! The 3D view as a dock panel: the electrical tool row and the viewport, beside the plan.

use crate::{electrical_tools, i18n, pane3d};

/// Draw the panel body: sync the scene with the drawing, the tool row, the viewport and the clicks it reports.
pub(crate) fn body(app: &mut crate::CadApp, ui: &mut egui::Ui) {
    // Rebuilds only when the arch model's revision (or the document) changed.
    app.sync_view3d();
    ui.horizontal_wrapped(|ui| {
        electrical_tools::light_set_chooser(ui, &mut app.session, &mut app.electrical);
        for info in electrical_tools::TOOLS {
            let on = app.electrical.armed == Some(info.tool);
            if ui.selectable_label(on, i18n::t(info.label)).clicked() {
                app.electrical.armed = if on { None } else { Some(info.tool) };
            }
        }
    });
    pane3d::draw(ui, &mut app.pane3d);
    if let Some(resp) = app.pane3d.menu_response.take() {
        crate::context_menu::show_in_3d(app, &resp);
    }
    // An armed electrical tool owns the click, a miss included: it must not clear the selection.
    if app.electrical.armed.is_some() {
        app.pane3d.cancel_miss();
    }
    // An armed outlet or switch tool takes the click: the face struck gives the side.
    if let Some(electrical_tools::Tool::Device(kind)) = app.electrical.armed
        && let Some(click) = app.pane3d.click.take()
    {
        match electrical_tools::pane_place(&mut app.session, kind, &click) {
            Ok(_) => app.electrical.note.clear(),
            Err(e) => {
                app.electrical.note = e.clone();
                app.session.echo(e);
            }
        }
        ui.ctx().request_repaint();
    }
    // A 3D click becomes the 2D selection: take the struck handle and wake the
    // canvas so it repaints with the new selection.
    if pane3d::apply_pick(&mut app.pane3d, &mut app.session).is_some() {
        ui.ctx().request_repaint();
    }
    if pane3d::apply_look(&mut app.pane3d, &mut app.session) > 0 {
        ui.ctx().request_repaint();
    }
}

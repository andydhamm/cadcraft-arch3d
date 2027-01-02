//! The 3D view as a dock panel: the viewport and its controls, beside the plan.

use crate::{electrical_tools, pane3d, picture};

/// Draw the panel body: sync the scene with the drawing, the controls, the viewport and the clicks it reports.
pub(crate) fn body(app: &mut crate::CadApp, ui: &mut egui::Ui) {
    let area = ui.max_rect();
    // Rebuilds only when the arch model's revision (or the document) changed.
    app.sync_view3d();
    if app.picture.is_shown() {
        picture::body(app, ui);
        return;
    }
    app.pane3d.picture_label = picture::button_label(app);
    // The light-set picker sits in the More menu, so it never adds a row above the picture.
    let (session, electrical, picture) = (&mut app.session, &mut app.electrical, &mut app.picture);
    pane3d::draw_with(ui, &mut app.pane3d, |ui| {
        ui.horizontal(|ui| electrical_tools::light_set_chooser(ui, session, electrical));
        picture::settings(ui, session, picture);
    });
    if std::mem::take(&mut app.pane3d.picture_pressed) {
        picture::pressed(app, ui.ctx());
    }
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
    if let Some(click) = &app.pane3d.click {
        app.edit_bar.note_place([click.point.x, click.point.y]);
    }
    // A 3D click becomes the 2D selection: take the struck handle and wake the
    // canvas so it repaints with the new selection.
    if pane3d::apply_pick(&mut app.pane3d, &mut app.session).is_some() {
        ui.ctx().request_repaint();
    }
    if pane3d::apply_look(&mut app.pane3d, &mut app.session) > 0 {
        ui.ctx().request_repaint();
    }
    // The bar of the same selection, over the bottom of the picture; not while one is being traced.
    if !app.picture.is_shown() {
        crate::edit_bar::show(app, ui, "view3d", area);
    }
}

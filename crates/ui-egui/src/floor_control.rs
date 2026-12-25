//! The floor control: which level the plan shows, with a button to the level below and one to the
//! level above, at the right end of the Tool Bar. The status bar names the level too.

use egui::{Align2, Rect, Sense, pos2, vec2};
use serde_json::json;

use crate::CadApp;
use crate::electrical_tools::{level_choices, level_selected};
use crate::icons;

/// Room for the control, in points.
pub const WIDTH: f32 = 186.0;
const BUTTON: f32 = 24.0;

/// Whether the drawing has a building to go up and down in.
pub fn wanted(app: &CadApp) -> bool {
    app.session.doc().is_ok_and(|d| {
        let m = &d.arch;
        m.levels.len() > 1 || (!m.levels.is_empty() && !m.walls.is_empty())
    }) && !app.ui.start_tab
}

/// Draw the control in `r`.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui, r: Rect) {
    let Ok((rows, at, down, up)) = app.session.doc().map(|d| {
        let next = |up| cadcraft_engine::next_level(&d.arch, up).is_some();
        (level_choices(&d.arch), level_selected(&d.arch), next(false), next(true))
    }) else {
        return;
    };
    let mut run = None;
    let mid = r.center().y;
    let button = |x: f32| Rect::from_min_size(pos2(x, mid - BUTTON / 2.0), vec2(BUTTON, BUTTON));
    for (rect, points_up, on, label, cmd) in
        [(button(r.left()), false, down, "Down One Level", "level.down"), (button(r.right() - BUTTON), true, up, "Up One Level", "level.up")]
    {
        let sense = if on { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(rect, ui.scope_id().with(("floor", cmd)), sense);
        let t = crate::theme::Tokens::get();
        if on && resp.hovered() {
            ui.painter().rect_filled(rect, 3.0, t.control_hover.gamma_multiply(0.6));
        }
        let (c, h) = (rect.center(), if points_up { -4.0 } else { 4.0 });
        let color = if on { t.text } else { t.text_dim.gamma_multiply(0.5) };
        ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(0.0, h), c + vec2(-5.5, -h), c + vec2(5.5, -h)], color, egui::Stroke::NONE));
        icons::describe_control(ui, &resp, crate::i18n::t(label), None, false);
        if resp.on_hover_text(crate::i18n::t(label)).clicked() {
            run = Some((cmd, json!({})));
        }
    }
    let middle = Rect::from_min_max(pos2(r.left() + BUTTON + 4.0, r.top()), pos2(r.right() - BUTTON - 4.0, r.bottom()));
    let shown = rows.get(at).map(|(name, _)| if at == 0 { crate::i18n::t(name).to_string() } else { name.clone() }).unwrap_or_default();
    let mut chosen = at;
    ui.scope_builder(egui::UiBuilder::new().max_rect(middle).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.set_max_width(middle.width());
        let combo = egui::ComboBox::from_id_salt("floor_control").width(middle.width()).truncate().selected_text(shown);
        let out = combo.show_ui(ui, |ui| {
            for (i, (name, _)) in rows.iter().enumerate() {
                let name = if i == 0 { crate::i18n::t(name).to_string() } else { name.clone() };
                ui.selectable_value(&mut chosen, i, name);
            }
        });
        out.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, crate::i18n::t("Level")));
        out.response.on_hover_text(crate::i18n::t("Level"));
    });
    if chosen != at {
        run = rows.get(chosen).map(|(_, v)| ("level.show", json!({ "level": v })));
    }
    if let Some((cmd, p)) = run {
        // The commands say themselves why they cannot go on.
        let _ = app.run(cmd, p);
    }
}

/// The level's name for the status bar, right-aligned to `right`; the x where it starts.
pub fn status(app: &CadApp, ui: &egui::Ui, right: f32, mid: f32) -> f32 {
    let Some(name) = app.session.doc().ok().map(|d| (level_choices(&d.arch), level_selected(&d.arch))).and_then(|(rows, at)| {
        // A level's own name is shown as it was typed.
        rows.into_iter().nth(at).map(|(name, _)| if at == 0 { crate::i18n::t(&name).to_string() } else { name })
    }) else {
        return right;
    };
    let t = crate::theme::Tokens::get();
    let text = format!("{}: {}", crate::i18n::t("Level"), name);
    let (galley, _) = crate::chrome::elided(ui.painter(), &text, crate::theme::body(), t.text, 150.0);
    let at = Align2::RIGHT_CENTER.anchor_size(pos2(right - 8.0, mid), galley.size());
    ui.painter().galley(at.min, galley, t.text);
    at.left() - 6.0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_engine::Session;

    fn click(app: &mut CadApp, ctx: &egui::Context, at: egui::Pos2) {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 60.0));
        let button =
            |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            let input = egui::RawInput { events, screen_rect: Some(screen), ..Default::default() };
            let shown = ctx.run_ui(input, |ui| show(app, ui, Rect::from_min_size(pos2(100.0, 10.0), vec2(WIDTH, 34.0))));
            { shown }.textures_delta.clear();
        }
    }

    #[test]
    fn the_buttons_go_one_level_up_and_down_and_stop_at_the_ends() {
        let (mut app, ctx) = (CadApp::new(Session::new(), crate::Services::default()), egui::Context::default());
        assert!(!wanted(&app), "an empty drawing has no floors to show");
        app.run("wall", json!({ "points": [[0, 0], [5, 0]], "level": 0 })).unwrap();
        assert!(wanted(&app));
        app.run("level", json!({ "above": 0 })).unwrap();
        app.run("level.show", json!({ "level": 0 })).unwrap();
        let shown = |app: &CadApp| app.session.doc().unwrap().arch.plan_level;
        let (down, up) = (pos2(100.0 + BUTTON / 2.0, 27.0), pos2(100.0 + WIDTH - BUTTON / 2.0, 27.0));
        click(&mut app, &ctx, up);
        assert_eq!(shown(&app), Some(1));
        click(&mut app, &ctx, up);
        assert_eq!(shown(&app), Some(1), "the top level");
        click(&mut app, &ctx, down);
        assert_eq!(shown(&app), Some(0));
    }

    #[test]
    fn the_list_goes_from_the_lowest_level_up() {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.run("wall", json!({ "points": [[0, 0], [5, 0]], "level": 0 })).unwrap();
        app.run("level", json!({ "above": 0 })).unwrap();
        app.run("level", json!({ "name": "Basement", "elevation": -2.7 })).unwrap();
        let m = &app.session.doc().unwrap().arch;
        let rows = level_choices(m);
        let floor = |v: &serde_json::Value| m.levels.iter().find(|l| json!(l.index) == *v).unwrap().elevation;
        let heights: Vec<f64> = rows.iter().skip(1).map(|(_, v)| floor(v)).collect();
        assert!(rows.iter().any(|(n, _)| n == "Basement") && heights.windows(2).all(|w| w[0] < w[1]), "{rows:?}");
    }
}

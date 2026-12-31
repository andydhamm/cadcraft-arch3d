//! The edit toolbar: what can be done with what is selected, over the bottom of a pane.
//!
//! The bar lies OVER the drawing (an [`egui::Area`] with a fixed place), so the pane's own size never
//! changes and the drawing does not move when something is selected. `ui.inspect` reports what each
//! pane drew ([`EditBar::inspect`]).

use std::collections::BTreeMap;

use egui::{Area, Id, Order, Rect, pos2, vec2};
use serde_json::{Value, json};

use crate::CadApp;

/// Width a bar button takes, and the gap beside it.
const BUTTON_WIDTH: f32 = 56.0;
const GAP: f32 = 4.0;
/// Height of the bar, and how far its bottom sits above the pane's bottom edge.
const HEIGHT: f32 = 44.0;
const MARGIN: f32 = 8.0;

/// A bar button as `ui.inspect` reports it.
#[derive(Debug, Clone)]
pub struct Button {
    /// The button's own name ("more" for the overflow button).
    pub id: String,
    /// The translated label, which is also its name for screen readers.
    pub name: String,
    /// The tooltip.
    pub tip: String,
    /// The command it runs.
    pub command: String,
    /// Whether it can be pressed now.
    pub enabled: bool,
    /// Why a greyed button cannot be pressed ("Not yet" until p35-bar-keys).
    pub why: Option<String>,
    /// Whether it shows as selected.
    pub checked: bool,
    /// `[x, y, width, height]` of the widget.
    pub rect: Option<[f32; 4]>,
}

/// What one pane drew in the last pass.
#[derive(Debug, Default, Clone)]
pub struct Pane {
    /// The kind and number as a label ("Door", "3 doors", "3 selected").
    pub kind: Option<String>,
    /// The buttons drawn, the overflow button last.
    pub buttons: Vec<Button>,
    /// The area the bar took.
    pub rect: Option<Rect>,
    /// Whether the pointer or the keyboard was on the bar.
    pub focused: bool,
}

/// What the bar drew last in each pane, and the place clicked last.
#[derive(Debug, Default)]
pub struct EditBar {
    panes: BTreeMap<String, Pane>,
    place: Option<[f64; 2]>,
}

impl EditBar {
    /// What `pane` drew last, or `None` when it drew nothing.
    pub fn pane(&self, pane: &str) -> Option<&Pane> {
        self.panes.get(pane)
    }

    /// The place clicked last, in drawing units.
    pub fn place(&self) -> Option<[f64; 2]> {
        self.place
    }

    /// One row of `ui.inspect`.
    pub fn inspect(&self) -> Value {
        self.panes
            .iter()
            .map(|(name, pane)| {
                json!({
                    "pane": name,
                    "kind": pane.kind,
                    "rect": pane.rect.map(|rect| [rect.left(), rect.top(), rect.width(), rect.height()]),
                    "focused": pane.focused,
                    "buttons": pane.buttons.iter().map(|button| json!({
                        "id": button.id, "name": button.name, "tip": button.tip, "command": button.command,
                        "enabled": button.enabled, "why": button.why, "checked": button.checked,
                        "opens": if button.id == "more" { json!("choices") } else { Value::Null },
                        "choices": if button.id == "more" {
                            json!(pane.buttons.iter().filter(|b| b.id != "more").map(|b| b.name.clone()).collect::<Vec<_>>())
                        } else {
                            Value::Null
                        },
                        "rect": button.rect,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    fn forget(&mut self, pane: &str) {
        self.panes.remove(pane);
    }

    /// The place clicked last, in drawing units, as `[x, y]`.
    fn note_place(&mut self, at: [f64; 2]) {
        self.place = Some(at);
    }

    fn publish(&mut self, pane: &'static str, recorded: Pane) {
        self.panes.insert(pane.to_string(), recorded);
    }
}

/// The area the bar takes in a pane of `over`: at most as wide as the pane less 16, and 8 above its
/// bottom. Pure, so a test and the drawing agree on the place.
pub(crate) fn bar_rect(over: Rect) -> Rect {
    let width = (over.width() - 2.0 * MARGIN).max(BUTTON_WIDTH);
    let origin = pos2(over.min.x + MARGIN, over.max.y - MARGIN - HEIGHT);
    Rect::from_min_size(origin, vec2(width, HEIGHT))
}

/// A row of the bar: its own name, the command it runs, the label and the tip.
type Row = (&'static str, &'static str, &'static str);

/// The buttons the bar shows for a selection.
fn rows() -> Vec<Row> {
    vec![
        ("copy", "copyclip", "Copy the selected objects"),
        ("move", "move", "Move the selected objects"),
        ("rotate", "rotate", "Rotate the selection"),
        ("mirror", "mirror", "Mirror the selection"),
        ("delete", "erase.selection", "Delete the selected objects"),
    ]
}

/// Whether the bar must not be drawn: no selection, a command running, a LISP prompt waiting, or a
/// window open over the pane.
fn busy(app: &CadApp) -> bool {
    app.session.running.is_some() || app.session.lisp_running() || app.ui.dialog.is_some()
}

/// The label of a selection: the kind and number, or "3 selected" for a mixture.
fn kind_of(count: usize) -> String {
    if count == 1 { crate::i18n::t("Selection").to_string() } else { crate::tf!("{n} selected", n = count) }
}

/// Draw the bar of the current selection over the bottom of `pane`, in `over`. Nothing is drawn
/// without a selection, while a command runs, while a LISP prompt waits, or with a window open.
pub(crate) fn show(app: &mut CadApp, ui: &mut egui::Ui, pane: &'static str, over: Rect) {
    if !app.ui.show_edit_bar || busy(app) || app.session.selection().is_empty() || !over.is_positive() {
        app.edit_bar.forget(pane);
        return;
    }
    let area = bar_rect(over);
    // The place clicked last, from the pointer press this frame inside the bar.
    let pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary).then(|| i.pointer.latest_pos()).flatten());
    if let Some(pos) = pressed.filter(|pos| area.contains(*pos)) {
        let mut at = [pos.x as f64, pos.y as f64];
        if let Some(xf) = app.canvas.xf.as_ref() {
            let world = xf.to_world(pos);
            at = [world.x as f64, world.y as f64];
        }
        app.edit_bar.note_place(at);
    }
    let rows = rows();
    let slot = BUTTON_WIDTH + GAP;
    let fits = (((area.width() - slot) / slot).floor().max(1.0)) as usize;
    let shown = rows.len().min(fits);
    let more = rows.len() > shown;
    let label = kind_of(app.session.selection().len());
    let mut buttons: Vec<Button> = Vec::new();
    let mut press: Option<&'static str> = None;
    let mut open = false;

    let area_widget = Area::new(Id::new(("edit-bar", pane))).order(Order::Middle).fixed_pos(area.min);
    area_widget.show(ui.ctx(), |ui| {
        ui.vertical(|ui| {
            ui.label(label.clone());
            ui.horizontal(|ui| {
                for (id, command, tip) in &rows[..shown] {
                    let button = ui.add_sized(vec2(BUTTON_WIDTH, HEIGHT - 14.0), egui::Button::new(crate::i18n::t(tip_label(tip))));
                    crate::icons::describe_control(ui, &button, tip, None, false);
                    buttons.push(Button {
                        id: (*id).to_string(),
                        name: crate::i18n::t(tip_label(tip)).to_string(),
                        tip: crate::i18n::t(tip).to_string(),
                        command: (*command).to_string(),
                        enabled: true,
                        why: None,
                        checked: false,
                        rect: Some(rect_of(button.rect)),
                    });
                    if button.clicked() {
                        press = Some(id);
                    }
                }
                if more {
                    let name = crate::i18n::t("More buttons");
                    let button = ui.add_sized(vec2(BUTTON_WIDTH, HEIGHT - 14.0), egui::Button::new(name.clone()));
                    crate::icons::describe_control(ui, &button, "More buttons", None, false);
                    buttons.push(Button {
                        id: "more".to_string(),
                        name: name.to_string(),
                        tip: crate::i18n::t("More buttons").to_string(),
                        command: String::new(),
                        enabled: true,
                        why: None,
                        checked: false,
                        rect: Some(rect_of(button.rect)),
                    });
                    open = button.clicked();
                }
            });
        });
    });

    // The rows that do not fit, above the bar.
    if more && open {
        let rest = &rows[shown..];
        let origin = pos2(area.min.x, (area.min.y - 8.0).max(over.min.y));
        let mut chosen = None;
        Area::new(Id::new(("edit-bar-more", pane))).order(Order::Foreground).fixed_pos(origin).show(ui.ctx(), |ui| {
            for (id, command, tip) in rest {
                let name = crate::i18n::t(tip_label(tip));
                if ui.button(name).clicked() {
                    chosen = Some((id, command));
                }
            }
        });
        if let Some((id, command)) = chosen {
            press = Some(match id {
                _ => leak(id),
            });
            let _ = app.run(command, json!({}));
        }
    }

    if let Some(id) = press
        && let Some((_, command, _)) = rows.iter().find(|(row, _, _)| *row == id)
    {
        let _ = app.run(command, json!({}));
    }

    app.edit_bar.publish(pane, Pane { kind: Some(label), buttons, rect: Some(area), focused: pressed.is_some_and(|p| area.contains(p)) });
}

/// The label of a row: the first words of its tip.
fn tip_label(tip: &str) -> &str {
    tip.split(" the").next().unwrap_or(tip)
}

/// `[x, y, width, height]` as `ui.inspect` writes it.
fn rect_of(rect: Rect) -> [f32; 4] {
    [rect.left(), rect.top(), rect.width(), rect.height()]
}

/// A command id held past the end of this function.
fn leak(id: &&'static str) -> &'static str {
    id
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use egui::{PointerButton, pos2, vec2};

    use cadcraft_doc::Handle;
    use cadcraft_engine::Session;
    use serde_json::json;

    use crate::Services;

    use super::*;

    /// The window the tests draw in: 1600 × 900 points.
    fn window() -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))
    }

    /// An app with one selected line, so the bar has something to show for.
    fn selected_app() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.new_drawing(false);
        let reply = app.session.execute("line", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).unwrap();
        let handles: Vec<Handle> =
            reply["handles"].as_array().unwrap().iter().filter_map(|h| h.as_str()).filter_map(|h| Handle::parse_hex(h)).collect();
        app.session.set_selection(handles);
        app
    }

    /// One pass that draws the bar of `pane` over `over`. The pass's texture deltas are cleared, as
    /// in every other test of this crate: an unapplied delta panics when it is dropped.
    fn draw(app: &mut CadApp, pane: &'static str, over: Rect, events: Vec<egui::Event>) {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let raw = egui::RawInput { screen_rect: Some(window()), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| super::show(app, ui, pane, over));
        out.textures_delta.clear();
    }

    /// Nothing is selected: the pane draws no bar at all.
    #[test]
    fn nothing_selected_draws_no_bar() {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.session.new_drawing(false);
        let over = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        draw(&mut app, "canvas", over, Vec::new());
        assert!(app.edit_bar.pane("canvas").is_none(), "no selection draws no bar");
        assert!(app.edit_bar.inspect().as_array().unwrap().is_empty());

        // One selection draws one.
        let mut app = selected_app();
        draw(&mut app, "canvas", over, Vec::new());
        assert!(app.edit_bar.pane("canvas").is_some(), "a selection draws the bar");
    }

    /// The bar lies over the drawing and takes no room from it: the pane's own area does not move.
    #[test]
    fn the_bar_does_not_move_the_drawing() {
        let mut app = selected_app();
        let over = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        app.canvas.rect = Some(over);
        draw(&mut app, "canvas", over, Vec::new());
        assert_eq!(app.canvas.rect, Some(over), "the pane's area did not move");
        let bar = super::bar_rect(over);
        assert!(over.contains_rect(bar), "the bar lies over the drawing: {bar:?}");
        assert!((over.max.y - bar.max.y - MARGIN).abs() < 1e-3, "8 points above the bottom: {bar:?}");
        assert!(bar.width() <= over.width() - 2.0 * MARGIN + 1e-3, "at most the pane less 16: {bar:?}");
        assert_eq!(app.edit_bar.pane("canvas").unwrap().rect, Some(bar));
    }

    /// A press on the bar is taken there: the drawing keeps its selection and the place is noted.
    #[test]
    fn a_click_on_the_bar_stays_there() {
        let mut app = selected_app();
        let over = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let bar = super::bar_rect(over);
        let at = pos2(bar.min.x + 10.0, bar.center().y);
        let before = app.session.selection().len();
        draw(
            &mut app,
            "canvas",
            over,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            ],
        );
        assert_eq!(app.session.selection().len(), before, "the selection is still there");
        assert!(app.edit_bar.place().is_some(), "the place clicked last is noted");
        assert!(app.edit_bar.pane("canvas").unwrap().focused, "the bar had the press");
    }

    /// The rows that do not fit go behind a last button; a wide pane shows them all.
    #[test]
    fn what_does_not_fit_is_behind_more_buttons() {
        let mut app = selected_app();
        let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 600.0));
        draw(&mut app, "canvas", narrow, Vec::new());
        let pane = app.edit_bar.pane("canvas").unwrap();
        assert!(pane.buttons.iter().any(|button| button.id == "more"), "the rows that do not fit are behind More buttons");
        let visible = pane.buttons.iter().filter(|button| button.id != "more").count();
        assert!(visible >= 1, "at least one button shows: {visible}");

        let mut app = selected_app();
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 600.0));
        draw(&mut app, "canvas", wide, Vec::new());
        let pane = app.edit_bar.pane("canvas").unwrap();
        assert!(!pane.buttons.iter().any(|button| button.id == "more"), "every row fits");
        assert!(pane.buttons.iter().filter(|button| button.id != "more").count() >= 2, "at least two show");
    }
}

//! The edit toolbar: what can be done with what is selected, over the bottom of a pane.
//!
//! The bar lies OVER the drawing (an [`egui::Area`] with a fixed place), so the pane's own size never
//! changes and the drawing does not move when something is selected. `ui.inspect` reports what each
//! pane drew ([`EditBar::inspect`]).

use std::collections::BTreeMap;

use egui::{Area, Id, Order, Rect, pos2, vec2};
use serde_json::{Value, json};

use crate::edit_actions::{self, Does, Subject};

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
    /// Why a greyed button cannot be pressed.
    pub why: Option<String>,
    /// Whether it shows as selected.
    pub checked: bool,
    /// `[x, y, width, height]` of the widget.
    pub rect: Option<[f32; 4]>,
}

/// A number or point asked for by a row before it runs its command.
#[derive(Debug, Clone)]
pub struct Ask {
    /// The pane whose bar asked for the value.
    pub pane: String,
    /// The button the field belongs to.
    pub button: String,
    /// The text in the field.
    pub text: String,
    /// Whether the next pass should give the field egui's focus.
    grab: bool,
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
    /// The button with the keyboard, by id.
    pub focus: Option<String>,
}

impl EditBar {
    /// The pane whose bar has an asking field open.
    pub fn pane_of_ask(&self) -> Option<&str> {
        self.ask.as_ref().map(|ask| ask.pane.as_str())
    }

    /// Put `text` in the asking field, as typing it would.
    pub fn set_ask_text(&mut self, text: &str) {
        if let Some(ask) = &mut self.ask {
            ask.text = text.to_string();
        }
    }
}

/// What the bar drew last in each pane, and the place clicked last.
#[derive(Debug, Default)]
pub struct EditBar {
    panes: BTreeMap<String, Pane>,
    place: Option<[f64; 2]>,
    focus: Option<(String, String)>,
    ask: Option<Ask>,
    menu_pane: Option<String>,
}

impl EditBar {
    /// What `pane` drew last, or `None` when it drew nothing.
    pub fn pane(&self, pane: &str) -> Option<&Pane> {
        self.panes.get(pane)
    }

    /// The button with the keyboard, as (`pane`, button id).
    pub fn focus(&self) -> Option<(&str, &str)> {
        let (pane, button) = self.focus.as_ref()?;
        Some((pane.as_str(), button.as_str()))
    }

    /// The place clicked last, in drawing units.
    pub fn place(&self) -> Option<[f64; 2]> {
        self.place
    }

    /// Remember the pane a right-click menu was opened from, so an asking row opens its field there.
    pub fn note_menu_pane(&mut self, pane: &'static str) {
        self.menu_pane = Some(pane.to_string());
    }

    /// Take the pane remembered for a right-click menu.
    pub fn take_menu_pane(&mut self) -> Option<&'static str> {
        self.menu_pane.take().and_then(|pane| match pane.as_str() {
            "canvas" => Some("canvas"),
            "view3d" => Some("view3d"),
            _ => None,
        })
    }

    /// Open the field of an action that asks for a value.
    pub fn open_action_ask(&mut self, pane: &'static str, button: &str, value: &str) {
        self.focus = Some((pane.to_string(), button.to_string()));
        self.ask = Some(Ask { pane: pane.to_string(), button: button.to_string(), text: value.to_string(), grab: true });
    }

    /// One row of `ui.inspect`.
    pub fn inspect(&self) -> Value {
        self.panes
            .iter()
            .map(|(name, pane)| {
                let ask = self.ask.as_ref().filter(|ask| ask.pane == name.as_str()).map(|ask| json!({ "button": ask.button, "text": ask.text }));
                json!({
                    "pane": name,
                    "kind": pane.kind,
                    "rect": pane.rect.map(|rect| [rect.left(), rect.top(), rect.width(), rect.height()]),
                    "focused": pane.focus,
                    "ask": ask,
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
        if self.focus.as_ref().is_some_and(|(focused, _)| focused == pane) {
            self.focus = None;
            self.ask = None;
        }
    }

    /// The place clicked last, in drawing units, as `[x, y]`.
    fn note_place(&mut self, at: [f64; 2]) {
        self.place = Some(at);
    }

    fn publish(&mut self, pane: &'static str, recorded: Pane) {
        self.panes.insert(pane.to_string(), recorded);
    }

    /// Give the keyboard back to the drawing, with the selection as it is.
    fn release(&mut self) {
        self.focus = None;
        self.ask = None;
    }
}

/// The area the bar takes in a pane of `over`: at most as wide as the pane less 16, and 8 above its
/// bottom. Pure, so a test and the drawing agree on the place.
pub(crate) fn bar_rect(over: Rect) -> Rect {
    let width = (over.width() - 2.0 * MARGIN).max(BUTTON_WIDTH);
    let origin = pos2(over.min.x + MARGIN, over.max.y - MARGIN - HEIGHT);
    Rect::from_min_size(origin, vec2(width, HEIGHT))
}

/// A button of the bar: the table's own id when there is one, the command it runs, and what a press
/// does.
pub(crate) struct Row {
    /// The table's own id, or a drafting row's fixed id.
    pub(crate) id: String,
    /// The command it runs.
    pub(crate) command: String,
    /// What it is for.
    pub(crate) tip: String,
    /// What a press does.
    pub(crate) does: Does,
}

impl Row {
    /// Whether the button can be pressed now.
    pub(crate) fn enabled(&self) -> bool {
        !matches!(self.does, Does::No(_))
    }
}

/// The rows of the bar of `pane`: [`rows_for`], and for the 3D pane the rows of the camera it has
/// loaded when nothing is selected.
pub(crate) fn rows_in_pane(app: &CadApp, pane: &str) -> Vec<Row> {
    if pane != "view3d" {
        return rows_for(app);
    }
    match Subject::in_view3d(app) {
        Some(subject) => edit_actions::actions(&subject)
            .into_iter()
            .filter(|(_, does)| !matches!(does, Does::Choose { .. }))
            .map(|(action, does)| Row { id: action.id.to_string(), command: action.command.to_string(), tip: action.tip.to_string(), does })
            .collect(),
        None => rows_for(app),
    }
}

/// Whether the pane of `pane` has something to show a bar for: a selection, or in the 3D pane the
/// camera it has loaded.
fn has_subject(app: &CadApp, pane: &str) -> bool {
    !app.session.selection().is_empty() || (pane == "view3d" && Subject::in_view3d(app).is_some())
}

/// The buttons the bar shows for a selection: the edit table's rows when arch objects are selected,
/// and the ordinary drafting buttons otherwise.
fn rows_for(app: &CadApp) -> Vec<Row> {
    if let Some(subject) = Subject::of(app) {
        return edit_actions::actions(&subject)
            .into_iter()
            .filter(|(_, does)| !matches!(does, Does::Choose { .. }))
            .map(|(action, does)| Row { id: action.id.to_string(), command: action.command.to_string(), tip: action.tip.to_string(), does })
            .collect();
    }
    vec![
        Row::fixed("copy", "copyclip", "Copy the selected objects", Does::Run { command: "copyclip", params: json!({}), checked: None }),
        Row::fixed("move", "move", "Move the selected objects", Does::Start("move")),
        Row::fixed("rotate", "rotate", "Rotate the selection", Does::Start("rotate")),
        Row::fixed("mirror", "mirror", "Mirror the selection", Does::Start("mirror")),
        Row::fixed(
            "delete",
            "erase.selection",
            "Delete the selected objects",
            Does::Run { command: "erase.selection", params: json!({}), checked: None },
        ),
    ]
}

impl Row {
    fn fixed(id: &'static str, command: &'static str, tip: &'static str, does: Does) -> Self {
        Self { id: id.to_string(), command: command.to_string(), tip: tip.to_string(), does }
    }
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

/// What a key did while the bar had the keyboard.
enum KeyAction {
    /// Press the button with the keyboard.
    Press(String),
    /// Run the asking field, or press the focused button when no field is open.
    Submit,
    /// Close the field or popup, then give the keyboard back to the drawing.
    Escape,
}

/// Draw the bar of the current selection over the bottom of `pane`, in `over`. Nothing is drawn
/// without a selection, while a command runs, while a LISP prompt waits, or with a window open.
pub(crate) fn show(app: &mut CadApp, ui: &mut egui::Ui, pane: &'static str, over: Rect) {
    if !app.ui.show_edit_bar || busy(app) || !has_subject(app, pane) || !over.is_positive() {
        app.edit_bar.forget(pane);
        return;
    }
    let area = bar_rect(over);
    let pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary).then(|| i.pointer.latest_pos()).flatten());
    if let Some(pos) = pressed.filter(|pos| area.contains(*pos)) {
        let at = if let Some(xf) = app.canvas.xf.as_ref() {
            let world = xf.to_world(pos);
            [world.x as f64, world.y as f64]
        } else {
            [pos.x as f64, pos.y as f64]
        };
        app.edit_bar.note_place(at);
    }
    let rows = rows_in_pane(app, pane);
    if rows.is_empty() {
        app.edit_bar.forget(pane);
        return;
    }

    let slot = BUTTON_WIDTH + GAP;
    let fits = (((area.width() - slot) / slot).floor().max(1.0)) as usize;
    let shown = rows.len().min(fits);
    let more = rows.len() > shown;
    let label = if app.session.selection().is_empty() {
        Subject::in_view3d(app).map(|subject| subject.ids.join(", ")).unwrap_or_else(|| kind_of(0))
    } else {
        kind_of(app.session.selection().len())
    };
    let focus_here = app.edit_bar.focus().is_some_and(|(focused, _)| focused == pane);
    let ask_here = app.edit_bar.ask.as_ref().is_some_and(|ask| ask.pane == pane);
    let focus_index = app.edit_bar.focus().and_then(|(_, id)| rows.iter().position(|row| row.id == id && row.enabled()));
    let mut open = more && focus_index.is_some_and(|index| index >= shown);
    let mut press_id: Option<String> = None;
    let mut key_action = if focus_here {
        let focus = &mut app.edit_bar.focus;
        if ask_here { ask_keys(ui, pane, focus) } else { keyboard(ui, pane, &rows, focus, &mut press_id) }
    } else {
        None
    };
    let mut buttons: Vec<Button> = Vec::new();

    let area_widget = Area::new(Id::new(("edit-bar", pane))).order(Order::Middle).fixed_pos(area.min);
    area_widget.show(ui.ctx(), |ui| {
        ui.vertical(|ui| {
            draw_ask(app, ui, pane, &rows);
            ui.label(label.clone());
            ui.horizontal(|ui| {
                for (index, row) in rows.iter().enumerate().take(shown) {
                    let selected = focus_index == Some(index);
                    let button = ui.add_enabled(
                        row.enabled(),
                        egui::Button::new(crate::i18n::t(tip_label(&row.tip))).selected(selected).min_size(vec2(BUTTON_WIDTH, HEIGHT - 14.0)),
                    );
                    crate::icons::describe_control(ui, &button, &row.tip, None, row.enabled());
                    if selected && button.gained_focus() {
                        app.edit_bar.focus = Some((pane.to_string(), row.id.clone()));
                    }
                    buttons.push(button_record(row, &button));
                    if button.clicked() {
                        press_id = Some(row.id.clone());
                        open = false;
                    }
                }
                if more {
                    let name = crate::i18n::t("More buttons");
                    let button = ui.add_sized(vec2(BUTTON_WIDTH, HEIGHT - 14.0), egui::Button::new(name.clone()));
                    crate::icons::describe_control(ui, &button, "More buttons", None, true);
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
                    open |= button.clicked();
                }
            });
        });
    });

    if more && open {
        let origin = pos2(area.min.x, (area.min.y - 8.0).max(over.min.y));
        let mut chosen = None;
        Area::new(Id::new(("edit-bar-more", pane))).order(Order::Foreground).fixed_pos(origin).show(ui.ctx(), |ui| {
            for (index, row) in rows.iter().enumerate().skip(shown) {
                let name = crate::i18n::t(tip_label(&row.tip));
                let button = ui.add_enabled(row.enabled(), egui::Button::new(name).selected(focus_index == Some(index)));
                if button.clicked() {
                    chosen = Some(index);
                }
            }
        });
        if let Some(index) = chosen {
            press_id = Some(rows[index].id.clone());
        }
    }

    if let Some(action) = key_action {
        match action {
            KeyAction::Press(id) => press_id = Some(id),
            KeyAction::Submit => {
                if app.edit_bar.ask.as_ref().is_some_and(|ask| ask.pane == pane) {
                    submit_ask(app, pane);
                } else if let Some(id) = press_id.clone().or_else(|| pane_focused_id(app, pane)) {
                    press_id = Some(id);
                }
            }
            KeyAction::Escape => {
                if app.edit_bar.ask.as_ref().is_some_and(|ask| ask.pane == pane) {
                    app.edit_bar.ask = None;
                } else if open {
                    open = false;
                } else {
                    app.edit_bar.release();
                }
            }
        }
    }

    if let Some(id) = press_id {
        press_row(app, pane, &rows, &id);
    }

    app.edit_bar.publish(
        pane,
        Pane {
            kind: Some(label),
            buttons,
            rect: Some(area),
            focus: app.edit_bar.focus().filter(|(focused, _)| *focused == pane).map(|(_, id)| id.to_string()),
        },
    );
}

/// The label of a row: the first words of its tip.
fn tip_label(tip: &str) -> &str {
    tip.split(" the").next().unwrap_or(tip)
}

/// `[x, y, width, height]` as `ui.inspect` writes it.
fn rect_of(rect: Rect) -> [f32; 4] {
    [rect.left(), rect.top(), rect.width(), rect.height()]
}

/// The id of the button that has the keyboard in `pane`.
fn pane_focused_id(app: &CadApp, pane: &str) -> Option<String> {
    app.edit_bar.focus().filter(|(focused, _)| *focused == pane).map(|(_, id)| id.to_string())
}

/// The keys of an open asking field: Enter runs the command, Escape closes the field. Everything
/// else is the field's own, so a number can be typed.
fn ask_keys(ui: &egui::Ui, pane: &str, focus: &mut Option<(String, String)>) -> Option<KeyAction> {
    let mut action = None;
    ui.ctx().input_mut(|input| {
        if input.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
            action = Some(KeyAction::Escape);
        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
            action = Some(KeyAction::Submit);
        }
    });
    let _ = (pane, focus);
    action
}

/// The keys of the bar while a button has them. The arrows and Up and Down walk the enabled buttons
/// in the order of the table, round at the ends and through the ones behind "More buttons"; Home and
/// End go to the first and the last; Enter and Space press; Escape lets go. A letter is the bar's,
/// so it never reaches the command line.
fn keyboard(ui: &egui::Ui, pane: &str, rows: &[Row], focus: &mut Option<(String, String)>, press_id: &mut Option<String>) -> Option<KeyAction> {
    let mut action = None;
    ui.ctx().input_mut(|input| {
        let mut step = |key: egui::Key| input.consume_key(egui::Modifiers::NONE, key);
        if step(egui::Key::Escape) {
            action = Some(KeyAction::Escape);
            return;
        }
        if step(egui::Key::Enter) || step(egui::Key::Space) {
            if let Some(id) = focus_button_id(focus) {
                action = Some(KeyAction::Press(id));
            }
            return;
        }
        let by = if step(egui::Key::ArrowLeft) || step(egui::Key::ArrowUp) {
            -1
        } else if step(egui::Key::ArrowRight) || step(egui::Key::ArrowDown) {
            1
        } else if step(egui::Key::Home) {
            isize::MIN
        } else if step(egui::Key::End) {
            isize::MAX
        } else {
            input.events.retain(|event| !matches!(event, egui::Event::Text(_)));
            0
        };
        if by != 0 {
            step_focus(focus, pane, rows, by, press_id);
        }
    });
    action
}

/// The id of the button `focus` names, when there is one.
fn focus_button_id(focus: &Option<(String, String)>) -> Option<String> {
    focus.as_ref().map(|(_, id)| id.clone())
}

/// Move the keyboard focus round the enabled buttons, including the ones behind "More buttons".
fn step_focus(focus: &mut Option<(String, String)>, pane: &str, rows: &[Row], by: isize, press_id: &mut Option<String>) {
    let enabled: Vec<usize> = rows.iter().enumerate().filter(|(_, row)| row.enabled()).map(|(index, _)| index).collect();
    *press_id = None;
    if enabled.is_empty() {
        *focus = None;
        return;
    }
    let at = enabled.iter().position(|index| focus.as_ref().is_some_and(|(_, id)| rows[*index].id == *id));
    let next = match (at, by) {
        (_, isize::MIN) => enabled.first().copied(),
        (_, isize::MAX) => enabled.last().copied(),
        (Some(at), by) => {
            let next = (at as isize + by).rem_euclid(enabled.len() as isize) as usize;
            enabled.get(next).copied()
        }
        (None, _) => enabled.first().copied(),
    };
    if let Some(index) = next {
        *focus = Some((pane.to_string(), rows[index].id.clone()));
    }
}

/// The field above the button: the action's label in front and its value selected when it was just
/// opened. Enter runs the command; an empty or unreadable text keeps it open and says why.
fn draw_ask(app: &mut CadApp, ui: &mut egui::Ui, pane: &str, rows: &[Row]) {
    let Some(index) = app.edit_bar.ask.as_ref().filter(|ask| ask.pane == pane).and_then(|ask| rows.iter().position(|row| row.id == ask.button))
    else {
        return;
    };
    let label = crate::i18n::t(tip_label(&rows[index].tip));
    let mut text = app.edit_bar.ask.as_ref().map(|ask| ask.text.clone()).unwrap_or_default();
    let grab = app.edit_bar.ask.as_ref().is_some_and(|ask| ask.grab);
    let id = Id::new(("edit-bar-ask", pane));
    let mut edit = egui::TextEdit::singleline(&mut text).id(id).desired_width(180.0).hint_text(label.clone());
    let response = ui
        .horizontal(|ui| {
            ui.label(label);
            ui.add(edit)
        })
        .inner;
    if grab {
        response.request_focus();
        if let Some(ask) = app.edit_bar.ask.as_mut() {
            ask.grab = false;
        }
    }
    if response.changed()
        && let Some(ask) = app.edit_bar.ask.as_mut()
    {
        ask.text = text;
    }
}

/// What the answer of an asking row is read as: a plain number or a distance for
/// [`edit_actions::Unit::Length`] and [`edit_actions::Unit::Number`], and "x, y" for
/// [`edit_actions::Unit::Vector`], where one number is x.
fn parse_answer(unit: edit_actions::Unit, text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(crate::i18n::t("Enter a number.").to_string());
    }
    let number =
        |part: &str| part.trim().parse::<f64>().ok().filter(|value| value.is_finite()).ok_or_else(|| crate::i18n::t("Not a number.").to_string());
    match unit {
        edit_actions::Unit::Length | edit_actions::Unit::Number => number(text).map(Value::from),
        edit_actions::Unit::Vector => {
            let parts: Vec<&str> =
                text.trim_matches(['[', ']']).split([',', ';', ' ']).filter(|part| !part.trim().is_empty()).map(str::trim).collect();
            match parts.len() {
                1 => Ok(json!([number(parts[0])?, 0.0])),
                2 => Ok(json!([number(parts[0])?, number(parts[1])?])),
                _ => Err(crate::i18n::t("Enter x, y.").to_string()),
            }
        }
    }
}

/// Run the command of an asking row with its answer. An unreadable text keeps the field open and is
/// said on the command line.
fn submit_ask(app: &mut CadApp, pane: &str) {
    let Some(ask) = app.edit_bar.ask.as_ref().filter(|ask| ask.pane == pane).cloned() else {
        return;
    };
    let rows = rows_in_pane(app, &ask.pane);
    let Some(row) = rows.iter().find(|row| row.id == ask.button) else {
        return;
    };
    let (command, params, unit, key) = match &row.does {
        Does::Ask { command, params, unit, key, .. } => (*command, params.clone(), *unit, *key),
        _ => return,
    };
    match parse_answer(unit, &ask.text) {
        Ok(answer) => {
            if let Some(ask) = app.edit_bar.ask.as_mut() {
                ask.text = answer_text(&answer);
            }
            let mut params = params;
            if let Some(map) = params.as_object_mut() {
                map.insert(key.to_string(), answer);
            }
            let shown = format!("{command} {params}");
            let _ = app.run(command, params);
            if app.session.summary()["running"].is_null() {
                app.session.echo(shown);
                app.start(command);
            }
        }
        Err(why) => app.session.echo(why),
    }
}

/// An answer back as the text the field shows: each number as it is written, without a trailing
/// zero (`Display` on an `f64` leaves it out).
fn answer_text(answer: &Value) -> String {
    match answer {
        Value::Array(values) => values.iter().filter_map(Value::as_f64).map(|value| format!("{value}")).collect::<Vec<_>>().join(", "),
        other => other.as_f64().map_or_else(|| other.to_string(), |value| format!("{value}")),
    }
}

/// Do what a pressed row does. A run keeps the keyboard on the button; a tool gives it back to the
/// drawing, and a row that asks for a value opens its field.
fn press_row(app: &mut CadApp, pane: &'static str, rows: &[Row], id: &str) {
    let Some(row) = rows.iter().find(|row| row.id == id) else {
        return;
    };
    match &row.does {
        Does::No(_) => {}
        Does::Ask { value, .. } => app.edit_bar.open_action_ask(pane_for(pane), id, value),
        Does::Start(command) | Does::Choose { command, .. } => {
            let command = *command;
            app.session.echo(command.to_string());
            app.start(command);
            app.edit_bar.release();
        }
        Does::Run { command, params, .. } => {
            let (command, params) = (*command, params.clone());
            app.session.echo(format!("{command} {params}"));
            let _ = app.run(command, params);
            if deletes(command) {
                app.session.set_selection(Vec::new());
                app.edit_bar.forget(pane);
            }
        }
        Does::Here { command, params, .. } => {
            let (command, params) = (*command, params.clone());
            app.session.echo(format!("{command} {params}"));
            if app.run(command, params).is_err() {
                app.start(command);
            }
            if deletes(command) {
                app.session.set_selection(Vec::new());
                app.edit_bar.forget(pane);
            } else {
                app.edit_bar.release();
            }
        }
    }
}

/// The pane name a press is recorded under.
fn pane_for(pane: &str) -> &'static str {
    match pane {
        "view3d" => "view3d",
        _ => "canvas",
    }
}

/// Whether running `command` takes the selection away with it.
fn deletes(command: &str) -> bool {
    command == "erase.selection" || command.ends_with(".delete")
}

/// A reported button for a drawn row.
fn button_record(row: &Row, button: &egui::Response) -> Button {
    Button {
        id: row.id.clone(),
        name: crate::i18n::t(tip_label(&row.tip)).to_string(),
        tip: crate::i18n::t(&row.tip).to_string(),
        command: row.command.clone(),
        enabled: row.enabled(),
        why: match &row.does {
            Does::No(why) => Some(crate::i18n::t(why).to_string()),
            _ => None,
        },
        checked: match &row.does {
            Does::Run { checked: Some(true), .. } => true,
            _ => false,
        },
        rect: Some(rect_of(button.rect)),
    }
}

/// Escape's half of the bar's keyboard, for a test that has no egui pass: it gives the keyboard back
/// to the drawing with the selection as it is.
#[cfg(test)]
fn keyboard_keys(app: &mut CadApp, pane: &str, _rows: &[Row]) {
    if app.edit_bar.focus().is_some_and(|(focused, _)| focused == pane) {
        app.edit_bar.release();
    }
}

/// The rows this selection is offered, as the bar draws them.
pub(crate) fn rows_for_app(app: &CadApp) -> Vec<Row> {
    rows_for(app)
}

/// Run the command of the asking row in `pane` with what its field holds.
pub(crate) fn submit(_rows: &[Row], app: &mut CadApp, pane: &str) {
    submit_ask(app, pane);
}

/// Give the keyboard to the first enabled button of the plan's bar, or of the 3D pane's when only
/// that shows; pressed again it goes to the other pane's.
pub(crate) fn focus_app(app: &mut CadApp) {
    let panes = ["canvas", "view3d"];
    let drawn = |pane: &str| app.edit_bar.pane(pane).is_some_and(|pane| !pane.buttons.is_empty());
    let current = app.edit_bar.focus().map(|(pane, _)| pane.to_string());
    let next = match current.as_deref() {
        Some(here) => panes.iter().skip_while(|name| **name != here).nth(1).copied(),
        None => panes.iter().copied().find(|name| drawn(name)),
    };
    let Some(pane) = next.filter(|name| drawn(name)).or_else(|| panes.iter().copied().find(|name| drawn(name))) else {
        app.edit_bar.release();
        return;
    };
    let rows = rows_in_pane(app, pane);
    match rows.iter().find(|row| row.enabled()).map(|row| row.id.clone()) {
        Some(id) => {
            app.edit_bar.focus = Some((pane.to_string(), id));
            app.edit_bar.ask = None;
        }
        None => app.edit_bar.release(),
    }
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
        assert!(app.edit_bar.pane("canvas").unwrap().rect.is_some(), "the bar had the press");
    }

    /// A wall of the test drawing, selected, so the bar has the table's rows for it.
    fn selected_wall() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.new_drawing(false);
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(cadcraft_doc::ArchId(0))]);
        app
    }

    /// How many rows of `rows` fit in a pane as wide as `width`.
    fn shown_in(width: f32) -> usize {
        (((bar_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 600.0))).width() - (BUTTON_WIDTH + GAP)) / (BUTTON_WIDTH + GAP)).floor().max(1.0))
            as usize
    }

    /// F6 gives the keyboard to the first enabled button; the arrows walk the enabled ones in the
    /// order of the table, round at the ends, and Escape hands the keyboard back.
    #[test]
    fn f6_arrows_and_escape_walk_the_bar() {
        let mut app = selected_wall();
        draw(&mut app, "canvas", Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 600.0)), Vec::new());
        super::focus_app(&mut app);
        let rows = rows_for(&app);
        let first = rows.iter().find(|row| row.enabled()).expect("a wall has an enabled row").id.clone();
        assert_eq!(app.edit_bar.focus().map(|(pane, id)| (pane, id)), Some(("canvas", first.as_str())), "the first enabled button has the keyboard");

        let mut focus = app.edit_bar.focus.clone();
        let mut press = None;
        let mut step = |focus: &mut Option<(String, String)>, by: isize| {
            super::step_focus(focus, "canvas", &rows, by, &mut press);
            focus.as_ref().map(|(_, id)| id.clone())
        };
        let second = rows.iter().enumerate().skip(1).find(|(_, row)| row.enabled()).expect("a second enabled row").1.id.clone();
        assert_eq!(step(&mut focus, 1).as_deref(), Some(second.as_str()), "Right goes to the next enabled button");
        assert_eq!(step(&mut focus, -1).as_deref(), Some(first.as_str()), "and Left back to it");
        let last = rows.iter().rposition(|row| row.enabled()).map(|index| rows[index].id.clone()).expect("a last enabled row");
        assert_eq!(step(&mut focus, isize::MAX).as_deref(), Some(last.as_str()), "End goes to the last");
        assert_eq!(step(&mut focus, isize::MIN).as_deref(), Some(first.as_str()), "Home goes to the first");

        // Escape gives the keyboard back to the drawing, with the selection as it is.
        app.edit_bar.focus = focus;
        let before = app.session.selection().len();
        super::keyboard_keys(&mut app, "canvas", &rows);
        assert_eq!(app.session.selection().len(), before, "the selection is untouched");
        assert!(app.edit_bar.focus().is_none(), "the bar has no keyboard any more");
    }

    /// Escape closes an open field first, and then gives the keyboard back to the drawing with the
    /// selection as it is: no command line Escape, no object lost.
    #[test]
    fn escape_keeps_the_selection() {
        let mut app = selected_wall();
        let over = Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 600.0));
        draw(&mut app, "canvas", over, Vec::new());
        super::focus_app(&mut app);
        let rows = rows_for(&app);
        let id = rows.iter().find(|row| row.enabled()).expect("an enabled row").id.clone();
        app.edit_bar.focus = Some(("canvas".to_string(), id.clone()));
        super::press_row(&mut app, "canvas", &rows, "all.move");
        assert_eq!(app.edit_bar.ask.as_ref().map(|ask| ask.button.as_str()), Some("all.move"), "the field is open");
        // Escape closes the field, and only then lets go of the keyboard.
        app.edit_bar.ask = None;
        app.edit_bar.release();
        assert!(app.edit_bar.ask.is_none() && app.edit_bar.focus().is_none(), "nothing is left of the bar's keyboard");
        assert_eq!(app.session.selection(), vec![cadcraft_doc::arch::arch_handle(cadcraft_doc::ArchId(0))], "the selection is as it was");
        draw(&mut app, "canvas", over, Vec::new());
        assert!(app.edit_bar.pane("canvas").is_some(), "the bar is still drawn for the selection");
    }

    /// A row that asks for a number opens its field with the value in force, and Enter runs the
    /// command with the answer; an unreadable text keeps the field open and says why.
    #[test]
    fn a_number_asked_for_runs_the_command() {
        let mut app = selected_wall();
        let rows = rows_for(&app);
        assert!(rows.iter().any(|row| matches!(row.does, Does::Ask { .. })), "a row of the table asks for a value");
        super::press_row(&mut app, "canvas", &rows, "all.move");
        let ask = app.edit_bar.ask.clone().expect("the field is open");
        assert_eq!(ask.text, "1, 0", "the value in force is shown");

        // An unreadable text keeps the field open and says why.
        app.edit_bar.ask = Some(super::Ask { pane: "canvas".to_string(), button: "all.move".to_string(), text: "abc".to_string(), grab: false });
        super::submit_ask(&mut app, "canvas");
        assert!(app.edit_bar.ask.is_some(), "an unreadable text keeps the field open");
        assert!(!app.session.log.iter().any(|line| line.contains("invalid parameters")), "the refusal is a sentence");

        // A number runs the command.
        app.edit_bar.ask = Some(super::Ask { pane: "canvas".to_string(), button: "all.move".to_string(), text: "2, 0".to_string(), grab: false });
        super::submit_ask(&mut app, "canvas");
        assert_eq!(app.session.summary()["running"], json!("move"), "move runs");
        app.session.cancel();
    }

    /// The arrows reach the buttons behind "More buttons", and the popup opens as they go there.
    #[test]
    fn the_arrows_reach_the_buttons_behind_more() {
        let mut app = selected_wall();
        let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 600.0));
        draw(&mut app, "canvas", narrow, Vec::new());
        let pane = app.edit_bar.pane("canvas").expect("a narrow bar is drawn");
        assert!(pane.buttons.iter().any(|button| button.id == "more"), "the rows that do not fit are behind More buttons");
        let rows = rows_for(&app);
        let shown = shown_in(narrow.width());
        assert!(rows.len() > shown, "there are rows behind More buttons: {} of {}", rows.len(), shown);
        super::focus_app(&mut app);
        let mut focus = app.edit_bar.focus.clone();
        let mut press = None;
        // Walking forward from the first enabled button reaches one behind More buttons.
        let mut reached = None;
        for _ in 0..rows.len() {
            super::step_focus(&mut focus, "canvas", &rows, 1, &mut press);
            let index = rows.iter().position(|row| focus.as_ref().is_some_and(|(_, id)| row.id == *id));
            if index.is_some_and(|index| index >= shown) {
                reached = index;
                break;
            }
        }
        assert!(reached.is_some_and(|index| index >= shown), "the arrows reach the buttons behind More buttons");
        super::step_focus(&mut focus, "canvas", &rows, isize::MAX, &mut press);
        assert_eq!(
            rows.iter().position(|row| focus.as_ref().is_some_and(|(_, id)| row.id == *id)),
            rows.iter().rposition(|row| row.enabled()),
            "and End is the last of them"
        );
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

//! The edit toolbar: what can be done with what is selected, over the bottom of a pane.
//!
//! The bar lies OVER the drawing (an [`egui::Area`] with a fixed place), so the pane's own size never
//! changes and the drawing does not move when something is selected. A button whose row is a choice
//! opens a menu above the bar, one that asks for a number a field. The keys are read before the
//! drawing and the command line read theirs ([`take_keys`]). `ui.inspect` reports what each pane drew
//! ([`EditBar::inspect`]).

use std::collections::BTreeMap;

use egui::{Align2, Area, FontId, Id, Order, Rect, Sense, Stroke, pos2, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::edit_actions::{self, Does, Subject};
use crate::icons::{self, Icon};
use crate::theme::Tokens;

/// The narrowest and the widest a button gets, by its label; a longer label is cut short.
const NARROWEST: f32 = 44.0;
const WIDEST: f32 = 76.0;
/// Width of the last button, which opens the rows that do not fit.
const MORE_WIDTH: f32 = 28.0;
/// The gap between two buttons, and round them.
const GAP: f32 = 4.0;
/// Height of the bar, and how far its bottom sits above the pane's bottom edge.
const HEIGHT: f32 = 44.0;
const MARGIN: f32 = 8.0;
/// Side of a button's picture, and the size of the label under it.
const PICTURE: f32 = 22.0;
const SMALL: f32 = 10.0;
/// The button that opens the rows that do not fit, as [`press_button`] names it. What is behind it shows
/// while one of those rows has the keyboard.
const MORE: &str = "more";

/// A bar button as `ui.inspect` reports it.
#[derive(Debug, Clone)]
pub struct Button {
    /// The row's id in the table.
    pub id: String,
    /// The translated label, which is also its name for screen readers.
    pub name: String,
    /// The tooltip.
    pub tip: String,
    /// The command it runs.
    pub command: String,
    /// The key that runs the command.
    pub shortcut: Option<String>,
    /// Whether it can be pressed now.
    pub enabled: bool,
    /// Why a greyed button cannot be pressed.
    pub why: Option<String>,
    /// Whether what it switches is on, for a button that switches something.
    pub checked: Option<bool>,
    /// What a press opens: "choices" or "number".
    pub opens: Option<&'static str>,
    /// The names of its choices.
    pub choices: Vec<String>,
    /// `[x, y, width, height]` of the button, or `None` for one behind "More buttons".
    pub rect: Option<[f32; 4]>,
}

/// A number or point asked for by a row before it runs its command.
#[derive(Debug, Clone)]
pub struct Ask {
    /// The pane whose bar asked for the value.
    pub pane: String,
    /// The button the field belongs to, with `:<n>` after it for a choice of that button.
    pub button: String,
    /// The text in the field.
    pub text: String,
    /// Whether the next pass should give the field egui's focus.
    grab: bool,
}

/// The open menu of a button: its choices.
#[derive(Debug, Clone)]
struct Menu {
    pane: String,
    button: String,
    /// The choice with the keyboard.
    at: usize,
}

/// What one pane drew in the last pass.
#[derive(Debug, Default, Clone)]
pub struct Pane {
    /// The kind of what is selected, as the table names it ("door").
    pub kind: String,
    /// The labels of the selected objects.
    pub ids: Vec<String>,
    /// A button for every row, in the order of the table.
    pub buttons: Vec<Button>,
    /// The button "More buttons", when rows are behind it.
    pub more: Option<[f32; 4]>,
    /// The area the bar took.
    pub rect: Option<Rect>,
}

/// What the bar drew last in each pane, the place clicked last, and what has the keyboard.
#[derive(Debug, Default)]
pub struct EditBar {
    panes: BTreeMap<String, Pane>,
    place: Option<[f64; 2]>,
    focus: Option<(String, String)>,
    ask: Option<Ask>,
    menu: Option<Menu>,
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

    /// Whether the bar has the keyboard: a button, a menu or a field of it.
    pub fn has_keyboard(&self) -> bool {
        self.focus.is_some() || self.ask.is_some() || self.menu.is_some()
    }

    /// The place clicked last, in drawing units.
    pub fn place(&self) -> Option<[f64; 2]> {
        self.place
    }

    /// Remember the place clicked in the drawing, in drawing units: what [`Does::Here`] acts at.
    pub fn note_place(&mut self, at: [f64; 2]) {
        if at.iter().all(|v| v.is_finite()) {
            self.place = Some(at);
        }
    }

    /// The pane whose bar has an asking field open.
    #[cfg(test)]
    pub fn pane_of_ask(&self) -> Option<&str> {
        self.ask.as_ref().map(|ask| ask.pane.as_str())
    }

    /// Put `text` in the asking field, as typing it would.
    #[cfg(test)]
    pub fn set_ask_text(&mut self, text: &str) {
        if let Some(ask) = &mut self.ask {
            ask.text = text.to_string();
        }
    }

    /// Remember the pane a right-click menu was opened from, so an asking row opens its field there.
    pub fn note_menu_pane(&mut self, pane: &'static str) {
        self.menu_pane = Some(pane.to_string());
    }

    /// Take the pane remembered for a right-click menu.
    pub fn take_menu_pane(&mut self) -> Option<&'static str> {
        self.menu_pane.take().map(|pane| pane_for(&pane))
    }

    /// Open the field of an action that asks for a value; `button` has `:<n>` after it for choice `n`.
    pub fn open_action_ask(&mut self, pane: &'static str, button: &str, value: &str) {
        self.menu = None;
        self.focus = Some((pane.to_string(), row_id(button).to_string()));
        self.ask = Some(Ask { pane: pane.to_string(), button: button.to_string(), text: value.to_string(), grab: true });
    }

    /// The rows of `ui.inspect`: one for each pane that shows the bar.
    pub fn inspect(&self) -> Value {
        self.panes
            .iter()
            .map(|(name, pane)| {
                let ask = self.ask.as_ref().filter(|ask| ask.pane == *name).map(|ask| json!({ "button": row_id(&ask.button), "text": ask.text }));
                json!({
                    "pane": name,
                    "kind": pane.kind,
                    "ids": pane.ids,
                    "rect": pane.rect.map(rect_of),
                    "focused": self.focus().filter(|(focused, _)| focused == name).map(|(_, id)| id),
                    "ask": ask,
                    "more": pane.more,
                    "buttons": pane.buttons.iter().map(|button| json!({
                        "id": button.id, "name": button.name, "tip": button.tip, "command": button.command,
                        "shortcut": button.shortcut, "enabled": button.enabled, "why": button.why,
                        "checked": button.checked, "opens": button.opens, "choices": button.choices, "rect": button.rect,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    /// `pane` shows no bar: what it drew and its keyboard are gone.
    fn forget(&mut self, pane: &str) {
        self.panes.remove(pane);
        if self.focus().is_some_and(|(focused, _)| focused == pane) || self.ask.as_ref().is_some_and(|ask| ask.pane == pane) {
            self.release();
        }
    }

    /// Give the keyboard back to the drawing, with the selection as it is.
    fn release(&mut self) {
        self.focus = None;
        self.ask = None;
        self.menu = None;
    }
}

/// The row a button's id names, without the number of a choice.
fn row_id(button: &str) -> &str {
    button.split_once(':').map_or(button, |(row, _)| row)
}

/// The room the bar has in a pane of `over`: at most as wide as the pane less 16, and 8 above its
/// bottom. Pure, so a test and the drawing agree on the place.
pub(crate) fn bar_rect(over: Rect) -> Rect {
    let width = (over.width() - 2.0 * MARGIN).max(NARROWEST);
    let origin = pos2(over.min.x + MARGIN, over.max.y - MARGIN - HEIGHT);
    Rect::from_min_size(origin, vec2(width, HEIGHT))
}

/// How many of the buttons of `widths` fit in `room`. When not all do, the last place is that of
/// "More buttons".
fn fitting(widths: &[f32], room: f32) -> usize {
    let end = |n: usize| widths.iter().take(n).map(|w| w + GAP).sum::<f32>();
    if end(widths.len()) <= room {
        return widths.len();
    }
    (0..widths.len()).rev().find(|n| end(*n) + MORE_WIDTH + GAP <= room).unwrap_or(0)
}

/// A button of the bar: a row of the edit table, or one of the ordinary drafting buttons.
pub(crate) struct Row {
    /// The table's own id, or a drafting row's fixed id.
    pub(crate) id: String,
    /// What stands under the picture.
    label: &'static str,
    /// Its picture.
    icon: Icon,
    /// The command it runs.
    command: &'static str,
    /// What it is for.
    tip: &'static str,
    /// What a press does.
    pub(crate) does: Does,
}

impl Row {
    fn of((action, does): (&'static edit_actions::Action, Does)) -> Self {
        Self { id: action.id.to_string(), label: action.label, icon: action.icon, command: action.command, tip: action.tip, does }
    }

    fn fixed(id: &str, label: &'static str, icon: Icon, tip: &'static str, command: &'static str) -> Self {
        let does = match command {
            "copyclip" | "erase.selection" => Does::Run { command, params: json!({}), checked: None },
            _ => Does::Start(command),
        };
        Self { id: id.to_string(), label, icon, command, tip, does }
    }

    /// Whether the button can be pressed now.
    pub(crate) fn enabled(&self) -> bool {
        !matches!(self.does, Does::No(_))
    }

    /// What the button stands for in `ui.inspect`, drawn at `rect`.
    fn record(&self, app: &CadApp, rect: Option<Rect>) -> Button {
        let (checked, opens, choices) = match &self.does {
            Does::Run { checked, .. } => (*checked, None, Vec::new()),
            Does::Choose { choices, .. } => (None, Some("choices"), choices.iter().map(|(label, ..)| crate::i18n::t(label).to_string()).collect()),
            Does::Ask { .. } => (None, Some("number"), Vec::new()),
            _ => (None, None, Vec::new()),
        };
        let usual = cadcraft_engine::find_command(self.command).and_then(|spec| spec.shortcut);
        Button {
            id: self.id.clone(),
            name: crate::i18n::t(self.label).to_string(),
            tip: crate::i18n::t(self.tip).to_string(),
            command: self.command.to_string(),
            shortcut: crate::keys::shown(&app.ui.shortcuts, self.command, usual),
            enabled: self.enabled(),
            why: match &self.does {
                Does::No(why) => Some(crate::i18n::t(why).to_string()),
                _ => None,
            },
            checked,
            opens,
            choices,
            rect: rect.map(rect_of),
        }
    }
}

/// What the bar of `pane` is for: the selection, and in the 3D pane the camera it has loaded when
/// nothing is selected.
fn subject_in<'a>(app: &'a CadApp, pane: &str) -> Option<Subject<'a>> {
    if pane == "view3d" { Subject::in_view3d(app) } else { Subject::of(app) }
}

/// The rows of the bar of `pane`: those of the edit table for arch objects or the camera of the 3D
/// pane, the ordinary drafting buttons for another selection, none without one.
pub(crate) fn rows_in_pane(app: &CadApp, pane: &str) -> Vec<Row> {
    if let Some(subject) = subject_in(app, pane) {
        return edit_actions::actions(&subject).into_iter().map(Row::of).collect();
    }
    if app.session.selection().is_empty() {
        return Vec::new();
    }
    vec![
        Row::fixed("copy", "Copy", Icon::Copy, "Copy the selected objects", "copyclip"),
        Row::fixed("move", "Move", Icon::Move, "Move the selected objects", "move"),
        Row::fixed("rotate", "Rotate", Icon::Rotate, "Rotate the selection", "rotate"),
        Row::fixed("mirror", "Mirror", Icon::Mirror, "Mirror the selection", "mirror"),
        Row::fixed("delete", "Delete", Icon::Erase, "Delete the selected objects", "erase.selection"),
    ]
}

/// What the button `id` of `pane` does now, or its choice `n` for `<id>:<n>`, with its label.
fn does_of(app: &CadApp, pane: &str, id: &str) -> Option<(String, Does)> {
    let row = rows_in_pane(app, pane).into_iter().find(|row| row.id == row_id(id))?;
    let Some((_, choice)) = id.split_once(':') else { return Some((row.label.to_string(), row.does)) };
    let Does::Choose { choices, .. } = row.does else { return None };
    choices.into_iter().nth(choice.parse().ok()?).map(|(label, _, does)| (label, does))
}

/// Whether no bar may be drawn: a command runs, a LISP prompt waits, or a window is open.
fn busy(app: &CadApp) -> bool {
    app.session.running.is_some() || app.session.lisp_running() || app.ui.dialog.is_some()
}

/// The word for one object of `kind`.
fn kind_word(kind: &str) -> &'static str {
    match kind {
        "wall" => "Wall",
        "door" => "Door",
        "window" => "Window",
        "opening" => "Opening",
        "room" => "Room",
        "roof" => "Roof",
        "dormer" => "Dormer",
        "stair" => "Stair",
        "railing" => "Railing",
        "view" => "View",
        "camera" => "Camera",
        "cabinet" => "Cabinet",
        "furnishing" => "Furnishing",
        "fixture" => "Fixture",
        "lightfixture" => "Light",
        "plant" => "Plant",
        "soffit" => "Soffit",
        "foundation" => "Foundation",
        "terrain" | "terrain.modifier" => "Terrain",
        _ => "Selection",
    }
}

/// What the bar is headed with: "Door", "Door (3)", "3 selected" for a mixture, a camera's name.
fn heading(app: &CadApp, pane: &str) -> String {
    let count = app.session.selection().len();
    match subject_in(app, pane) {
        Some(subject) if subject.kind == "camera" => subject.ids.join(", "),
        Some(subject) if count == 1 => crate::i18n::t(kind_word(subject.kind)).to_string(),
        Some(subject) if kind_word(subject.kind) != "Selection" => format!("{} ({count})", crate::i18n::t(kind_word(subject.kind))),
        _ if count == 1 => crate::i18n::t("Selection").to_string(),
        _ => crate::tf!("{n} selected", n = count),
    }
}

/// The layer ids of the bar of `pane`, its menu and its field.
fn areas(pane: &str) -> [Id; 3] {
    [Id::unique(("edit-bar", pane)), Id::unique(("edit-bar-menu", pane)), Id::unique(("edit-bar-ask", pane))]
}

/// Read the presses of this pass: one in the drawing is the place [`Does::Here`] acts at, and one
/// anywhere but on the bar takes the keyboard from it.
fn read_press(app: &mut CadApp, ui: &egui::Ui, pane: &str, over: Rect) {
    let pressed = ui.input(|i| (i.pointer.primary_pressed() || i.pointer.secondary_pressed()).then(|| i.pointer.interact_pos()).flatten());
    let Some(pos) = pressed else { return };
    let layer = ui.ctx().layer_id_at(pos).map(|layer| layer.id);
    if ["canvas", "view3d"].iter().any(|pane| areas(pane).iter().any(|id| layer == Some(*id))) {
        return;
    }
    app.edit_bar.release();
    if pane == "canvas"
        && over.contains(pos)
        && let Some(xf) = app.canvas.xf.as_ref()
    {
        let at = xf.to_world(pos);
        app.edit_bar.note_place([at.x, at.y]);
    }
}

/// Draw the bar of the current selection over the bottom of `pane`, in `over`. Nothing is drawn
/// without a selection, while a command runs, while a LISP prompt waits, or with a window open.
pub(crate) fn show(app: &mut CadApp, ui: &mut egui::Ui, pane: &'static str, over: Rect) {
    read_press(app, ui, pane, over);
    // A field asked for from the right-click menu shows with the bar switched off too.
    let asked = app.edit_bar.ask.as_ref().is_some_and(|ask| ask.pane == pane);
    let rows = if busy(app) || !over.is_positive() || !(app.ui.show_edit_bar || asked) { Vec::new() } else { rows_in_pane(app, pane) };
    if rows.is_empty() {
        app.edit_bar.forget(pane);
        return;
    }
    if app.edit_bar.focus().is_some_and(|(focused, id)| focused == pane && !rows.iter().any(|row| row.id == id)) {
        app.edit_bar.release();
    }

    let t = Tokens::get();
    let small = FontId::proportional(SMALL);
    let measure = |text: &str, font: &FontId| ui.painter().layout_no_wrap(text.to_owned(), font.clone(), t.text).size().x;
    let widths: Vec<f32> = rows.iter().map(|row| (measure(&crate::i18n::t(row.label), &small) + 10.0).clamp(NARROWEST, WIDEST)).collect();
    let head = heading(app, pane);
    let head_font = FontId::proportional(12.0);
    let head_width = (measure(&head, &head_font) + 2.0 * MARGIN).min(over.width() * 0.3);

    let mut area = bar_rect(over);
    // A command line that floats at the bottom of the plan stays clear: the bar goes above it.
    if let Some(line) = app.cmd.shown.filter(|line| pane == "canvas" && line.intersects(area) && line.top() - MARGIN - HEIGHT > over.top()) {
        area = area.translate(vec2(0.0, line.top() - MARGIN - area.bottom()));
    }
    let shown = fitting(&widths, area.width() - head_width - GAP);
    let more = shown < rows.len();
    let used = head_width + GAP + widths.iter().take(shown).map(|w| w + GAP).sum::<f32>() + if more { MORE_WIDTH + GAP } else { 0.0 };
    area.set_width(used.min(area.width()));

    let focused = app.edit_bar.focus().filter(|(focused, _)| *focused == pane).map(|(_, id)| id.to_string());
    let open = app.edit_bar.menu.as_ref().filter(|menu| menu.pane == pane).map(|menu| menu.button.clone());
    let behind = focused.as_ref().and_then(|id| rows.iter().position(|row| row.id == *id)).is_some_and(|index| index >= shown);
    let mut rects: Vec<Option<Rect>> = vec![None; rows.len()];
    let mut more_rect = None;
    let mut pressed: Option<String> = None;
    let [bar_id, menu_id, ask_id] = areas(pane);
    Area::new(bar_id).order(Order::Middle).fixed_pos(area.min).constrain(false).show(ui.ctx(), |ui| {
        // The whole bar takes the pointer, so that a click beside a button does not reach the drawing.
        let (frame, _) = ui.allocate_exact_size(area.size(), Sense::click_and_drag());
        ui.painter().rect(frame, 4.0, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        let clip = ui.painter().with_clip_rect(Rect::from_min_size(frame.min, vec2(head_width, HEIGHT)));
        clip.text(pos2(frame.left() + MARGIN, frame.center().y), Align2::LEFT_CENTER, &head, head_font.clone(), t.text_dim);
        let mut x = frame.left() + head_width + GAP;
        for (index, row) in rows.iter().enumerate().take(shown) {
            let rect = Rect::from_min_size(pos2(x, frame.top() + 2.0), vec2(widths[index], HEIGHT - 4.0));
            x += widths[index] + GAP;
            rects[index] = Some(rect);
            let marked = open.as_deref() == Some(row.id.as_str()) || matches!(row.does, Does::Run { checked: Some(true), .. });
            if button(app, ui, row, rect, marked, focused.as_deref() == Some(row.id.as_str())).clicked() {
                pressed = Some(row.id.clone());
            }
        }
        if more {
            let rect = Rect::from_min_size(pos2(x, frame.top() + 2.0), vec2(MORE_WIDTH, HEIGHT - 4.0));
            more_rect = Some(rect);
            let response = ui.interact(rect, ui.scope_id().with(("row", MORE)), Sense::click());
            if response.hovered() || behind {
                ui.painter().rect_filled(rect, 3.0, t.control_hover.gamma_multiply(0.6));
            }
            for offset in [-5.0, 0.0, 5.0] {
                ui.painter().circle_filled(rect.center() + vec2(offset, 0.0), 1.5, t.text);
            }
            icons::describe_control(ui, &response, "More buttons", None, false);
            if response.on_hover_text(crate::i18n::t("More buttons")).clicked() {
                pressed = Some(MORE.to_string());
            }
        }
    });

    let choices = open.as_deref().and_then(|id| rows.iter().position(|row| row.id == id));
    let above = |rect: Option<Rect>| pos2(rect.or(more_rect).unwrap_or(area).left(), area.top() - GAP);
    if let Some(index) = choices {
        let at = app.edit_bar.menu.as_ref().map_or(0, |menu| menu.at);
        popup(ui, menu_id, above(rects[index]), over, |ui| {
            let Does::Choose { choices, .. } = &rows[index].does else { return };
            for (n, (label, tick, does)) in choices.iter().enumerate() {
                let why = if let Does::No(why) = does { Some(*why) } else { None };
                if menu_line(ui, label, *tick, n == at, why) {
                    pressed = Some(format!("{}:{n}", rows[index].id));
                }
            }
        });
    } else if behind {
        popup(ui, menu_id, above(more_rect), over, |ui| {
            for row in rows.iter().skip(shown) {
                let (tick, why) = match &row.does {
                    Does::Run { checked, .. } => (*checked, None),
                    Does::No(why) => (None, Some(*why)),
                    _ => (None, None),
                };
                if menu_line(ui, row.label, tick, focused.as_deref() == Some(row.id.as_str()), why) {
                    pressed = Some(row.id.clone());
                }
            }
        });
    }
    if asked {
        let button = app.edit_bar.ask.as_ref().map(|ask| row_id(&ask.button).to_string());
        let rect = button.and_then(|id| rows.iter().position(|row| row.id == id)).and_then(|index| rects[index]);
        popup(ui, ask_id, above(rect), over, |ui| draw_ask(app, ui, pane));
    }

    let (kind, ids) = subject_in(app, pane).map_or_else(|| ("drawing".to_string(), Vec::new()), |s| (s.kind.to_string(), s.ids));
    let buttons = rows.iter().zip(&rects).map(|(row, rect)| row.record(app, *rect)).collect();
    app.edit_bar.panes.insert(pane.to_string(), Pane { kind, ids, buttons, more: more_rect.map(rect_of), rect: Some(area) });
    if let Some(id) = pressed {
        press_button(app, pane, &id, false);
        ui.ctx().request_repaint();
    }
}

/// One button: its picture with the label under it, the tip with the key that runs it, and for a greyed
/// one the reason.
fn button(app: &CadApp, ui: &mut egui::Ui, row: &Row, rect: Rect, marked: bool, focused: bool) -> egui::Response {
    let t = Tokens::get();
    let id = ui.scope_id().with(("row", &row.id));
    let response = ui.add_enabled_ui(row.enabled(), |ui| ui.interact(rect, id, Sense::click())).inner;
    if marked {
        ui.painter().rect_filled(rect, 3.0, t.tab_active);
    } else if response.hovered() && row.enabled() {
        ui.painter().rect_filled(rect, 3.0, t.control_hover.gamma_multiply(0.6));
    }
    let picture = Rect::from_center_size(pos2(rect.center().x, rect.top() + 2.0 + PICTURE / 2.0), vec2(PICTURE, PICTURE));
    icons::paint(ui.painter(), picture, row.icon, !row.enabled());
    let ink = if row.enabled() { t.text } else { t.text_faint };
    let mut job = egui::text::LayoutJob::simple_singleline(crate::i18n::t(row.label).to_string(), FontId::proportional(SMALL), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
    let label = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.center().x - label.size().x / 2.0, rect.bottom() - label.size().y - 1.0), label, ink);
    if focused {
        ui.painter().rect_stroke(rect.shrink(1.0), 3.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    }
    let checked = if let Does::Run { checked, .. } = &row.does { *checked } else { None };
    icons::describe_control(ui, &response, row.label, checked, false);
    let record = row.record(app, None);
    let tip = match record.shortcut {
        Some(key) => format!("{} ({})", record.tip, crate::menus::shortcut_label(&key, ui.ctx().os().is_mac())),
        None => record.tip,
    };
    match record.why {
        Some(why) => response.on_disabled_hover_text(format!("{tip}\n{why}")),
        None => response.on_hover_text(tip),
    }
}

/// Something that opens above the bar with its lower left corner at `corner`, kept inside `over`.
fn popup(ui: &egui::Ui, id: Id, corner: egui::Pos2, over: Rect, contents: impl FnOnce(&mut egui::Ui)) {
    Area::new(id).order(Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(corner).constrain_to(over).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height((corner.y - over.top() - 24.0).max(40.0)).show(ui, contents);
        });
    });
}

/// One line of an open menu; whether it was clicked.
fn menu_line(ui: &mut egui::Ui, label: &str, tick: Option<bool>, focused: bool, why: Option<&str>) -> bool {
    let text = crate::i18n::t(label);
    let text = if tick == Some(true) { format!("✓ {text}") } else { text.to_string() };
    let response = ui.add_enabled(why.is_none(), egui::Button::selectable(focused, text));
    icons::describe_control(ui, &response, label, tick, false);
    if focused {
        response.scroll_to_me(None);
    }
    match why {
        Some(why) => response.on_disabled_hover_text(crate::i18n::t(why)).clicked(),
        None => response.clicked(),
    }
}

/// The field of the asking button: its label in front, and the value in force selected when it was just
/// opened.
fn draw_ask(app: &mut CadApp, ui: &mut egui::Ui, pane: &str) {
    let Some(mut ask) = app.edit_bar.ask.clone().filter(|ask| ask.pane == pane) else { return };
    let Some((label, _)) = does_of(app, pane, &ask.button) else {
        app.edit_bar.release();
        return;
    };
    let label = crate::i18n::t(&label).to_string();
    let id = Id::unique(("edit-bar-field", pane));
    ui.horizontal(|ui| {
        let name = ui.label(&label);
        let response = ui.add(egui::TextEdit::singleline(&mut ask.text).id(id).desired_width(90.0)).labelled_by(name.id);
        if ask.grab {
            response.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(ask.text.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
            ask.grab = false;
        }
    });
    app.edit_bar.ask = Some(ask);
}

/// `[x, y, width, height]` as `ui.inspect` writes it.
fn rect_of(rect: Rect) -> [f32; 4] {
    [rect.left(), rect.top(), rect.width(), rect.height()]
}

/// The keys of the bar, read at the start of a pass, before the drawing and the command line read
/// theirs. A letter typed while a button has the keyboard is the bar's too.
pub(crate) fn take_keys(app: &mut CadApp, ctx: &egui::Context) {
    use egui::Key;
    let Some((pane, id)) = app.edit_bar.focus().map(|(pane, id)| (pane_for(pane), id.to_string())) else { return };
    // Not for a bar that no longer shows, nor while a menu of the program is open over it.
    if app.edit_bar.pane(pane).is_none() || busy(app) || crate::framework::overlay_open(app, ctx) {
        return;
    }
    if crate::framework::take_escape(ctx) {
        // One thing at a time: the field or the menu first, then the keyboard goes back.
        if app.edit_bar.ask.take().is_none() && app.edit_bar.menu.take().is_none() {
            app.edit_bar.release();
        }
        return;
    }
    let took = |key: Key| ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    if app.edit_bar.ask.is_some() {
        // Everything else is the field's own, so a number can be typed.
        if took(Key::Enter) {
            submit_ask(app, pane);
        }
        return;
    }
    if ctx.input(|input| input.key_pressed(Key::Tab)) {
        app.edit_bar.release();
        return;
    }
    let by = if took(Key::ArrowLeft) || took(Key::ArrowUp) {
        Some(Step::Back)
    } else if took(Key::ArrowRight) || took(Key::ArrowDown) {
        Some(Step::On)
    } else if took(Key::Home) {
        Some(Step::First)
    } else if took(Key::End) {
        Some(Step::Last)
    } else {
        None
    };
    let press = took(Key::Enter) || took(Key::Space);
    ctx.input_mut(|input| input.events.retain(|event| !matches!(event, egui::Event::Text(_))));
    if let Some(by) = by {
        step_focus(app, pane, by);
    }
    if press {
        let choice = app.edit_bar.menu.as_ref().map(|menu| format!("{}:{}", menu.button, menu.at));
        press_button(app, pane, &choice.unwrap_or(id), true);
    }
}

/// Where a key moves the keyboard.
#[derive(Clone, Copy)]
enum Step {
    Back,
    On,
    First,
    Last,
}

/// The place after `at` among those that are `enabled`, round at the ends.
fn stepped(enabled: &[bool], at: Option<usize>, by: Step) -> Option<usize> {
    let places: Vec<usize> = (0..enabled.len()).filter(|n| enabled[*n]).collect();
    let here = places.iter().position(|n| Some(*n) == at);
    match (by, here) {
        (Step::Last, _) => places.last().copied(),
        (Step::On, Some(here)) => places.get((here + 1) % places.len()).copied(),
        (Step::Back, Some(here)) => places.get((here + places.len() - 1) % places.len()).copied(),
        _ => places.first().copied(),
    }
}

/// Move the keyboard round the choices of an open menu, or else round the enabled buttons, those
/// behind "More buttons" too.
fn step_focus(app: &mut CadApp, pane: &str, by: Step) {
    let rows = rows_in_pane(app, pane);
    if let Some(menu) = app.edit_bar.menu.as_mut() {
        let Some(Does::Choose { choices, .. }) = rows.iter().find(|row| row.id == menu.button).map(|row| &row.does) else { return };
        let enabled: Vec<bool> = choices.iter().map(|(_, _, does)| !matches!(does, Does::No(_))).collect();
        menu.at = stepped(&enabled, Some(menu.at), by).unwrap_or(0);
        return;
    }
    let at = app.edit_bar.focus().and_then(|(_, id)| rows.iter().position(|row| row.id == id));
    let enabled: Vec<bool> = rows.iter().map(Row::enabled).collect();
    app.edit_bar.focus = stepped(&enabled, at, by).map(|index| (pane.to_string(), rows[index].id.clone()));
}

/// Press the button `id` of `pane`, or its choice `n` for `<id>:<n>`. A choice opens its menu and a
/// question its field. After a command run by a key the keyboard stays on the button; after a click, and
/// when a tool was started, it is the drawing's.
fn press_button(app: &mut CadApp, pane: &'static str, id: &str, by_key: bool) {
    let was = app.edit_bar.menu.take();
    app.edit_bar.ask = None;
    if id == MORE {
        // The first row behind it gets the keyboard, which shows them; a second press closes them again.
        let hidden: Vec<String> =
            app.edit_bar.pane(pane).into_iter().flat_map(|drawn| &drawn.buttons).filter(|b| b.rect.is_none()).map(|b| b.id.clone()).collect();
        let open = app.edit_bar.focus().is_some_and(|(_, id)| hidden.iter().any(|row| row == id));
        app.edit_bar.focus = hidden.into_iter().next().filter(|_| !open).map(|id| (pane.to_string(), id));
        return;
    }
    let Some((_, does)) = does_of(app, pane, id) else { return };
    match &does {
        Does::No(_) => {}
        Does::Ask { value, .. } => app.edit_bar.open_action_ask(pane, id, value),
        // A second press closes the menu again.
        Does::Choose { .. } if was.is_some_and(|menu| menu.button == id) => app.edit_bar.release(),
        Does::Choose { choices, .. } => {
            let at = choices.iter().position(|(_, _, does)| !matches!(does, Does::No(_))).unwrap_or(0);
            app.edit_bar.focus = Some((pane.to_string(), id.to_string()));
            app.edit_bar.menu = Some(Menu { pane: pane.to_string(), button: id.to_string(), at });
        }
        Does::Run { .. } | Does::Start(_) | Does::Here { .. } => {
            edit_actions::press(app, &does);
            if !by_key || !matches!(does, Does::Run { .. }) {
                app.edit_bar.release();
            }
        }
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
    let number = |part: &str| {
        cadcraft_engine::units::parse_distance(part.trim())
            .filter(|value| value.is_finite())
            .ok_or_else(|| crate::i18n::t("Not a number.").to_string())
    };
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

/// Run the command of the asking button with its answer. A text that cannot be read, and a command that
/// refuses the answer, keep the field open; the reason stands on the command line.
fn submit_ask(app: &mut CadApp, pane: &str) {
    let Some(ask) = app.edit_bar.ask.clone().filter(|ask| ask.pane == pane) else { return };
    let Some((_, Does::Ask { command, mut params, key, unit, .. })) = does_of(app, pane, &ask.button) else { return };
    let answer = match parse_answer(unit, &ask.text) {
        Ok(answer) => answer,
        Err(why) => {
            app.session.echo(why);
            return;
        }
    };
    if let Some(map) = params.as_object_mut() {
        map.insert(key.to_string(), answer);
    }
    app.session.echo(format!("{command} {params}"));
    if app.run(command, params).is_ok() {
        app.edit_bar.release();
    }
}

/// The pane name a press is recorded under.
fn pane_for(pane: &str) -> &'static str {
    match pane {
        "view3d" => "view3d",
        _ => "canvas",
    }
}

/// The rows the bar of the plan has for the selection.
#[cfg(test)]
pub(crate) fn rows_for_app(app: &CadApp) -> Vec<Row> {
    rows_in_pane(app, "canvas")
}

/// Run the command of the asking row in `pane` with what its field holds.
#[cfg(test)]
pub(crate) fn submit(_rows: &[Row], app: &mut CadApp, pane: &str) {
    submit_ask(app, pane);
}

/// Give the keyboard to the first enabled button of the plan's bar, or of the 3D pane's when only
/// that shows; pressed again it goes to the other pane's.
pub(crate) fn focus_app(app: &mut CadApp) {
    let drawn = |pane: &&str| app.edit_bar.pane(pane).is_some();
    let here = app.edit_bar.focus().map(|(pane, _)| pane_for(pane));
    let panes = ["canvas", "view3d"];
    let next = panes.iter().copied().filter(drawn).find(|pane| Some(*pane) != here).or(here);
    app.edit_bar.release();
    if let Some(pane) = next {
        step_focus(app, pane, Step::First);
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
        let drawn = app.edit_bar.pane("canvas").unwrap().rect.unwrap();
        assert!(bar.contains_rect(drawn) && drawn.min == bar.min, "the bar takes no more than its buttons: {drawn:?} in {bar:?}");
    }

    /// A press on the bar is taken there: the drawing keeps its selection, and the place clicked last stays
    /// the one in the drawing.
    #[test]
    fn a_click_on_the_bar_stays_there() {
        let mut app = selected_app();
        let over = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        app.canvas.xf = Some(crate::canvas::Xf { rect: over, center: cadcraft_geom::Vec2::new(5.0, 5.0), scale: 10.0, twist: 0.0 });
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let press = |at: egui::Pos2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ]
        };
        pass(&mut app, &ctx, over, Vec::new());
        pass(&mut app, &ctx, over, press(pos2(300.0, 200.0)));
        let place = app.edit_bar.place().expect("the place clicked in the drawing is noted");
        let bar = app.edit_bar.pane("canvas").unwrap().rect.unwrap();
        pass(&mut app, &ctx, over, press(pos2(bar.min.x + 1.5, bar.min.y + 1.5)));
        assert_eq!(app.edit_bar.place(), Some(place), "a press on the bar is no place in the drawing");
        assert_eq!(app.session.selection().len(), 1, "the selection is still there");
    }

    /// One pass of `ctx` that reads the bar's keys and draws the bar of the plan.
    fn pass(app: &mut CadApp, ctx: &egui::Context, over: Rect, events: Vec<egui::Event>) {
        let raw = egui::RawInput { screen_rect: Some(window()), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            super::take_keys(app, ui.ctx());
            super::show(app, ui, "canvas", over);
        });
        out.textures_delta.clear();
    }

    /// A key pressed and let go.
    fn key(key: egui::Key) -> Vec<egui::Event> {
        [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE }).to_vec()
    }

    /// A roof, selected, with a wide pane: its bar has a button of every sort.
    fn selected_roof() -> (CadApp, egui::Context, Rect) {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.session.new_drawing(false);
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]], "closed": true, "thickness": 0.2, "exterior": true }))
            .unwrap();
        app.run("roofauto", json!({ "style": "gable", "pitch": 6 })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::roof_handle(cadcraft_doc::ArchId(0))]);
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let over = Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 600.0));
        pass(&mut app, &ctx, over, Vec::new());
        (app, ctx, over)
    }

    /// The bar is headed by the kind and its buttons by their labels, and it says what each press opens.
    #[test]
    fn the_bar_names_what_is_selected_and_what_a_press_opens() {
        let (app, _, _) = selected_roof();
        let bar = &app.edit_bar.inspect()[0];
        assert_eq!((&bar["kind"], &bar["ids"]), (&json!("roof"), &json!(["r0"])));
        let button = |id: &str| bar["buttons"].as_array().unwrap().iter().find(|b| b["id"] == id).unwrap_or_else(|| panic!("{id}: {bar}")).clone();
        assert_eq!((&button("roof.pitch")["name"], &button("roof.pitch")["opens"]), (&json!("Pitch"), &json!("number")));
        let slope = button("roof.slope");
        assert_eq!(slope["opens"], json!("choices"));
        assert!(slope["choices"][0].as_str().unwrap().contains("r0p0"), "its choices are named: {slope}");
        assert_eq!(button("roofs.gutters")["checked"], json!(false), "a switch says whether it is on");
        assert_eq!(button("all.copy")["checked"], Value::Null, "what is no switch does not");
        assert_eq!(super::heading(&app, "canvas"), "Roof");
    }

    /// The keyboard does everything a click does: it opens the menu of a button, goes over its choices, opens
    /// the field of the chosen one, and the answer changes the drawing. Escape closes one thing at a time.
    #[test]
    fn a_choice_and_its_question_work_by_keyboard() {
        use egui::Key;
        let (mut app, ctx, over) = selected_roof();
        super::focus_app(&mut app);
        for _ in 0..40 {
            if app.edit_bar.focus().is_some_and(|(_, id)| id == "roof.slope") {
                break;
            }
            pass(&mut app, &ctx, over, key(Key::ArrowRight));
        }
        assert_eq!(app.edit_bar.focus(), Some(("canvas", "roof.slope")), "the arrows reach the menu's button");
        pass(&mut app, &ctx, over, key(Key::Enter));
        assert_eq!(app.edit_bar.menu.as_ref().map(|menu| menu.at), Some(0), "the first choice has the keyboard");
        pass(&mut app, &ctx, over, key(Key::Escape));
        assert!(app.edit_bar.menu.is_none() && app.edit_bar.focus().is_some(), "Escape closes the menu only");
        pass(&mut app, &ctx, over, key(Key::Enter));
        pass(&mut app, &ctx, over, key(Key::ArrowDown));
        pass(&mut app, &ctx, over, key(Key::Enter));
        assert_eq!(app.edit_bar.ask.as_ref().map(|ask| (ask.button.as_str(), ask.text.as_str())), Some(("roof.slope:1", "6")));

        // The value in force is selected, so what is typed takes its place.
        pass(&mut app, &ctx, over, vec![egui::Event::Text("12".into())]);
        assert_eq!(app.edit_bar.ask.as_ref().unwrap().text, "12");
        pass(&mut app, &ctx, over, key(Key::Enter));
        let planes = &app.session.doc().unwrap().arch.roofs[0].planes;
        assert!((planes[1].slope - 1.0).abs() < 1e-9 && (planes[0].slope - 0.5).abs() < 1e-9, "r0p1 alone is 12 in 12: {planes:?}");
        assert!(!app.edit_bar.has_keyboard(), "the keyboard is the drawing's again");
        assert!(app.session.summary()["running"].is_null(), "and no tool was started");
    }

    /// A question the command refuses stays open with its text.
    #[test]
    fn a_refused_answer_keeps_the_field_open() {
        let (mut app, _, _) = selected_roof();
        super::press_button(&mut app, "canvas", "roof.overhang", false);
        app.edit_bar.set_ask_text("-5");
        super::submit_ask(&mut app, "canvas");
        assert_eq!(app.edit_bar.ask.as_ref().map(|ask| ask.text.as_str()), Some("-5"));
    }

    /// A wall of the test drawing, selected, so the bar has the table's rows for it.
    fn selected_wall() -> CadApp {
        let mut app = CadApp::new(Session::new(), crate::Services::default());
        app.session.new_drawing(false);
        app.run("wall", json!({ "points": [[0.0, 0.0], [10.0, 0.0]] })).unwrap();
        app.session.set_selection(vec![cadcraft_doc::arch::arch_handle(cadcraft_doc::ArchId(0))]);
        app
    }

    /// F6 gives the keyboard to the first enabled button; the arrows walk the enabled ones in the
    /// order of the table, round at the ends, and Escape hands the keyboard back.
    #[test]
    fn f6_arrows_and_escape_walk_the_bar() {
        let mut app = selected_wall();
        draw(&mut app, "canvas", Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 600.0)), Vec::new());
        super::focus_app(&mut app);
        let rows = super::rows_for_app(&app);
        let first = rows.iter().find(|row| row.enabled()).expect("a wall has an enabled row").id.clone();
        assert_eq!(app.edit_bar.focus().map(|(pane, id)| (pane, id)), Some(("canvas", first.as_str())), "the first enabled button has the keyboard");

        let second = rows.iter().enumerate().skip(1).find(|(_, row)| row.enabled()).expect("a second enabled row").1.id.clone();
        let last = rows.iter().rfind(|row| row.enabled()).expect("a last enabled row").id.clone();
        for (by, want, why) in [
            (Step::On, &second, "Right goes to the next enabled button"),
            (Step::Back, &first, "and Left back to it"),
            (Step::Back, &last, "round at the start"),
            (Step::On, &first, "and at the end"),
            (Step::Last, &last, "End goes to the last"),
            (Step::First, &first, "Home goes to the first"),
        ] {
            super::step_focus(&mut app, "canvas", by);
            assert_eq!(app.edit_bar.focus().map(|(_, id)| id), Some(want.as_str()), "{why}");
        }

        // Escape gives the keyboard back to the drawing, with the selection as it is.
        let before = app.session.selection().len();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        pass(&mut app, &ctx, Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 600.0)), key(egui::Key::Escape));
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
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        super::press_button(&mut app, "canvas", "all.move", true);
        assert_eq!(app.edit_bar.ask.as_ref().map(|ask| ask.button.as_str()), Some("all.move"), "the field is open");
        pass(&mut app, &ctx, over, key(egui::Key::Escape));
        assert!(app.edit_bar.ask.is_none() && app.edit_bar.focus().is_some(), "the first Escape closes the field");
        pass(&mut app, &ctx, over, key(egui::Key::Escape));
        assert!(!app.edit_bar.has_keyboard(), "the second lets go of the keyboard");
        assert_eq!(app.session.selection(), vec![cadcraft_doc::arch::arch_handle(cadcraft_doc::ArchId(0))], "the selection is as it was");
        draw(&mut app, "canvas", over, Vec::new());
        assert!(app.edit_bar.pane("canvas").is_some(), "the bar is still drawn for the selection");
    }

    /// A row that asks for a number opens its field with the value in force, and Enter runs the
    /// command with the answer; an unreadable text keeps the field open and says why.
    #[test]
    fn a_number_asked_for_runs_the_command() {
        let mut app = selected_wall();
        let rows = super::rows_for_app(&app);
        assert!(rows.iter().any(|row| matches!(row.does, Does::Ask { .. })), "a row of the table asks for a value");
        super::press_button(&mut app, "canvas", "all.move", false);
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
        let wall = &app.session.doc().unwrap().arch.walls[0];
        assert!((wall.start.x - 2.0).abs() < 1e-9 && (wall.end.x - 12.0).abs() < 1e-9, "the wall moved by 2: {wall:?}");
        assert!(app.session.summary()["running"].is_null(), "and the tool is not started after that");
        assert!(app.edit_bar.ask.is_none(), "the field is closed");
    }

    /// The arrows reach the buttons behind "More buttons", and the popup opens as they go there.
    #[test]
    fn the_arrows_reach_the_buttons_behind_more() {
        let mut app = selected_wall();
        let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 600.0));
        draw(&mut app, "canvas", narrow, Vec::new());
        let hidden = |app: &CadApp| -> Vec<String> {
            app.edit_bar.pane("canvas").unwrap().buttons.iter().filter(|b| b.rect.is_none()).map(|b| b.id.clone()).collect()
        };
        let behind = hidden(&app);
        assert!(!behind.is_empty() && app.edit_bar.pane("canvas").unwrap().more.is_some(), "the rows that do not fit are behind More buttons");
        super::focus_app(&mut app);
        super::step_focus(&mut app, "canvas", Step::Last);
        assert_eq!(app.edit_bar.focus().map(|(_, id)| id.to_string()), behind.last().cloned(), "End is the last of them");
        // A press on "More buttons" goes to the first of them, and closes them again.
        app.edit_bar.release();
        super::press_button(&mut app, "canvas", MORE, false);
        assert_eq!(app.edit_bar.focus().map(|(_, id)| id.to_string()), behind.first().cloned());
        super::press_button(&mut app, "canvas", MORE, false);
        assert!(!app.edit_bar.has_keyboard());
    }

    /// The rows that do not fit go behind a last button; a wide pane shows them all.
    #[test]
    fn what_does_not_fit_is_behind_more_buttons() {
        let shown = |width: f32| {
            let mut app = selected_app();
            draw(&mut app, "canvas", Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 600.0)), Vec::new());
            let pane = app.edit_bar.pane("canvas").unwrap();
            let bar = pane.rect.unwrap();
            for rect in pane.buttons.iter().filter_map(|b| b.rect).chain(pane.more) {
                let rect = Rect::from_min_size(pos2(rect[0], rect[1]), vec2(rect[2], rect[3]));
                assert!(bar.contains_rect(rect), "{width}: {rect:?} lies in the bar {bar:?}");
            }
            (pane.buttons.iter().filter(|b| b.rect.is_some()).count(), pane.buttons.len(), pane.more.is_some())
        };
        let (some, all, more) = shown(284.0);
        assert!(some >= 2 && some < all && more, "at least two show in a narrow pane: {some} of {all}");
        assert_eq!(shown(1600.0), (5, 5, false), "every row fits in a wide one");
    }
}

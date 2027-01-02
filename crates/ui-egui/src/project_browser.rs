//! The project browser panel (phase 36): floors, plan views, elevations and sections, cameras, sheets and other layouts,
//! schedules, framing drawings and saved views, each once and under a name of its own.
//!
//! The list is made from the drawing in every frame and never kept, so whatever changes it shows in the next one. What is
//! kept is how somebody looks at it ([`State`]). Every change goes through a command ([`run`]).

use std::collections::BTreeSet;

use cadcraft_doc::arch::project::{ProjectGroup, ProjectItem, ProjectKind, ProjectRef, project_items};
use egui::{Event, EventFilter, Key, Rect, Sense, pos2, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::icons::{self, Icon};
use crate::theme::Tokens;

mod rows;
#[cfg(test)]
mod tests;

use rows::{Line, Spot, lines};

/// Height of a line, in points.
const ROW: f32 = 20.0;
/// How far an item stands in from its heading.
const INDENT: f32 = 16.0;
/// Side of the picture of an item.
const ICON: f32 = 15.0;

/// What the panel remembers from frame to frame. It belongs to the window: another drawing only takes the keyboard's place.
#[derive(Clone, Debug, Default)]
pub struct State {
    search: String,
    closed: BTreeSet<ProjectGroup>,
    /// The line the keyboard is on, and the place it had: what is gone hands the keyboard to what took its place.
    at: Option<Spot>,
    index: usize,
    /// The tree has the keyboard: as of the last frame.
    has_keys: bool,
    /// Give the tree the keyboard in the next frame it is drawn in.
    take_keys: bool,
    /// Bring the line of the keyboard into sight.
    reveal: bool,
    /// The drawing of the last frame.
    drawing: Option<u64>,
    shown: Shown,
}

/// What the last frame drew.
#[derive(Clone, Debug, Default)]
struct Shown {
    viewport: egui::ViewportId,
    frame: u64,
    panel: Option<Rect>,
    /// The height the lines had to show in.
    height: f32,
    headings: Vec<(ProjectGroup, Rect)>,
    items: Vec<(ProjectRef, Rect)>,
    open_ms: f64,
    worst_ms: f64,
}

/// The one Tab stop of the tree: its lines have the keyboard through it.
fn tree_id() -> egui::Id {
    egui::Id::unique("project_browser_tree")
}

fn search_id() -> egui::Id {
    egui::Id::unique("project_browser_search")
}

/// The items of the drawing that is open, none without one.
fn items(app: &CadApp) -> Option<Vec<ProjectItem>> {
    Some(project_items(app.session.doc().ok()?, &app.session.layout_space()))
}

/// Run `command` for the panel: it is written to the history as it could be typed. A refusal is there too ([`CadApp::run`]).
fn run(app: &mut CadApp, command: &str, params: Value) -> Result<Value, String> {
    app.session.echo(format!("{command} {params}"));
    app.run(command, params)
}

/// Open an item. A camera looks into the 3D view, so that is opened with it.
fn open(app: &mut CadApp, item: &ProjectRef) {
    if run(app, "project.open", json!({ "item": item.to_string() })).is_ok() && item.kind == ProjectKind::Camera && !app.ui.show_three_d {
        let _ = run(app, "ui.show3d", json!({ "on": true }));
    }
}

/// What belongs to one row beside its text: renaming, the menu, dragging.
fn row_extras(app: &mut CadApp, ui: &mut egui::Ui, response: &egui::Response, row: &ProjectItem) {
    let _ = (app, ui, response, row);
}

/// What lies beside the panel: the picture of an item.
fn overlay(app: &mut CadApp, ui: &mut egui::Ui, panel: Rect) {
    let _ = (app, ui, panel);
}

impl State {
    /// Put the keyboard on line `index` of `lines`.
    fn go(&mut self, lines: &[Line], index: usize) {
        self.index = index.min(lines.len().saturating_sub(1));
        self.at = lines.get(self.index).map(Line::spot);
        self.reveal = true;
    }

    /// The line the keyboard is on. When it is gone: the heading of a group that was closed over it, else the line that
    /// took its place.
    fn settle(&mut self, items: &[ProjectItem], lines: &[Line]) {
        let Some(at) = &self.at else { return };
        if let Some(index) = lines.iter().position(|line| line.is(at)) {
            self.index = index;
            return;
        }
        let group = match at {
            Spot::Item(item) if self.search.trim().is_empty() => items.iter().find(|i| i.item == *item).map(|i| i.group),
            _ => None,
        };
        let heading = group.and_then(|group| lines.iter().position(|line| line.is(&Spot::Heading(group))));
        self.go(lines, heading.unwrap_or(self.index));
    }

    fn toggle(&mut self, group: ProjectGroup) {
        if !self.closed.remove(&group) {
            self.closed.insert(group);
        }
    }
}

/// The keys while the tree or its search has the keyboard, before any shortcut looks at them.
pub fn take_keys(app: &mut CadApp, ctx: &egui::Context) {
    // Called once in every frame, before anything is drawn: behind another tab the panel shows nothing.
    let shown = &mut app.project.shown;
    shown.panel = None;
    shown.headings.clear();
    shown.items.clear();
    let focused = ctx.memory(|m| m.focused());
    app.project.has_keys = focused == Some(tree_id());
    if focused == Some(search_id()) {
        // The first Escape clears the search, the second one leaves it.
        if crate::framework::escape_pressed(ctx) && crate::framework::take_escape(ctx) && std::mem::take(&mut app.project.search).is_empty() {
            ctx.memory_mut(|m| m.surrender_focus(search_id()));
        }
        return;
    }
    if focused != Some(tree_id()) {
        return;
    }
    if crate::framework::escape_pressed(ctx) && crate::framework::take_escape(ctx) {
        (app.project.at, app.project.has_keys) = (None, false);
        return ctx.memory_mut(|m| m.surrender_focus(tree_id()));
    }
    // A shortcut with Ctrl or Cmd (Undo after a deletion) is the drawing's: the tree steps aside for this pass.
    let chord = |e: &Event| {
        matches!(e, Event::Copy | Event::Cut | Event::Paste(_)) || matches!(e, Event::Key { modifiers, .. } if modifiers.command || modifiers.ctrl)
    };
    if ctx.input(|i| i.events.iter().any(chord)) {
        app.project.take_keys = true;
        ctx.memory_mut(|m| m.surrender_focus(tree_id()));
    }
    // Every other key is the tree's, whether it does something with it or not.
    let mut keys = Vec::new();
    let mut typed = String::new();
    ctx.input_mut(|i| {
        i.events.retain(|event| match event {
            Event::Key { key, pressed, modifiers, .. } if !chord(event) && *key != Key::Tab => {
                if *pressed && !modifiers.any() {
                    keys.push(*key);
                }
                false
            }
            Event::Text(text) => {
                typed.push_str(text);
                false
            }
            _ => true,
        });
    });
    if !keys.is_empty() {
        for key in keys {
            press(app, key);
        }
        ctx.request_repaint();
    }
    // Letters are searched for, and the field has the keyboard from then on.
    if !typed.trim().is_empty() {
        app.project.search.push_str(typed.trim_start());
        let mut edit = egui::text_edit::TextEditState::load(ctx, search_id()).unwrap_or_default();
        let end = egui::text::CCursor::new(app.project.search.chars().count());
        edit.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        edit.store(ctx, search_id());
        ctx.memory_mut(|m| m.request_focus(search_id()));
    }
}

/// One key of the tree.
fn press(app: &mut CadApp, key: Key) {
    let Some(items) = items(app) else { return };
    let mut state = std::mem::take(&mut app.project);
    let lines = lines(&items, &state.closed, &state.search);
    state.settle(&items, &lines);
    let page = ((state.shown.height / ROW) as usize).saturating_sub(1).max(1);
    let (here, line) = (state.index, lines.get(state.index).copied().filter(|_| state.at.is_some()));
    let mut todo: Option<(Key, ProjectRef)> = None;
    match (key, line) {
        (_, None) if !lines.is_empty() => state.go(&lines, 0),
        (Key::ArrowUp, _) => state.go(&lines, here.saturating_sub(1)),
        (Key::ArrowDown, _) => state.go(&lines, here + 1),
        (Key::PageUp, _) => state.go(&lines, here.saturating_sub(page)),
        (Key::PageDown, _) => state.go(&lines, here + page),
        (Key::Home, _) => state.go(&lines, 0),
        (Key::End, _) => state.go(&lines, lines.len()),
        (Key::ArrowLeft, Some(Line::Item(item))) => {
            let heading = lines.iter().position(|line| line.is(&Spot::Heading(item.group)));
            state.go(&lines, heading.unwrap_or(here));
        }
        (Key::ArrowLeft, Some(Line::Heading { group, .. })) => drop(state.closed.insert(group)),
        (Key::ArrowRight, Some(Line::Heading { group, .. })) => drop(state.closed.remove(&group)),
        (Key::Enter, Some(Line::Heading { group, .. })) => state.toggle(group),
        (Key::Enter | Key::Delete, Some(Line::Item(item))) => todo = Some((key, item.item.clone())),
        _ => {}
    }
    app.project = state;
    match todo {
        Some((Key::Enter, item)) => open(app, &item),
        Some((_, item)) => drop(run(app, "project.delete", json!({ "item": item.to_string() }))),
        None => {}
    }
}

/// The panel's body. It scrolls itself, so no scroll area is put round it.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    let start = crate::now_ms();
    let panel = ui.max_rect().intersect(ui.clip_rect());
    let Some(items) = items(app) else {
        ui.label(crate::tl!("No drawing is open"));
        app.project.shown = Shown { panel: Some(panel), ..Shown::default() };
        return;
    };
    let mut state = std::mem::take(&mut app.project);
    let drawing = app.session.state().ok().map(|s| s.uid);
    if state.drawing != drawing {
        (state.drawing, state.at) = (drawing, None);
    }
    search_field(ui, &mut state);
    let lines = lines(&items, &state.closed, &state.search);
    state.settle(&items, &lines);
    let (viewport, frame) = (ui.ctx().viewport_id(), ui.ctx().cumulative_frame_nr());
    let before = std::mem::take(&mut state.shown);
    state.shown = Shown { viewport, frame, panel: Some(panel), ..Shown::default() };

    // One Tab stop for all lines: there may be hundreds.
    let area = ui.available_rect_before_wrap();
    let tree = ui.interact(area, tree_id(), Sense::focusable_noninteractive());
    tree.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tree, true, crate::tl!("Project Browser")));
    if std::mem::take(&mut state.take_keys) {
        tree.request_focus();
    }
    let has_keys = ui.memory(|m| m.has_focus(tree_id()));
    if has_keys {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(tree_id(), EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true })
        });
        if state.at.is_none() {
            state.go(&lines, 0);
        }
    }
    state.has_keys = has_keys;
    let reveal = std::mem::take(&mut state.reveal).then_some(state.index);
    app.project = state;

    let mut act = None;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let scroll = egui::ScrollArea::vertical().id_salt("project_browser").auto_shrink([false, false]).animated(false);
    let out = scroll.show_rows(ui, ROW, lines.len(), |ui, range| {
        if let Some(index) = reveal {
            let top = ui.max_rect().top() + (index as f32 - range.start as f32) * ROW;
            ui.scroll_to_rect(Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(1.0, ROW)), None);
        }
        for line in lines.get(range).unwrap_or_default() {
            let did = match line {
                Line::Heading { group, count, closed } => heading(app, ui, (*group, *count, *closed)),
                Line::Item(item) => row(app, ui, item),
            };
            act = did.or(act.take());
        }
    });
    if reveal.is_some() {
        // The line comes into sight in the pass after this one.
        ui.ctx().request_repaint();
    }
    app.project.shown.height = out.inner_rect.height();
    overlay(app, ui, panel);
    match act {
        Some(Act::Mark(spot)) => mark(app, ui, spot),
        Some(Act::Toggle(group)) => {
            app.project.toggle(group);
            mark(app, ui, Spot::Heading(group));
        }
        Some(Act::Open(item)) => {
            mark(app, ui, Spot::Item(item.clone()));
            open(app, &item);
        }
        None => {}
    }
    let (shown, took) = (&mut app.project.shown, crate::now_ms() - start);
    // The first frame after the panel was away makes the text of its lines: that is the time it takes to open.
    let went_on = before.open_ms > 0.0 && before.viewport == viewport && before.frame + 1 >= frame;
    (shown.open_ms, shown.worst_ms) = if went_on { (before.open_ms, before.worst_ms.max(took)) } else { (took, 0.0) };
}

/// What somebody did to a line with the mouse.
enum Act {
    Mark(Spot),
    Toggle(ProjectGroup),
    Open(ProjectRef),
}

/// Give a line the keyboard.
fn mark(app: &mut CadApp, ui: &egui::Ui, spot: Spot) {
    (app.project.at, app.project.has_keys) = (Some(spot), true);
    ui.memory_mut(|m| m.request_focus(tree_id()));
    ui.ctx().request_repaint();
}

fn search_field(ui: &mut egui::Ui, state: &mut State) {
    let keep_escape = EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true };
    let field = egui::TextEdit::singleline(&mut state.search)
        .id(search_id())
        .hint_text(crate::tl!("Search"))
        .desired_width(f32::INFINITY)
        .event_filter(keep_escape);
    let response = ui.add(field);
    let name = crate::tl!("Search the project");
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::TextInput, true, name);
        info.current_text_value = Some(state.search.clone());
        info
    });
    crate::control::record_widget(ui, &response, "Search the project", "textbox", None);
    ui.add_space(4.0);
}

/// Room for one line: its place, and what the mouse does there. It is no Tab stop of its own.
fn line_space(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug) -> (Rect, egui::Response) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), ROW));
    (rect, ui.interact(rect, tree_id().with(id), Sense::CLICK))
}

/// What a line has behind it: the pointer over it, or the keyboard on it.
fn backing(app: &CadApp, ui: &egui::Ui, rect: Rect, response: &egui::Response, active: bool, spot: impl Fn(&Spot) -> bool) {
    let t = Tokens::get();
    if active {
        ui.painter().rect_filled(rect, 0.0, t.tab_active);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, t.control_hover);
    }
    if app.project.at.as_ref().is_some_and(spot) && app.project.has_keys {
        ui.painter().rect_stroke(rect.shrink(1.0), 2.0, egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
    }
}

fn heading(app: &mut CadApp, ui: &mut egui::Ui, (group, count, closed): (ProjectGroup, usize, bool)) -> Option<Act> {
    let (rect, response) = line_space(ui, ("group", group));
    let t = Tokens::get();
    backing(app, ui, rect, &response, false, |spot| *spot == Spot::Heading(group));
    let p = ui.painter();
    let chevron = Rect::from_center_size(pos2(rect.left() + 9.0, rect.center().y), vec2(12.0, 12.0));
    icons::paint(p, chevron, if closed { Icon::ChevronRight } else { Icon::ChevronDown }, false);
    let number = p.layout_no_wrap(count.to_string(), crate::theme::small(), t.text_dim);
    let number_at = pos2(rect.right() - 6.0 - number.size().x, rect.center().y - number.size().y * 0.5);
    let name = crate::i18n::t(group.name());
    let (text, _) = crate::chrome::elided(p, name, crate::theme::body(), t.text, number_at.x - 6.0 - (rect.left() + 20.0));
    p.galley(pos2(rect.left() + 20.0, rect.center().y - text.size().y * 0.5), text, t.text);
    p.galley(number_at, number, t.text_dim);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, true, !closed, name));
    crate::control::record_widget(ui, &response, group.name(), "button", Some(!closed));
    let seen = rect.intersect(ui.clip_rect());
    if seen.is_positive() {
        app.project.shown.headings.push((group, seen));
    }
    response.clicked().then_some(Act::Toggle(group))
}

fn row(app: &mut CadApp, ui: &mut egui::Ui, item: &ProjectItem) -> Option<Act> {
    let (rect, mut response) = line_space(ui, ("item", &item.item));
    let t = Tokens::get();
    backing(app, ui, rect, &response, item.active, |spot| matches!(spot, Spot::Item(at) if *at == item.item));
    let p = ui.painter();
    let middle = rect.center().y;
    let square = |x: f32, side: f32| Rect::from_min_size(pos2(x, middle - side * 0.5), vec2(side, side));
    let mut x = rect.left() + INDENT;
    icons::paint(p, square(x, ICON), rows::icon(item), false);
    x += ICON + 5.0;
    if item.open {
        p.circle_filled(pos2(x + 2.0, middle), 2.0, t.accent);
        x += 8.0;
    }
    let pin = if item.pinned { 15.0 } else { 0.0 };
    let room = rect.right() - 6.0 - pin - x;
    // The name comes first: the note has what the name leaves, and at most two fifths.
    let (name, cut) = crate::chrome::elided(p, &item.name, crate::theme::body(), t.text, room);
    let (note, _) = crate::chrome::elided(p, &rows::note(item), crate::theme::small(), t.text_dim, (room - name.size().x - 8.0).min(room * 0.4));
    let name_at = pos2(x, middle - name.size().y * 0.5);
    let after = x + name.size().x;
    // The fonts have no bold of their own here: drawn twice, a hair apart, it reads as bold.
    if item.active {
        p.galley(name_at + vec2(0.5, 0.0), name.clone(), t.text);
    }
    p.galley(name_at, name, t.text);
    if item.pinned {
        icons::paint(p, square(after + 3.0, 11.0), Icon::Fix, true);
    }
    if !item.note.is_empty() && note.size().x > 10.0 {
        p.galley(pos2(rect.right() - 6.0 - note.size().x, middle - note.size().y * 0.5), note, t.text_dim);
    }
    // The name as it is: a sheet called Line is not a command, and is not translated.
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, item.active, &item.name));
    crate::control::record_widget(ui, &response, &item.name, "button", Some(item.active));
    let seen = rect.intersect(ui.clip_rect());
    if seen.is_positive() {
        app.project.shown.items.push((item.item.clone(), seen));
    }
    if cut {
        response = response.on_hover_text(&item.name);
    }
    row_extras(app, ui, &response, item);
    if response.double_clicked() { Some(Act::Open(item.item.clone())) } else { response.clicked().then(|| Act::Mark(Spot::Item(item.item.clone()))) }
}

/// `ui.inspect`'s `projectBrowser`: null while the panel is not shown.
pub fn inspect(app: &CadApp) -> Value {
    if !app.ui.docking.layout().contains(&crate::docking::Panel::Project) {
        return Value::Null;
    }
    let (state, listed) = (&app.project, items(app).unwrap_or_default());
    let rect = |r: Option<&Rect>| r.map_or(Value::Null, |r| json!([r.left(), r.top(), r.width(), r.height()]));
    let places: std::collections::HashMap<&ProjectRef, &Rect> = state.shown.items.iter().map(|(item, r)| (item, r)).collect();
    let (mut groups, mut listed_rows) = (Vec::new(), Vec::new());
    for line in lines(&listed, &state.closed, &state.search) {
        match line {
            Line::Heading { group, count, closed } => {
                let at = state.shown.headings.iter().find(|(g, _)| *g == group).map(|(_, r)| r);
                groups.push(json!({ "group": group.key(), "name": group.name(), "count": count, "closed": closed, "rect": rect(at) }));
            }
            Line::Item(i) => listed_rows.push(json!({
                "item": i.item.to_string(), "group": i.group.key(), "name": i.name, "note": i.note, "level": i.level,
                "open": i.open, "active": i.active, "pinned": i.pinned, "rect": rect(places.get(&i.item).copied()),
            })),
        }
    }
    let focused = state.at.as_ref().filter(|_| state.has_keys).and_then(|at| match at {
        Spot::Item(item) => Some(item.to_string()),
        Spot::Heading(_) => None,
    });
    json!({
        "rect": rect(state.shown.panel.as_ref()), "search": state.search, "focused": focused, "groups": groups, "rows": listed_rows,
        "drawn": state.shown.items.len(), "openMs": state.shown.open_ms, "worstMs": state.shown.worst_ms,
        "rename": null, "menu": null, "drag": null, "picture": null,
    })
}

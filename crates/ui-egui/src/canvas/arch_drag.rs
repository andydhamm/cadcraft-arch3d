//! Dragging arch objects in the plan: a press on a handle of the selected object, or on the body of
//! an arch object, followed by a drag moves it. All rules (what is under the pointer, which handles
//! show, what a drop gives) come from [`cadcraft_engine::arch_drag`]; this file only carries the
//! pointer to them and draws what they answer.
//!
//! A press with no command running arms a drag ([`begin`]). Once [`super::press::Press`] says the
//! press has become a drag, the drag is live: every frame [`update`] asks for a preview and the
//! model stays as it is. Letting go runs the one command of the preview ([`finish`]), or says why
//! the drop is refused. Escape ([`cancel`]) drops the drag and the release after it does nothing.

use cadcraft_doc::Handle;
use cadcraft_engine::arch_drag::{self, DragKind, DragPart, DragPreview, DragTarget};
use cadcraft_geom::Vec2;
use egui::{Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};

use super::Xf;
use crate::CadApp;
use crate::theme::Tokens;

/// How near (points) a press must be to a handle's centre to take it.
const HANDLE_PICK_PX: f32 = 8.0;
/// The side (points) of a handle square, and the diameter of the round rotate handle.
const HANDLE_PX: f32 = 10.0;

/// An arch drag in progress (armed while the press may still be a click, live once it is a drag).
pub(crate) struct ArchDrag {
    /// What is dragged and by which part.
    pub target: DragTarget,
    /// Where the press went down (drawing units).
    pub press: Vec2,
    /// The preview at the pointer, as of the last [`update`].
    pub preview: DragPreview,
}

/// The drag that ended last, for `ui.inspect`.
pub(crate) struct LastDrag {
    /// The object's id.
    pub id: String,
    /// Whether the drop ran its command.
    pub committed: bool,
    /// The snap the drop had.
    pub snap: Option<&'static str>,
    /// The sentence the drop was refused with.
    pub refused: Option<String>,
}

/// The level the plan shows, as the drag rules number it.
fn shown_level(doc: &cadcraft_doc::Drawing) -> usize {
    doc.arch.plan_level.unwrap_or(0) as usize
}

/// What kind of object the id of a handle belongs to.
fn kind_of(doc: &cadcraft_doc::Drawing, id: &str, part: DragPart) -> DragKind {
    use cadcraft_arch::dimension::ArchObject;
    if matches!(part, DragPart::Eye | DragPart::Target | DragPart::Height) {
        return DragKind::Camera;
    }
    let found = cadcraft_arch::dimension::handle_of_label(&doc.arch, id).and_then(|h| cadcraft_arch::dimension::object_of(&doc.arch, h));
    match found {
        Some(ArchObject::Wall(_)) => DragKind::Wall,
        Some(ArchObject::Opening(_)) => DragKind::Opening,
        Some(ArchObject::Cabinet(_)) => DragKind::Cabinet,
        Some(ArchObject::Fixture(_)) => DragKind::Fixture,
        Some(ArchObject::Furnishing(_)) => DragKind::Furnishing,
        None => DragKind::Plant,
    }
}

/// The selectable proxy handle of the object a body drag moves.
fn proxy_handle(doc: &cadcraft_doc::Drawing, target: &DragTarget) -> Option<Handle> {
    if target.kind == DragKind::Plant {
        let n: u32 = target.id.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
        return Some(cadcraft_doc::arch::plant_handle(cadcraft_doc::ArchId(n)));
    }
    cadcraft_arch::dimension::handle_of_label(&doc.arch, &target.id)
}

/// Whether a press may arm a drag: nothing is running and nothing else holds the pointer.
fn idle(app: &CadApp) -> bool {
    app.session.running.is_none()
        && !app.session.prompting()
        && app.session.pending_window.is_none()
        && app.canvas.arch_drag.is_none()
        && matches!(app.session.layout_space(), cadcraft_doc::Space::Model)
}

/// A primary press at `world` / `screen` with no command running: arms a drag of the handle within
/// [`HANDLE_PICK_PX`] of the press, else of the arch object under it. Returns whether one is armed.
pub(crate) fn begin(app: &mut CadApp, world: Vec2, screen: Pos2, xf: &Xf) -> bool {
    app.canvas.arch_armed = None;
    if !idle(app) || xf.scale <= 0.0 || !xf.scale.is_finite() {
        return false;
    }
    let Ok(doc) = app.session.doc() else { return false };
    let selection = app.session.selection();
    let set = arch_drag::handles(doc, &selection, 1.0 / xf.scale);
    let mut armed = set.handles.iter().find(|h| xf.to_screen(h.at).distance(screen) <= HANDLE_PICK_PX).map(|h| DragTarget {
        id: h.id.clone(),
        kind: kind_of(doc, &h.id, h.part),
        part: h.part,
    });
    if armed.is_none() {
        let aperture = app.session.pixel_size() * app.session.settings.pickbox.max(1.0) * 1.5;
        // An entity under the press wins, as it does for the click.
        let entity = cadcraft_engine::select::pick_in(doc, &app.session.space(), app.session.viewport_frozen(), world, aperture).is_some();
        if !entity {
            armed = arch_drag::target_at(doc, shown_level(doc), world, aperture);
        }
    }
    let Some(target) = armed else { return false };
    app.canvas.arch_armed = Some(ArchDrag { target, press: world, preview: DragPreview::default() });
    true
}

/// Whether the armed drag is of a handle (the press then does nothing else).
pub(crate) fn armed_handle(app: &CadApp) -> bool {
    app.canvas.arch_armed.as_ref().is_some_and(|a| a.target.part != DragPart::Body)
}

/// The armed drag becomes live: a body drag selects its object.
pub(crate) fn go_live(app: &mut CadApp) {
    let Some(armed) = app.canvas.arch_armed.take() else { return };
    if armed.target.part == DragPart::Body
        && let Ok(doc) = app.session.doc()
        && let Some(h) = proxy_handle(doc, &armed.target)
        && !app.session.selection().contains(&h)
    {
        app.session.set_selection(vec![h]);
    }
    app.canvas.arch_drag = Some(armed);
}

/// The pointer is at `world`: preview the drop there. The model is not touched.
pub(crate) fn update(app: &mut CadApp, world: Vec2, unit_per_px: f64) {
    let Some(mut drag) = app.canvas.arch_drag.take() else { return };
    if let Ok(doc) = app.session.doc() {
        drag.preview = arch_drag::preview(doc, &drag.target, drag.press, world, unit_per_px);
    }
    app.canvas.arch_drag = Some(drag);
}

/// The button came up on a live drag: refuse with the preview's sentence, run its command (one
/// undo step) or do nothing.
pub(crate) fn finish(app: &mut CadApp) {
    app.canvas.arch_armed = None;
    let Some(drag) = app.canvas.arch_drag.take() else { return };
    let (id, snap) = (drag.target.id, drag.preview.snap);
    let refusal = if let Some(sentence) = drag.preview.refused {
        Some(sentence)
    } else if let Some((cmd, params)) = drag.preview.commit {
        match app.session.execute(&cmd, &params) {
            Ok(done) => {
                if let Some(m) = done.get("message").and_then(Value::as_str) {
                    for l in m.lines() {
                        app.session.echo(l.to_string());
                    }
                }
                app.canvas.last_drag = Some(LastDrag { id, committed: true, snap, refused: None });
                return;
            }
            Err(e) => Some(e.sentence()),
        }
    } else {
        return;
    };
    if let Some(sentence) = &refusal {
        app.session.echo(sentence.clone());
    }
    app.canvas.last_drag = Some(LastDrag { id, committed: false, snap, refused: refusal });
}

/// Escape: drop the drag. The last drag stays as it was, and the press is forgotten so the release
/// after it selects and opens nothing.
pub(crate) fn cancel(app: &mut CadApp) {
    app.canvas.arch_drag = None;
    app.canvas.arch_armed = None;
    app.canvas.press = None;
}

/// The handles shown now: those of the selection, while nothing runs.
fn shown_handles(app: &CadApp, xf: &Xf) -> arch_drag::HandleSet {
    if app.session.running.is_some() || xf.scale <= 0.0 || !xf.scale.is_finite() {
        return arch_drag::HandleSet::default();
    }
    match app.session.doc() {
        Ok(doc) => arch_drag::handles(doc, &app.session.selection(), 1.0 / xf.scale),
        Err(_) => arch_drag::HandleSet::default(),
    }
}

fn handle_rect(xf: &Xf, at: Vec2) -> Rect {
    Rect::from_center_size(xf.to_screen(at), vec2(HANDLE_PX, HANDLE_PX))
}

/// Draw the handles, and while dragging the preview outline and labels. Colours are the theme's.
pub(crate) fn paint(app: &CadApp, painter: &egui::Painter, xf: &Xf, t: Tokens) {
    let set = shown_handles(app, xf);
    for [a, b] in &set.lines {
        painter.line_segment([xf.to_screen(*a), xf.to_screen(*b)], Stroke::new(1.0, t.selection));
    }
    for h in &set.handles {
        let r = handle_rect(xf, h.at);
        let stroke = Stroke::new(1.0, t.selection);
        if h.part == DragPart::Rotate {
            painter.circle_filled(r.center(), HANDLE_PX / 2.0, t.grip);
            painter.circle_stroke(r.center(), HANDLE_PX / 2.0, stroke);
        } else {
            painter.rect_filled(r, 0.0, t.grip);
            painter.rect_stroke(r, 0.0, stroke, StrokeKind::Middle);
        }
    }
    let Some(drag) = &app.canvas.arch_drag else { return };
    for ring in &drag.preview.outline {
        let pts: Vec<Pos2> = ring.iter().map(|p| xf.to_screen(*p)).collect();
        if pts.len() >= 2 {
            painter.add(Shape::line(pts, Stroke::new(2.0, t.selection)));
        }
    }
    for (at, text) in &drag.preview.labels {
        painter.text(xf.to_screen(*at), Align2::CENTER_BOTTOM, text, FontId::proportional(12.0), t.canvas_ink);
    }
}

/// The name a handle has for assistive technology.
fn handle_name(part: DragPart) -> &'static str {
    match part {
        DragPart::Rotate => crate::tl!("Rotate handle"),
        DragPart::Start => crate::tl!("Start handle"),
        DragPart::End => crate::tl!("End handle"),
        DragPart::Eye => crate::tl!("Camera eye handle"),
        DragPart::Target => crate::tl!("Camera target handle"),
        DragPart::Height => crate::tl!("Camera height handle"),
        DragPart::Body => crate::tl!("Object"),
    }
}

/// Each shown handle as a focusable widget with its name, and a live region that says how the last
/// drag ended.
pub(crate) fn widgets(app: &CadApp, ui: &egui::Ui, xf: &Xf) {
    for h in &shown_handles(app, xf).handles {
        let name = handle_name(h.part);
        let id = egui::Id::new(("arch-handle", &h.id, h.part.name()));
        let r = ui.interact(handle_rect(xf, h.at), id, Sense::focusable_noninteractive());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    }
    let Some(last) = &app.canvas.last_drag else { return };
    let said = match (&last.refused, last.committed) {
        (Some(why), _) => why.clone(),
        (None, true) => crate::tf!("Moved {id}", id = last.id),
        (None, false) => return,
    };
    let at = Rect::from_min_size(pos2(xf.rect.left(), xf.rect.bottom() - 1.0), vec2(1.0, 1.0));
    let r = ui.interact(at, egui::Id::new("arch-drag-said"), Sense::focusable_noninteractive());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, said.clone()));
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
}

/// The `drag`, `lastDrag` and `handles` of `ui.inspect`. Handle rects are in window points and need
/// the plan's transform; without one they are `null`.
pub(crate) fn inspect(app: &CadApp, xf: Option<&Xf>) -> (Value, Value, Value) {
    let drag = app.canvas.arch_drag.as_ref().map_or(Value::Null, |d| {
        let preview = if d.preview.values.is_object() { d.preview.values.clone() } else { json!({}) };
        json!({
            "id": d.target.id,
            "kind": d.target.kind.name(),
            "part": d.target.part.name(),
            "preview": preview,
            "snap": d.preview.snap,
            "refused": d.preview.refused,
        })
    });
    let last =
        app.canvas.last_drag.as_ref().map_or(Value::Null, |l| json!({"id": l.id, "committed": l.committed, "snap": l.snap, "refused": l.refused}));
    let handles = match xf {
        Some(xf) => shown_handles(app, xf)
            .handles
            .iter()
            .map(|h| {
                let r = handle_rect(xf, h.at);
                json!({
                    "id": h.id,
                    "part": h.part.name(),
                    "at": [h.at.x, h.at.y],
                    "rect": [r.left(), r.top(), r.width(), r.height()],
                })
            })
            .collect(),
        None => Vec::new(),
    };
    (drag, last, Value::Array(handles))
}

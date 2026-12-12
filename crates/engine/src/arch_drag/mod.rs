use cadcraft_doc::{ArchId, Drawing, Handle};
use cadcraft_geom::Vec2;
use serde_json::Value;

pub mod camera;
pub mod object;
pub mod opening;
pub mod wall;

/// Architecture drag target kinds, corresponding to the object categories that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    Opening,
    Wall,
    Furnishing,
    Cabinet,
    Fixture,
    Plant,
    Camera,
}

impl DragKind {
    /// Stable string name used in the drag contract and tests.
    pub fn name(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Wall => "wall",
            Self::Furnishing => "furnishing",
            Self::Cabinet => "cabinet",
            Self::Fixture => "fixture",
            Self::Plant => "plant",
            Self::Camera => "camera",
        }
    }
}

/// Which part of an arch object is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragPart {
    Body,
    Start,
    End,
    Rotate,
    Eye,
    Target,
    Height,
}

impl DragPart {
    /// Stable part name for previews and drag metadata.
    pub fn name(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Start => "start",
            Self::End => "end",
            Self::Rotate => "rotate",
            Self::Eye => "eye",
            Self::Target => "target",
            Self::Height => "height",
        }
    }
}

/// A resolved plan-space target under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct DragTarget {
    pub id: String,
    pub kind: DragKind,
    pub part: DragPart,
}

/// The handle data a single drag shows while a selection is active.
#[derive(Clone, Debug, PartialEq)]
pub struct DragHandle {
    pub id: String,
    pub part: DragPart,
    pub at: Vec2,
}

/// A set of draggable grips and connection lines to paint.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HandleSet {
    pub handles: Vec<DragHandle>,
    pub lines: Vec<[Vec2; 2]>,
}

/// The result of previewing a drag at a pointer location.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragPreview {
    pub values: Value,
    pub snap: Option<&'static str>,
    pub refused: Option<String>,
    pub commit: Option<(String, Value)>,
    pub outline: Vec<Vec<Vec2>>,
    pub labels: Vec<(Vec2, String)>,
}

/// Shared refusal response for later drag segments that are not implemented yet.
pub fn refused_preview() -> DragPreview {
    DragPreview {
        values: Value::Null,
        snap: None,
        refused: Some("Dragging this object is not available yet.".to_string()),
        commit: None,
        outline: Vec::new(),
        labels: Vec::new(),
    }
}

/// Resolve the arch object under a plan point.
pub fn target_at(d: &Drawing, level: usize, p: Vec2, aperture: f64) -> Option<DragTarget> {
    if !p.is_finite() || !aperture.is_finite() || aperture.is_sign_negative() {
        return None;
    }
    opening::hit(d, level, p, aperture)
        .or_else(|| wall::hit(d, level, p, aperture))
        .or_else(|| object::hit(d, level, p, aperture))
        .or_else(|| camera::hit(d, level, p, aperture))
}

/// Resolve a synthetic arch handle back to its drag kind and object id.
pub fn target_of_handle(h: Handle) -> Option<(DragKind, String)> {
    if let Some(id) = cadcraft_doc::arch::furnishing_id_of_handle(h) {
        return Some((DragKind::Furnishing, cadcraft_doc::arch::furnishing_label(id)));
    }
    if cadcraft_doc::arch::is_opening_handle(h) {
        let id = (h.0 - cadcraft_doc::arch::ARCH_HANDLE_BASE - cadcraft_doc::arch::OPENING_HANDLE_OFFSET) as u32;
        return Some((DragKind::Opening, format!("o{}", id)));
    }
    if cadcraft_doc::arch::is_arch_handle(h) {
        let id = (h.0 - cadcraft_doc::arch::ARCH_HANDLE_BASE) as u32;
        return Some((DragKind::Wall, format!("w{}", id)));
    }
    None
}

/// The drag kind and label of one selected proxy handle, by the lookup the plan's labels use, so every draggable kind
/// resolves (`target_of_handle` reads walls and openings only, and takes any other arch proxy for a wall). Plants have
/// no handles of their own, so they resolve to nothing here.
fn selected_target(d: &Drawing, h: Handle) -> Option<(DragKind, String)> {
    use cadcraft_arch::dimension::{ArchObject, object_label, object_of};
    let kind = match object_of(&d.arch, h)? {
        ArchObject::Wall(_) => DragKind::Wall,
        ArchObject::Opening(_) => DragKind::Opening,
        ArchObject::Cabinet(_) => DragKind::Cabinet,
        ArchObject::Fixture(_) => DragKind::Fixture,
        ArchObject::Furnishing(_) => DragKind::Furnishing,
    };
    Some((kind, object_label(&d.arch, h)?))
}

/// Handles for a single selected arch object (none for several selected objects or a non-arch handle), plus the
/// active saved camera's whenever one is set, selected or not (decision 129). Empty with a non-finite `unit_per_px`.
/// The UI (and MCP/CLI through `preview`) reads the grips it shows, and a press the handle it lands on, from here.
pub fn handles(d: &Drawing, selection: &[Handle], unit_per_px: f64) -> HandleSet {
    let mut out = HandleSet::default();
    if !unit_per_px.is_finite() {
        return out;
    }
    if let [one] = selection
        && let Some((kind, id)) = selected_target(d, *one)
    {
        match kind {
            DragKind::Wall => wall::handles(d, &id, unit_per_px, &mut out),
            DragKind::Opening => opening::handles(d, &id, unit_per_px, &mut out),
            DragKind::Furnishing | DragKind::Cabinet | DragKind::Fixture | DragKind::Plant => object::handles(d, &id, unit_per_px, &mut out),
            DragKind::Camera => camera::handles(d, &id, unit_per_px, &mut out),
        }
    }
    // The active saved camera (the one the 3D pane is showing) always adds its eye, target and
    // height handles and the eye-to-target line, so a plan drag can also move it. A selected
    // entity handle is never a camera handle (those are synthetic), so this never double-draws.
    if let Some(name) = d.arch.active_camera.as_deref() {
        camera::handles(d, name, unit_per_px, &mut out);
    }
    out
}

/// Build the preview for a drag. Unsupported drags refuse with the standard message.
pub fn preview(d: &Drawing, target: &DragTarget, press: Vec2, pointer: Vec2, unit_per_px: f64) -> DragPreview {
    if !press.is_finite() || !pointer.is_finite() || !unit_per_px.is_finite() {
        return refused_preview();
    }
    match target.kind {
        DragKind::Opening => opening::preview(d, target, press, pointer, unit_per_px),
        DragKind::Wall => wall::preview(d, target, press, pointer, unit_per_px),
        DragKind::Furnishing | DragKind::Cabinet | DragKind::Fixture | DragKind::Plant => object::preview(d, target, press, pointer, unit_per_px),
        DragKind::Camera => camera::preview(d, target, press, pointer, unit_per_px),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use cadcraft_doc::arch::{arch_handle, opening_handle};
    use serde_json::json;

    #[test]
    fn arch_drag_names_cover_every_kind_and_part() {
        let kinds =
            [DragKind::Opening, DragKind::Wall, DragKind::Furnishing, DragKind::Cabinet, DragKind::Fixture, DragKind::Plant, DragKind::Camera];
        let parts = [DragPart::Body, DragPart::Start, DragPart::End, DragPart::Rotate, DragPart::Eye, DragPart::Target, DragPart::Height];
        assert_eq!(
            kinds.iter().map(|k| k.name()).collect::<Vec<_>>(),
            vec!["opening", "wall", "furnishing", "cabinet", "fixture", "plant", "camera"]
        );
        assert_eq!(parts.iter().map(|p| p.name()).collect::<Vec<_>>(), vec!["body", "start", "end", "rotate", "eye", "target", "height"]);
    }

    #[test]
    fn arch_drag_handles_are_empty_without_a_selection() {
        let d = Drawing::default();
        assert!(handles(&d, &[], 1.0).handles.is_empty());
        assert!(handles(&d, &[Handle::default()], 1.0).handles.is_empty());
        assert!(handles(&d, &[], 1.0).lines.is_empty());
    }

    #[test]
    fn arch_drag_preview_of_an_unknown_id_is_refused_not_a_panic() {
        let d = Drawing::default();
        let target = DragTarget { id: "x99".to_string(), kind: DragKind::Wall, part: DragPart::Body };
        let preview = preview(&d, &target, Vec2::ZERO, Vec2::new(10.0, 20.0), 1.0);
        assert_eq!(preview.refused.as_deref(), Some("Dragging this object is not available yet."));
        assert!(preview.commit.is_none());
    }

    #[test]
    fn arch_drag_non_finite_pointer_is_refused() {
        let d = Drawing::default();
        let target = DragTarget { id: "w0".to_string(), kind: DragKind::Wall, part: DragPart::Body };
        let invalid = preview(&d, &target, Vec2::new(f64::NAN, 0.0), Vec2::new(1.0, 2.0), 1.0);
        assert_eq!(invalid.refused.as_deref(), Some("Dragging this object is not available yet."));
        let inf = preview(&d, &target, Vec2::new(f64::INFINITY, 0.0), Vec2::new(1.0, 2.0), 1.0);
        assert_eq!(inf.refused.as_deref(), Some("Dragging this object is not available yet."));
    }

    #[test]
    fn arch_drag_target_of_handle_maps_wall_and_opening_handles() {
        let wall = arch_handle(ArchId(0));
        let opening = opening_handle(ArchId(0));
        assert_eq!(target_of_handle(wall), Some((DragKind::Wall, "w0".to_string())));
        assert_eq!(target_of_handle(opening), Some((DragKind::Opening, "o0".to_string())));
    }

    /// A single selected wall exposes its Start and End handles at the centre-line
    /// endpoints — the behaviour the spec (and the UI grip drag) depends on. The
    /// pre-fix stub returned an empty set, so this fails until `handles` dispatches.
    #[test]
    fn arch_drag_handles_expose_wall_start_and_end_handles() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        let d = s.doc().expect("doc");
        assert!(d.arch.wall(ArchId(0)).is_some(), "wall w0 should exist");
        let hs = handles(d, &[arch_handle(ArchId(0))], 0.5);
        assert_eq!(hs.handles.len(), 2, "a wall exposes Start and End handles");
        assert!(hs.handles.iter().any(|h| h.part == DragPart::Start && h.at.near(Vec2::ZERO, 1e-6)), "missing Start handle");
        assert!(hs.handles.iter().any(|h| h.part == DragPart::End && h.at.near(Vec2::new(10.0, 0.0), 1e-6)), "missing End handle");
    }

    /// The selected object's handles are joined to the active saved camera's handles.
    /// With an active camera a wall selection shows 2 wall handles + 3 camera handles
    /// (Eye, Target, Height); the camera's line is also present.
    #[test]
    fn arch_drag_handles_adds_active_camera_handles() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("camera", &json!({ "save": "c", "kind": "full", "eye": [0.0, -5.0, 1.6], "target": [0.0, 0.0, 1.6] })).expect("camera");
        {
            let mut d = s.doc_mut().expect("doc");
            d.arch.active_camera = Some("c".to_string());
        }
        let d = s.doc().expect("doc");
        let hs = handles(d, &[arch_handle(ArchId(0))], 1.0);
        assert_eq!(hs.handles.len(), 5, "2 wall + 3 camera handles");
        assert_eq!(hs.lines.len(), 1, "camera eye-to-target line");
        assert!(hs.handles.iter().any(|h| h.part == DragPart::Eye && h.at.near(Vec2::new(0.0, -5.0), 1e-6)), "missing Eye handle");
        assert!(hs.handles.iter().any(|h| h.part == DragPart::Target && h.at.near(Vec2::ZERO, 1e-6)), "missing Target handle");
        // Height handle = eye.y - HEIGHT_HANDLE_PX * unit_per_px = -5.0 - 28.0 = -33.0.
        assert!(hs.handles.iter().any(|h| h.part == DragPart::Height && h.at.near(Vec2::new(0.0, -33.0), 1e-6)), "missing Height handle");
    }

    /// With no active camera a single wall shows only its two own handles.
    #[test]
    fn arch_drag_handles_omits_camera_when_none_active() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        let d = s.doc().expect("doc");
        assert!(d.arch.active_camera.is_none(), "no camera yet, so active should be empty");
        let hs = handles(d, &[arch_handle(ArchId(0))], 1.0);
        assert_eq!(hs.handles.len(), 2, "no active camera: only the wall's own handles");
        assert!(hs.lines.is_empty(), "no camera line without an active camera");
    }

    /// The active saved camera's handles are there with nothing selected (decision 129: the camera's handles live
    /// in the plan): guide section 07 and phase-28 check 04 drag the height handle right after `camera {use}`, and a
    /// press finds its handle through `handles` too, so an empty selection must not hide them.
    #[test]
    fn arch_drag_handles_show_the_active_camera_with_nothing_selected() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("camera", &json!({ "save": "c", "kind": "full", "eye": [0.0, -5.0, 1.6], "target": [0.0, 0.0, 1.6] })).expect("camera");
        {
            let mut d = s.doc_mut().expect("doc");
            d.arch.active_camera = Some("c".to_string());
        }
        let d = s.doc().expect("doc");
        let hs = handles(d, &[], 1.0);
        assert_eq!(hs.handles.len(), 3, "eye, target and height of the active camera: {:?}", hs.handles);
        assert!(hs.handles.iter().any(|h| h.part == DragPart::Height && h.at.near(Vec2::new(0.0, -33.0), 1e-6)), "missing Height handle");
        assert_eq!(hs.lines.len(), 1, "camera eye-to-target line");
        let several = handles(d, &[arch_handle(ArchId(0)), arch_handle(ArchId(0))], 1.0);
        assert_eq!(several.handles.len(), 3, "several selected: no object's grips, the camera's still");
    }

    /// A selected furnishing resolves to its kind and label and shows its rotate handle (phase-28 check 02 turns the
    /// chair by it). Only walls and openings resolved before, and every other arch proxy read as a wall with an id
    /// that does not exist.
    #[test]
    fn arch_drag_handles_show_a_selected_furnishings_rotate_handle() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        s.execute("library.place", &json!({ "item": "chair-dining-2", "at": [0.0, 0.0] })).expect("chair");
        let d = s.doc().expect("doc");
        let f = &d.arch.furnishings[0];
        let hs = handles(d, &[cadcraft_doc::arch::furnishing_handle(f.id)], 0.01);
        assert_eq!(hs.handles.len(), 1, "the chair's rotate handle: {:?}", hs.handles);
        assert_eq!(hs.handles[0].part, DragPart::Rotate);
        // The row names its object, as walls and cameras do (p28lib.inc contract 3): the canvas finds the kind a press
        // drags from this id, and `f0.rotate` named no object (it read as a plant).
        assert_eq!(hs.handles[0].id, cadcraft_arch::dimension::object_label(&d.arch, cadcraft_doc::arch::furnishing_handle(f.id)).unwrap());
    }

    /// Several selected objects are never resolved: the spec requires an empty
    /// `HandleSet`, so a multi-object drag never paints a single object's grips.
    #[test]
    fn arch_drag_handles_empty_for_multiple_selection() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [10.0, 0.0]]})).expect("wall");
        s.execute("wall", &json!({"points": [[0.0, 10.0], [0.0, 0.0]]})).expect("wall 2");
        let d = s.doc().expect("doc");
        let hs = handles(d, &[arch_handle(ArchId(0)), arch_handle(ArchId(1))], 1.0);
        assert!(hs.handles.is_empty(), "a multi-object selection shows no handles");
        assert!(hs.lines.is_empty(), "a multi-object selection shows no lines");
    }
}

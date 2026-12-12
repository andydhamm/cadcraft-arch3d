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

/// Handles for a single selected arch object, or an empty set when no single object is selected.
pub fn handles(d: &Drawing, selection: &[Handle], unit_per_px: f64) -> HandleSet {
    if selection.len() != 1 {
        return HandleSet::default();
    }
    let _ = (d, unit_per_px, selection[0]);
    HandleSet::default()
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
    use cadcraft_doc::arch::{arch_handle, opening_handle};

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
}

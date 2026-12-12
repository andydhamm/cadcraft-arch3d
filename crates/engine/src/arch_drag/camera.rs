use cadcraft_doc::Drawing;
use cadcraft_geom::Vec2;

use super::{DragPreview, DragTarget, HandleSet, refused_preview};

pub(super) fn hit(_d: &Drawing, _level: usize, _p: Vec2, _aperture: f64) -> Option<DragTarget> {
    None
}

pub(super) fn handles(_d: &Drawing, _id: &str, _unit_per_px: f64, _out: &mut HandleSet) {}

pub(super) fn preview(_d: &Drawing, _target: &DragTarget, _press: Vec2, _pointer: Vec2, _unit_per_px: f64) -> DragPreview {
    refused_preview()
}

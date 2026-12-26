//! What stands on the ground: how high the ground is under it, and following it.

use super::TerrainError;
use super::surface::SiteSurface;
use cadcraft_doc::arch::{ArchModel, ModifierKind, TerrainModifier};
use cadcraft_geom::{Vec2, point_in_polygon};

/// The height of the ground at `p`: the terrain's surface, and the top of the path that lies on it (the
/// last one where they cross). `None` where the terrain does not reach.
pub fn ground_at(surface: &SiteSurface, p: Vec2) -> Option<f64> {
    let z = surface.modified_at(p).filter(|z| z.is_finite())?;
    let on = |m: &TerrainModifier| match &m.kind {
        ModifierKind::Path { polygon, thickness, .. } if *thickness > 0.0 && thickness.is_finite() && point_in_polygon(polygon, p) => {
            Some(*thickness)
        }
        _ => None,
    };
    Some(z + surface.modifiers().iter().rev().find_map(on).unwrap_or(0.0))
}

/// The elevation above its level's floor of something on the ground at `at` on `level`.
pub fn elevation_on(model: &ArchModel, surface: &SiteSurface, level: u32, at: [f64; 2]) -> Option<f64> {
    let p = Vec2::new(at[0], at[1]);
    Some(ground_at(surface, p)? - crate::floor::floor_at(model, level, p))
}

/// The new elevation of every furnishing that stands on the ground and is no longer at its height; none
/// where the terrain does not reach, or without one.
pub fn unsettled(model: &ArchModel) -> Result<Vec<(usize, f64)>, TerrainError> {
    if model.terrain.is_none() || !model.furnishings.iter().any(|f| f.on_terrain) {
        return Ok(Vec::new());
    }
    let surface = SiteSurface::new(model)?;
    let standing = model.furnishings.iter().enumerate().filter(|(_, f)| f.on_terrain);
    let moved = standing.filter_map(|(i, f)| Some((i, elevation_on(model, &surface, f.level, f.at)?, f.elevation)));
    Ok(moved.filter(|(_, now, was)| (now - was).abs() > 1e-9).map(|(i, now, _)| (i, now)).collect())
}

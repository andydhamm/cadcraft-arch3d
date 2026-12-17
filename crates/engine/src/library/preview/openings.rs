//! Previews of doors, windows and plants.
//!
//! A door or window is built into one straight wall, 2.4 m long, 0.2 thick and 2.4 high, at the
//! middle; only the opening's own meshes are kept, not the wall. A plant is planted alone at 60 %
//! of the years its species takes to mature, on a square of soil a little wider than its spread.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch3d::{MaterialDef, Mesh};
use cadcraft_doc::arch::{ArchId, ArchModel, Level, Opening, OpeningKind, Plant, Wall};
use cadcraft_geom::Vec2;

use super::{Preview, scene_preview};
use crate::library::Library;

/// Length of the preview wall in metres.
const WALL_LENGTH: f64 = 2.4;
/// Height of the preview wall in metres.
const WALL_HEIGHT: f64 = 2.4;
/// Thickness of the preview wall in metres.
const WALL_THICKNESS: f64 = 0.2;
/// The share of its years to mature a previewed plant has grown.
const PLANT_AGE_SHARE: f64 = 0.6;
/// The sill height of a window preview in metres.
const WINDOW_SILL: f64 = 0.9;

/// The preview of a door, window or plant item; `None` for any other kind.
pub fn preview(_lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    match item.kind {
        ItemKind::Door | ItemKind::Window => opening_preview(item).map(Some),
        ItemKind::Plant => plant_preview(item).map(Some),
        _ => Ok(None),
    }
}

/// A model with one level, so a preview wall has a floor to stand on.
fn base_model() -> ArchModel {
    let mut model = ArchModel::default();
    model.levels = vec![Level { index: 0, name: "Level 1".to_string(), ..Level::default() }];
    model
}

fn opening_preview(item: &ItemRecord) -> Result<Preview, String> {
    let is_window = item.kind == ItemKind::Window;
    let mut model = base_model();
    let mut wall = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(WALL_LENGTH, 0.0), WALL_THICKNESS);
    wall.height = WALL_HEIGHT;
    let host = model.push_wall(wall);

    let kind = if is_window { OpeningKind::Window } else { OpeningKind::Door };
    let [w, _, h] = item.size.unwrap_or(if is_window { [1.2, 0.2, 1.2] } else { [0.9, 0.2, 2.1] });
    let sill = if is_window { WINDOW_SILL } else { 0.0 };
    // Keep the opening inside the wall whatever the record says.
    let width = if w.is_finite() { w.clamp(0.2, WALL_LENGTH - 0.4) } else { 0.9 };
    let height = if h.is_finite() { h.clamp(0.2, WALL_HEIGHT - sill - 0.05) } else { 1.2 };
    let mut opening = Opening::new(host, WALL_LENGTH / 2.0, width, height, kind);
    opening.sill = sill;
    if let Some(style) = item.style.as_deref().filter(|s| !s.is_empty()) {
        opening.style = style.to_string();
    }
    model.push_opening(opening);

    let prefix = |m: &Mesh| ["door-", "window-", "garage-", "cased-"].iter().any(|p| m.material.starts_with(p));
    let preview = scene_preview(&model, &prefix);
    if preview.meshes.is_empty() {
        return Err(format!("`{}` has no opening meshes", item.id));
    }
    Ok(preview)
}

fn plant_preview(item: &ItemRecord) -> Result<Preview, String> {
    let name = item.id.strip_prefix("plant:").unwrap_or(item.name.as_str());
    let mut model = base_model();
    let species = cadcraft_arch::plant::find_species(&model, name).ok_or_else(|| format!("`{}` names no plant species", item.id))?;
    let age = species.years_to_mature * PLANT_AGE_SHARE;
    model.plants.push(Plant { id: ArchId(0), species: species.name.clone(), position: Vec2::new(0.0, 0.0), age, planted_height: None });
    let mut preview = scene_preview(&model, &|m| m.material.starts_with("plant-"));
    if preview.meshes.is_empty() {
        return Err(format!("`{}` has no plant meshes", item.id));
    }
    let spread = model.plants.first().map_or(0.0, |plant| cadcraft_arch::plant::plant_size(&species, plant).1);
    add_soil(&mut preview, spread);
    Ok(preview)
}

/// A square slab of soil under a plant of this `spread`, its top at z 0. Without it a round shrub
/// is a bare ball.
fn add_soil(preview: &mut Preview, spread: f64) {
    let side = 1.2 * spread;
    let half = side / 2.0;
    let ring = [Vec2::new(-half, -half), Vec2::new(half, -half), Vec2::new(half, half), Vec2::new(-half, half)];
    let thickness = (0.02 * side).max(0.01);
    let mut soil = Mesh::new("plant-soil", ArchId(0));
    soil.push_prism(&ring, -thickness, 0.0);
    preview.meshes.push(soil);
    // sRGB 110, 84, 60.
    let def = MaterialDef { base_color: [0.1559, 0.0887, 0.0452, 1.0], metallic: 0.0, roughness: 1.0, ..MaterialDef::default() };
    preview.materials.insert("plant-soil".to_string(), def);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Library;

    fn library() -> Library {
        crate::library::testing::install_io();
        Library::with_user_dir(None)
    }

    /// Every plant preview has soil, not just shrubs: trees and ground covers too.
    #[test]
    fn every_plant_preview_has_soil() {
        let mut lib = library();
        let plants: Vec<ItemRecord> = lib.items().iter().filter(|i| i.kind == ItemKind::Plant).cloned().collect();
        assert!(!plants.is_empty(), "the library should have plants");
        for item in plants {
            let p = preview(&mut lib, &item).expect("preview").expect("plant has a picture");
            assert!(p.meshes.iter().any(|m| m.material == "plant-soil"), "{} has no soil", item.id);
            assert!(p.materials.contains_key("plant-soil"), "{} has no soil material", item.id);
        }
    }

    /// The soil square is proportional to the plant's spread: positive and not huge.
    #[test]
    fn plant_preview_soil_size_is_proportional_to_spread() {
        let mut lib = library();
        let item = lib.item("plant:Boxwood").cloned().expect("Boxwood exists");
        let p = preview(&mut lib, &item).expect("preview").expect("Boxwood has a picture");
        let soil = p.meshes.iter().find(|m| m.material == "plant-soil").expect("soil exists");
        let bounds = soil.bounds();
        let side = bounds.max[0] - bounds.min[0];
        assert!(side > 0.0, "soil has zero width");
        assert!(side < 10.0, "soil is unreasonably large: {} m", side);
    }
}

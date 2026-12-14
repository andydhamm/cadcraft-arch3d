//! Previews of light fixtures: the housing mesh at the origin.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch::light::{find_type, fixture_from_type};
use cadcraft_arch3d::fixture::fixture_housing;
use cadcraft_doc::arch::{ArchId, ArchModel, FixtureShape};
use cadcraft_geom::{Vec2, Vec3};

use super::{Preview, scene_preview};
use crate::library::Library;

/// The housing of the fixture, shown as it hangs (ceiling) or as a short run (strip).
pub fn preview(_lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    if item.kind != ItemKind::LightFixture {
        return Ok(None);
    }
    let name = item.id.strip_prefix("lightfixture:").unwrap_or(&item.id);
    let Some(ty) = find_type(name) else { return Ok(None) };
    let mut fixture = fixture_from_type(ArchId(0), &ty, Vec2::ZERO);
    if fixture.shape == FixtureShape::Strip {
        fixture.path = vec![Vec2::new(-0.3, 0.0), Vec2::new(0.3, 0.0)];
    }
    let z = if fixture.shape == FixtureShape::FloorLamp { 1.5 } else { 0.0 };
    let meshes = fixture_housing(&fixture, Some(Vec3::new(0.0, 0.0, z)));
    if meshes.is_empty() {
        return Ok(None);
    }
    // The colours come from the scene's material table.
    let mut model = ArchModel::default();
    model.lights.push(fixture);
    let table = scene_preview(&model, &|_| false);
    Ok(Some(Preview { meshes, materials: table.materials, textures: table.textures }))
}

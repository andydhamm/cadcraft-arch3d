//! Previews of light fixtures: the housing mesh at the origin.

use cadcraft_arch::library::ItemRecord;
use cadcraft_arch3d::fixture::fixture_housing;
use cadcraft_doc::arch::ArchId;
use cadcraft_doc::arch::light::LightFixture;
use cadcraft_geom::Vec2;

use super::Preview;
use crate::library::Library;

/// The housing of the fixture, shown as it hangs (ceiling) or as a short run (strip).
pub fn preview(_lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    let name = item.id.strip_prefix("lightfixture:").ok_or("not a light fixture item")?;
    let fixture = LightFixture::new(ArchId::wall(0), name, Vec2::ZERO);
    let meshes = fixture_housing(&fixture, None);
    if meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(Preview { meshes, ..Preview::default() }))
}

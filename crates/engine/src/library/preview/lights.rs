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
        // Short enough that the thin housing still has some width in the icon.
        fixture.path = vec![Vec2::new(-0.06, 0.0), Vec2::new(0.06, 0.0)];
    }
    let mut model = ArchModel::default();
    model.lights.push(fixture);
    let table = scene_preview(&model, &|_| true);
    if table.meshes.is_empty() {
        return Ok(None);
    }
    let mut preview = Preview { meshes: table.meshes, materials: table.materials, textures: table.textures };
    // scene_preview returns meshes but not always their material definitions; fill in any that are missing.
    for mesh in &preview.meshes {
        if !preview.materials.contains_key(&mesh.material) {
            preview.materials.insert(mesh.material.clone(), cadcraft_arch3d::MaterialDef::default());
        }
    }
    Ok(Some(preview))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library over the built-in and sample sets, with no user catalog.
    fn library() -> Library {
        crate::library::testing::install_io();
        Library::with_user_dir(None)
    }

    /// The first light fixture item, if the library has one.
    fn light_item(lib: &Library) -> Option<ItemRecord> {
        lib.items().iter().find(|i| i.kind == ItemKind::LightFixture).cloned()
    }

    /// Every item of every other kind is left to the other preview files: no meshes here.
    #[test]
    fn only_light_fixture_items_draw_a_preview() {
        let mut lib = library();
        let ids: Vec<String> = lib.items().iter().map(|i| i.id.clone()).collect();
        assert!(!ids.is_empty(), "the library should have items");
        let mut lights = 0;
        for id in ids {
            let Some(item) = lib.item(&id).cloned() else { continue };
            match preview(&mut lib, &item).expect("a preview should never fail") {
                Some(p) => {
                    assert!(item.kind == ItemKind::LightFixture, "{id} is not a light fixture");
                    assert!(!p.meshes.is_empty(), "{id} drew an empty picture");
                    lights += 1;
                }
                None => assert!(item.kind != ItemKind::LightFixture, "{id} is a light fixture with no preview"),
            }
        }
        assert!(lights > 0, "the sample set should have light fixture items");
    }

    /// A hostile name — empty, whitespace or one no catalogue type answers — draws nothing
    /// rather than failing.
    #[test]
    fn an_unknown_light_fixture_name_draws_nothing() {
        let mut lib = library();
        let mut item = light_item(&lib).expect("the library should have a light fixture");
        for name in ["", "   ", "does-not-exist", "lightfixture:does-not-exist", "0"] {
            item.id = format!("lightfixture:{name}");
            assert!(preview(&mut lib, &item).expect("an unknown name should not fail").is_none(), "no fixture type answers {name:?}");
        }
    }

    /// The strip is shown as a short run: a long one is a hairline in the icon.
    #[test]
    fn the_strip_preview_is_a_short_run() {
        let mut lib = library();
        let item = lib.item("lightfixture:LED strip").cloned().expect("the library has the LED strip");
        let p = preview(&mut lib, &item).expect("preview").expect("the strip has a picture");
        assert!(!p.meshes.is_empty());
        let bounds: Vec<_> = p.meshes.iter().map(|m| m.bounds()).collect();
        let lo = bounds.iter().map(|b| b.min[0]).fold(f64::INFINITY, f64::min);
        let hi = bounds.iter().map(|b| b.max[0]).fold(f64::NEG_INFINITY, f64::max);
        assert!(hi - lo <= 0.15, "the run spans {} m", hi - lo);
    }

    /// Two previews of the same item are the same picture: the icon must not depend on how often
    /// it is asked for.
    #[test]
    fn light_previews_are_reproducible() {
        let mut lib = library();
        let items: Vec<ItemRecord> = lib.items().iter().filter(|i| i.kind == ItemKind::LightFixture).cloned().collect();
        assert!(!items.is_empty(), "the sample set should have light fixture items");
        for item in items {
            let a = preview(&mut lib, &item).expect("preview").expect("a light fixture has a picture").meshes.len();
            let b = preview(&mut lib, &item).expect("preview").expect("a light fixture has a picture").meshes.len();
            assert_eq!(a, b, "{} should build the same meshes twice", item.id);
        }
    }

    /// Every strip fixture in the library has a short preview run, not just the LED strip.
    #[test]
    fn every_strip_fixture_preview_is_short() {
        let mut lib = library();
        let strips: Vec<ItemRecord> = lib.items().iter().filter(|i| i.kind == ItemKind::LightFixture && i.id.contains("strip")).cloned().collect();
        assert!(!strips.is_empty(), "the library should have strip fixtures");
        for item in strips {
            let p = preview(&mut lib, &item).expect("preview").expect("strip has a picture");
            let bounds: Vec<_> = p.meshes.iter().map(|m| m.bounds()).collect();
            let lo = bounds.iter().map(|b| b.min[0]).fold(f64::INFINITY, f64::min);
            let hi = bounds.iter().map(|b| b.max[0]).fold(f64::NEG_INFINITY, f64::max);
            assert!(hi - lo <= 0.15, "{} spans {} m", item.id, hi - lo);
        }
    }

    /// The strip preview carries the scene's material table, so its housing has a colour.
    #[test]
    fn strip_preview_has_materials() {
        let mut lib = library();
        let item = lib.item("lightfixture:LED strip").cloned().expect("the library has the LED strip");
        let p = preview(&mut lib, &item).expect("preview").expect("strip has a picture");
        assert!(!p.materials.is_empty(), "the strip preview should carry materials");
        let housing_materials: Vec<&String> = p.meshes.iter().map(|m| &m.material).collect();
        for mat in housing_materials {
            assert!(p.materials.contains_key(mat), "preview is missing material {mat}");
        }
    }
}

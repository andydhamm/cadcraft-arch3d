//! Preview scenes: the meshes an item's library icon is drawn from.
//!
//! A preview is a small model built around the item (a wall for a door, soil for a plant), run
//! through the same [`Scene3d::build`] the 3D view uses, keeping only the meshes that are the item.

pub mod casework;
pub mod devices;
pub mod groups;
pub mod lights;
pub mod openings;

use std::collections::BTreeMap;

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch3d::{MaterialDef, Mesh, Scene3d};
use cadcraft_doc::arch::{ArchModel, ImageRgba};

use crate::library::Library;

/// The meshes of an item's preview with the materials and textures they name.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// The item's meshes, world space, z up.
    pub meshes: Vec<Mesh>,
    /// How the named materials look (a mesh whose material is not here has its built-in look).
    pub materials: BTreeMap<String, MaterialDef>,
    /// The pixels the materials' texture keys name.
    pub textures: BTreeMap<String, ImageRgba>,
}

/// The preview of `item`, or `None` when its kind has no preview scene (yet).
pub fn item_preview(lib: &mut Library, item: &ItemRecord) -> Result<Option<Preview>, String> {
    match item.kind {
        ItemKind::Door | ItemKind::Window | ItemKind::Plant => openings::preview(lib, item),
        // Each of the others looks at the item's kind itself and answers `None` for what is not its.
        _ => {
            let others: [fn(&mut Library, &ItemRecord) -> Result<Option<Preview>, String>; 4] =
                [casework::preview, lights::preview, groups::preview, devices::preview];
            for make in others {
                if let Some(p) = make(lib, item)? {
                    return Ok(Some(p));
                }
            }
            Ok(None)
        }
    }
}

/// Build `model` with [`Scene3d::build`] and keep the meshes `keep` accepts, with the scene's
/// materials and textures.
pub fn scene_preview(model: &ArchModel, keep: &dyn Fn(&Mesh) -> bool) -> Preview {
    let scene = Scene3d::build(model);
    let meshes: Vec<Mesh> = scene.meshes.iter().filter(|m| !m.indices.is_empty() && keep(m)).cloned().collect();
    // The icon samples pixels: the pictures kept as files are decoded for the meshes that show them.
    let mut textures = scene.textures.clone();
    for key in meshes.iter().filter_map(|m| scene.materials.get(&m.material)?.texture.as_ref()) {
        if scene.image_file(key).is_some()
            && let Some(image) = scene.image(key)
        {
            textures.insert(key.clone(), image.into_owned());
        }
    }
    Preview { meshes, materials: scene.materials, textures }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use cadcraft_doc::arch::{Furnishing, ImageFile, PartImages, SymbolMesh, SymbolPart};

    /// A furnishing whose symbol keeps its colour as a file shows it in the icon of a group.
    #[test]
    fn a_furnishings_picture_file_reaches_its_icon() {
        let picture = ImageRgba::new(64, 64, [30u8, 160, 60, 255].repeat(64 * 64));
        let part = SymbolPart {
            positions: vec![[-0.5, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.0, 1.0]],
            normals: vec![[0.0, -1.0, 0.0]; 3],
            uvs: vec![[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]],
            indices: vec![0, 1, 2],
            base_color: [1.0; 4],
            images: PartImages { colour: Some(0), ..Default::default() },
            ..Default::default()
        };
        let symbol = SymbolMesh { key: "s".into(), parts: vec![part], image_files: vec![ImageFile::of(&picture).unwrap()], ..Default::default() };
        let mut model = ArchModel::default();
        model.symbols.insert("s".into(), symbol);
        model.push_furnishing(Furnishing { symbol: "s".into(), size: [1.0; 3], ..Default::default() });
        let preview = scene_preview(&model, &|_| true);
        let shown = preview.meshes.iter().filter_map(|m| preview.materials.get(&m.material)?.texture.as_deref()).next().unwrap();
        let image = preview.textures.get(shown).expect("the pixels the icon samples");
        assert!(image.is_valid() && image.mean_srgb()[1] > 2 * image.mean_srgb()[0]);
    }
}

//! One name for equal pictures. Library items that were made from the same materials each bring
//! their own copy of a picture; the renderers give every name a place in memory of its own, so the
//! materials of a scene name the first of equal pictures and the others leave the scene.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{MaterialDef, Scene3d};

/// What a material reads a picture as: pictures of one name are read one way.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    /// Colours; `true` when only see-through materials show it, which keeps its thin parts thin.
    Colour(bool),
    Normal,
    Data,
}

/// Tells pictures apart without comparing every pixel.
#[derive(PartialEq, Eq, Hash)]
enum Print {
    File(u64, usize),
    Pixels(u32, u32, Vec<u8>),
}

fn print_of(scene: &Scene3d, key: &str) -> Option<Print> {
    if let Some(file) = scene.image_file(key) {
        return Some(Print::File(file.stamp(), file.bytes().len()));
    }
    let image = scene.textures.get(key).filter(|i| i.is_valid())?;
    let step = (image.rgba.len() / 61).max(1);
    Some(Print::Pixels(image.width, image.height, image.rgba.iter().step_by(step).copied().collect()))
}

/// Whether the pictures `a` and `b`, whose prints are equal, are equal.
fn equal(scene: &Scene3d, a: &str, b: &str) -> bool {
    match (scene.image_file(a), scene.image_file(b)) {
        // A file's stamp is made from all its bytes.
        (Some(_), Some(_)) => true,
        (None, None) => scene.textures.get(a).map(|i| &i.rgba) == scene.textures.get(b).map(|i| &i.rgba),
        _ => false,
    }
}

/// The pictures of `def` with what it reads them as; `sheer` holds the colours of [`Role::Colour`]`(true)`.
fn pictures_of<'a>(def: &'a mut MaterialDef, sheer: &BTreeSet<String>) -> [(Role, &'a mut Option<String>); 6] {
    let thin = def.texture.as_ref().is_some_and(|k| sheer.contains(k));
    [
        (Role::Colour(thin), &mut def.texture),
        (Role::Normal, &mut def.normal_texture),
        (Role::Data, &mut def.roughness_texture),
        (Role::Data, &mut def.metallic_texture),
        (Role::Data, &mut def.occlusion_texture),
        (Role::Colour(false), &mut def.emission_texture),
    ]
}

/// Let the materials of `scene` that show equal pictures name one of them, the first in the order of
/// the materials, and drop the others. A finish's own picture keeps its name, which the renderers know.
pub(crate) fn share(scene: &mut Scene3d) {
    let mut materials = std::mem::take(&mut scene.materials);
    let shown = |blend: bool| materials.values().filter(move |d| d.blend == blend).filter_map(|d| d.texture.clone());
    let solid: BTreeSet<String> = shown(false).collect();
    let sheer: BTreeSet<String> = shown(true).filter(|k| !solid.contains(k) && scene.image_file(k).is_some_and(|f| f.sheer)).collect();

    let mut first: HashMap<(Role, Print), Vec<String>> = HashMap::new();
    let mut named: HashMap<(Role, String), String> = HashMap::new();
    let (mut kept, mut given_up) = (BTreeSet::new(), BTreeSet::new());
    for (role, slot) in materials.values_mut().flat_map(|def| pictures_of(def, &sheer)) {
        let Some(key) = slot.as_mut() else { continue };
        if !key.starts_with("finish:") {
            let name = named.entry((role, key.clone())).or_insert_with(|| {
                let Some(print) = print_of(scene, key) else { return key.clone() };
                let alike = first.entry((role, print)).or_default();
                match alike.iter().find(|other| equal(scene, other, key)) {
                    Some(other) => other.clone(),
                    None => {
                        alike.push(key.clone());
                        key.clone()
                    }
                }
            });
            if name != key {
                given_up.insert(std::mem::replace(key, name.clone()));
            }
        }
        kept.insert(key.clone());
    }
    for key in given_up.difference(&kept) {
        scene.image_files.remove(key);
        scene.textures.remove(key);
    }
    scene.materials = materials;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::arch::{ImageFile, ImageRgba};

    fn file(grey: u8, alpha: u8) -> ImageFile {
        ImageFile::of(&ImageRgba::new(8, 8, [grey, grey, grey, alpha].repeat(64))).unwrap()
    }

    fn some(key: &str) -> Option<String> {
        Some(key.to_string())
    }

    /// A scene of materials `a`, `b`, `c` with a colour, a normal map and a surface map each, all
    /// alike in `a` and `b`.
    fn scene() -> Scene3d {
        let mut s = Scene3d::default();
        for (name, grey) in [("a", 90), ("b", 90), ("c", 91)] {
            let keys = [name.to_string(), format!("{name}:normal"), format!("{name}:r")];
            for (i, key) in keys.iter().enumerate() {
                s.image_files.insert(key.clone(), file(grey + 10 * i as u8, 255));
            }
            let [colour, normal, surface] = keys.map(Some);
            let def = MaterialDef { texture: colour, normal_texture: normal, roughness_texture: surface, ..Default::default() };
            s.materials.insert(name.to_string(), def);
        }
        s
    }

    #[test]
    fn equal_pictures_of_different_items_take_one_place() {
        let mut s = scene();
        share(&mut s);
        assert_eq!(s.materials["a"], s.materials["b"]);
        assert_eq!((s.materials["b"].texture.as_deref(), s.materials["b"].normal_texture.as_deref()), (Some("a"), Some("a:normal")));
        assert_eq!(s.materials["c"].texture.as_deref(), Some("c"), "a picture of its own keeps its name");
        assert_eq!(s.image_files.keys().collect::<Vec<_>>(), ["a", "a:normal", "a:r", "c", "c:normal", "c:r"]);
        let once = s.clone();
        share(&mut s);
        assert_eq!(s.materials, once.materials);
    }

    /// A picture that one material shows as a colour and another reads as a map has a name for each,
    /// and a normal map's name ends as the renderers want it.
    #[test]
    fn a_picture_is_shared_only_by_materials_that_read_it_alike() {
        let mut s = Scene3d::default();
        for key in ["a", "b", "n:normal"] {
            s.image_files.insert(key.into(), file(128, 255));
        }
        s.materials.insert("1".into(), MaterialDef { texture: some("a"), ..Default::default() });
        s.materials.insert("2".into(), MaterialDef { roughness_texture: some("b"), normal_texture: some("n:normal"), ..Default::default() });
        let before = s.clone();
        share(&mut s);
        assert_eq!((&s.materials, s.image_files.len()), (&before.materials, 3));
        // A thin curtain's picture is drawn another way on a surface that is not see-through.
        let thin = file(128, 100);
        assert!(thin.sheer);
        for key in ["a", "b", "c"] {
            s.image_files.insert(key.into(), thin.clone());
        }
        let shows = |key: &str, blend| MaterialDef { texture: some(key), blend, ..Default::default() };
        s.materials = [("1", shows("a", true)), ("2", shows("b", false)), ("3", shows("c", true))].map(|(n, d)| (n.to_string(), d)).into();
        share(&mut s);
        let shown: Vec<_> = s.materials.values().filter_map(|d| d.texture.as_deref()).collect();
        assert_eq!(shown, ["a", "b", "a"]);
    }

    #[test]
    fn small_textures_are_compared_pixel_by_pixel() {
        let mut s = Scene3d::default();
        let mut other = ImageRgba::new(64, 64, vec![7; 64 * 64 * 4]);
        for key in ["a", "b"] {
            s.textures.insert(key.into(), other.clone());
        }
        // A pixel the print does not look at.
        other.rgba[2] = 8;
        s.textures.insert("c".into(), other);
        s.textures.insert("finish:brick".into(), ImageRgba::new(64, 64, vec![7; 64 * 64 * 4]));
        s.textures.insert("bad".into(), ImageRgba::new(4, 4, Vec::new()));
        for key in ["a", "b", "c", "finish:brick", "bad", "gone"] {
            s.materials.insert(key.into(), MaterialDef { texture: some(key), ..Default::default() });
        }
        share(&mut s);
        let shown: Vec<_> = s.materials.iter().map(|(n, d)| (n.as_str(), d.texture.as_deref().unwrap())).collect();
        assert_eq!(shown, [("a", "a"), ("b", "a"), ("bad", "bad"), ("c", "c"), ("finish:brick", "finish:brick"), ("gone", "gone")]);
        assert!(!s.textures.contains_key("b") && s.textures.len() == 4);
    }
}

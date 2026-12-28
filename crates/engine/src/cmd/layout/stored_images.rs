//! The pictures a drawing carries itself (the camera images of a house's sheets), when its layouts
//! go to another drawing: they have no file to be found again by.

use std::collections::BTreeMap;

use cadcraft_doc::{Drawing, Entity, EntityKind};

use super::super::image;

/// Leave the house of `t` behind, which holds only layouts: it stands in model space. The stored
/// pictures the layouts show stay, and the layers are as the sheets show them: the records of what an
/// open plan view made of them go with the house.
pub(super) fn keep_pictures_only(t: &mut Drawing) {
    if let Some(found) = t.as_found() {
        *t = found;
    }
    let shown = image::image_paths(t);
    let mut pictures = std::mem::take(&mut t.arch).sheet_images;
    pictures.retain(|path, _| shown.contains(path));
    t.arch.sheet_images = pictures;
}

/// Give a stored picture of `src` another name where its own is another picture's in `d`.
pub(super) fn name_apart(src: &mut Drawing, d: &Drawing) {
    let taken = image::image_paths(d);
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (path, png) in &src.arch.sheet_images {
        let held = &d.arch.sheet_images;
        if held.get(path).map_or(taken.contains(path), |own| own != png) {
            let stem = path.strip_suffix(".png").unwrap_or(path);
            let used = |n: &String| held.contains_key(n) || taken.contains(n) || src.arch.sheet_images.contains_key(n);
            if let Some(free) = (2u32..).map(|i| format!("{stem}-{i}.png")).find(|n| !used(n)) {
                names.insert(path.clone(), free);
            }
        }
    }
    for (path, name) in &names {
        if let Some(png) = src.arch.sheet_images.remove(path) {
            src.arch.sheet_images.insert(name.clone(), png);
        }
    }
    let new = |e: &Entity| if let EntityKind::Image(i) = &e.kind { names.get(&i.path).cloned() } else { None };
    let put = |e: &mut Entity, name: String| {
        if let EntityKind::Image(i) = &mut e.kind {
            i.name.clone_from(&name);
            i.path = name;
        }
    };
    for l in src.layouts.iter_mut() {
        l.entities.modify_each(new, put);
    }
}

/// Store in `d` the pictures of `src` that `d` shows now, and load them. Returns one message for
/// each that could not be kept or read.
pub(super) fn take_over(d: &mut Drawing, src: &Drawing) -> Vec<String> {
    if src.arch.sheet_images.is_empty() {
        return Vec::new();
    }
    let shown = image::image_paths(d);
    let mut notes = Vec::new();
    for (path, png) in &src.arch.sheet_images {
        let new = shown.contains(path) && !d.arch.sheet_images.contains_key(path);
        if new && !d.arch.store_sheet_image(path, png.clone(), &shown) {
            notes.push(format!("Image {path}: not saved with this drawing, which holds as many sheet images as it can"));
        }
    }
    let paths: Vec<String> = shown.into_iter().collect();
    let mut rasters = d.rasters.clone();
    notes.extend(image::load_stored(&paths, &src.arch.sheet_images, &mut rasters));
    d.rasters = rasters;
    notes
}

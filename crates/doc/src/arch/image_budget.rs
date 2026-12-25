//! How many picture files a drawing keeps: one budget over its materials and its symbols.

use super::{ArchModel, ImageFile, MaterialRef};
use std::collections::{BTreeMap, BTreeSet};

/// The most picture files a drawing keeps, of its materials and its symbols together (bytes). A
/// house dressed with sixty scanned props of four 1024 pixel pictures takes about 100 MiB.
pub const MAX_IMAGE_FILES_BYTES: usize = 128 << 20;

/// The sides pictures are reduced to, one after the other, until the drawing fits.
const SIDES: [u32; 5] = [1024, 512, 256, 128, 64];

/// Where a picture file is kept.
#[derive(Clone)]
enum Place {
    Material(String),
    Symbol(String, usize),
}

impl ArchModel {
    /// Bytes of all picture files. A symbol counts once, however many furnishings show it.
    pub fn image_bytes(&self) -> usize {
        self.image_files.values().chain(self.symbols.values().flat_map(|s| &s.image_files)).map(|f| f.bytes().len()).sum()
    }

    /// Forget the picture files of materials that nothing in the drawing shows.
    pub fn drop_unused_images(&mut self) {
        if self.image_files.is_empty() {
            return;
        }
        let shown = self.shown_materials();
        let named: BTreeSet<&str> = shown.iter().filter_map(|id| self.materials.get(id)).flat_map(|m| m.image_keys()).collect();
        // A picture is kept under its item's id, and its maps under `id:<kind>`.
        let kept = |key: &str| {
            let maps_of = |id: &String| key.strip_prefix(id.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'));
            named.contains(key) || shown.iter().any(maps_of)
        };
        let gone: Vec<String> = self.image_files.keys().filter(|k| !kept(k)).cloned().collect();
        for key in gone {
            self.image_files.remove(&key);
        }
    }

    /// Bring the picture files down to `most` bytes: those nothing shows go first, then the largest
    /// ones are made smaller, a halving at a time. Says what it did to pictures in use; `None` when
    /// they stay as they are.
    pub fn fit_images(&mut self, most: usize) -> Option<String> {
        if self.image_bytes() <= most {
            return None;
        }
        self.drop_unused_images();
        let before = self.image_bytes();
        let mut held = before;
        let mut touched = BTreeSet::new();
        // Copies of one file share its bytes and are reduced once.
        let mut made: BTreeMap<(usize, u32), Option<ImageFile>> = BTreeMap::new();
        for side in SIDES {
            for (place, id) in self.larger_than(side) {
                if held <= most {
                    break;
                }
                let Some(file) = self.image_at(&place) else { continue };
                let smaller = made.entry((file.bytes().as_ptr() as usize, side)).or_insert_with(|| file.reduced(side));
                if let Some(smaller) = smaller {
                    held = held - file.bytes().len() + smaller.bytes().len();
                    *file = smaller.clone();
                    touched.insert(id);
                }
            }
        }
        let count = touched.len();
        (count > 0).then(|| {
            let (before, held) = (before.div_ceil(1 << 20), held.div_ceil(1 << 20));
            format!("{count} pictures of materials and furnishings were made smaller to keep the drawing's pictures at {held} MiB (they took {before} MiB)")
        })
    }

    /// The files with a side longer than `side`, the largest first, each with a name for its place.
    fn larger_than(&self, side: u32) -> Vec<(Place, String)> {
        let materials = self.image_files.iter().map(|(k, f)| (f, Place::Material(k.clone()), k.clone()));
        let symbols = self.symbols.iter().flat_map(|(k, s)| {
            let named = move |(i, f)| (f, Place::Symbol(k.clone(), i), format!("{k}/{i}"));
            s.image_files.iter().enumerate().map(named)
        });
        let mut all: Vec<_> = materials.chain(symbols).filter(|(f, ..)| f.size.iter().any(|s| *s > side)).collect();
        all.sort_by_key(|(f, ..)| std::cmp::Reverse(f.bytes().len()));
        all.into_iter().map(|(_, place, name)| (place, name)).collect()
    }

    fn image_at(&mut self, place: &Place) -> Option<&mut ImageFile> {
        match place {
            Place::Material(key) => self.image_files.get_mut(key),
            Place::Symbol(key, i) => self.symbols.get_mut(key)?.image_files.get_mut(*i),
        }
    }

    /// The ids of the library materials the paints and the objects with a material of their own show.
    fn shown_materials(&self) -> BTreeSet<String> {
        let painted = self.paints.values().filter_map(|p| p.material.clone());
        let own = (self.posts.iter().map(|p| &p.material))
            .chain(self.beams.iter().map(|b| &b.material))
            .chain(self.soffits.iter().map(|s| &s.material))
            .chain(self.openings.iter().map(|o| &o.material));
        let own = own.filter_map(|m| MaterialRef::parse(m.as_deref()?));
        let item = |m| if let MaterialRef::Item(id) = m { Some(id) } else { None };
        painted.chain(own).filter_map(item).collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::{ImageRgba, MaterialSpec, Opening, Paint, Post, Soffit, SymbolMesh};
    use super::*;

    /// A noisy picture, which no format makes small.
    fn noise(side: u32, seed: u32) -> ImageFile {
        let mut v = seed;
        let mut next = |i: u32| {
            v = v.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if i % 4 == 3 { 255 } else { (v >> 24) as u8 }
        };
        ImageFile::of(&ImageRgba::new(side, side, (0..side * side * 4).map(&mut next).collect())).unwrap()
    }

    /// Materials shown in every way a drawing spells it, and two that nothing shows.
    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        for (n, id) in ["painted", "post", "x:niche", "soffit", "unused", "other"].into_iter().enumerate() {
            m.image_files.insert(id.into(), noise(128, n as u32));
        }
        m.image_files.insert("painted:roughness".into(), noise(128, 9));
        m.image_files.insert("elsewhere".into(), noise(128, 10));
        m.materials.insert("post".into(), MaterialSpec { texture: Some("elsewhere".into()), ..Default::default() });
        m.paints.insert("wall/w0/left".into(), Paint { material: Some(MaterialRef::Item("painted".into())), ..Default::default() });
        m.posts.push(Post { material: Some("item:post".into()), ..Default::default() });
        m.openings.push(Opening { material: Some("item:x:niche".into()), ..Default::default() });
        m.soffits.push(Soffit { material: Some("item:soffit".into()), ..Default::default() });
        m
    }

    #[test]
    fn pictures_in_use_stay_and_the_rest_goes() {
        let mut m = model();
        m.drop_unused_images();
        let kept: Vec<&str> = m.image_files.keys().map(String::as_str).collect();
        assert_eq!(kept, ["elsewhere", "painted", "painted:roughness", "post", "soffit", "x:niche"]);
        // Over the budget the same go first, and nothing in use is touched when that is enough.
        let (mut over, room) = (model(), m.image_bytes());
        assert_eq!(over.fit_images(room), None);
        assert_eq!(over.image_files, m.image_files);
    }

    #[test]
    fn the_budget_is_one_and_the_largest_give_way_first() {
        let mut m = model();
        m.drop_unused_images();
        let props = |side| SymbolMesh { image_files: vec![noise(side, 3), noise(side, 4)], ..Default::default() };
        m.symbols.insert("large".into(), props(512));
        m.symbols.insert("small".into(), props(64));
        let small = m.symbols["small"].clone();
        let most = m.image_bytes() / 2;
        let note = m.fit_images(most).unwrap();
        assert!(m.image_bytes() <= most && note.starts_with("2 pictures"), "{note}");
        assert!(m.symbols["large"].image_files.iter().all(|f| f.is_valid() && f.size == [256, 256]));
        assert_eq!(m.symbols["small"], small);
        assert_eq!(m.fit_images(most), None, "once is enough");
        // Whatever the budget, no picture is lost.
        let count = m.image_files.len();
        assert!(m.fit_images(1).is_some());
        assert!(m.image_files.len() == count && m.image_files.values().all(ImageFile::is_valid));
    }

    #[test]
    fn a_reduced_picture_keeps_its_colours_and_its_holes() {
        let rgba = (0..64 * 64u32).flat_map(|i| if (i / 64 + i) % 2 == 0 { [40, 160, 40, 255] } else { [0; 4] }).collect();
        let small = ImageFile::of(&ImageRgba::new(64, 64, rgba)).unwrap().reduced(16).unwrap();
        assert_eq!(small.size, [16, 16]);
        assert!(small.decode().unwrap().rgba.chunks_exact(4).all(|p| p[1].abs_diff(160) <= 2 && p[3].abs_diff(128) <= 1));
    }
}

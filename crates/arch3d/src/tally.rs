//! What makes a scene big: its things by name, with how many there are and the triangles they take.

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_doc::ArchId;

use crate::incremental::{ObjectKind, object_key};
use crate::{Mesh, Scene3d};

/// Everything of one name in a scene: every placed copy of a library item, or every wall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contributor {
    /// The item's name, or the kind of a part of the building (`wall`, `terrain`).
    pub name: String,
    /// How many there are.
    pub count: usize,
    /// The triangles they take together.
    pub triangles: usize,
    /// Some of them take none of their own: they are copies of another.
    pub shared: bool,
}

fn kind_name(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Wall => "wall",
        ObjectKind::Opening => "opening",
        ObjectKind::Room => "room",
        ObjectKind::Roof => "roof",
        ObjectKind::Stair => "stair",
        ObjectKind::Railing => "railing",
        ObjectKind::Terrain => "terrain",
        ObjectKind::Path => "path",
        ObjectKind::Plant => "plant",
        ObjectKind::Light => "light",
        ObjectKind::Cabinet => "cabinet",
        ObjectKind::Fixture => "fixture",
        ObjectKind::Furnishing => "furnishing",
        ObjectKind::Electrical => "outlet or switch",
        ObjectKind::Soffit => "soffit",
        ObjectKind::Foundation => "foundation",
        ObjectKind::Post => "post",
        ObjectKind::Beam => "beam",
        ObjectKind::Dormer => "dormer",
        ObjectKind::Countertop => "countertop",
        ObjectKind::Backsplash => "backsplash",
        ObjectKind::MoldingLine => "molding",
        ObjectKind::Level => "floor frame",
    }
}

impl Scene3d {
    /// The `most` things of the scene that take the most triangles, the largest first and equal ones
    /// by name. `triangles` says what a mesh, the `i`th of [`Scene3d::meshes`], takes.
    pub fn largest(&self, most: usize, triangles: impl Fn(usize, &Mesh) -> usize) -> Vec<Contributor> {
        let items: BTreeMap<ArchId, &str> = self.furnishing_boxes.iter().filter(|b| !b.name.is_empty()).map(|b| (b.id, b.name.as_str())).collect();
        let mut found: BTreeMap<&str, (BTreeSet<ArchId>, usize, bool)> = BTreeMap::new();
        for (i, mesh) in self.meshes.iter().enumerate() {
            let key = object_key(mesh);
            let item = items.get(&key.id).filter(|_| key.kind == ObjectKind::Furnishing);
            let (ids, sum, shared) = found.entry(item.copied().unwrap_or(kind_name(key.kind))).or_default();
            ids.insert(key.id);
            let takes = triangles(i, mesh);
            *sum = sum.saturating_add(takes);
            *shared |= takes == 0 && mesh.triangle_count() > 0;
        }
        let mut out: Vec<Contributor> = found
            .into_iter()
            .map(|(name, (ids, triangles, shared))| Contributor { name: name.to_owned(), count: ids.len(), triangles, shared })
            .collect();
        out.sort_by(|a, b| b.triangles.cmp(&a.triangles).then_with(|| a.name.cmp(&b.name)));
        out.truncate(most);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchModel;
    use cadcraft_doc::arch::{Furnishing, SymbolMesh, SymbolPart};

    fn symbol(triangles: usize) -> SymbolMesh {
        let part = SymbolPart {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 1.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            indices: [0, 1, 2].repeat(triangles),
            ..Default::default()
        };
        SymbolMesh { parts: vec![part.clone(), part], ..Default::default() }
    }

    #[test]
    fn the_largest_things_are_named_and_counted() {
        let mut model = ArchModel::default();
        model.symbols.insert("fir".into(), symbol(50));
        model.symbols.insert("chair".into(), symbol(3));
        for (id, key, name) in [(0, "fir", "Fir"), (1, "chair", "Chair"), (2, "fir", "Fir"), (3, "fir", "Fir")] {
            let f = Furnishing { id: ArchId(id), symbol: key.into(), name: name.into(), size: [1.0; 3], ..Default::default() };
            model.furnishings.push(f);
        }
        let wall = cadcraft_doc::Wall { end: cadcraft_geom::Vec2::new(4.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() };
        model.push_wall(wall);
        let scene = Scene3d::build(&model);
        let all = scene.largest(9, |_, m| m.triangle_count());
        assert_eq!(all[0], Contributor { name: "Fir".into(), count: 3, triangles: 300, shared: false });
        assert!(all.iter().any(|c| c.name == "wall" && c.count == 1));
        assert!(all.iter().any(|c| c.name == "Chair" && c.triangles == 6));
        assert!(all.is_sorted_by_key(|c| std::cmp::Reverse(c.triangles)));
        assert_eq!(all.iter().map(|c| c.triangles).sum::<usize>(), scene.triangle_count());
        assert_eq!(scene.largest(1, |_, m| m.triangle_count()), all[..1]);
        assert!(Scene3d::default().largest(3, |_, m| m.triangle_count()).is_empty());
    }
}

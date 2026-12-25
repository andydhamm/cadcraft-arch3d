//! Posts and beams: each a prism between two levels. A post's meshes are `column` (or
//! `column:<material key>`), a beam's `girder`, so neither is taken for a deck's or a railing's
//! posts and beams.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Beam, Level, MaterialRef, Post};
use cadcraft_geom::Vec2;

use crate::Scene3d;
use crate::mesh::Mesh;
use crate::planar::{PlaneZ, push_between};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PostIn {
    pub post: Post,
    pub level: Level,
    /// The floor under it, above the level's. The post's height is its top above the level's floor.
    pub floor: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BeamIn {
    pub beam: Beam,
    pub level: Level,
    /// The height of the underside above the level's floor.
    pub bottom: f64,
}

pub(crate) fn post_input(model: &ArchModel, p: &Post) -> PostIn {
    PostIn { post: p.clone(), level: crate::level_for(model, p.level), floor: cadcraft_arch::floor::offset_at(model, p.level, p.at) }
}

pub(crate) fn beam_input(model: &ArchModel, b: &Beam) -> BeamIn {
    BeamIn { beam: b.clone(), level: crate::level_for(model, b.level), bottom: model.beam_bottom(b) }
}

fn material_of(base: &str, key: Option<&str>) -> String {
    key.and_then(MaterialRef::parse).map_or_else(|| base.to_string(), |m| format!("{base}:{}", m.key()))
}

fn prism(mut mesh: Mesh, level: &Level, ring: &[Vec2], from: f64, height: f64) -> Vec<Mesh> {
    mesh.level_elevation = level.elevation;
    let z = level.elevation + from;
    push_between(&mut mesh, ring, &[], PlaneZ::flat(z), PlaneZ::flat(z + height));
    if mesh.positions.is_empty() { Vec::new() } else { vec![mesh] }
}

pub(crate) fn post_meshes(i: &PostIn) -> Vec<Mesh> {
    let height = i.post.height - i.floor;
    if i.post.check().is_err() || height <= 0.0 {
        return Vec::new();
    }
    let mesh = Mesh::new(&material_of("column", i.post.material.as_deref()), i.post.id);
    prism(mesh, &i.level, &i.post.outline(), i.floor, height)
}

pub(crate) fn beam_meshes(i: &BeamIn) -> Vec<Mesh> {
    if i.beam.check().is_err() || !i.bottom.is_finite() {
        return Vec::new();
    }
    let mesh = Mesh::new(&material_of("girder", i.beam.material.as_deref()), i.beam.id);
    prism(mesh, &i.level, &i.beam.outline(), i.bottom, i.beam.depth)
}

/// Add the definitions of the posts' and beams' own materials to `scene`.
pub(crate) fn materials(model: &ArchModel, scene: &mut Scene3d) {
    let posts = model.posts.iter().map(|p| ("column", p.material.as_deref()));
    let beams = model.beams.iter().map(|b| ("girder", b.material.as_deref()));
    for (base, key) in posts.chain(beams) {
        let Some(m) = key.and_then(MaterialRef::parse) else { continue };
        let name = format!("{base}:{}", m.key());
        if !scene.materials.contains_key(&name) {
            let def = crate::paint::ref_def(model, &m);
            crate::paint::add_images(model, scene, &def);
            scene.materials.insert(name, def);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::incremental::SceneCache;
    use cadcraft_doc::ArchId;

    fn z_range(meshes: &[Mesh], material: &str) -> (f32, f32) {
        let zs = meshes.iter().filter(|m| m.material == material).flat_map(|m| m.positions.iter().map(|p| p[2]));
        zs.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
    }

    #[test]
    fn a_beam_sits_on_its_posts_and_follows_them() {
        let mut m = ArchModel::default();
        for x in [0.0, 3.0] {
            m.push_post(Post { at: Vec2::new(x, 0.0), height: 2.0, ..Default::default() });
        }
        m.push_beam(Beam { start: Vec2::ZERO, end: Vec2::new(3.0, 0.0), ..Default::default() });
        let scene = Scene3d::build(&m);
        assert_eq!(z_range(&scene.meshes, "column"), (0.0, 2.0));
        let (lo, hi) = z_range(&scene.meshes, "girder");
        assert!((lo - 2.0).abs() < 1e-5 && hi > lo, "{lo} {hi}");
        assert!(scene.meshes.iter().all(Mesh::is_manifold));
        let beam = scene.meshes.iter().find(|m| m.material == "girder").map(crate::object_key);
        assert_eq!(beam, Some(crate::ObjectKey::new(crate::ObjectKind::Beam, ArchId(0))));

        // Raising the posts raises the beam in an incremental update too.
        let mut cache = SceneCache::new(&m).0;
        for p in &mut m.posts {
            p.height = 2.5;
        }
        cache.update(&m);
        assert!((z_range(&cache.scene().meshes, "girder").0 - 2.5).abs() < 1e-5);
    }
}

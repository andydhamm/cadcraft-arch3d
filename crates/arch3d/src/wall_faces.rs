//! The faces of a wall whose type rules it: each shows the material of the layer that is outermost there, unless the wall
//! has a finish or a paint of its own.

use cadcraft_arch::wall_layers::layer_material;
use cadcraft_doc::arch::paint::Side;
use cadcraft_doc::arch::{MaterialRef, Wall, WallPart};
use cadcraft_doc::{ArchId, ArchModel};

use crate::mesh::Mesh;
use crate::texture::texture;
use crate::uv::face_uvs;

/// How the mesh of such a face is called: this, and the material after a colon.
pub(crate) const FACE: &str = "wall-face";

/// One face of a wall, or of its part under or over a split.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayerFace {
    part: WallPart,
    /// Whether it is the face to the outside.
    outside: bool,
    material: MaterialRef,
}

/// The faces of `wall` that show a layer's material: those whose layer has one that can be shown.
pub(crate) fn faces(model: &ArchModel, wall: &Wall) -> Vec<LayerFace> {
    let mut out = Vec::new();
    for p in model.layered_parts(wall) {
        for (outside, layer) in [(true, p.ty.layers.first()), (false, p.ty.layers.last())] {
            let material = layer.and_then(|l| layer_material(model, l));
            out.extend(material.map(|material| LayerFace { part: p.part, outside, material }));
        }
    }
    out
}

/// How far the middle of the upper part of `wall` lies out of its line, to the outside.
pub(crate) fn upper_out(model: &ArchModel, wall: &Wall) -> f64 {
    model.layered_parts(wall).iter().find(|p| p.part == WallPart::Above).map_or(0.0, |p| p.out)
}

/// `meshes`, made for `wall` or for its part `part`, with the faces of its layers as meshes of their own. `thickness` is
/// that of the part.
pub(crate) fn split(faces: &[LayerFace], wall: &Wall, (part, thickness): (WallPart, f64), outer: Side, meshes: Vec<Mesh>) -> Vec<Mesh> {
    if !faces.iter().any(|f| f.part == part) {
        return meshes;
    }
    let as_part = Wall { thickness, ..wall.clone() };
    let inner = if outer == Side::Right { Side::Left } else { Side::Right };
    let mut out = Vec::with_capacity(meshes.len() + 2);
    for mesh in meshes {
        let mut rest = mesh;
        if rest.material == "wall" {
            for f in faces.iter().filter(|f| f.part == part) {
                let (mut side, other) = crate::finish::split_side(&as_part, &rest, if f.outside { outer } else { inner });
                if side.indices.is_empty() {
                    continue;
                }
                let tile = match &f.material {
                    MaterialRef::Finish(finish) => texture(*finish).tile,
                    _ => crate::paint::TILE_DEFAULT.map(f64::from),
                };
                side = face_uvs(&side, tile);
                side.material = format!("{FACE}:{}", f.material.key());
                rest = other;
                out.push(side);
            }
        }
        if !rest.indices.is_empty() {
            out.push(rest);
        }
    }
    out
}

/// The type and the layer, counted from 1 from outside, that lie at `n` to the left of the line of the wall `id`, `up` over
/// its bottom. `None` for a wall without layers and for a place outside them.
pub fn layer_at(model: &ArchModel, id: ArchId, n: f64, up: f64) -> Option<(String, usize)> {
    let w = model.wall(id)?;
    let part = model.layered_parts(w).into_iter().find(|p| up >= p.from - 1e-9 && p.to.is_none_or(|to| up < to))?;
    let outer = cadcraft_arch::outer_side::outer_side(model, w);
    let offs = part.offsets(outer);
    let at = offs.windows(2).position(|b| matches!(b, [a, c] if n >= a.min(*c) - 1e-9 && n <= a.max(*c) + 1e-9))?;
    Some((part.ty.name.clone(), at + 1))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Scene3d;
    use cadcraft_doc::arch::{LayerFunction, WallLayer, WallType};
    use cadcraft_geom::Vec2;

    /// One wall 4 m long, brick outside, a word that is no material inside.
    fn model() -> ArchModel {
        let layer = |material: &str, thickness: f64, function| WallLayer {
            material: material.into(),
            thickness,
            function: Some(function),
            ..WallLayer::default()
        };
        let mut m = ArchModel::default();
        m.types.push(WallType {
            name: "Mine".into(),
            layers: vec![
                layer("brick", 0.1, LayerFunction::Finish),
                layer("wood", 0.14, LayerFunction::Structure),
                layer("plaster of some kind", 0.02, LayerFunction::Board),
            ],
            rules: true,
            ..WallType::default()
        });
        let mut w = Wall { wall_type: "Mine".into(), ..Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2) };
        m.follow_type(&mut w);
        m.push_wall(w);
        m
    }

    fn materials(m: &ArchModel) -> Vec<String> {
        Scene3d::build(m).meshes.iter().map(|m| m.material.clone()).collect()
    }

    #[test]
    fn the_outer_layer_is_a_face_of_its_own() {
        let m = model();
        let scene = Scene3d::build(&m);
        let brick = scene.meshes.iter().find(|m| m.material == "wall-face:finish:brick").unwrap();
        // All of it on the outer face, the right one.
        assert!(brick.positions.iter().all(|p| (p[1] + 0.13).abs() < 1e-5), "{:?}", brick.positions);
        assert_eq!(faces(&m, &m.walls[0]).len(), 1);
    }

    #[test]
    fn a_finish_of_the_wall_goes_before_its_layers() {
        let mut m = model();
        m.walls[0].finish = Some(cadcraft_doc::arch::Finish::Concrete);
        assert!(!materials(&m).iter().any(|k| k.starts_with(FACE)), "{:?}", materials(&m));
    }

    #[test]
    fn a_point_in_a_wall_has_its_layer() {
        let m = model();
        let id = m.walls[0].id;
        let at = |n: f64| layer_at(&m, id, n, 1.0).map(|(_, i)| i);
        assert_eq!([at(-0.1), at(0.0), at(0.12), at(0.2)], [Some(1), Some(2), Some(3), None]);
        assert!(layer_at(&ArchModel::default(), id, 0.0, 1.0).is_none());
    }
}

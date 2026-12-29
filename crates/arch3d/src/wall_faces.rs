//! The faces of a wall whose type rules it: each shows the material of the layer that is outermost there, unless the wall
//! has a finish or a paint of its own.

use cadcraft_doc::arch::paint::Side;
use cadcraft_doc::arch::{Finish, MaterialRef, Wall, WallPart};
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
            let material = layer.and_then(|l| shown(model, &l.material));
            out.extend(material.map(|material| LayerFace { part: p.part, outside, material }));
        }
    }
    out
}

/// The material a layer's own name stands for: a finish, a colour, or a material of the drawing. Any other name is only a
/// name.
fn shown(model: &ArchModel, name: &str) -> Option<MaterialRef> {
    let name = name.trim();
    let found = Finish::parse(&name.to_ascii_lowercase()).map(MaterialRef::Finish).or_else(|| MaterialRef::parse(name))?;
    match &found {
        MaterialRef::Item(id) if !model.materials.contains_key(id) => None,
        _ => Some(found),
    }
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
    let offs = ArchModel::boundary_offsets(part.ty, outer);
    let at = offs.windows(2).position(|b| matches!(b, [a, c] if n >= a.min(*c) - 1e-9 && n <= a.max(*c) + 1e-9))?;
    Some((part.ty.name.clone(), at + 1))
}

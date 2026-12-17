//! Phase 31 sectional garage-door leaf meshes.

use cadcraft_doc::ArchId;
use cadcraft_doc::arch::LeafKind;
use cadcraft_geom::{Vec2, Vec3};

use crate::mesh::Mesh;

/// Material name for every garage-door leaf component.
pub const GARAGE_LEAF_MATERIAL: &str = "garage-leaf";

/// Number of horizontal sections in a sectional garage door.
pub const GARAGE_SECTION_COUNT: usize = 4;

/// Vertical height of the joint groove between neighbouring sections, in metres.
pub const GARAGE_JOINT_HEIGHT: f64 = 0.01;

/// Depth of the joint groove from the exterior face, in metres.
pub const GARAGE_JOINT_DEPTH: f64 = 0.008;

const MIN_SPAN: f64 = 1e-9;

/// The local frame of a garage-door leaf: `origin` is the leaf centre at its bottom edge,
/// `along` runs horizontally across the opening, and `normal` is through the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafFrame {
    /// Bottom centre of the leaf in model coordinates.
    pub origin: Vec3,
    /// Horizontal direction across the door.
    pub along: Vec2,
    /// Direction through the wall thickness.
    pub normal: Vec2,
    /// Leaf width along `along`.
    pub width: f64,
    /// Leaf height vertically.
    pub height: f64,
    /// Leaf thickness through the wall.
    pub thickness: f64,
}

impl LeafFrame {
    /// A leaf frame from its bottom centre and local axes.
    pub const fn new(origin: Vec3, along: Vec2, normal: Vec2, width: f64, height: f64, thickness: f64) -> Self {
        Self { origin, along, normal, width, height, thickness }
    }

    /// Whether every input number is finite.
    pub fn is_finite(&self) -> bool {
        self.origin.x.is_finite()
            && self.origin.y.is_finite()
            && self.origin.z.is_finite()
            && self.along.is_finite()
            && self.normal.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.thickness.is_finite()
    }
}

/// Whether `leaf` should be drawn as a sectional garage door rather than a one-piece panel.
///
/// The exact variant names live in `crates/doc`, so this classifies known non-sectional leaf kinds
/// directly and falls back to the debug name for future leaf kinds.
fn leaf_is_sectional(leaf: LeafKind) -> bool {
    if matches!(leaf, LeafKind::None | LeafKind::Glazed) {
        return false;
    }
    let name = format!("{leaf:?}");
    if name.contains("Section") {
        return true;
    }
    !(name.contains("One") || name.contains("Piece") || name.contains("Panel") || name.contains("Solid"))
}

/// One closed leaf box from `u0..u1` across the door and `z0..z1` vertically.
fn leaf_box(frame: &LeafFrame, u0: f64, u1: f64, z0: f64, z1: f64, id: ArchId) -> Option<Mesh> {
    let along_len = frame.along.len();
    let normal_len = frame.normal.len();
    if !(along_len > MIN_SPAN && normal_len > MIN_SPAN && frame.width > MIN_SPAN && frame.height > MIN_SPAN) {
        return None;
    }
    let width = u1 - u0;
    let height = z1 - z0;
    if !(width > MIN_SPAN && height > MIN_SPAN && frame.thickness > MIN_SPAN) {
        return None;
    }

    let along = frame.along / along_len;
    let normal = frame.normal / normal_len;
    let origin = Vec2::new(frame.origin.x, frame.origin.y);
    let half = frame.thickness / 2.0;
    let a = origin + along * u0;
    let b = origin + along * u1;

    let p0 = a + normal * half;
    let p1 = a - normal * half;
    let p2 = b - normal * half;
    let p3 = b + normal * half;

    let mut mesh = Mesh::new(GARAGE_LEAF_MATERIAL.to_string(), id);
    mesh.push_prism(&[p0, p1, p2, p3], z0, z1);
    if mesh.positions.is_empty() { None } else { Some(mesh) }
}

/// Build the garage-door leaf meshes for `leaf`.
///
/// A sectional leaf becomes four equal closed horizontal panels separated by the 10 mm joint
/// groove; any other real leaf kind becomes one closed panel. The returned material is always
/// [`GARAGE_LEAF_MATERIAL`].
pub fn garage_leaf_meshes(frame: &LeafFrame, leaf: LeafKind, id: ArchId) -> Vec<(String, Mesh)> {
    if !frame.is_finite() || matches!(leaf, LeafKind::None) {
        return Vec::new();
    }

    let u0 = -frame.width / 2.0;
    let u1 = frame.width / 2.0;
    let z0 = frame.origin.z;
    let z1 = frame.origin.z + frame.height;

    if !leaf_is_sectional(leaf) {
        return leaf_box(frame, u0, u1, z0, z1, id).into_iter().map(|mesh| (GARAGE_LEAF_MATERIAL.to_string(), mesh)).collect();
    }

    let pitch = frame.height / GARAGE_SECTION_COUNT as f64;
    let mut out = Vec::new();
    for section in 0..GARAGE_SECTION_COUNT {
        let section_z0 = z0 + section as f64 * pitch;
        let section_z1 = section_z0 + pitch;
        let z0 = if section == 0 { section_z0 } else { section_z0 + GARAGE_JOINT_HEIGHT / 2.0 };
        let z1 = if section + 1 == GARAGE_SECTION_COUNT { section_z1 } else { section_z1 - GARAGE_JOINT_HEIGHT / 2.0 };
        if let Some(mesh) = leaf_box(frame, u0, u1, z0, z1, id) {
            out.push((GARAGE_LEAF_MATERIAL.to_string(), mesh));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> LeafFrame {
        LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045)
    }

    #[test]
    fn a_sectional_door_has_four_sections() {
        let meshes = garage_leaf_meshes(&frame(), LeafKind::HalfGlazed, ArchId(1));
        assert_eq!(meshes.len(), 4);
        assert!(meshes.iter().all(|(material, _)| material == GARAGE_LEAF_MATERIAL));
    }

    #[test]
    fn a_one_piece_door_is_one_panel() {
        let meshes = garage_leaf_meshes(&frame(), LeafKind::Glazed, ArchId(2));
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].0, GARAGE_LEAF_MATERIAL);
        assert!(meshes[0].1.triangle_count() > 0);
    }

    #[test]
    fn garage_meshes_are_closed() {
        for leaf in [LeafKind::HalfGlazed, LeafKind::Glazed] {
            for (_, mesh) in garage_leaf_meshes(&frame(), leaf, ArchId(3)) {
                assert!(mesh.is_manifold(), "{} is not closed", mesh.material);
                assert!(mesh.triangle_count() > 0);
            }
        }
    }
}

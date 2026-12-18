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

/// Whether `v` survives the cast to an f32 mesh coordinate as a finite number.
fn finite_as_f32(v: f64) -> bool {
    (v as f32).is_finite()
}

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
    // Two coincident or collinear axes would build a zero-area box: it is index-consistent but not a
    // closed solid, so the section is refused like any other degenerate input.
    if (along.x * normal.y - along.y * normal.x).abs() < MIN_SPAN {
        return None;
    }
    let origin = Vec2::new(frame.origin.x, frame.origin.y);
    let half = frame.thickness / 2.0;
    let a = origin + along * u0;
    let b = origin + along * u1;

    let p0 = a + normal * half;
    let p1 = a - normal * half;
    let p2 = b - normal * half;
    let p3 = b + normal * half;
    // A coordinate beyond the f32 range is `inf` once the mesh casts it, so such a box is an
    // unprobeable solid: the section is refused like any other degenerate input.
    let corners = [p0.x, p0.y, p1.x, p1.y, p2.x, p2.y, p3.x, p3.y, z0, z1];
    if !corners.iter().copied().all(finite_as_f32) {
        return None;
    }

    let mut mesh = Mesh::new(GARAGE_LEAF_MATERIAL, id);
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
    // The joint may never be taller than the section it separates, or a short leaf would lose its
    // middle sections and stop showing four sections at all.
    let joint = GARAGE_JOINT_HEIGHT.min(pitch / 2.0);
    let mut out = Vec::new();
    for section in 0..GARAGE_SECTION_COUNT {
        let section_z0 = z0 + section as f64 * pitch;
        let section_z1 = section_z0 + pitch;
        let z0 = if section == 0 { section_z0 } else { section_z0 + joint / 2.0 };
        let z1 = if section + 1 == GARAGE_SECTION_COUNT { section_z1 } else { section_z1 - joint / 2.0 };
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

    /// The joint is 10 mm tall, so a leaf shorter than four times that cannot keep four positive
    /// sections at the full joint: the joint shrinks to half a pitch and the door still shows four
    /// closed sections instead of collapsing to two or none.
    #[test]
    fn a_short_sectional_door_still_has_four_sections() {
        for height in [0.02_f64, 0.04, 0.05, 2.1] {
            let f = LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, height, 0.045);
            let meshes = garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(1));
            assert_eq!(meshes.len(), 4, "a {height} m leaf gave {} sections", meshes.len());
            for (_, mesh) in &meshes {
                assert!(mesh.is_manifold(), "a section of the {height} m leaf is not closed");
                assert_eq!(mesh.triangle_count(), 12, "a section is one prism");
            }
        }
    }

    /// A degenerate or hostile frame — a zero, negative, non-finite or coincident axis, a zero or
    /// negative span, or a NaN anywhere — gives no leaf at all rather than a zero-area box.
    #[test]
    fn garage_meshes_refuse_a_degenerate_frame() {
        let cases = [
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(1.0, 0.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 0.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 0.0, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, -0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), -3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, f64::NAN), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(f64::NAN, 1.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), f64::INFINITY, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 1e300, 0.045),
        ];
        for f in &cases {
            assert!(garage_leaf_meshes(f, LeafKind::HalfGlazed, ArchId(1)).is_empty(), "a sectional leaf was built for {f:?}");
            assert!(garage_leaf_meshes(f, LeafKind::Glazed, ArchId(1)).is_empty(), "a one-piece leaf was built for {f:?}");
        }
        assert!(garage_leaf_meshes(&frame(), LeafKind::None, ArchId(1)).is_empty(), "no leaf kind is no leaf");
    }

    /// The spec's probe rule: a point 4 mm inside the exterior face at a joint finds no leaf, while a
    /// point inside a section does — the groove separates the sections.
    #[test]
    fn a_probe_at_a_joint_finds_no_leaf() {
        let f = frame();
        let face = f.thickness / 2.0 - 0.004;
        let scene = crate::Scene3d {
            meshes: garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(5)).into_iter().map(|(_, mesh)| mesh).collect(),
            ..Default::default()
        };
        for joint in [f.origin.z + f.height / 4.0, f.origin.z + f.height / 2.0, f.origin.z + 3.0 * f.height / 4.0] {
            for side in [face, -face] {
                let at_joint = scene.probe(Vec3::new(f.origin.x, f.origin.y + side, joint));
                assert!(at_joint.is_none(), "a probe at the joint {joint} found {:?}", at_joint.map(|h| h.part));
            }
        }
        // A section's middle, not a joint: `height / 4` is the first joint, which finds no leaf.
        assert!(scene.probe(Vec3::new(f.origin.x, face, f.origin.z + f.height / 8.0)).is_some(), "a probe inside a section hits the leaf");
    }

    /// Every section stays inside the leaf's own band — within `thickness / 2` of the leaf centre
    /// line and between the leaf bottom and top — and its vertices stay finite as f32, for an
    /// ordinary leaf and for a huge one on an oblique axis.
    #[test]
    fn garage_sections_stay_inside_the_leaf_band() {
        for height in [2.1_f64, 1000.0] {
            let eps = 1e-3 * height;
            let f = LeafFrame::new(Vec3::new(5.0, -2.0, 1.0), Vec2::new(0.6, 0.8), Vec2::new(-0.8, 0.6), 3.0, height, 0.045);
            let meshes = garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(6));
            assert_eq!(meshes.len(), GARAGE_SECTION_COUNT, "a {height} m leaf gave {} sections", meshes.len());
            for (_, mesh) in &meshes {
                for p in &mesh.positions {
                    assert!(p[0].is_finite() && p[1].is_finite() && p[2].is_finite(), "non-finite vertex in {}", mesh.material);
                    let d = Vec2::new(p[0] as f64 - f.origin.x, p[1] as f64 - f.origin.y);
                    let across = d.dot(Vec2::new(f.along.x, f.along.y));
                    let through = d.dot(Vec2::new(f.normal.x, f.normal.y));
                    assert!(across.abs() <= f.width / 2.0 + eps, "vertex {} m across the leaf", across);
                    assert!(through.abs() <= f.thickness / 2.0 + eps, "vertex {} m through the leaf", through);
                    assert!(p[2] as f64 >= f.origin.z - eps && p[2] as f64 <= f.origin.z + f.height + eps, "vertex z={}", p[2] as f64);
                }
            }
        }
    }

    /// The sections are returned bottom to top, each carries [`GARAGE_LEAF_MATERIAL`] and the leaf's
    /// own id, and the top section reaches the leaf top — the order and naming the opening branch and
    /// the glTF node names read.
    #[test]
    fn garage_sections_are_ordered_and_named() {
        let f = frame();
        let meshes = garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(9));
        assert_eq!(meshes.len(), GARAGE_SECTION_COUNT);
        let mut last_top = f64::NEG_INFINITY;
        for (material, mesh) in &meshes {
            assert_eq!(material, GARAGE_LEAF_MATERIAL);
            assert_eq!(mesh.object, ArchId(9), "the section carries the leaf id");
            let top = mesh.positions.iter().map(|p| p[2] as f64).fold(f64::NEG_INFINITY, f64::max);
            assert!(top > last_top + 1e-6, "sections must rise: {top} after {last_top}");
            last_top = top;
        }
        assert!((last_top - (f.origin.z + f.height)).abs() < 1e-5, "the top section reaches the leaf top: {last_top}");
    }

    /// A one-piece leaf is a single closed panel spanning the whole opening, bottom to top.
    #[test]
    fn a_one_piece_panel_spans_the_whole_leaf() {
        let f = frame();
        let one = garage_leaf_meshes(&f, LeafKind::Glazed, ArchId(4));
        assert_eq!(one.len(), 1);
        let zs: Vec<f64> = one[0].1.positions.iter().map(|p| p[2] as f64).collect();
        let bottom = zs.iter().copied().fold(f64::INFINITY, f64::min);
        let top = zs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((bottom - f.origin.z).abs() < 1e-5, "panel bottom {bottom}");
        assert!((top - (f.origin.z + f.height)).abs() < 1e-5, "panel top {top}");
    }

    /// A leaf whose span, width, thickness or position is beyond the f32 coordinate range builds
    /// nothing (its vertices would overflow to infinity), while a huge-but-representable leaf still
    /// builds its four sections with finite vertices.
    #[test]
    fn a_leaf_beyond_the_f32_range_builds_nothing() {
        let huge = f32::MAX as f64;
        for height in [1e300_f64, f64::INFINITY] {
            let f = LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, height, 0.045);
            assert!(garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(1)).is_empty(), "a sectional leaf was built for height {height}");
            assert!(garage_leaf_meshes(&f, LeafKind::Glazed, ArchId(1)).is_empty(), "a one-piece leaf was built for height {height}");
        }
        let cases = [
            LeafFrame::new(Vec3::new(huge * 2.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, huge * 2.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 1e300, 2.1, 0.045),
            LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 3.0, 2.1, 1e300),
        ];
        for f in &cases {
            assert!(garage_leaf_meshes(f, LeafKind::HalfGlazed, ArchId(1)).is_empty(), "a sectional leaf was built for {f:?}");
            assert!(garage_leaf_meshes(f, LeafKind::Glazed, ArchId(1)).is_empty(), "a one-piece leaf was built for {f:?}");
        }

        let big = LeafFrame::new(Vec3::new(5.0, 0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), 1.0e20, 1.0e20, 0.045);
        let meshes = garage_leaf_meshes(&big, LeafKind::HalfGlazed, ArchId(2));
        assert_eq!(meshes.len(), GARAGE_SECTION_COUNT, "a huge-but-representable leaf keeps its four sections");
        for (_, mesh) in &meshes {
            assert!(
                mesh.positions.iter().all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite()),
                "non-finite vertex in {}",
                mesh.material
            );
        }
    }

    /// Four equal sections on one pitch: the joint groove takes half its height off each neighbour,
    /// so the gap between two neighbours is [`GARAGE_JOINT_HEIGHT`] and every section is one closed
    /// prism of 12 triangles.
    #[test]
    fn the_sections_are_even_and_the_gaps_match_the_joint() {
        let f = frame();
        let pitch = f.height / GARAGE_SECTION_COUNT as f64;
        let meshes = garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(7));
        assert_eq!(meshes.len(), GARAGE_SECTION_COUNT);
        let mut bottoms: Vec<f64> = Vec::new();
        let mut tops: Vec<f64> = Vec::new();
        for (_, mesh) in &meshes {
            assert!(mesh.is_manifold(), "a section is not a closed solid");
            assert_eq!(mesh.triangle_count(), 12, "a section is one prism");
            let zs: Vec<f64> = mesh.positions.iter().map(|p| p[2] as f64).collect();
            bottoms.push(zs.iter().copied().fold(f64::INFINITY, f64::min));
            tops.push(zs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        }
        for (i, &bottom) in bottoms.iter().enumerate() {
            let expected = f.origin.z + if i == 0 { 0.0 } else { i as f64 * pitch + GARAGE_JOINT_HEIGHT / 2.0 };
            assert!((bottom - expected).abs() < 1e-6, "section {i} bottom {bottom}, expected {expected}");
        }
        for (i, &top) in tops.iter().enumerate() {
            let expected = f.origin.z + if i + 1 == GARAGE_SECTION_COUNT { f.height } else { (i as f64 + 1.0) * pitch - GARAGE_JOINT_HEIGHT / 2.0 };
            assert!((top - expected).abs() < 1e-6, "section {i} top {top}, expected {expected}");
        }
        for i in 0..GARAGE_SECTION_COUNT - 1 {
            let gap = bottoms[i + 1] - tops[i];
            assert!((gap - GARAGE_JOINT_HEIGHT).abs() < 1e-6, "gap {gap} between sections {i} and {}", i + 1);
        }
    }

    /// The joint band carries no surface at any depth through the leaf, so a probe through the
    /// groove never finds the door, while a point inside a section does at the same depths.
    #[test]
    fn the_joint_is_empty_through_the_whole_leaf_depth() {
        let f = frame();
        let pitch = f.height / GARAGE_SECTION_COUNT as f64;
        let scene = crate::Scene3d {
            meshes: garage_leaf_meshes(&f, LeafKind::HalfGlazed, ArchId(8)).into_iter().map(|(_, mesh)| mesh).collect(),
            ..Default::default()
        };
        let half = f.thickness / 2.0;
        for joint in [pitch, 2.0 * pitch, 3.0 * pitch] {
            for side in [-half + 0.001, -half / 2.0, 0.0, half / 2.0, half - 0.001] {
                let at_joint = scene.probe(Vec3::new(f.origin.x, f.origin.y + side, f.origin.z + joint));
                assert!(at_joint.is_none(), "a probe at the joint {joint} depth {side} found {:?}", at_joint.map(|h| h.part));
            }
        }
        for mid in [pitch / 2.0, 1.5 * pitch, 2.5 * pitch] {
            for side in [-half + 0.001, 0.0, half - 0.001] {
                assert!(
                    scene.probe(Vec3::new(f.origin.x, f.origin.y + side, f.origin.z + mid)).is_some(),
                    "a probe inside a section at {mid} depth {side} missed the leaf"
                );
            }
        }
    }
}

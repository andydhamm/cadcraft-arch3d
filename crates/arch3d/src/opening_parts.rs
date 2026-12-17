//! The glass panes and leaf boxes of an opening, as plain numbers for inspection and probing.
//!
//! Both lists are written from the same numbers [`crate::openings::opening_meshes`] builds its
//! glass and leaf solids from, so a pane centre probes `glass` and a leaf box centre probes `leaf`.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Opening, OpeningKind};
use cadcraft_geom::Vec2;

use crate::openings::{glass_plane, has_glass, leaf_parts};

/// One glass pane of an opening, in model coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    /// Centre of the pane, in the middle of its thickness.
    pub centre: [f64; 3],
    /// Unit normal of the pane (the host wall's left normal, `z` zero).
    pub normal: [f64; 3],
    /// Size along the wall.
    pub width: f64,
    /// Size up.
    pub height: f64,
}

/// One leaf slab of a door in its closed position, in model coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafBox {
    /// Centre of the box.
    pub centre: [f64; 3],
    /// Unit normal through the leaf (the host wall's left normal, `z` zero).
    pub normal: [f64; 3],
    /// Size along the wall.
    pub width: f64,
    /// Size up.
    pub height: f64,
    /// Size through the leaf.
    pub thickness: f64,
}

/// The panes of `o`: one per sash pane for windows, one for glazed doors, none
/// otherwise or with a missing or degenerate host wall.
pub fn panes(model: &ArchModel, o: &Opening) -> Vec<Pane> {
    if !has_glass(o) {
        return Vec::new();
    }
    let Some(wall) = model.walls.iter().find(|w| w.id == o.host) else { return Vec::new() };
    let d = wall.end - wall.start;
    if !(d.len() > 1e-9) || !d.len().is_finite() {
        return Vec::new();
    }
    let dir = d.normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let (base, top) = crate::wall_span(model, wall).unwrap_or((0.0, wall.height));
    let (glass_rect, glass_off) = crate::openings::flat_glass(o, wall.thickness, base, top);

    let sash_panes = if matches!(o.kind, OpeningKind::Window) {
        let (_, panes) = crate::sash::build(o, &glass_rect, "window", glass_off);
        panes
    } else {
        // Glazed door: single pane at the glass plane.
        vec![crate::sash::SashPane {
            centre_u: (glass_rect.u0 + glass_rect.u1) / 2.0,
            centre_z: (glass_rect.z0 + glass_rect.z1) / 2.0,
            width: glass_rect.u1 - glass_rect.u0,
            height: glass_rect.z1 - glass_rect.z0,
            off: glass_off,
        }]
    };

    let mut out = Vec::new();
    for p in sash_panes {
        let mid = wall.start + dir * (o.offset + p.centre_u) + normal * p.off;
        if mid.x.is_finite()
            && mid.y.is_finite()
            && p.centre_z.is_finite()
            && p.width.is_finite()
            && p.height.is_finite()
            && p.width > 1e-9
            && p.height > 1e-9
        {
            out.push(Pane { centre: [mid.x, mid.y, p.centre_z], normal: [normal.x, normal.y, 0.0], width: p.width, height: p.height });
        }
    }
    out
}

/// The leaf boxes of `o` in the closed position, one per leaf solid the mesh builder makes.
pub fn leaf_boxes(model: &ArchModel, o: &Opening) -> Vec<LeafBox> {
    let Some(wall) = model.walls.iter().find(|w| w.id == o.host) else { return Vec::new() };
    let d = wall.end - wall.start;
    if !(d.len() > 1e-9) || !d.len().is_finite() {
        return Vec::new();
    }
    let dir = d.normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let (base, top) = crate::wall_span(model, wall).unwrap_or((0.0, wall.height));
    let frame_z0 = base + o.sill;
    let frame_z1 = (base + o.sill + o.height).min(top);
    let centre = wall.start + dir * o.offset;
    let mut out = Vec::new();
    for p in leaf_parts(o, wall.thickness, frame_z0, frame_z1) {
        let (width, height) = (p.u1 - p.u0, p.z1 - p.z0);
        let mid = centre + dir * ((p.u0 + p.u1) / 2.0) + normal * p.off;
        let z = (p.z0 + p.z1) / 2.0;
        let finite = mid.x.is_finite() && mid.y.is_finite() && z.is_finite() && width.is_finite() && height.is_finite();
        if finite && width.abs() > 1e-9 && height.abs() > 1e-9 && p.depth > 0.0 {
            out.push(LeafBox { centre: [mid.x, mid.y, z], normal: [normal.x, normal.y, 0.0], width, height, thickness: p.depth });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use crate::probe::probe;
    use cadcraft_doc::arch::{DoorOperation, DoorType, LeafKind, OpeningKind, WindowOperation, WindowType};
    use cadcraft_doc::{ArchId, Wall};

    fn model() -> ArchModel {
        let mut m = ArchModel::default();
        m.walls.push(Wall {
            id: ArchId(1),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(10.0, 0.0),
            thickness: 0.3,
            height: 2.5,
            ..Default::default()
        });
        m
    }

    fn opening(kind: OpeningKind, style: &str, width: f64, height: f64, sill: f64) -> Opening {
        Opening {
            id: ArchId(100),
            host: ArchId(1),
            offset: 5.0,
            width,
            height,
            sill,
            frame_width: 0.05,
            frame_depth: 0.1,
            casing_width: 0.05,
            casing_depth: 0.02,
            style: style.to_string(),
            kind,
            ..Default::default()
        }
    }

    fn scene_with(m: &ArchModel, o: Opening) -> Scene3d {
        let mut m = m.clone();
        m.openings.push(o);
        Scene3d::build(&m)
    }

    #[test]
    fn pane_centres_probe_glass() {
        let m = model();
        for o in [opening(OpeningKind::Window, "fixed", 1.2, 1.5, 0.9), opening(OpeningKind::Door, "sliding", 1.8, 2.1, 0.0)] {
            let found = panes(&m, &o);
            assert_eq!(found.len(), 1, "{}", o.style);
            let scene = scene_with(&m, o.clone());
            let c = found[0].centre;
            let hit = probe(&scene, cadcraft_geom::Vec3::new(c[0], c[1], c[2]));
            assert_eq!(hit.map(|h| h.part).as_deref(), Some("glass"), "{}", o.style);
        }
        assert!(panes(&m, &opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0)).is_empty());
    }

    #[test]
    fn leaf_box_centres_probe_leaf() {
        let m = model();
        let cases = [("hinged", 0.9), ("hinged", 1.5), ("sliding", 1.8), ("bifold", 1.2)];
        for (style, width) in cases {
            let o = opening(OpeningKind::Door, style, width, 2.1, 0.0);
            let boxes = leaf_boxes(&m, &o);
            assert!(!boxes.is_empty(), "{style}");
            let scene = scene_with(&m, o);
            for b in boxes {
                let hit = probe(&scene, cadcraft_geom::Vec3::new(b.centre[0], b.centre[1], b.centre[2]));
                assert_eq!(hit.map(|h| h.part).as_deref(), Some("leaf"), "{style} {width}");
            }
        }
        let cased = opening(OpeningKind::CasedOpening, "cased", 0.9, 2.1, 0.0);
        assert!(leaf_boxes(&m, &cased).is_empty());
        assert!(leaf_boxes(&m, &opening(OpeningKind::Window, "fixed", 1.0, 1.0, 0.9)).is_empty());
    }

    #[test]
    fn a_glazed_leaf_door_has_a_pane() {
        let m = model();
        let mut o = opening(OpeningKind::Door, "hinged", 0.9, 2.1, 0.0);
        assert!(panes(&m, &o).is_empty(), "a slab leaf has no glass");
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::Glazed, ..DoorType::default() });
        assert_eq!(panes(&m, &o).len(), 1);
        o.door_type = Some(DoorType { operation: DoorOperation::Swing, leaves: 1, leaf: LeafKind::HalfGlazed, ..DoorType::default() });
        assert_eq!(panes(&m, &o).len(), 1);
        // A slab bifold has no glass.
        let bifold = opening(OpeningKind::Door, "bifold", 0.9, 2.1, 0.0);
        assert!(panes(&m, &bifold).is_empty());
    }

    #[test]
    fn a_labelled_window_builds_from_its_fields() {
        let m = model();
        // A style text that names nothing: only the fields decide.
        let mut o = opening(OpeningKind::Window, "Kitchen door glass sliding", 0.8, 1.5, 0.9);
        o.label = Some("W1".to_string());
        o.window_type = Some(WindowType { operation: WindowOperation::Casement, ..WindowType::default() });
        let wm = m.walls.iter().map(|w| (w.id, w)).collect();
        let meshes = crate::openings::opening_meshes(&wm, &o, None);
        assert!(meshes.iter().any(|x| x.material == "window-glass"));
        assert!(meshes.iter().any(|x| x.material == "window-frame"));
        assert!(!meshes.iter().any(|x| x.material.contains("leaf")));
        assert_eq!(panes(&m, &o).len(), 1);
        assert!(leaf_boxes(&m, &o).is_empty());
    }
}

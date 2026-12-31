//! 3D solids of a projecting window: the sash panels that stand out from the wall, and the seat
//! board, head board, sill and lean-to roof the projection carries.
//!
//! The panels come from [`cadcraft_arch::projection::projection_panels`], the one place the plan
//! drawing and the builder read them, so a bay in a plan and the same bay in 3D agree exactly. The
//! wall's own hole stays the unit's width ([`crate::openings`] cuts it), and the unit is built
//! outside the wall's exterior face.
//!
//! Every solid is a closed prism, so each one stays probeable (decision 15) and nothing is left
//! open.

use cadcraft_arch::projection::{ProjectionSpec, projection_chain, projection_panels};
use cadcraft_doc::arch::{Opening, OpeningKind};
use cadcraft_doc::{ArchId, Wall};
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;
use crate::opening_parts::projection_ends;

/// Thickness (metres) of a projecting panel's frame member.
pub const PANEL_FRAME: f64 = 0.05;

/// Thickness (metres) of a projecting panel's glass.
pub const PANEL_GLASS: f64 = 0.006;

/// Thickness (metres) of the seat board under a projecting window.
pub const SEAT_T: f64 = 0.025;

/// Thickness (metres) of the sill under a projecting window.
pub const SILL_T: f64 = 0.03;

/// Width (metres) of the band the sill follows under the panels.
pub const SILL_BAND: f64 = 0.05;

/// Thickness (metres) of the roof over a projecting window.
pub const ROOF_T: f64 = 0.02;

/// How far (metres) the projection's roof sits above the head of the opening.
pub const ROOF_ABOVE_HEAD: f64 = 0.1;

/// The material of the roof over a projection whose house roof carries no covering finish.
pub const PLAIN_ROOF: &str = "window-roof";

/// The roof material for a projection, `window-roof-<finish>` when the house roof's covering finish
/// is known, [`PLAIN_ROOF`] otherwise.
pub fn roof_material(finish: Option<&str>) -> String {
    match finish.map(str::trim).filter(|f| !f.is_empty()) {
        Some(finish) => format!("{PLAIN_ROOF}-{finish}"),
        None => PLAIN_ROOF.to_string(),
    }
}

/// The solids of a projecting window: one frame mesh and one glass mesh over its panels, then the
/// seat board, the head board, the sill band and the roof.
///
/// `base` is the host wall's bottom elevation and `finish` the house roof's covering finish (the
/// name the roof's material carries), if it has one. `spec` is the caller's fallback for a projection
/// whose stored type cannot be read; a bay, box or bow builds from the same spec and end points
/// [`crate::opening_parts::panes`] reports. `None` when the opening is not a window, its host is
/// missing or degenerate, or the projection cannot be drawn.
pub fn projecting_meshes(o: &Opening, wall: Option<&Wall>, spec: &ProjectionSpec, base: f64, finish: Option<&str>) -> Vec<Mesh> {
    let Some(wall) = wall else { return Vec::new() };
    if o.kind != OpeningKind::Window {
        return Vec::new();
    }
    let d = wall.end - wall.start;
    if !d.is_finite() || !(d.len() > 1e-9) {
        return Vec::new();
    }
    let (s0, e0) = projection_ends(o, wall);
    let Some(chain) = projection_chain(spec, s0, e0) else { return Vec::new() };
    if chain.len() < 3 || !base.is_finite() {
        return Vec::new();
    }
    let dir = d.normalized();
    let frame_z0 = base + o.sill;
    let head = base + o.sill + o.height;
    if !(head > frame_z0) {
        return Vec::new();
    }

    let mut out: Vec<Mesh> = Vec::new();
    // The panels: a sill rail and a head rail per panel, with the sheet of glass standing between
    // them. A frame member over the panel's whole height would bury the 6 mm glass inside a solid
    // slab on the same line, so the model would hold no glazing a probe could read (`glass`).
    let mut frames = Mesh::new("window-frame", o.id);
    let mut glass = Mesh::new("window-glass", o.id);
    for &(s, e) in &projection_panels(spec, s0, e0).unwrap_or_default() {
        push_band(&mut frames, s, e, PANEL_FRAME, frame_z0, frame_z0 + PANEL_FRAME, o.id);
        push_band(&mut frames, s, e, PANEL_FRAME, head - PANEL_FRAME, head, o.id);
        push_band(&mut glass, s, e, PANEL_GLASS, frame_z0 + PANEL_FRAME, head - PANEL_FRAME, o.id);
    }
    if !frames.positions.is_empty() {
        out.push(frames);
    }
    if !glass.positions.is_empty() {
        out.push(glass);
    }

    // The seat board and the head board cover the projection's plan area, the wall face closing it.
    let seat_top = frame_z0;
    push_plate(&mut out, &chain, "window-seat", seat_top - SEAT_T, seat_top, o.id);
    push_plate(&mut out, &chain, "window-headboard", head - SEAT_T, head, o.id);

    // The sill follows the panels' own lines, under the seat board.
    let sill_top = seat_top - SEAT_T;
    let mut sill = Mesh::new("window-sill", o.id);
    for &(s, e) in &projection_panels(spec, s0, e0).unwrap_or_default() {
        push_band(&mut sill, s, e, SILL_BAND, sill_top - SILL_T, sill_top, o.id);
    }
    if !sill.positions.is_empty() {
        out.push(sill);
    }

    // The lean-to roof over the projection, 0.1 m above the head.
    push_plate(&mut out, &chain, &roof_material(finish), head + ROOF_ABOVE_HEAD, head + ROOF_ABOVE_HEAD + ROOF_T, o.id);
    out.retain(|m| !m.positions.is_empty());
    out
}

/// A closed prism over the plan band of `thickness` either side of the line `s` → `e`, from `z0`
/// to `z1`.
fn push_band(mesh: &mut Mesh, s: Vec2, e: Vec2, thickness: f64, z0: f64, z1: f64, id: ArchId) {
    let d = e - s;
    if !d.is_finite() || !(d.len() > 1e-9) || !(z1 > z0) {
        return;
    }
    let n = Vec2::new(-d.y, d.x).normalized();
    let half = thickness / 2.0;
    mesh.push_prism(&[s + n * half, s - n * half, e - n * half, e + n * half], z0, z1);
}

/// A closed prism over the plan polygon `ring`, from `z0` to `z1`.
fn push_plate(meshes: &mut Vec<Mesh>, ring: &[Vec2], material: &str, z0: f64, z1: f64, id: ArchId) {
    if ring.len() < 3 || !(z1 > z0) {
        return;
    }
    if !ring.iter().all(|p| p.is_finite()) {
        return;
    }
    let mut mesh = Mesh::new(material, id);
    mesh.push_prism(ring, z0, z1);
    if !mesh.positions.is_empty() {
        meshes.push(mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene3d;
    use crate::incremental::SceneCache;
    use cadcraft_arch::projection::MAX_BOW_PANELS;
    use cadcraft_doc::arch::{Level, Opening, OpeningKind};
    use cadcraft_doc::{ArchId, ArchModel, Wall};
    use cadcraft_geom::Vec2;

    /// The host wall: 10 m along +x at y = 0, 0.3 m thick, 2.5 m high.
    fn wall() -> Wall {
        Wall { id: ArchId(1), start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.3, height: 2.5, ..Default::default() }
    }

    /// A 1.2 × 1.5 window on that wall, sill 0.9.
    fn bay_window() -> Opening {
        Opening {
            id: ArchId(10),
            host: ArchId(1),
            offset: 5.0,
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            style: "bay".into(),
            kind: OpeningKind::Window,
            ..Default::default()
        }
    }

    fn spec() -> ProjectionSpec {
        ProjectionSpec { depth: 0.6, side_angle: 60.0, ..ProjectionSpec::default() }
    }

    #[test]
    fn a_bay_has_a_seat_head_board_sill_and_roof() {
        let (o, w) = (bay_window(), wall());
        let meshes = projecting_meshes(&o, Some(&w), &spec(), 0.0, Some("Shake"));
        let materials: Vec<&str> = meshes.iter().map(|m| m.material.as_str()).collect();
        for want in ["window-frame", "window-glass", "window-seat", "window-headboard", "window-sill", "window-roof-Shake"] {
            assert!(materials.contains(&want), "no {want} mesh, got {materials:?}");
        }
        assert_eq!(materials.iter().filter(|m| **m == "window-roof").count(), 0, "a named finish names the roof");

        // The seat board's top is the sill height and the head board's top the head.
        let seat = meshes.iter().find(|m| m.material == "window-seat").expect("the seat board");
        let z = |m: &Mesh| (m.positions.iter().map(|p| p[2]).fold(f32::MIN, f32::max), m.positions.iter().map(|p| p[2]).fold(f32::MAX, f32::min));
        assert!((z(seat).1 - (0.9 - SEAT_T) as f32).abs() < 1e-4, "seat board bottom {}", z(seat).1);
        let head = meshes.iter().find(|m| m.material == "window-headboard").expect("the head board");
        assert!((z(head).1 - (0.9 + 1.5 - SEAT_T) as f32).abs() < 1e-4, "head board bottom {}", z(head).1);

        // The sill sits under the seat board, outside, and the roof 0.1 m above the head.
        let sill = meshes.iter().find(|m| m.material == "window-sill").expect("the sill");
        assert!((z(sill).1 - (0.9 - SEAT_T - SILL_T) as f32).abs() < 1e-4, "sill bottom {}", z(sill).1);
        let roof = meshes.iter().find(|m| m.material == "window-roof-Shake").expect("the roof");
        assert!((z(roof).0 - (0.9 + 1.5 + ROOF_ABOVE_HEAD + ROOF_T) as f32).abs() < 1e-4, "roof top {}", z(roof).0);

        // The unit stands out from the wall's exterior face: every panel vertex is off the wall
        // centre plane, on one side of it.
        for m in meshes.iter().filter(|m| m.material == "window-frame") {
            assert!(m.positions.iter().all(|p| (p[1] as f64).abs() > 1e-6), "a panel sits on the wall's centre plane");
        }
    }

    #[test]
    fn a_plain_projection_roof_carries_the_plain_material() {
        let (o, w) = (bay_window(), wall());
        let meshes = projecting_meshes(&o, Some(&w), &spec(), 0.0, None);
        assert!(meshes.iter().any(|m| m.material == "window-roof"));
        assert!(!meshes.iter().any(|m| m.material.starts_with("window-roof-")));
        // A window is not a projection, and a degenerate host builds nothing.
        let door = Opening { kind: OpeningKind::Door, ..bay_window() };
        assert!(projecting_meshes(&door, Some(&w), &spec(), 0.0, None).is_empty());
        let collapsed = Wall { end: wall().start, ..wall() };
        assert!(projecting_meshes(&bay_window(), Some(&collapsed), &spec(), 0.0, None).is_empty());
        assert!(projecting_meshes(&bay_window(), None, &spec(), 0.0, None).is_empty());
    }

    /// A bay stands out from the wall's exterior face — the right side of start → end — whatever
    /// way the wall runs: every solid lies on that side of the wall's centre plane, so the unit
    /// never reaches into the room.
    #[test]
    fn projection_stands_on_the_exterior_side_for_both_wall_directions() {
        let forward = wall();
        let backward = Wall { id: ArchId(1), start: Vec2::new(10.0, 0.0), end: Vec2::ZERO, thickness: 0.3, height: 2.5, ..Default::default() };
        // Offset 5.0 on either wall is the same point at x = 5; the exterior normal is (0, -1)
        // along +x and (0, 1) along -x.
        for (w, sign) in [(&forward, -1.0), (&backward, 1.0)] {
            let o = bay_window();
            let meshes = projecting_meshes(&o, Some(w), &spec(), 0.0, None);
            assert!(!meshes.is_empty(), "the bay builds on a wall running {:?}", w.end - w.start);
            for m in meshes.iter().filter(|m| m.material == "window-frame" || m.material == "window-glass") {
                for p in m.positions.iter() {
                    assert!(sign * (p[1] as f64) > 1e-9, "{} sits inside the wall at {:?}", m.material, p);
                }
            }
        }
    }

    #[test]
    fn incremental_build_equals_full_with_a_bay() {
        let mut model = ArchModel::default();
        model.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        model.walls.push(wall());
        model.openings.push(bay_window());
        let (mut cache, _) = SceneCache::new(&model);
        assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest(), "a projecting window builds");

        // The host wall moves: the bay's panels are a pure function of the opening and its host, so
        // the rebuilt parts and the ones moved over still equal a full build.
        let mut next = model.clone();
        if let Some(w) = next.walls.iter_mut().find(|w| w.id == ArchId(1)) {
            (w.start, w.end) = (w.start + Vec2::new(1.0, 0.0), Vec2::new(9.0, 0.0));
        }
        cache.update(&next);
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest(), "the incremental scene equals the full one");
        let spec = spec();
        let before = projecting_meshes(&model.openings[0], Some(&model.walls[0]), &spec, 0.0, None);
        let after = projecting_meshes(&next.openings[0], Some(&next.walls[0]), &spec, 0.0, None);
        assert!(!before.is_empty() && !after.is_empty(), "the bay builds before and after the edit");
        assert_ne!(before, after, "the panels follow the moved host wall");
    }

    /// The seat board sits just outside the exterior face at sill height and probes as `seat`:
    /// the spec's end-to-end check that the projection's floor is where a user would expect to
    /// place a plant or sit.
    #[test]
    fn the_seat_board_probes_as_seat_outside_the_exterior_face() {
        use crate::probe::probe;
        use cadcraft_geom::Vec3;

        let mut model = ArchModel::default();
        model.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        model.walls.push(wall());
        model.openings.push(bay_window());
        let scene = Scene3d::build(&model);

        // The exterior face is at y = -thickness/2 = -0.15. The seat board covers the projection's
        // plan area from the exterior face outward, at z = sill - SEAT_T to sill. Probe 5 cm outside
        // the exterior face on the centre line, at the middle of the seat board's thickness.
        let exterior_y = -wall().thickness / 2.0;
        let point = Vec3::new(5.0, exterior_y - 0.05, 0.9 - SEAT_T / 2.0);
        let hit = probe(&scene, point);
        assert!(hit.is_some(), "the probe at {:?} should hit the seat board", point);
        assert_eq!(hit.unwrap().part, "seat", "the seat board's part is 'seat'");
    }

    /// The projection stands on the exterior side of the wall for every wall direction, not just
    /// ±x: the exterior face is always the right side of start → end, and the unit never reaches
    /// into the room.
    #[test]
    fn projection_stands_on_the_exterior_side_for_all_wall_directions() {
        let directions = [
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)),  // +x, exterior is -y
            (Vec2::new(10.0, 0.0), Vec2::new(0.0, 0.0)),  // -x, exterior is +y
            (Vec2::new(0.0, 0.0), Vec2::new(0.0, 10.0)),  // +y, exterior is +x
            (Vec2::new(0.0, 10.0), Vec2::new(0.0, 0.0)),  // -y, exterior is -x
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0)), // diagonal, exterior is (1,-1)/√2
        ];
        for (start, end) in directions {
            let w = Wall { id: ArchId(1), start, end, thickness: 0.3, height: 2.5, ..Default::default() };
            let o = Opening {
                id: ArchId(10),
                host: ArchId(1),
                offset: 5.0,
                width: 1.2,
                height: 1.5,
                sill: 0.9,
                style: "bay".into(),
                kind: OpeningKind::Window,
                ..Default::default()
            };
            let spec = spec();
            let meshes = projecting_meshes(&o, Some(&w), &spec, 0.0, None);
            assert!(!meshes.is_empty(), "the bay builds on a wall from {:?} to {:?}", start, end);

            let dir = (end - start).normalized();
            let exterior = Vec2::new(dir.y, -dir.x);
            let face = w.thickness / 2.0;

            // The projection's outermost panel vertex must stand past the exterior face.
            let mut max_dist = f64::NEG_INFINITY;
            for m in meshes.iter().filter(|m| m.material == "window-frame" || m.material == "window-glass") {
                for p in m.positions.iter() {
                    let v = Vec2::new(p[0] as f64, p[1] as f64) - start;
                    let dist = v.dot(exterior);
                    max_dist = max_dist.max(dist);
                }
            }
            // The bay's depth is 0.6 m; the centre panel reaches face + depth, the side panels
            // reach less. A conservative check: at least 0.3 m past the exterior face.
            assert!(max_dist > face + 0.3, "the bay does not stand out from the exterior face (wall {:?}->{:?}, max dist {})", start, end, max_dist);

            // No panel vertex may lie inside the wall (past the room face).
            for m in meshes.iter().filter(|m| m.material == "window-frame" || m.material == "window-glass") {
                for p in m.positions.iter() {
                    let v = Vec2::new(p[0] as f64, p[1] as f64) - start;
                    let dist = v.dot(exterior);
                    assert!(dist > -face - 1e-9, "{} has a vertex inside the wall at {:?} (wall {:?}->{:?})", m.material, p, start, end);
                }
            }
        }
    }

    /// A bow with no finish asked for carries the plain roof, and every solid it builds is a closed
    /// prism: the seat board, the head board, the sill band, the roof and both panel meshes.
    #[test]
    fn a_bow_projection_carries_the_plain_roof_and_closed_solids() {
        let bow = ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 4, ..ProjectionSpec::default() };
        let meshes = projecting_meshes(&bay_window(), Some(&wall()), &bow, 0.0, None);
        assert!(!meshes.is_empty(), "a bow builds solids");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "{} is empty", m.material);
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
        }
        let materials: Vec<&str> = meshes.iter().map(|m| m.material.as_str()).collect();
        assert!(materials.contains(&"window-roof"), "an unnamed finish carries the plain roof");
        assert!(!materials.iter().any(|m| m.starts_with("window-roof-")), "a projection with no finish names none");
        for want in ["window-frame", "window-glass", "window-seat", "window-headboard", "window-sill"] {
            assert!(materials.contains(&want), "no {want} mesh, got {materials:?}");
        }
    }

    /// A bay narrower than twice its side panels' run still builds: the plan geometry refuses nothing
    /// here (the command does), and what it builds stays a closed solid whose vertices are all
    /// outside the wall.
    #[test]
    fn a_bay_narrower_than_its_run_still_builds_closed_solids() {
        let o = Opening { width: 0.1, ..bay_window() };
        let meshes = projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None);
        assert!(!meshes.is_empty(), "a narrow bay still builds");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "{} is empty", m.material);
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
            assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
        }
        // Nothing reaches into the room: every vertex stands out of the wall's centre plane.
        assert!(meshes.iter().all(|m| m.positions.iter().all(|p| (p[1] as f64).abs() > 1e-6)));
    }

    /// A projection whose two ends coincide (an opening of no width, or one at a point) builds
    /// nothing rather than a poisoned ring, and a huge depth stays finite.
    #[test]
    fn a_coincident_end_or_a_huge_depth_never_builds_a_poisoned_projection() {
        let zero = Opening { width: 0.0, ..bay_window() };
        assert!(projecting_meshes(&zero, Some(&wall()), &spec(), 0.0, None).is_empty(), "an opening of no width projects nothing");
        let huge = projecting_meshes(&bay_window(), Some(&wall()), &ProjectionSpec { depth: 1e9, ..spec() }, 0.0, None);
        assert!(!huge.is_empty(), "a bay of an enormous depth still builds");
        for m in &huge {
            assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
        }
    }

    /// A bow that asks for more panels than an arc can hold is clipped to [`MAX_BOW_PANELS`], and
    /// what it builds is still a set of closed solids under the opening's own id.
    #[test]
    fn a_bow_with_more_panels_than_the_cap_builds_closed_solids() {
        let bow = ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: MAX_BOW_PANELS + 40, ..ProjectionSpec::default() };
        let meshes = projecting_meshes(&bay_window(), Some(&wall()), &bow, 0.0, None);
        assert!(!meshes.is_empty(), "a bow past the panel cap still builds");
        let glass = meshes.iter().find(|m| m.material == "window-glass").expect("the bow's glass");
        // One band of glass per panel on the arc, each a closed prism of at least four triangles.
        assert!(glass.triangle_count() >= MAX_BOW_PANELS * 4, "the capped bow carries one glass band per panel: {}", glass.triangle_count());
        for m in &meshes {
            assert!(!m.positions.is_empty(), "{} is empty", m.material);
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
            assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
        }
    }

    /// A projection whose opening is shorter than two frame members has no room for glass between
    /// them: the frame bands, the seat board, the head board and the roof are still built, and no
    /// zero-height glass mesh is left behind.
    #[test]
    fn a_projection_shorter_than_its_frame_members_builds_no_glass() {
        let o = Opening { height: 2.0 * PANEL_FRAME - 1e-3, ..bay_window() };
        let meshes = projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None);
        let materials: Vec<&str> = meshes.iter().map(|m| m.material.as_str()).collect();
        assert!(!meshes.is_empty(), "the projection still builds its boards and its roof");
        assert!(!materials.contains(&"window-glass"), "no glass fits between the frame members: {materials:?}");
        assert!(materials.contains(&"window-frame") && materials.contains(&"window-seat") && materials.contains(&"window-roof"));
        for m in &meshes {
            assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
        }
    }

    /// An opening whose width cannot give two distinct ends (no width at all, or a hostile one) has
    /// no projection: `projecting_meshes` answers nothing rather than a chain of coincident points.
    #[test]
    fn an_opening_with_no_usable_width_projects_nothing() {
        let collapsed = Opening { width: 0.0, ..bay_window() };
        assert!(projecting_meshes(&collapsed, Some(&wall()), &spec(), 0.0, None).is_empty(), "an opening of no width projects nothing");
        for hostile in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
            let o = Opening { width: hostile, ..bay_window() };
            assert!(projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None).is_empty(), "the width {hostile} projects nothing");
        }
    }

    /// The projection's boards and roof stand in the order the spec names: the seat board under the
    /// sill band, the head board under the roof, and the roof's bottom above the head of the unit.
    #[test]
    fn the_projection_boards_and_roof_stand_in_the_order_the_spec_names() {
        let (o, w) = (bay_window(), wall());
        let meshes = projecting_meshes(&o, Some(&w), &spec(), 0.0, None);
        let span = |material: &str| {
            let m = meshes.iter().find(|m| m.material == material).unwrap_or_else(|| panic!("no {material} mesh"));
            let z = m.positions.iter().map(|p| p[2] as f64);
            (z.clone().fold(f64::MAX, f64::min), z.fold(f64::MIN, f64::max))
        };
        let seat = span("window-seat");
        let sill = span("window-sill");
        let head = span("window-headboard");
        let roof = span("window-roof");
        assert!(sill.0 < seat.0, "the sill sits under the seat board: {} vs {}", sill.0, seat.0);
        assert!(seat.0 < head.0, "the head board is above the seat board: {} vs {}", seat.0, head.0);
        assert!(roof.0 > head.1, "the roof is above the head of the unit: roof bottom {} vs head top {}", roof.0, head.1);
        assert!((seat.1 - o.sill).abs() < 1e-4, "the seat board's top is the sill height: {}", seat.1);
        assert!((roof.0 - (o.sill + o.height + ROOF_ABOVE_HEAD)).abs() < 1e-4, "the roof's bottom is 0.1 m above the head: {}", roof.0);
    }

    /// The sill band follows the panels' own lines and sits under the seat board: one band per panel
    /// of the projection (twelve triangles each, a closed prism), its top exactly on the seat
    /// board's bottom, and its bottom [`SILL_T`] under that. The spec's "a sill 0.03 thick outside
    /// under the panels" reads off the meshes the builder makes, not off their names.
    #[test]
    fn the_projection_sill_band_follows_its_panels_under_the_seat_board() {
        let (o, w) = (bay_window(), wall());
        let meshes = projecting_meshes(&o, Some(&w), &spec(), 0.0, None);
        let span = |material: &str| {
            let m = meshes.iter().find(|m| m.material == material).unwrap_or_else(|| panic!("no {material} mesh"));
            let z = m.positions.iter().map(|p| p[2] as f64);
            (z.clone().fold(f64::MAX, f64::min), z.fold(f64::MIN, f64::max))
        };
        let sill = span("window-sill");
        let seat = span("window-seat");
        assert!((sill.1 - seat.0).abs() < 1e-4, "the sill's top is not the seat board's bottom: {} vs {}", sill.1, seat.0);
        assert!((sill.0 - (seat.0 - SILL_T)).abs() < 1e-4, "the sill is not {} m thick: {}", SILL_T, sill.0);

        let (s0, e0) = projection_ends(&o, &w);
        let panels = projection_panels(&spec(), s0, e0).expect("the projection's panels");
        let sill_mesh = meshes.iter().find(|m| m.material == "window-sill").expect("the sill");
        assert_eq!(sill_mesh.triangle_count(), panels.len() * 12, "one closed band per panel, none over the wall face");
        for m in &meshes {
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
        }
    }

    /// A projection whose depth is smaller than the geometry's own tolerance draws no chain, so the
    /// builder answers nothing rather than a ring of coincident points: a depth that is no depth to
    /// draw leaves the wall's hole as the whole unit and builds no seat board, sill band or roof.
    #[test]
    fn a_projection_of_a_depth_below_the_tolerance_builds_nothing() {
        let (o, w) = (bay_window(), wall());
        for depth in [0.0f64, -1e-12, 1e-12, f64::NAN, f64::NEG_INFINITY] {
            let spec = ProjectionSpec { depth, ..spec() };
            assert!(projection_chain(&spec, Vec2::ZERO, Vec2::new(1.0, 0.0)).is_none(), "the depth {depth} draws a chain");
            assert!(projecting_meshes(&o, Some(&w), &spec, 0.0, None).is_empty(), "the depth {depth} builds solids");
        }
    }

    #[test]
    fn projection_roof_material_carries_a_trimmed_finish() {
        assert_eq!(roof_material(None), PLAIN_ROOF);
        assert_eq!(roof_material(Some("")), PLAIN_ROOF);
        assert_eq!(roof_material(Some("   ")), PLAIN_ROOF);
        assert_eq!(roof_material(Some("  Shake  ")), "window-roof-Shake");
    }

    /// The projection's roof really is over its panels: every glass panel stands inside the roof
    /// plate's own plan outline, for a bay, a box and a bow alike, so the lean-to covers the whole
    /// unit and not a part of it.
    #[test]
    fn the_projection_roof_covers_the_plan_area_of_its_panels() {
        let cases = [
            ("bay", spec()),
            ("box", ProjectionSpec { depth: 0.5, side_angle: 90.0, ..spec() }),
            ("bow", ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 4 }),
        ];
        for (name, s) in cases {
            let meshes = projecting_meshes(&bay_window(), Some(&wall()), &s, 0.0, None);
            let roof = meshes.iter().find(|m| m.material == "window-roof").unwrap_or_else(|| panic!("the {name} has no roof"));
            let b = roof.bounds();
            let glass = meshes.iter().find(|m| m.material == "window-glass").expect("the panels carry their glass");
            // A glass band stands `PANEL_GLASS / 2` either side of its own plan line, so a millimetre
            // of slack is allowed round the roof's own outline.
            let eps = 0.02;
            for p in glass.positions.iter() {
                assert!(
                    (p[0] as f64) >= b.min[0] as f64 - eps && (p[0] as f64) <= b.max[0] as f64 + eps,
                    "{name}: a panel lies beside the roof in x: {p:?}"
                );
                assert!(
                    (p[1] as f64) >= b.min[1] as f64 - eps && (p[1] as f64) <= b.max[1] as f64 + eps,
                    "{name}: a panel lies beside the roof in y: {p:?}"
                );
            }
        }
    }

    /// A unit enormously wide still builds: the side panels' run along the wall is bounded by the
    /// unit's own half-width, every solid stays finite and closed, and the panels keep their glass.
    #[test]
    fn an_enormously_wide_projection_stays_finite_and_closed() {
        let o = Opening { width: 1.0e7, ..bay_window() };
        let meshes = projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None);
        assert!(!meshes.is_empty(), "an enormously wide bay still builds");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "the panels carry their glass");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "{} is empty", m.material);
            assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
        }
    }

    /// The projection stands out of a wall that runs along -y too: the exterior face is the right
    /// side of start → end, which here is -x, so no panel, frame or sill band of the unit reaches
    /// past the wall's centre plane into the room.
    #[test]
    fn the_projection_stands_out_of_a_wall_that_runs_along_negative_y() {
        let w = Wall { id: ArchId(1), start: Vec2::new(0.0, 10.0), end: Vec2::ZERO, thickness: 0.3, height: 2.5, ..Default::default() };
        let o = Opening {
            id: ArchId(10),
            host: ArchId(1),
            offset: 5.0,
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            style: "bay".into(),
            kind: OpeningKind::Window,
            ..Default::default()
        };
        let meshes = projecting_meshes(&o, Some(&w), &spec(), 0.0, None);
        assert!(!meshes.is_empty(), "the bay builds on a wall running -y");
        for m in meshes.iter().filter(|m| m.material == "window-frame" || m.material == "window-glass" || m.material == "window-sill") {
            for p in m.positions.iter() {
                assert!((p[0] as f64) < 0.0, "{} stands inside the wall at {:?}", m.material, p);
            }
        }
    }

    /// An opening of a negative width has no span to project: its ends coincide, the plan chain is
    /// nothing, and the builder answers no meshes rather than a ring of one point.
    #[test]
    fn a_negative_width_projects_nothing() {
        for width in [-0.5f64, -1.0e-9] {
            let o = Opening { width, ..bay_window() };
            assert!(projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None).is_empty(), "the width {width} projects nothing");
        }
    }

    /// The projection's roof really is over its panels: every glass panel stands inside the roof
    /// plate's own plan outline, for a bay, a box and a bow alike, so the lean-to covers the whole
    /// unit and not a part of it.
    #[test]
    fn the_projection_roof_covers_the_plan_area_of_its_panels() {
        let cases = [
            ("bay", spec()),
            ("box", ProjectionSpec { depth: 0.5, side_angle: 90.0, ..spec() }),
            ("bow", ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 4 }),
        ];
        for (name, s) in cases {
            let meshes = projecting_meshes(&bay_window(), Some(&wall()), &s, 0.0, None);
            let roof = meshes.iter().find(|m| m.material == "window-roof").unwrap_or_else(|| panic!("the {name} has no roof"));
            let b = roof.bounds();
            let glass = meshes.iter().find(|m| m.material == "window-glass").expect("the panels carry their glass");
            // A glass band stands `PANEL_GLASS / 2` either side of its own plan line, so a millimetre
            // of slack is allowed round the roof's own outline.
            let eps = 0.02;
            for p in glass.positions.iter() {
                assert!(
                    (p[0] as f64) >= b.min[0] as f64 - eps && (p[0] as f64) <= b.max[0] as f64 + eps,
                    "{name}: a panel lies beside the roof in x: {p:?}"
                );
                assert!(
                    (p[1] as f64) >= b.min[1] as f64 - eps && (p[1] as f64) <= b.max[1] as f64 + eps,
                    "{name}: a panel lies beside the roof in y: {p:?}"
                );
            }
        }
    }

    /// A unit enormously wide still builds: the side panels' run along the wall is bounded by the
    /// unit's own half-width, every solid stays finite and closed, and the panels keep their glass.
    #[test]
    fn an_enormously_wide_projection_stays_finite_and_closed() {
        let o = Opening { width: 1.0e7, ..bay_window() };
        let meshes = projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None);
        assert!(!meshes.is_empty(), "an enormously wide bay still builds");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "the panels carry their glass");
        for m in &meshes {
            assert!(!m.positions.is_empty(), "{} is empty", m.material);
            assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
        }
    }

    /// The projection stands out of a wall that runs along -y too: the exterior face is the right
    /// side of start → end, which here is -x, so no panel, frame or sill band of the unit reaches
    /// past the wall's centre plane into the room.
    #[test]
    fn the_projection_stands_out_of_a_wall_that_runs_along_negative_y() {
        let w = Wall { id: ArchId(1), start: Vec2::new(0.0, 10.0), end: Vec2::ZERO, thickness: 0.3, height: 2.5, ..Default::default() };
        let o = Opening {
            id: ArchId(10),
            host: ArchId(1),
            offset: 5.0,
            width: 1.2,
            height: 1.5,
            sill: 0.9,
            style: "bay".into(),
            kind: OpeningKind::Window,
            ..Default::default()
        };
        let meshes = projecting_meshes(&o, Some(&w), &spec(), 0.0, None);
        assert!(!meshes.is_empty(), "the bay builds on a wall running -y");
        for m in meshes.iter().filter(|m| m.material == "window-frame" || m.material == "window-glass" || m.material == "window-sill") {
            for p in m.positions.iter() {
                assert!((p[0] as f64) < 0.0, "{} stands inside the wall at {:?}", m.material, p);
            }
        }
    }

    /// An opening of a negative width has no span to project: its ends coincide, the plan chain is
    /// nothing, and the builder answers no meshes rather than a ring of one point.
    #[test]
    fn a_negative_width_projects_nothing() {
        for width in [-0.5f64, -1.0e-9] {
            let o = Opening { width, ..bay_window() };
            assert!(projecting_meshes(&o, Some(&wall()), &spec(), 0.0, None).is_empty(), "the width {width} projects nothing");
        }
    }

    /// The projection follows the base of the span it is built in: every solid stands `base` higher,
    /// the seat board's top is the sill above it and the head board's top the head, so a window on a
    /// sunken floor keeps its boards under it. A head at or below the sill leaves nothing to build.
    #[test]
    fn the_projection_solids_follow_the_base_of_their_span() {
        let (o, w) = (bay_window(), wall());
        let up = 0.75;
        let meshes = projecting_meshes(&o, Some(&w), &spec(), up, None);
        assert!(!meshes.is_empty(), "the projection builds on a raised base");
        let span = |material: &str| {
            let m = meshes.iter().find(|m| m.material == material).unwrap_or_else(|| panic!("no {material} mesh"));
            let z = m.positions.iter().map(|p| p[2] as f64);
            (z.clone().fold(f64::MAX, f64::min), z.fold(f64::MIN, f64::max))
        };
        let seat = span("window-seat");
        assert!((seat.0 - (up + o.sill - SEAT_T)).abs() < 1e-4, "the seat board's bottom {}", seat.0);
        assert!((seat.1 - (up + o.sill)).abs() < 1e-4, "the seat board's top {}", seat.1);
        let head = span("window-headboard");
        assert!((head.1 - (up + o.sill + o.height)).abs() < 1e-4, "the head board's top {}", head.1);
        // The sill stands under the seat board at the same base.
        let sill = span("window-sill");
        assert!(sill.0 < seat.0 && sill.1 <= seat.0 + 1e-9, "the sill is under the seat board");
        // A unit with no head above its sill builds nothing at all.
        let flat = Opening { height: 0.0, ..bay_window() };
        assert!(projecting_meshes(&flat, Some(&w), &spec(), up, None).is_empty(), "no head above the sill");
    }

    /// A host wall with a non-finite thickness leaves the projection's ends nowhere to stand: the
    /// chain's points are then not finite, so `projecting_meshes` answers nothing rather than a mesh
    /// of non-finite vertices.
    #[test]
    fn a_host_wall_with_a_non_finite_thickness_builds_nothing() {
        let (o, w) = (bay_window(), wall());
        for thickness in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let hostile = Wall { thickness, ..w.clone() };
            assert!(projecting_meshes(&o, Some(&hostile), &spec(), 0.0, None).is_empty(), "a thickness of {thickness} builds nothing");
        }
        // A wall whose thickness is only huge still builds a finite unit, and a zero-thickness wall
        // puts its ends on its own centre plane.
        for thickness in [1e6f64, 0.0] {
            let meshes = projecting_meshes(&o, Some(&Wall { thickness, ..w.clone() }), &spec(), 0.0, None);
            assert!(!meshes.is_empty(), "a thickness of {thickness} still builds");
            for m in &meshes {
                assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
            }
        }
    }

    /// Every solid a projection builds is a closed prism under the opening's own id, for a bay, a
    /// box and a bow alike: the cache, the pick and the exports read their owner from that id, and
    /// nothing of the projection may carry another object's number or leave an open solid behind.
    #[test]
    fn every_projection_solid_is_closed_and_carries_the_openings_id() {
        let specs = [
            spec(),
            ProjectionSpec { depth: 0.5, side_angle: 90.0, ..ProjectionSpec::default() },
            ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 5, ..ProjectionSpec::default() },
        ];
        for spec in specs {
            let (o, w) = (bay_window(), wall());
            let meshes = projecting_meshes(&o, Some(&w), &spec, 0.0, None);
            assert!(!meshes.is_empty(), "the projection builds solids");
            for m in &meshes {
                assert!(!m.positions.is_empty(), "{} is empty", m.material);
                assert_eq!(m.object, o.id, "{} carries another object's id", m.material);
                assert!(crate::mesh_is_finite(m), "{} has a non-finite vertex", m.material);
                assert!(m.is_manifold(), "{} is not a closed solid", m.material);
            }
        }
    }

    #[test]
    fn projecting_meshes_refuse_a_zero_height_or_non_finite_base() {
        let (o, w) = (bay_window(), wall());
        let zero = Opening { height: 0.0, ..o.clone() };
        assert!(projecting_meshes(&zero, Some(&w), &spec(), 0.0, None).is_empty(), "a zero-height projection has no head above its sill");
        assert!(projecting_meshes(&o, Some(&w), &spec(), f64::NAN, None).is_empty(), "a non-finite base builds nothing");
        assert!(projecting_meshes(&o, Some(&w), &spec(), f64::INFINITY, None).is_empty(), "an infinite base builds nothing");
    }

    #[test]
    fn a_bow_projection_builds_closed_solids() {
        let bow = ProjectionSpec { depth: 0.5, side_angle: 0.0, panels: 5, ..ProjectionSpec::default() };
        let meshes = projecting_meshes(&bay_window(), Some(&wall()), &bow, 0.0, None);
        assert!(!meshes.is_empty(), "a bow projection builds solids");
        assert!(meshes.iter().any(|m| m.material == "window-glass"), "the bow glass is built");
        for m in meshes {
            assert!(!m.positions.is_empty(), "{} is empty", m.material);
            assert!(m.is_manifold(), "{} is not a closed solid", m.material);
        }
    }

    #[test]
    fn projection_ends_lie_on_the_exterior_face_for_a_diagonal_wall() {
        let w = Wall { id: ArchId(1), start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 10.0), thickness: 0.3, height: 2.5, ..Default::default() };
        let o = bay_window();
        let (a, b) = projection_ends(&o, &w);
        let dir = (w.end - w.start).normalized();
        let exterior = Vec2::new(dir.y, -dir.x) * (w.thickness / 2.0);
        let centre_on_face = w.start + dir * o.offset + exterior;
        let mid = (a + b) * 0.5;
        assert!((mid - centre_on_face).len() < 1e-9, "the projection ends are centred on the exterior face: {a:?} {b:?}");
        let along = (b - a).normalized();
        assert!((along.dot(dir).abs() - 1.0).abs() < 1e-9, "the projection ends run along the wall: {along:?}");
        for p in [a, b] {
            let off = (p - w.start - dir * o.offset).dot(Vec2::new(dir.y, -dir.x));
            assert!((off - w.thickness / 2.0).abs() < 1e-9, "a projection end is not on the exterior face: {p:?}");
        }
    }

    /// A projection whose side angle is no angle still builds: the plan geometry it reads draws the
    /// square form, so the panels, their glass, the boards and the roof are all closed finite solids
    /// under the opening's own id, and nothing reaches into the wall.
    #[test]
    fn a_projection_of_a_no_angle_builds_closed_solids() {
        for angle in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let spec = ProjectionSpec { depth: 0.5, side_angle: angle, ..ProjectionSpec::default() };
            let meshes = projecting_meshes(&bay_window(), Some(&wall()), &spec, 0.0, None);
            let materials: Vec<&str> = meshes.iter().map(|m| m.material.as_str()).collect();
            assert!(!meshes.is_empty(), "the angle {angle:?} builds nothing");
            for want in ["window-frame", "window-glass", "window-seat", "window-headboard", "window-sill", "window-roof"] {
                assert!(materials.contains(&want), "the angle {angle:?}: no {want} mesh, got {materials:?}");
            }
            for m in &meshes {
                assert!(crate::mesh_is_finite(m), "the angle {angle:?}: {} has a non-finite vertex", m.material);
                assert!(m.is_manifold(), "the angle {angle:?}: {} is not a closed solid", m.material);
                assert_eq!(m.object, bay_window().id, "the angle {angle:?}: {} carries another object's id", m.material);
                for p in m.positions.iter() {
                    assert!((p[1] as f64).abs() > 1e-6, "the angle {angle:?}: {} sits on the wall's centre plane", m.material);
                }
            }
        }
    }
}

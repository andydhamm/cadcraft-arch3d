//! Door hardware layout: handle, deadbolt, hinges and their bounding boxes.
//!
//! This module derives the 3D positions of a door's hardware (rose, grip, deadbolt, hinges)
//! from the opening and wall data. The geometry matches what `arch3d::openings` uses to build
//! the leaf, so the hardware sits on the leaf surface.

use cadcraft_doc::arch::hardware::{DoorFunction, DoorHandle};
use cadcraft_doc::arch::{DoorHardware as Hardware, DoorOperation, Hinge as HingeSide, OpeningKind};
use cadcraft_doc::{Opening, Wall};
use cadcraft_geom::{Vec2, Vec3};

/// A single piece of door hardware with its centre and half-extents.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HardwareBox {
    pub centre: Vec3,
    /// Half-extents: along the wall, across it, up.
    pub half: [f64; 3],
    /// Direction along the wall (unit).
    pub along: Vec2,
    pub kind: HardwarePart,
}

/// The kind of a single hardware piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwarePart {
    Rose,
    Grip,
    Deadbolt,
    Hinge,
    Plate,
}

/// The layout of all hardware on a door.
#[derive(Debug, Clone)]
pub struct DoorHardwareLayout {
    /// Centre of the rose on the face towards the wall's left. `None` when the item asks for no
    /// handle, because then there is no rose to name a point on.
    pub handle_at: Option<Vec3>,
    pub deadbolt_at: Option<Vec3>,
    /// At most [`MAX_HINGES`] points, spread over the leaf's hinge edge.
    pub hinges_at: Vec<Vec3>,
    pub boxes: Vec<HardwareBox>,
}

/// Check that an opening is a hinged door, single or a pair (the only kind that takes hardware).
pub fn fits(o: &Opening) -> Result<(), String> {
    let hinged = o.door_type().is_some_and(|d| matches!(d.operation, DoorOperation::Swing | DoorOperation::DualSwing));
    if o.kind == OpeningKind::Door && hinged { Ok(()) } else { Err("door hardware fits hinged doors".to_string()) }
}

/// Thickness of a hinged door leaf (matches `arch3d::openings`).
const LEAF_THICKNESS: f64 = 0.045;

/// The most hinge boxes one door layout reports. A door leaf takes two or three; the count is
/// asked for, and an absurd one is capped so hostile data cannot drive one mesh per hinge.
pub const MAX_HINGES: usize = 8;

/// A copy of `band_offset` in `arch3d::openings`: the centre offset `off` of a part of depth
/// `depth`, clamped so the part stays inside a wall of thickness `wall_t`.
fn band_offset(off: f64, depth: f64, wall_t: f64) -> f64 {
    if !wall_t.is_finite() || !depth.is_finite() {
        return off;
    }
    let min = -wall_t / 2.0 + depth / 2.0;
    let max = wall_t / 2.0 - depth / 2.0;
    if min > max { 0.0 } else { off.clamp(min, max) }
}

/// Compute the door hardware layout for a wall and opening.
///
/// Handle, deadbolt and turn boxes stand on the two faces of the leaf, outside it; the hinges sit
/// in the gap between the jamb and the leaf's hinge edge. `handle_at` and `deadbolt_at` are the
/// centres of the rose and deadbolt on the face towards the wall's left.
///
/// Returns None when the opening has no hardware or does not fit.
pub fn layout(wall: &Wall, o: &Opening, floor_z: f64) -> Option<DoorHardwareLayout> {
    let hw = o.hardware.as_ref()?;
    fits(o).ok()?;

    // All inputs must be finite.
    let w = o.width;
    let h = o.height;
    let sill = o.sill;
    if !w.is_finite() || !h.is_finite() || !sill.is_finite() || !floor_z.is_finite() || !o.offset.is_finite() {
        return None;
    }
    // A recess outside the finite range is refused too: `band_offset` would clamp it onto a wall
    // face and report hardware for a door no command could have placed.
    if !o.recess.is_finite() {
        return None;
    }
    // A zero-width opening has no place for hardware.
    if w <= 0.0 {
        return None;
    }

    // Centre of the leaf across the wall, where arch3d builds it.
    let leaf_c = band_offset(o.recess - wall.thickness / 2.0 + LEAF_THICKNESS / 2.0, LEAF_THICKNESS, wall.thickness);
    if !leaf_c.is_finite() || !o.frame_width.is_finite() {
        return None;
    }

    // Wall direction (unit), computed by hand so we only rely on field access and Vec2::new.
    let d = wall.end - wall.start;
    let len = (d.x * d.x + d.y * d.y).sqrt();
    if !len.is_finite() || len <= 0.0 {
        return None;
    }
    let dir = Vec2::new(d.x / len, d.y / len);
    // Across the wall (unit normal), used to place parts on the two faces of the leaf.
    let across = Vec2::new(-dir.y, dir.x);
    if !dir.is_finite() || !across.is_finite() {
        return None;
    }

    // Hinge side: left or right relative to the wall direction.
    let hinge_left = matches!(o.hinge, HingeSide::Left);

    // Handle position: 0.914 above the bottom, 0.06 from the latch edge.
    let bottom = floor_z + sill;
    let handle_z = bottom + 0.914;

    // Latch edge is opposite the hinges.
    let latch_sign: f64 = if hinge_left { 1.0 } else { -1.0 };
    let handle_x = latch_sign * (w / 2.0 - 0.06);

    // Opening centre in world 2D: wall.start + dir * offset.
    let centre_x = wall.start.x + dir.x * o.offset;
    let centre_y = wall.start.y + dir.y * o.offset;
    // Handle position in world 2D.
    let handle_pos_x = centre_x + dir.x * handle_x;
    let handle_pos_y = centre_y + dir.y * handle_x;

    // The centre of a box of half-depth `half_across` standing on a face of the leaf, outside it
    // (`side` is +1 on the face towards the wall's left, -1 on the other).
    let on_face = |side: f64, half_across: f64, z: f64| {
        let off = leaf_c + side * (LEAF_THICKNESS / 2.0 + half_across);
        Vec3::new(handle_pos_x + across.x * off, handle_pos_y + across.y * off, z)
    };
    const ROSE_HALF: [f64; 3] = [0.03, 0.006, 0.03];
    const DEADBOLT_HALF: [f64; 3] = [0.03, 0.006, 0.03];

    // A handle kind of `None` builds no rose, so there is no handle point to report.
    let handle_kind = hw.handle;
    let has_handle = !matches!(handle_kind, DoorHandle::None);
    let handle_at = has_handle.then(|| on_face(1.0, ROSE_HALF[1], handle_z));

    // Deadbolt position (when deadbolt or function Entry).
    let has_deadbolt = hw.deadbolt || matches!(hw.function, DoorFunction::Entry);
    let deadbolt_z = bottom + 1.067;
    let deadbolt_at = has_deadbolt.then(|| on_face(1.0, DEADBOLT_HALF[1], deadbolt_z));

    // Hinges: in the gap between the jamb's inner face (w/2 - fw/2) and the leaf's hinge edge
    // (w/2 - fw), across the middle of the leaf.
    let hinge_sign: f64 = if hinge_left { -1.0 } else { 1.0 };
    let hinge_x = hinge_sign * (w / 2.0 - 0.75 * o.frame_width);
    let hinge_pos_x = centre_x + dir.x * hinge_x + across.x * leaf_c;
    let hinge_pos_y = centre_y + dir.y * hinge_x + across.y * leaf_c;

    let n = (hw.hinges as usize).clamp(0, MAX_HINGES);
    let bottom_h = bottom + 0.25;
    let top_h = bottom + h - 0.18;
    let mut hinges_at: Vec<Vec3> = Vec::new();
    if n >= 2 && top_h > bottom_h {
        for k in 0..n {
            let t = k as f64 / (n - 1) as f64;
            let z = bottom_h + t * (top_h - bottom_h);
            hinges_at.push(Vec3::new(hinge_pos_x, hinge_pos_y, z));
        }
    }

    // Build the boxes; each face part stands outside its face of the leaf.
    let mut boxes: Vec<HardwareBox> = Vec::new();
    let sides = [1.0, -1.0];
    let face_box = |side: f64, half: [f64; 3], z: f64, kind: HardwarePart| HardwareBox { centre: on_face(side, half[1], z), half, along: dir, kind };

    // Rose: r 0.03, 0.006 across, on each face (for any handle kind).
    if has_handle {
        for side in sides {
            boxes.push(face_box(side, ROSE_HALF, handle_z, HardwarePart::Rose));
        }
    }

    // Grip: knob = a 0.05 cube on each face; lever = a bar 0.11 along x 0.02 x 0.02 on each
    // face; handleset = a plate on the outside face plus a lever on the inside face.
    if has_handle {
        match handle_kind {
            DoorHandle::Knob => {
                for side in sides {
                    boxes.push(face_box(side, [0.025, 0.025, 0.025], handle_z, HardwarePart::Grip));
                }
            }
            DoorHandle::Lever => {
                for side in sides {
                    boxes.push(face_box(side, [0.055, 0.01, 0.01], handle_z, HardwarePart::Grip));
                }
            }
            DoorHandle::Handleset => {
                // Plate on the outside face (the + face), lever inside (the - face).
                boxes.push(face_box(1.0, [0.035, 0.01, 0.15], handle_z, HardwarePart::Plate));
                boxes.push(face_box(-1.0, [0.055, 0.01, 0.01], handle_z, HardwarePart::Grip));
            }
            _ => {}
        }
    }

    // Deadbolt: 0.06 square, 0.012 across, on each face.
    if has_deadbolt {
        for side in sides {
            boxes.push(face_box(side, DEADBOLT_HALF, deadbolt_z, HardwarePart::Deadbolt));
        }
    }

    // Function Privacy adds a small turn button on the inside rose.
    if matches!(hw.function, DoorFunction::Privacy) && has_handle {
        boxes.push(face_box(1.0, [0.012, 0.006, 0.012], handle_z, HardwarePart::Grip));
    }

    // Hinges: 0.09 tall, 0.024 along, 0.008 across.
    for c in &hinges_at {
        boxes.push(HardwareBox { centre: *c, half: [0.012, 0.004, 0.045], along: dir, kind: HardwarePart::Hinge });
    }

    Some(DoorHardwareLayout { handle_at, deadbolt_at, hinges_at, boxes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::Opening;

    fn wall() -> Wall {
        Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() }
    }

    fn opening(hinge_side: &str) -> Opening {
        let hinge = if hinge_side == "left" { HingeSide::Left } else { HingeSide::Right };
        Opening { width: 0.9, height: 2.1, sill: 0.0, offset: 5.0, hinge, style: "hinged".to_string(), ..Opening::default() }
    }

    fn hw() -> Hardware {
        Hardware { handle: DoorHandle::Knob, deadbolt: true, hinges: 3, function: DoorFunction::Entry, ..Hardware::default() }
    }

    #[test]
    fn zero_width_opening_returns_none() {
        let w = wall();
        let mut o = opening("left");
        o.width = 0.0;
        o.hardware = Some(hw());
        assert!(layout(&w, &o, 0.0).is_none());
    }

    #[test]
    fn no_hardware_returns_none() {
        let w = wall();
        let o = opening("left");
        assert!(layout(&w, &o, 0.0).is_none());
    }

    #[test]
    fn window_does_not_fit() {
        let mut o = opening("left");
        o.kind = OpeningKind::Window;
        assert_eq!(fits(&o), Err("door hardware fits hinged doors".to_string()));
    }

    #[test]
    fn lever_handle_produces_bar_boxes() {
        let w = wall();
        let mut o = opening("left");
        let mut h = hw();
        h.handle = DoorHandle::Lever;
        h.deadbolt = false;
        o.hardware = Some(h);
        let layout = layout(&w, &o, 0.0).unwrap();
        let grips: Vec<_> = layout.boxes.iter().filter(|b| b.kind == HardwarePart::Grip).collect();
        assert_eq!(grips.len(), 2);
        for g in &grips {
            assert!((g.half[0] - 0.055).abs() < 1e-9, "lever half along: {}", g.half[0]);
            assert!((g.half[1] - 0.01).abs() < 1e-9, "lever half across: {}", g.half[1]);
            assert!((g.half[2] - 0.01).abs() < 1e-9, "lever half up: {}", g.half[2]);
        }
    }

    #[test]
    fn handleset_produces_plate_and_lever() {
        let w = wall();
        let mut o = opening("left");
        let mut h = hw();
        h.handle = DoorHandle::Handleset;
        h.deadbolt = false;
        o.hardware = Some(h);
        let layout = layout(&w, &o, 0.0).unwrap();
        let plates: Vec<_> = layout.boxes.iter().filter(|b| b.kind == HardwarePart::Plate).collect();
        let grips: Vec<_> = layout.boxes.iter().filter(|b| b.kind == HardwarePart::Grip).collect();
        assert_eq!(plates.len(), 1);
        assert_eq!(grips.len(), 1);
        assert!((plates[0].half[0] - 0.035).abs() < 1e-9, "plate half along: {}", plates[0].half[0]);
        assert!((plates[0].half[2] - 0.15).abs() < 1e-9, "plate half up: {}", plates[0].half[2]);
    }

    #[test]
    fn privacy_function_adds_turn_button() {
        let w = wall();
        let mut o = opening("left");
        let mut h = hw();
        h.function = DoorFunction::Privacy;
        h.deadbolt = false;
        o.hardware = Some(h);
        let layout = layout(&w, &o, 0.0).unwrap();
        let grips: Vec<_> = layout.boxes.iter().filter(|b| b.kind == HardwarePart::Grip).collect();
        assert_eq!(grips.len(), 3, "two knob grips plus one turn button");
        let button = grips.iter().find(|g| (g.half[0] - 0.012).abs() < 1e-9).unwrap();
        assert!((button.half[2] - 0.012).abs() < 1e-9, "button half up: {}", button.half[2]);
    }

    #[test]
    fn non_finite_width_returns_none() {
        let w = wall();
        let mut o = opening("left");
        o.width = f64::NAN;
        o.hardware = Some(hw());
        assert!(layout(&w, &o, 0.0).is_none());
    }

    #[test]
    fn negative_sill_works() {
        let w = wall();
        let mut o = opening("left");
        o.sill = -0.5;
        o.hardware = Some(hw());
        let layout = layout(&w, &o, 0.0).unwrap();
        let handle = layout.handle_at.unwrap();
        assert!((handle.z - (-0.5 + 0.914)).abs() < 1e-9, "handle z with negative sill: {}", handle.z);
    }

    #[test]
    fn handle_is_0_914_up_and_0_06_from_the_latch_edge() {
        let w = wall();
        let mut o = opening("left");
        o.hardware = Some(hw());
        let layout = layout(&w, &o, 0.0).unwrap();
        let handle = layout.handle_at.unwrap();
        assert!((handle.z - 0.914).abs() < 1e-9, "handle z: {}", handle.z);
        // Hinges on left, latch on right: handle at x = offset + (w/2 - 0.06)
        assert!((handle.x - (5.0 + 0.39)).abs() < 1e-9, "handle x: {}", handle.x);
    }

    #[test]
    fn deadbolt_is_at_1_067() {
        let w = wall();
        let mut o = opening("left");
        o.hardware = Some(hw());
        let layout = layout(&w, &o, 0.0).unwrap();
        let db = layout.deadbolt_at.unwrap();
        assert!((db.z - 1.067).abs() < 1e-9, "deadbolt z: {}", db.z);
    }

    #[test]
    fn hinges_spread_between_0_25_and_top_minus_0_18() {
        let w = wall();
        let mut o = opening("left");
        o.hardware = Some(hw());
        let layout = layout(&w, &o, 0.0).unwrap();
        let top = 2.1 - 0.18; // 1.92
        assert_eq!(layout.hinges_at.len(), 3);
        assert!((layout.hinges_at[0].z - 0.25).abs() < 1e-9);
        assert!((layout.hinges_at[2].z - top).abs() < 1e-9);
        for z in &layout.hinges_at {
            assert!(z.z >= 0.25 - 1e-9 && z.z <= top + 1e-9);
        }
    }

    #[test]
    fn hinge_side_flips_handle_and_hinges() {
        let w = wall();
        let mut o_left = opening("left");
        o_left.hardware = Some(hw());
        let mut o_right = opening("right");
        o_right.hardware = Some(hw());
        let l_left = layout(&w, &o_left, 0.0).unwrap();
        let l_right = layout(&w, &o_right, 0.0).unwrap();
        assert!((l_left.handle_at.unwrap().x - l_right.handle_at.unwrap().x).abs() > 1e-9);
        assert!((l_left.hinges_at[0].x - l_right.hinges_at[0].x).abs() > 1e-9);
    }

    #[test]
    fn hardware_boxes_stay_off_the_leaf() {
        let w = wall();
        for (side, recess, handle) in [("left", 0.0, DoorHandle::Lever), ("right", 0.05, DoorHandle::Knob), ("left", -0.05, DoorHandle::Handleset)] {
            let mut o = opening(side);
            o.frame_width = 0.06;
            o.recess = recess;
            o.hardware = Some(Hardware { handle, function: DoorFunction::Privacy, deadbolt: true, hinges: 3, ..Hardware::default() });
            let layout = layout(&w, &o, 0.0).unwrap();
            // The leaf as arch3d builds it: across the band c +/- 0.0225, along +/-(w/2 - fw).
            let c = (recess - 0.1_f64 + 0.0225).clamp(-0.0775, 0.0775);
            let edge = o.width / 2.0 - o.frame_width;
            for b in &layout.boxes {
                // The wall runs along x, so across is y.
                let across = (b.centre.y - c).abs() < b.half[1] + 0.0225 - 1e-9;
                let along = (b.centre.x - o.offset).abs() < b.half[0] + edge - 1e-9;
                // A hinge is inside the leaf's band across, so it must clear it along.
                assert!(!(across && along), "{side} {recess}: {b:?} enters the leaf");
            }
            assert_eq!(layout.hinges_at.len(), 3);
            for hinge in &layout.hinges_at {
                let from_centre = (hinge.x - o.offset).abs();
                assert!(from_centre > edge && from_centre < o.width / 2.0 - o.frame_width / 2.0, "hinge at {from_centre}");
            }
        }
    }

    /// A door whose recess, wall thickness or offset carries a non-finite number takes no hardware
    /// at all: a NaN centre would otherwise leak into every point, which `arch3d` then drops one
    /// box at a time and the built mesh count stops agreeing with `boxes.len()`.
    #[test]
    fn non_finite_geometry_returns_none() {
        let w = wall();
        let mut o = opening("left");
        o.hardware = Some(hw());
        for offset in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut bad = o.clone();
            bad.offset = offset;
            assert!(layout(&w, &bad, 0.0).is_none(), "offset {offset}");
        }
        for recess in [f64::NAN, f64::INFINITY] {
            let mut bad = o.clone();
            bad.recess = recess;
            assert!(layout(&w, &bad, 0.0).is_none(), "recess {recess}");
        }
        let thin = Wall { thickness: f64::NAN, ..wall() };
        assert!(layout(&thin, &o, 0.0).is_none(), "wall of unknown thickness");
    }

    /// A wall thinner than the leaf cannot hold it in a band, so `band_offset` puts the leaf on the
    /// wall's centre line; the hardware stands off the leaf there too.
    #[test]
    fn hardware_boxes_stay_off_the_leaf_in_a_thin_wall() {
        let w = Wall { thickness: 0.03, ..wall() };
        let mut o = opening("left");
        o.frame_width = 0.06;
        o.hardware = Some(Hardware { handle: DoorHandle::Lever, function: DoorFunction::Passage, deadbolt: true, hinges: 2, ..Hardware::default() });
        let layout = layout(&w, &o, 0.0).expect("a lever door on a 0.03 wall still takes hardware");
        // The leaf is clamped onto the centre line: across +/- LEAF_THICKNESS / 2 at c = 0.
        let c = band_offset(o.recess - w.thickness / 2.0 + LEAF_THICKNESS / 2.0, LEAF_THICKNESS, w.thickness);
        let edge = o.width / 2.0 - o.frame_width;
        for b in &layout.boxes {
            let across = (b.centre.y - c).abs() < b.half[1] + LEAF_THICKNESS / 2.0 - 1e-9;
            let along = (b.centre.x - o.offset).abs() < b.half[0] + edge - 1e-9;
            assert!(!(across && along), "{b:?} enters the leaf");
        }
        for hinge in &layout.hinges_at {
            let from_centre = (hinge.x - o.offset).abs();
            assert!(from_centre > edge, "hinge at {from_centre} is on the leaf");
        }
        assert_eq!(layout.hinges_at.len(), 2);
    }

    /// The plan limit: on a 0.9 m leaf the handle sits 0.78 to 0.90 m from the hinge line.
    #[test]
    fn handle_to_hinge_span_is_within_the_plan_limits() {
        let w = wall();
        let mut o = opening("left");
        o.frame_width = 0.06;
        o.hardware = Some(hw());
        let layout = layout(&w, &o, 0.0).expect("layout");
        let handle = layout.handle_at.expect("a knob door has a handle");
        let hinge_line = o.offset - (o.width / 2.0 - 0.75 * o.frame_width);
        let span = (handle.x - hinge_line).abs();
        assert!((0.78..0.90).contains(&span), "handle to hinge {span}");
        // The deadbolt stands over the handle, in the same column.
        let db = layout.deadbolt_at.expect("an entry door has a deadbolt");
        assert!((db.x - handle.x).abs() < 1e-9 && (db.z - handle.z - 0.153).abs() < 1e-9);
    }

    /// A handle kind of `None` builds no rose and no deadbolt-less box on the faces, so the layout
    /// reports no handle point rather than a point no box covers.
    #[test]
    fn a_none_handle_builds_no_rose_and_no_handle_point() {
        let w = wall();
        let mut o = opening("left");
        let mut h = hw();
        h.handle = DoorHandle::None;
        // A deadbolt is asked for by its own flag or by the Entry function (decision 150), so a
        // door with neither asks for no deadbolt and reports no deadbolt point.
        h.deadbolt = false;
        h.function = DoorFunction::Passage;
        o.hardware = Some(h);
        let layout = layout(&w, &o, 0.0).expect("layout");
        assert!(layout.handle_at.is_none(), "no rose means no handle point");
        assert!(layout.deadbolt_at.is_none());
        assert!(!layout.boxes.iter().any(|b| b.kind == HardwarePart::Rose || b.kind == HardwarePart::Grip));
        assert_eq!(layout.boxes.iter().filter(|b| b.kind == HardwarePart::Hinge).count(), 3);
    }

    /// An absurd hinge count is capped, so hostile data cannot build one mesh per hinge.
    #[test]
    fn an_absurd_hinge_count_is_capped() {
        let w = wall();
        let mut o = opening("left");
        let mut h = hw();
        h.hinges = 100;
        o.hardware = Some(h);
        let layout = layout(&w, &o, 0.0).expect("layout");
        assert_eq!(layout.hinges_at.len(), MAX_HINGES);
        assert_eq!(layout.boxes.iter().filter(|b| b.kind == HardwarePart::Hinge).count(), MAX_HINGES);
        // The spread is unchanged: the first and last sit on the two limits.
        assert!((layout.hinges_at[0].z - 0.25).abs() < 1e-9);
        assert!((layout.hinges_at[MAX_HINGES - 1].z - (o.height - 0.18)).abs() < 1e-9);
    }

    /// A door too short for its hinge spread, and a door asking for one hinge, get no hinges.
    #[test]
    fn a_short_door_and_a_single_hinge_get_no_hinges() {
        let w = wall();
        let mut short = opening("left");
        short.height = 0.3;
        short.hardware = Some(hw());
        let short_layout = layout(&w, &short, 0.0).expect("layout");
        assert!(short_layout.hinges_at.is_empty(), "0.25 .. 0.12 is no span");
        assert_eq!(short_layout.boxes.iter().filter(|b| b.kind == HardwarePart::Hinge).count(), 0);

        let mut one = opening("left");
        let mut h = hw();
        h.hinges = 1;
        one.hardware = Some(h);
        let single = layout(&w, &one, 0.0).expect("layout");
        assert!(single.hinges_at.is_empty(), "one hinge is not a spread");
        assert!(single.handle_at.is_some(), "the rose stands whatever the hinges");
    }

    /// Every box the layout reports is finite, whatever recess and frame width the door carries.
    #[test]
    fn every_box_is_finite_for_a_range_of_doors() {
        let w = wall();
        for (recess, fw, handle) in [(0.0, 0.0, DoorHandle::Knob), (0.05, 0.06, DoorHandle::Lever), (-0.05, 0.12, DoorHandle::Handleset)] {
            let mut o = opening("left");
            o.recess = recess;
            o.frame_width = fw;
            o.hardware = Some(Hardware { handle, function: DoorFunction::Privacy, deadbolt: true, hinges: 3, ..Hardware::default() });
            let layout = layout(&w, &o, 0.0).expect("layout");
            assert!(!layout.boxes.is_empty());
            for b in &layout.boxes {
                assert!(b.centre.is_finite(), "{b:?}");
                assert!(b.half.iter().all(|h| h.is_finite() && *h > 0.0), "{b:?}");
                assert!(b.along.is_finite());
            }
        }
    }

    /// A recess that is not finite is refused with the rest of the hostile inputs, while a huge
    /// finite one is clamped into the wall band and still lays out.
    #[test]
    fn a_recess_outside_the_finite_range_takes_no_hardware() {
        let w = wall();
        let mut o = opening("left");
        o.hardware = Some(hw());
        for recess in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut bad = o.clone();
            bad.recess = recess;
            assert!(layout(&w, &bad, 0.0).is_none(), "recess {recess}");
        }
        let huge = o.clone();
        let layout = layout(&w, &huge, 0.0).expect("a finite recess still lays out");
        for b in &layout.boxes {
            assert!(b.centre.is_finite() && b.half.iter().all(|h| h.is_finite()), "{b:?}");
        }
    }

    /// A wall of zero thickness cannot hold its leaf in a band, so the band rule puts the leaf on
    /// the centre line and every box stands off it there.
    #[test]
    fn a_zero_thickness_wall_puts_the_hardware_on_the_centre_line() {
        let w = Wall { thickness: 0.0, ..wall() };
        let mut o = opening("left");
        o.frame_width = 0.06;
        o.hardware = Some(Hardware { handle: DoorHandle::Knob, function: DoorFunction::Passage, deadbolt: true, hinges: 2, ..Hardware::default() });
        let layout = layout(&w, &o, 0.0).expect("a zero-thickness wall still lays out");
        for b in &layout.boxes {
            assert!(b.centre.is_finite(), "{b:?}");
            assert!(b.half.iter().all(|h| h.is_finite() && *h > 0.0), "{b:?}");
            let across = b.centre.y.abs() < b.half[1] + LEAF_THICKNESS / 2.0 - 1e-9;
            let along = (b.centre.x - o.offset).abs() < b.half[0] + (o.width / 2.0 - o.frame_width) - 1e-9;
            assert!(!(across && along), "{b:?} enters the leaf");
        }
    }

    /// A host wall whose ends coincide, or whose end carries a non-finite number, is degenerate:
    /// there is no direction along the wall and so no place for hardware.
    #[test]
    fn a_degenerate_host_wall_takes_no_hardware() {
        let mut o = opening("left");
        o.hardware = Some(hw());
        let coincident = Wall { end: Vec2::new(0.0, 0.0), ..wall() };
        assert!(layout(&coincident, &o, 0.0).is_none(), "a zero-length wall has no direction");
        for end in [f64::NAN, f64::INFINITY, -f64::INFINITY] {
            let bad = Wall { end: Vec2::new(end, 0.0), ..wall() };
            assert!(layout(&bad, &o, 0.0).is_none(), "end x {end}");
            let bad_start = Wall { start: Vec2::new(0.0, end), ..wall() };
            assert!(layout(&bad_start, &o, 0.0).is_none(), "start y {end}");
        }
    }

    /// The deadbolt follows its own flag or the Entry function: a Passage door asks for no
    /// deadbolt and reports no point, an Entry door always does.
    #[test]
    fn the_deadbolt_follows_its_own_flag_and_the_entry_function() {
        let w = wall();
        let mut o = opening("left");
        let mut h = hw();
        h.handle = DoorHandle::Knob;
        h.deadbolt = false;
        h.function = DoorFunction::Passage;
        o.hardware = Some(h.clone());
        let passage = layout(&w, &o, 0.0).expect("layout");
        assert!(passage.deadbolt_at.is_none(), "a passage door asks for no deadbolt");
        assert!(!passage.boxes.iter().any(|b| b.kind == HardwarePart::Deadbolt));

        o.hardware = Some(h.clone());
        h.function = DoorFunction::Entry;
        o.hardware = Some(h);
        let entry = layout(&w, &o, 0.0).expect("layout");
        let db = entry.deadbolt_at.expect("an entry door has a deadbolt");
        assert!((db.z - 1.067).abs() < 1e-9, "deadbolt z: {}", db.z);
        assert!(entry.boxes.iter().any(|b| b.kind == HardwarePart::Deadbolt));
    }

    #[test]
    fn sliding_door_does_not_fit() {
        let mut o = opening("left");
        o.style = "sliding".to_string();
        assert_eq!(fits(&o), Err("door hardware fits hinged doors".to_string()));
    }

    #[test]
    fn a_hinged_pair_takes_hardware() {
        let mut o = opening("left");
        o.style = "hinged double".to_string();
        o.hardware = Some(hw());
        assert_eq!(o.door_type().map(|d| d.leaves), Some(2));
        assert_eq!(fits(&o), Ok(()));
        assert!(layout(&wall(), &o, 0.0).is_some());
        // The operation decides, not the text: a label that says "hinged" on a sliding door fits nothing.
        let mut sliding = opening("left");
        sliding.door_type = Some(cadcraft_doc::arch::DoorType { operation: DoorOperation::Sliding, ..Default::default() });
        assert!(fits(&sliding).is_err());
    }

    #[test]
    fn points_are_inside_their_boxes() {
        let w = wall();
        let mut o = opening("left");
        o.hardware = Some(hw());
        let layout = layout(&w, &o, 0.0).unwrap();
        // handle_at is inside the first rose box
        let handle = layout.handle_at.unwrap();
        let rose_box = layout.boxes.iter().find(|b| b.kind == HardwarePart::Rose).unwrap();
        assert!(
            (handle.x - rose_box.centre.x).abs() <= rose_box.half[0] + 1e-9
                && (handle.y - rose_box.centre.y).abs() <= rose_box.half[1] + 1e-9
                && (handle.z - rose_box.centre.z).abs() <= rose_box.half[2] + 1e-9
        );
        // deadbolt_at is inside the deadbolt box
        let db = layout.deadbolt_at.unwrap();
        let db_box = layout.boxes.iter().find(|b| b.kind == HardwarePart::Deadbolt).unwrap();
        assert!(
            (db.x - db_box.centre.x).abs() <= db_box.half[0] + 1e-9
                && (db.y - db_box.centre.y).abs() <= db_box.half[1] + 1e-9
                && (db.z - db_box.centre.z).abs() <= db_box.half[2] + 1e-9
        );
        // each hinge centre is inside its hinge box
        let hinge_boxes: Vec<_> = layout.boxes.iter().filter(|b| b.kind == HardwarePart::Hinge).collect();
        assert_eq!(hinge_boxes.len(), layout.hinges_at.len());
        for (i, (c, hinge_box)) in layout.hinges_at.iter().zip(hinge_boxes).enumerate() {
            assert!(
                (c.x - hinge_box.centre.x).abs() <= hinge_box.half[0] + 1e-9
                    && (c.y - hinge_box.centre.y).abs() <= hinge_box.half[1] + 1e-9
                    && (c.z - hinge_box.centre.z).abs() <= hinge_box.half[2] + 1e-9,
                "hinge {} not in box",
                i
            );
        }
    }

    /// The plan limit — the handle 0.78 to 0.90 m from the hinge line on a 0.9 m leaf — holds for
    /// every frame width a door may carry and on both hinge sides, since the span is
    /// `w - 0.06 - 0.75 * frame_width`. The deadbolt stands in the same column on both sides.
    #[test]
    fn handle_to_hinge_span_stays_in_the_plan_limits_across_frame_widths() {
        let w = wall();
        for frame_width in [0.0, 0.02, 0.04, 0.06] {
            for hinge_side in ["left", "right"] {
                let mut o = opening(hinge_side);
                o.frame_width = frame_width;
                o.hardware = Some(hw());
                let layout = layout(&w, &o, 0.0).expect("layout");
                let handle = layout.handle_at.expect("a knob door has a handle");
                let from_hinge_line = o.width / 2.0 - 0.75 * frame_width;
                let hinge_line = if hinge_side == "left" { o.offset - from_hinge_line } else { o.offset + from_hinge_line };
                let span = (handle.x - hinge_line).abs();
                assert!((0.78..0.90).contains(&span), "frame width {frame_width}, {hinge_side}: span {span}");
                let db = layout.deadbolt_at.expect("an entry door has a deadbolt");
                assert!((db.x - handle.x).abs() < 1e-9 && (db.z - handle.z - 0.153).abs() < 1e-9, "frame width {frame_width}, {hinge_side}");
            }
        }
    }

    /// Huge and tiny numbers keep the invariant: whatever the wall's thickness, the leaf's recess
    /// and the size of the opening, every box is finite with positive half-extents, the handle and
    /// deadbolt keep their heights above the level floor, and no box enters the leaf.
    #[test]
    fn boxes_stay_off_the_leaf_for_huge_and_tiny_numbers() {
        // (wall thickness, opening width, frame width, recess, floor elevation)
        let cases = [(0.2, 1.0e6, 0.06, 0.0, 0.0), (0.2, 0.9, 0.06, 0.0, 1.0e9), (1.0e-6, 0.9, 0.06, 0.0, 0.0), (10.0, 0.9, 0.06, 0.0, -1.0e6)];
        for (thickness, width, frame_width, recess, floor_z) in cases {
            let w = Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(40.0, 0.0), thickness, ..Wall::default() };
            let mut o = opening("left");
            o.width = width;
            o.frame_width = frame_width;
            o.recess = recess;
            o.hardware =
                Some(Hardware { handle: DoorHandle::Lever, function: DoorFunction::Privacy, deadbolt: true, hinges: 3, ..Hardware::default() });
            let layout = layout(&w, &o, floor_z).expect("a large door still takes hardware");
            let handle = layout.handle_at.expect("a lever door has a handle");
            let db = layout.deadbolt_at.expect("a deadbolt is asked for");
            assert!((handle.z - (floor_z + 0.914)).abs() < 1e-6, "thickness {thickness}, width {width}: handle z {}", handle.z);
            assert!((db.z - (floor_z + 1.067)).abs() < 1e-6, "thickness {thickness}, width {width}: deadbolt z {}", db.z);

            let c = band_offset(recess - thickness / 2.0 + LEAF_THICKNESS / 2.0, LEAF_THICKNESS, thickness);
            let edge = width / 2.0 - frame_width;
            let jamb_inner = width / 2.0 - frame_width / 2.0;
            for b in &layout.boxes {
                assert!(b.centre.is_finite(), "{b:?}");
                assert!(b.half.iter().all(|h| h.is_finite() && *h > 0.0), "{b:?}");
                assert!(b.along.is_finite() && (b.along.len() - 1.0).abs() < 1e-9, "{b:?}");
                let across = (b.centre.y - c).abs() < b.half[1] + LEAF_THICKNESS / 2.0 - 1e-9;
                let along = (b.centre.x - o.offset).abs() < b.half[0] + edge - 1e-9;
                assert!(!(across && along), "thickness {thickness}, width {width}, recess {recess}: {b:?} enters the leaf");
            }
            for hinge in &layout.hinges_at {
                let from_centre = (hinge.x - o.offset).abs();
                assert!(from_centre > edge && from_centre < jamb_inner, "thickness {thickness}, width {width}: hinge at {from_centre}");
                assert!(hinge.z.is_finite() && (hinge.z - floor_z).abs() > 0.1, "thickness {thickness}, width {width}: hinge at {}", hinge.z);
            }
        }
    }

    /// The layout is a pure function of its inputs: the same wall, opening and elevation give the
    /// same boxes and points, whatever else the drawing holds.
    #[test]
    fn layout_is_a_pure_function_of_its_inputs() {
        let w = wall();
        let mut o = opening("right");
        o.frame_width = 0.06;
        o.hardware =
            Some(Hardware { handle: DoorHandle::Handleset, function: DoorFunction::Entry, deadbolt: true, hinges: 3, ..Hardware::default() });
        let first = layout(&w, &o, 1.5).expect("layout");
        let second = layout(&w, &o, 1.5).expect("layout");
        assert_eq!(first.handle_at, second.handle_at);
        assert_eq!(first.deadbolt_at, second.deadbolt_at);
        assert_eq!(first.hinges_at, second.hinges_at);
        assert_eq!(first.boxes.len(), second.boxes.len());
        for (a, b) in first.boxes.iter().zip(&second.boxes) {
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.centre, b.centre);
            assert_eq!(a.half, b.half);
            assert_eq!(a.along, b.along);
        }
        // A different elevation moves every point by the same amount and nothing else.
        let up = layout(&w, &o, 2.5).expect("layout");
        assert_eq!(up.boxes.len(), first.boxes.len());
        for (a, b) in first.boxes.iter().zip(&up.boxes) {
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.centre.x, b.centre.x);
            assert_eq!(a.centre.y, b.centre.y);
            assert!((b.centre.z - a.centre.z - 1.0).abs() < 1e-9, "z moved by {}", b.centre.z - a.centre.z);
        }
    }
}

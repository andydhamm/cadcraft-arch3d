//! Door hardware layout: handle, deadbolt, hinges and their bounding boxes.
//!
//! This module derives the 3D positions of a door's hardware (rose, grip, deadbolt, hinges)
//! from the opening and wall data. The geometry matches what `arch3d::openings` uses to build
//! the leaf, so the hardware sits on the leaf surface.

use crate::{Opening, Wall};
use cadcraft_doc::OpeningKind;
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
    pub handle_at: Option<Vec3>,
    pub deadbolt_at: Option<Vec3>,
    pub hinges_at: Vec<Vec3>,
    pub boxes: Vec<HardwareBox>,
}

/// Check that an opening is a hinged door (the only kind that takes hardware).
pub fn fits(o: &Opening) -> Result<(), String> {
    if o.kind == OpeningKind::Door && o.style == "hinged" { Ok(()) } else { Err("door hardware fits hinged doors".to_string()) }
}

/// Compute the door hardware layout for a wall and opening.
///
/// Returns None when the opening has no hardware or does not fit.
pub fn layout(wall: &Wall, o: &Opening, floor_z: f64) -> Option<DoorHardwareLayout> {
    let hw = o.hardware.as_ref()?;
    fits(o).ok()?;

    // All inputs must be finite.
    let w = o.width;
    let h = o.height;
    let sill = o.sill;
    if !w.is_finite() || !h.is_finite() || !sill.is_finite() || !floor_z.is_finite() {
        return None;
    }
    // A zero-width opening has no place for hardware.
    if w <= 0.0 {
        return None;
    }

    // Leaf thickness (matches arch3d::openings).
    const LEAF_THICKNESS: f64 = 0.05;

    // Wall direction (unit).
    let dir = (wall.end - wall.start).normalize();
    if !dir.is_finite() {
        return None;
    }

    // Hinge side: "left" or "right" relative to the wall direction.
    let hinge_left = o.hinge_side == "left";

    // Handle position: 0.914 above the bottom, 0.06 from the latch edge.
    let bottom = floor_z + sill;
    let handle_z = bottom + 0.914;

    // Latch edge is opposite the hinges.
    let latch_sign: f64 = if hinge_left { 1.0 } else { -1.0 };
    let handle_x = latch_sign * (w / 2.0 - 0.06);

    // Leaf centre (in 2D, along the wall).
    let leaf_x = o.offset;
    let handle_2d = Vec2::new(leaf_x + handle_x, wall.end.y - wall.start.y * 0.0); // placeholder, replaced below

    // Actually compute handle position in world 2D:
    // The opening centre is at offset along the wall from wall.start.
    // We need the world 2D position. Use wall.start + dir * offset.
    let centre_2d = wall.start + dir * o.offset;
    let handle_pos_2d = centre_2d + dir * handle_x;

    let handle_at = Vec3::new(handle_pos_2d.x, handle_pos_2d.y, handle_z);

    // Deadbolt position (when deadbolt or function Entry).
    let has_deadbolt = hw.deadbolt || hw.function == "entry";
    let deadbolt_z = bottom + 1.067;
    let deadbolt_at = if has_deadbolt { Some(Vec3::new(handle_pos_2d.x, handle_pos_2d.y, deadbolt_z)) } else { None };

    // Hinges: on the hinge edge, centred on the leaf's hinge-side face.
    let hinge_sign: f64 = if hinge_left { -1.0 } else { 1.0 };
    let hinge_x = hinge_sign * (w / 2.0 - 0.012);
    let hinge_pos_2d = centre_2d + dir * hinge_x;

    let n = hw.hinges as usize;
    let bottom_h = bottom + 0.25;
    let top_h = bottom + h - 0.18;
    let mut hinges_at: Vec<Vec3> = Vec::new();
    if n >= 2 && top_h > bottom_h {
        for k in 0..n {
            let t = k as f64 / (n - 1) as f64;
            let z = bottom_h + t * (top_h - bottom_h);
            hinges_at.push(Vec3::new(hinge_pos_2d.x, hinge_pos_2d.y, z));
        }
    }

    // Build the boxes.
    let mut boxes: Vec<HardwareBox> = Vec::new();

    let handle_kind = hw.handle;

    // Rose: r 0.03, 0.006 across, on each face.
    if handle_kind == "rose" || handle_kind == "grip" || handle_kind == "handleset" {
        let half_rose = [0.03, 0.006, 0.03];
        for face in [-LEAF_THICKNESS / 2.0, LEAF_THICKNESS / 2.0] {
            boxes.push(HardwareBox {
                centre: Vec3::new(handle_pos_2d.x, handle_pos_2d.y, handle_z + face),
                half: half_rose,
                along: dir,
                kind: HardwarePart::Rose,
            });
        }
    }

    // Grip: knob (0.05 cube) or lever (0.11 x 0.02 x 0.02).
    if handle_kind == "grip" || handle_kind == "rose" || handle_kind == "handleset" {
        let (half_grip, grip_off) = match handle_kind {
            "grip" => ([0.025, 0.025, 0.025], 0.05),
            "handleset" => ([0.055, 0.01, 0.01], 0.04),
            _ => ([0.025, 0.025, 0.025], 0.05),
        };
        for face in [-LEAF_THICKNESS / 2.0, LEAF_THICKNESS / 2.0] {
            boxes.push(HardwareBox {
                centre: Vec3::new(handle_pos_2d.x, handle_pos_2d.y, handle_z + face),
                half: half_grip,
                along: dir,
                kind: HardwarePart::Grip,
            });
        }
    }

    // Deadbolt: 0.06 square, 0.012 across, on each face.
    if has_deadbolt {
        boxes.push(HardwareBox {
            centre: Vec3::new(handle_pos_2d.x, handle_pos_2d.y, deadbolt_z),
            half: [0.03, 0.006, 0.03],
            along: dir,
            kind: HardwarePart::Deadbolt,
        });
    }

    // Hinges: 0.09 tall, 0.03 along, 0.008 across.
    for c in &hinges_at {
        boxes.push(HardwareBox { centre: *c, half: [0.015, 0.004, 0.045], along: dir, kind: HardwarePart::Hinge });
    }

    Some(DoorHardwareLayout { handle_at: Some(handle_at), deadbolt_at, hinges_at, boxes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::Opening;

    fn wall() -> Wall {
        Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(10.0, 0.0), thickness: 0.2, ..Wall::default() }
    }

    fn opening(hinge_side: &str) -> Opening {
        Opening {
            width: 0.9,
            height: 2.1,
            sill: 0.0,
            offset: 5.0,
            hinge_side: hinge_side.to_string(),
            swing: "in".to_string(),
            style: "hinged".to_string(),
            ..Opening::default()
        }
    }

    fn hw() -> Hardware {
        Hardware { handle: "rose".to_string(), deadbolt: true, hinges: 3, function: "entry".to_string(), ..Hardware::default() }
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
            assert!(*z >= 0.25 - 1e-9 && *z <= top + 1e-9);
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
    fn sliding_door_does_not_fit() {
        let mut o = opening("left");
        o.style = "sliding".to_string();
        assert_eq!(fits(&o), Err("door hardware fits hinged doors".to_string()));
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
        for (i, c) in layout.hinges_at.iter().enumerate() {
            let hinge_box = layout.boxes.iter().find(|b| b.kind == HardwarePart::Hinge).unwrap();
            assert!(
                (c.x - hinge_box.centre.x).abs() <= hinge_box.half[0] + 1e-9
                    && (c.y - hinge_box.centre.y).abs() <= hinge_box.half[1] + 1e-9
                    && (c.z - hinge_box.centre.z).abs() <= hinge_box.half[2] + 1e-9,
                "hinge {} not in box",
                i
            );
        }
    }
}

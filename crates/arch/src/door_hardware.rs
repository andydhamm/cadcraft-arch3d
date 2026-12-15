//! Door hardware layout: handle, deadbolt, hinges and their bounding boxes.
//!
//! This module derives the 3D positions of a door's hardware (rose, grip, deadbolt, hinges)
//! from the opening and wall data. The geometry matches what `arch3d::openings` uses to build
//! the leaf, so the hardware sits on the leaf surface.

use cadcraft_doc::arch::hardware::{DoorFunction, DoorHandle};
use cadcraft_doc::arch::{DoorHardware as Hardware, Hinge as HingeSide, OpeningKind};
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

    // handle_at is the centre of the rose on the first face (across = +LEAF_THICKNESS/2).
    let handle_at = Vec3::new(handle_pos_x + across.x * (LEAF_THICKNESS / 2.0), handle_pos_y + across.y * (LEAF_THICKNESS / 2.0), handle_z);

    // Deadbolt position (when deadbolt or function Entry).
    let has_deadbolt = hw.deadbolt || matches!(hw.function, DoorFunction::Entry);
    let deadbolt_z = bottom + 1.067;
    let deadbolt_at = if has_deadbolt {
        Some(Vec3::new(handle_pos_x + across.x * (LEAF_THICKNESS / 2.0), handle_pos_y + across.y * (LEAF_THICKNESS / 2.0), deadbolt_z))
    } else {
        None
    };

    // Hinges: on the hinge edge, centred on the leaf's hinge-side face.
    let hinge_sign: f64 = if hinge_left { -1.0 } else { 1.0 };
    let hinge_x = hinge_sign * (w / 2.0 - 0.012);
    let hinge_pos_x = centre_x + dir.x * hinge_x;
    let hinge_pos_y = centre_y + dir.y * hinge_x;

    let n = hw.hinges as usize;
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

    // Build the boxes. The two leaf faces live at across = +/- LEAF_THICKNESS/2.
    let mut boxes: Vec<HardwareBox> = Vec::new();
    let faces = [LEAF_THICKNESS / 2.0, -LEAF_THICKNESS / 2.0];

    let handle_kind = hw.handle;
    let has_handle = !matches!(handle_kind, DoorHandle::None);

    // Rose: r 0.03, 0.006 across, on each face (for any handle kind).
    if has_handle {
        let half_rose = [0.03, 0.006, 0.03];
        for &face in &faces {
            boxes.push(HardwareBox {
                centre: Vec3::new(handle_pos_x + across.x * face, handle_pos_y + across.y * face, handle_z),
                half: half_rose,
                along: dir,
                kind: HardwarePart::Rose,
            });
        }
    }

    // Grip: knob = a 0.05 cube on each face; lever = a bar 0.11 along x 0.02 x 0.02 on each
    // face; handleset = a plate on the outside face plus a lever on the inside face.
    if has_handle {
        match handle_kind {
            DoorHandle::Knob => {
                for &face in &faces {
                    boxes.push(HardwareBox {
                        centre: Vec3::new(handle_pos_x + across.x * face, handle_pos_y + across.y * face, handle_z),
                        half: [0.025, 0.025, 0.025],
                        along: dir,
                        kind: HardwarePart::Grip,
                    });
                }
            }
            DoorHandle::Lever => {
                for &face in &faces {
                    boxes.push(HardwareBox {
                        centre: Vec3::new(handle_pos_x + across.x * face, handle_pos_y + across.y * face, handle_z),
                        half: [0.055, 0.01, 0.01],
                        along: dir,
                        kind: HardwarePart::Grip,
                    });
                }
            }
            DoorHandle::Handleset => {
                // Plate on the outside face (first face), lever inside (second face).
                boxes.push(HardwareBox {
                    centre: Vec3::new(handle_pos_x + across.x * faces[0], handle_pos_y + across.y * faces[0], handle_z),
                    half: [0.035, 0.01, 0.15],
                    along: dir,
                    kind: HardwarePart::Plate,
                });
                boxes.push(HardwareBox {
                    centre: Vec3::new(handle_pos_x + across.x * faces[1], handle_pos_y + across.y * faces[1], handle_z),
                    half: [0.055, 0.01, 0.01],
                    along: dir,
                    kind: HardwarePart::Grip,
                });
            }
            _ => {}
        }
    }

    // Deadbolt: 0.06 square, 0.012 across, on each face.
    if has_deadbolt {
        for &face in &faces {
            boxes.push(HardwareBox {
                centre: Vec3::new(handle_pos_x + across.x * face, handle_pos_y + across.y * face, deadbolt_z),
                half: [0.03, 0.006, 0.03],
                along: dir,
                kind: HardwarePart::Deadbolt,
            });
        }
    }

    // Function Privacy adds a small turn button on the inside rose.
    if matches!(hw.function, DoorFunction::Privacy) && has_handle {
        boxes.push(HardwareBox {
            centre: Vec3::new(handle_pos_x + across.x * (LEAF_THICKNESS / 2.0), handle_pos_y + across.y * (LEAF_THICKNESS / 2.0), handle_z),
            half: [0.012, 0.006, 0.012],
            along: dir,
            kind: HardwarePart::Grip,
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
}
